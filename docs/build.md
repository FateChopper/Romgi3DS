# Build and test Romgi3Ds

[Back to the project](../README.md) · [Catalog guide](../upstream.md) · [GitHub Actions](https://github.com/FateChopper/romgi/actions)

Run commands from the repository root. The source crate and native library retain the name `romgi`. The Android application label is **Romgi3Ds** and the package is `dev.fatechopper.romgi`.

## Host checks

Use a current stable Rust toolchain with rustfmt and Clippy. The SQLite and TLS dependencies also need a C compiler and build tools.

```sh
rustup component add rustfmt clippy
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --lib
```

The standard tests run without a live catalog, TorBox account or game downloads. Small SQLite and gzip fixtures exercise search, source filters, catalog upgrades and failed refreshes. Loopback transfers cover ranges, queue recovery and cancellation at completion. TorBox tests intercept requests before network access and exercise account checks, cache-only adds, pack matching, credential handling and service errors.

## ARM64 APK

Use Linux or macOS with a JDK, `zip`, Android SDK Platform 36, Build Tools 36.0.0 and NDK 28.2.13676358. Set `ANDROID_HOME` to the SDK root. Set `ANDROID_NDK_HOME` if the NDK is installed separately.

```sh
rustup target add aarch64-linux-android
bash scripts/build-android.sh
```

The [build script](../scripts/build-android.sh) checks the NativeActivity entry point, ELF segment alignment, APK alignment for 16 KiB pages and the Android signature. The default output is `target/android/Romgi3Ds-arm64.apk`. If you set `CARGO_TARGET_DIR`, look under its `android/` directory instead.

The script creates a local development keystore outside the checkout. Keep it private and reuse it for your own upgrades. A local or CI-generated certificate will usually differ from the [signed previews](https://github.com/FateChopper/romgi/releases). Use a separate test device or emulator to avoid replacing an installation with important data.

To verify a downloaded preview on Linux, put both release assets in one directory and run the following there.

```sh
sha256sum -c Romgi3Ds-arm64.apk.sha256
"$ANDROID_HOME/build-tools/36.0.0/apksigner" verify --print-certs Romgi3Ds-arm64.apk
```

The [release workflow](../.github/workflows/release.yml) checks the signing certificate, package, version, application label, ABI and checksum before publication. Compare the signer digest with the one pinned there. The checksum identifies a particular APK and changes between builds.

## Offscreen rendering

On Linux, install Mesa, EGL and OpenGL ES. On Ubuntu, the runtime packages used in CI are `libegl1`, `libgles2` and `libgl1-mesa-dri`.

```sh
cargo run --locked --example dual_test
cargo run --locked --example capture
```

The dual test checks two EGL contexts, navigation, rapid reversals, swapped roles, resizing and single-screen fallback. It also checks transition and settled frames for **26 routes** in preview, controls and single-screen layouts. The capture example writes images under `captures/` using the app renderer and sample data, including a 3840 × 2160 upper-screen capture.

## Android emulator

Use a fresh Android 13 x86_64 emulator with `adb` and GNU `timeout` on your path. Keep the default Cargo output directory for the device script. The script changes the emulator’s simulated display configuration and clears its log buffer.

```sh
rustup target add x86_64-linux-android
ROMGI_DEVICE_SMOKE=1 bash scripts/build-android.sh x86_64
bash scripts/test-device.sh
```

The [emulator workflow](../.github/workflows/device.yml) runs a test-only Android Keystore round trip, enters synthetic characters on the masked key screen, then exercises display attachment, removal and reconnection. It saves logs and screenshots to `captures/device/`. No real API key is needed. Leave `ROMGI_DEVICE_SMOKE` unset for normal builds.

## Optional full catalog check

Use an existing local v4 `version.json` with its matching `romdb.db.gz` in the same folder. Every listed source needs at least one entry. Allow room for the expanded database and indexes.

```sh
ROMGI_TEST_MANIFEST=/path/to/version.json \
  cargo test --locked --lib check_full_catalog_offline -- --ignored --nocapture
```

The test imports into temporary storage, verifies title counts and each source filter, searches for a title and reopens the saved copy offline. It requests no game files. Set `ROMGI_TEST_CAPTURE=1` for screenshots of the source list on a host with EGL.

## Display behavior and hardware checks

The two Android NativeActivity windows share one model and one audio stream. Each has an independent EGL context and swap interval. When the main window looks for a companion, it prefers the Thor’s 1240 × 1080 panel in either orientation. Android must allow the second activity to launch. The app waits for a successful frame before treating a display as connected.

The renderer requests a native-resolution mode up to 120 Hz, or up to 60 Hz with the rate preference lowered. Android chooses the actual refresh rate. Elapsed time drives animation. The ES 3 background shader uses a mipmapped 3840 × 2160 single-channel pattern. Text and vector icons render at each display’s resolution. Downloaded covers are limited to 1024 pixels on the longest side. The original 80-second **Tide Pool** loop streams from a local 48 kHz stereo Vorbis file.

**AYN Thor support remains experimental.** The lower panel has been reported to stay blank or show Android. Emulator results cannot establish physical panel routing or sustained frame rate. For a useful hardware report, include the app version, firmware, panel settings and these observations.

1. Launch with both screens on. Check whether each panel displays the expected content, then try **Settings → Reconnect screen** and **Swap screens**.
2. Disable and re-enable the lower panel. Check one-screen controls, selection continuity and recovery after sleep and wake.
3. Check audio focus and confirm there is only one music stream. Compare scrolling and artwork loading on each panel. Record observed refresh modes and dropped frames separately.
4. Test Android Files on a cold and warm launch. Try accepting and declining an import, opening a duplicate and interrupting an update. Confirm the previous catalog remains usable after a failed refresh.

Before sharing logs or screenshots, remove any account details, private filenames, credentials and download links.
