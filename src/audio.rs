//! A single music stream for the whole application, shared by both displays.
//! Decode and blocking AAudio I/O run off the render and real-time threads.

use lewton::{inside_ogg::OggStreamReader, VorbisError};
use std::io::Cursor;

const MUSIC: &[u8] = include_bytes!("../assets/tide.ogg");
const RATE: usize = 48_000;
const CHANNELS: usize = 2;

struct Track(OggStreamReader<Cursor<&'static [u8]>>);

impl Track {
    fn new() -> Result<Self, VorbisError> {
        OggStreamReader::new(Cursor::new(MUSIC)).map(Self)
    }

    /// Keep the output stream and gain continuous across the Vorbis granule boundary.
    fn packet(&mut self) -> Result<Vec<i16>, VorbisError> {
        loop {
            match self.0.read_dec_packet_itl()? {
                Some(samples) if !samples.is_empty() => return Ok(samples),
                Some(_) => continue, // Vorbis priming packet.
                None => *self = Self::new()?,
            }
        }
    }
}

#[derive(Default)]
struct Gain {
    value: f32,
    target: f32,
    remaining: usize,
}

impl Gain {
    fn apply(&mut self, pcm: &mut [i16], target: f32) {
        if self.target != target {
            self.target = target;
            self.remaining = if target == 0.0 { RATE / 16 } else { RATE / 8 };
        }
        // One gain per stereo frame. A new ramp begins at the current gain,
        // even if the previous ramp was interrupted by a lifecycle change.
        for pair in pcm.as_chunks_mut::<CHANNELS>().0 {
            if self.remaining > 0 {
                self.value += (target - self.value) / self.remaining as f32;
                self.remaining -= 1;
            }
            for sample in pair {
                *sample = (*sample as f32 * self.value).round() as i16;
            }
        }
    }
}

#[cfg(target_os = "android")]
pub use android::Audio;

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use ndk::audio::{
        AudioContentType, AudioDirection, AudioError, AudioFormat, AudioSharingMode, AudioStream,
        AudioStreamBuilder, AudioStreamState, AudioUsage,
    };
    use std::{
        sync::{
            atomic::{AtomicU32, Ordering},
            Arc,
        },
        thread::{self, JoinHandle},
        time::Duration,
    };

    pub struct Audio {
        target: Arc<AtomicU32>,
        worker: Option<JoinHandle<()>>,
    }

    impl Audio {
        pub fn new() -> Self {
            let target = Arc::new(AtomicU32::new(0));
            let command = target.clone();
            let worker = thread::Builder::new()
                .name("romgi-music".into())
                .spawn(move || {
                    if let Err(err) = run(&command) {
                        log::warn!("Menu audio unavailable: {err:?}");
                    }
                })
                .map_err(|err| log::warn!("Music thread unavailable: {err}"))
                .ok();
            Self { target, worker }
        }

        pub fn set(&mut self, volume: f32, foreground: bool) {
            let next = if foreground && volume.is_finite() {
                volume.clamp(0.0, 1.0)
            } else {
                0.0
            };
            if self.target.load(Ordering::Relaxed) != next.to_bits() {
                self.publish(next);
            }
        }

        fn publish(&self, value: f32) {
            self.target.store(value.to_bits(), Ordering::Release);
            if let Some(worker) = &self.worker {
                worker.thread().unpark();
            }
        }
    }

    impl Drop for Audio {
        fn drop(&mut self) {
            self.publish(-1.0);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    fn open() -> Result<AudioStream, AudioError> {
        let stream = AudioStreamBuilder::new()?
            .direction(AudioDirection::Output)
            .sharing_mode(AudioSharingMode::Shared)
            .usage(AudioUsage::Game)
            .content_type(AudioContentType::Music)
            .channel_count(CHANNELS as i32)
            .sample_rate(RATE as i32)
            .format(AudioFormat::PCM_I16)
            .open_stream()?;
        if stream.channel_count() != CHANNELS as i32
            || stream.sample_rate() != RATE as i32
            || stream.format() != AudioFormat::PCM_I16
        {
            return Err(AudioError::InvalidFormat);
        }
        // Prime with silence before starting the endpoint.
        let _ = write_frames(&stream, &[0; CHANNELS * 960], 0)?;
        stream.request_start()?;
        Ok(stream)
    }

    fn write_frames(
        stream: &AudioStream,
        pcm: &[i16],
        timeout_ns: i64,
    ) -> Result<usize, AudioError> {
        let frames = pcm.len() / CHANNELS;
        // SAFETY: open() verified stereo PCM16. AAudio reads at most 'frames'
        // interleaved pairs and does not retain the pointer after this call.
        let result = unsafe { stream.write(pcm.as_ptr().cast(), frames as i32, timeout_ns) };
        let written = match result {
            Ok(n) => n as usize,
            // ndk 0.9 treats every nonzero AAudio result as an error. For
            // AAudioStream_write a positive value is a successful frame count.
            Err(e) if i32::from(e) > 0 => i32::from(e) as usize,
            Err(e) => return Err(e),
        };
        if written > frames {
            return Err(AudioError::Internal);
        }
        Ok(written)
    }

    fn write_all(stream: &AudioStream, mut pcm: &[i16]) -> Result<(), AudioError> {
        while !pcm.is_empty() {
            let written = write_frames(stream, pcm, 100_000_000)?;
            if written == 0 {
                return Err(AudioError::Timeout);
            }
            pcm = &pcm[written * CHANNELS..];
        }
        Ok(())
    }

    fn run(command: &AtomicU32) -> Result<(), VorbisError> {
        let mut track = Track::new()?;
        let mut stream: Option<AudioStream> = None;
        let mut gain = Gain::default();
        loop {
            let target = f32::from_bits(command.load(Ordering::Acquire));
            if target <= 0.0 && gain.value == 0.0 {
                // Drain the fade, then release the device while preserving the
                // decoder position. No background polling or silent writes.
                if let Some(output) = stream.take() {
                    let _ = output.request_stop();
                    let _ = output.wait_for_state_change(AudioStreamState::Stopping, 120_000_000);
                }
                if target < 0.0 {
                    break;
                }
                thread::park();
                continue;
            }

            if stream.is_none() {
                match open() {
                    Ok(output) => stream = Some(output),
                    Err(err) => {
                        log::warn!("Opening menu audio: {err}");
                        thread::park_timeout(Duration::from_secs(2));
                        continue;
                    }
                }
            }

            let mut pcm = track.packet()?;
            gain.apply(&mut pcm, target.max(0.0));
            if let Some(output) = &stream {
                if let Err(err) = write_all(output, &pcm) {
                    // Device routes can change when headphones are connected.
                    log::warn!("Reopening menu audio: {err}");
                    stream = None;
                    gain = Gain::default();
                    thread::park_timeout(Duration::from_millis(250));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_is_stereo_aligned_and_reversible() {
        let mut gain = Gain::default();
        let mut pcm = vec![16000; CHANNELS * 1200];
        gain.apply(&mut pcm, 1.0);
        assert!(pcm.windows(2).all(|s| s[1] >= s[0]));
        assert!(pcm.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
        let mut fade = vec![16000; CHANNELS * (RATE / 16)];
        gain.apply(&mut fade, 0.0);
        assert!((fade[0] - pcm[pcm.len() - 1]).abs() <= 2);
        assert!(fade.windows(2).all(|s| s[1] <= s[0]));
        assert_eq!(gain.value, 0.0);
        assert_eq!(fade.last(), Some(&0));
    }

    #[test]
    fn soundtrack_is_stereo_and_loops_on_the_exact_frame() {
        let mut track = Track::new().unwrap();
        assert_eq!(track.0.ident_hdr.audio_sample_rate, RATE as u32);
        assert_eq!(track.0.ident_hdr.audio_channels, CHANNELS as u8);
        let first = track.packet().unwrap();
        // Seek close to the end to avoid decoding 80 seconds in debug builds.
        track.0.seek_absgp_pg((RATE * 79) as u64).unwrap();
        let last = (RATE * 80) as u64;
        for _ in 0..500 {
            let _ = track.packet().unwrap();
            if track.0.get_last_absgp() == Some(last) {
                assert_eq!(track.packet().unwrap(), first);
                return;
            }
        }
        panic!("missing 80-second loop boundary");
    }
}
