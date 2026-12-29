//! A display ID is assigned by Android, not by the model of the handheld.
//! A window counts as present only after an actual frame has reached EGL.
use std::time::{Duration, Instant};

pub(crate) const GRACE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Display {
    pub id: i32,
    pub width: i32,
    pub height: i32,
}

pub(crate) fn destinations(here: i32, screens: &mut Vec<Display>) {
    screens.retain(|d| d.id != here && (here == 0 || d.id == 0));
    // Prefer the Thor panel over an attached TV or a virtual display. Other
    // handhelds retain Android's order. Orientation can change on wake.
    screens.sort_by_key(|d| !matches!((d.width, d.height), (1240, 1080) | (1080, 1240)));
}

pub(crate) struct Frames {
    last: Instant,
    ready: bool,
}

impl Default for Frames {
    fn default() -> Self {
        Self {
            last: Instant::now(),
            ready: false,
        }
    }
}

impl Frames {
    pub fn presented(&mut self, now: Instant) -> bool {
        self.last = now;
        !std::mem::replace(&mut self.ready, true)
    }

    pub fn lost(&mut self) {
        self.ready = false;
    }

    pub fn stale(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last) >= GRACE
    }

    pub fn visible(&self, now: Instant) -> bool {
        self.ready && !self.stale(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_handheld_over_external_screen_in_either_orientation() {
        let hdmi = Display {
            id: 2,
            width: 1920,
            height: 1080,
        };
        let main = Display { id: 0, ..hdmi };
        for (width, height) in [(1240, 1080), (1080, 1240)] {
            let lower = Display {
                id: 9,
                width,
                height,
            };
            let mut screens = vec![main, hdmi, lower];
            destinations(0, &mut screens);
            assert_eq!(screens, [lower, hdmi]);
            let mut screens = vec![hdmi, lower, main];
            destinations(9, &mut screens);
            assert_eq!(screens, [main]);
        }
    }

    #[test]
    fn stopped_failed_and_stalled_panels_allow_recovery() {
        let mut frames = Frames::default();
        let now = Instant::now();
        assert!(!frames.visible(now) && !frames.stale(now));
        assert!(frames.stale(now + GRACE));
        assert!(frames.presented(now));
        assert!(!frames.presented(now));
        assert!(frames.visible(now));
        frames.lost();
        assert!(!frames.visible(now));
        assert!(frames.presented(now));
        assert!(!frames.visible(now + GRACE));
        assert!(frames.stale(now + GRACE));
    }
}
