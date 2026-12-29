# Romgi for dual-screen handhelds

**Version 0.3.0** is a native Rust preview of [Christian Prado’s Romgi](https://github.com/caprado/romgi) for Android 11 and newer. Browse a compatible catalog, save favorites and manage direct downloads with a controller or the touch screen. The APK includes an original menu soundtrack and no games.

<p align="center">
  <img src="docs/Hero-1920-options.webp" alt="Two floating spanners and a shopping bag on the upper display" width="720"><br>
  <img src="docs/Controls-1240-options.webp" alt="Settings / Other selected in the amber carousel" width="465">
</p>

The images above are offscreen captures from the app. A highlighted tile on the lower panel drives the banner on the upper panel. **Settings → Swap screens** switches their roles. With one available display, the app keeps navigation and all actions together.

The bag, tools, controller, cartridges and other menu symbols are drawn from vector paths in [Rust](src/symbols.rs). The orange frame stays in place while the carousel moves. Touching a setting also moves controller focus and updates the upper panel. Tap the scroll track to jump to a row.

<details>
<summary>Browse on both displays</summary>
<p align="center">
  <img src="docs/Hero-1920-home.webp" alt="Browse banner with the smiling bag" width="720"><br>
  <img src="docs/Controls-1240-home.webp" alt="Browse, search field and shortcut strip" width="465">
</p>
</details>

## Catalogs in 0.3.0

Open **Catalog → Romgi catalog** to check the weekly database. Review its version, download size and number of titles, then choose **Import catalog**. Once installed, **Catalog → Sources** shows the recorded health and title counts for each source. Pick a source to filter Browse or choose **All sources** to clear that filter. Titles can appear under more than one source.

<p align="center">
  <img src="docs/sources.webp" alt="Source selection on the lower display, captured using the December 27 catalog" width="465">
</p>

Use **Saved catalogs** to add another database, switch offline, or remove an inactive copy. An existing 0.2.0 installation retains its database and favorites. **Check for updates** reads a small version file before downloading any new database. The catalog belongs to the upstream project, which does not provide support for this fork.

[Android previews and checksums](https://github.com/FateChopper/romgi/releases)

## Getting started

Install the ARM64 preview on an Android 11+ device with OpenGL ES 3. On a dual-screen handheld such as the AYN Thor, turn on both panels and open Romgi. From **Browse**, press **Left** once to highlight **Settings / Other**, then press **A**. Check **Dual screen** to see whether Android has opened the companion window.

| Status | What it means |
| --- | --- |
| Connected | The main display shows the preview and the companion shows the controls by default. Choose **Swap screens** to reverse them. |
| Auto • one screen active | Romgi is looking for a second display. The menu remains usable on one screen. Check that Android allows apps to open on the other panel. |
| Off | Press **A** on this row to turn automatic detection back on. |

To use your own v4 database, choose **Add by address**. After the first import you will find it in **Saved catalogs**. Android file managers that grant access to local database files can also use **Open with → Romgi**. Confirm the import inside the app. A failed refresh leaves the previous database in place.

Choose **Browse** to filter by system and region. Open a title, then choose an authorized direct download. **Library → File details → Save to Downloads** copies a completed file to the shared Downloads/Romgi folder. The original stays in app storage and may be removed on uninstall.

| Control | Action |
| --- | --- |
| D-pad, stick, swipe | Move through the carousel or list |
| A, tap | Select the focused tile or activate a row |
| B, Android Back | Return to the previous screen |
| X / Y | Open search / toggle a favorite in game details |
| L / R | Page through results |
| Select | Return to the main menu |
| Start, Enter or Done | Submit text |
| Left / right on volume | Adjust the music level |

Tap the music icon to mute. The Music tile opens the volume controls. The 80-second original track **Tide Pool** streams from a local 48 kHz stereo Vorbis file. Playback fades when both windows lose focus.

## Build and test

Use current stable Rust, a JDK, zip, Android SDK 36, Build Tools 36.0.0 and NDK 28.2.13676358 on Linux or macOS. Set ANDROID_HOME to the SDK root. The script accepts ANDROID_NDK_HOME for a separate NDK installation.

```sh
rustup target add aarch64-linux-android
cargo test --locked --lib
bash scripts/build-android.sh
```

The script verifies NativeActivity linkage, APK signing and 16 KiB alignment. It produces `target/android/Romgi-arm64.apk`. Keep your local development keystore for subsequent updates. Builds from other machines or ephemeral CI runners may have a different signing key.

On Linux with Mesa, EGL and OpenGL ES installed, run the offscreen checks and create captures with these commands.

```sh
cargo run --locked --example dual_test
cargo run --locked --example capture
```

The dual test checks navigation, rapid reversals, role swaps, the transition and settled frames for all 21 screens in three layouts, and surface resizing. The capture command also saves those layouts with synthetic catalog and download entries under `captures/`. No live catalog is needed. The Android emulator workflow installs an x86_64 build and captures selection changes across display attachment, removal and reconnection.

## Display and performance

Two Android NativeActivity windows share one model and one audio stream. Each has an independent EGL context and swap interval. Android must allow launching the second activity on the selected panel. A display can also reject a refresh-rate request. On supported panels the app requests a native-resolution mode up to 120 Hz, or up to 60 Hz with the rate preference lowered. Each frame uses elapsed time for motion. **Reduce motion** disables the moving wallpaper, carousel easing and page transitions.

The ES 3 background shader uses a mipmapped 3840 × 2160 single-channel pattern. Text and vector icons render at the resolution of each display. Downloaded covers are limited to 1024 pixels on the longest side. The capture example renders the upper panel at 4K. Sustained frame rate requires a hardware test. Verify timing, panel routing, audio interruptions and suspend/resume on the target hardware before treating this as a release.

## Scope of this port

The app code in this branch is Rust. It uses Android platform APIs, SQLite, embedded GLSL and native dependencies. The [preserved Flutter branch](https://github.com/FateChopper/romgi/tree/upstream-flutter) contains the original client. This preview covers multiple v4 catalogs, source filters, search, public HTTPS files, two concurrent downloads, pause and resume, favorites, export and local library tracking. Torrent transport, account login, automatic archive extraction, per-system public destinations and a persistent Android foreground service remain outside this build. See [catalog compatibility and storage](upstream.md).

## Credits

The original Romgi code is distributed under the [MIT license](LICENSE). Nunito is distributed under the [SIL Open Font License](assets/OFL.txt). The vector symbols, wallpaper and instrumental theme were created for this fork.
