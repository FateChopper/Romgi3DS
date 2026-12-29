<h1 align="center">Romgi3Ds</h1>
<p align="center">
  Browse Romgi catalogs, save favorites and manage downloads on an Android handheld.<br>
  Built in Rust for touch and controller input, with optional TorBox support.
</p>

<p align="center">
  <a href="https://github.com/FateChopper/romgi/actions/workflows/android.yml"><img src="https://github.com/FateChopper/romgi/actions/workflows/android.yml/badge.svg?branch=main" alt="Rust and Android build status"></a>
  <a href="https://github.com/FateChopper/romgi/actions/workflows/device.yml"><img src="https://github.com/FateChopper/romgi/actions/workflows/device.yml/badge.svg?branch=main" alt="Android emulator display test status"></a>
</p>

<p align="center">
  <strong><a href="https://github.com/FateChopper/romgi/releases/download/v0.4.1/Romgi3Ds-arm64.apk">Download Romgi3Ds 0.4.1 beta · ARM64 APK</a></strong><br>
  <a href="https://github.com/FateChopper/romgi/releases/download/v0.4.1/Romgi3Ds-arm64.apk.sha256">SHA-256 checksum</a> ·
  <a href="https://github.com/FateChopper/romgi/releases/tag/v0.4.1">Release notes</a> ·
  <a href="docs/build.md">Build and test</a><br>
  <sub>Requires Android 11 or newer, ARM64 and OpenGL ES 3</sub>
</p>

<p align="center">
  <img src="docs/Hero-1920-options.webp" width="60%" alt="Settings preview with floating tools and a smiling shopping bag">
  <img src="docs/Controls-1240-options.webp" width="38.75%" alt="Settings / Other selected in the touchscreen carousel">
</p>

**Upgrading from 0.4.0 or 0.3.0?** Install the signed beta over your existing GitHub build to keep your catalogs, favorites and files. If Android reports a signature conflict, check which build you installed before uninstalling. Removing the app can erase local data.

> [!IMPORTANT]
> **Beta 0.5 (0.5.0) installs separately as Romgi3Ds Test.** The release link above installs the older, regular beta. For this preview, get the ARM64 artifact from [the branch workflow](https://github.com/FateChopper/romgi/actions/workflows/android.yml?query=branch%3Achatgpt%2Fthor-presentation).
>
> **Dual screen is experimental on the AYN Thor.** If the lower panel stays blank or shows Android, [check the display status or switch to one screen](#using-two-screens). Physical Thor verification is still needed.

## Get started

1. Open **Catalog → Romgi catalog**, review the size and title count, then choose **Import catalog**. For your own v4 database, use **Add by address** or open a local `.db` or `.db.gz` file with Romgi3Ds in Android Files.
2. In **Browse**, filter by system and region. Use **Catalog → Sources** to narrow results to one provider. Open a title and press **Y** to save it to Favorites.
3. Choose a file. Direct HTTPS downloads work without an account. TorBox entries require a connection and a separate confirmation. The APK includes no games. Only download files you have permission to use.
4. Manage transfers in **Downloads**. To keep a separate copy in the shared `Downloads/Romgi` folder, open a completed file in **Library** and choose **Save to Downloads**.

Read the [catalog and storage guide](upstream.md) for offline switching, updates, file limits and recovery.

## SteamGridDB on the test branch

Use **Settings → SteamGridDB → Enter API key** to paste your [own SteamGridDB key](https://www.steamgriddb.com/profile/preferences/api). The app checks it using a fixed search for “Portal” before saving it separately in Android Keystore. **Disconnect** removes the saved key and cached matches.

Opening a game sends its title to SteamGridDB when connected. The app skips common file paths and links. A single exact match can supply a name, release year, verification status, game ID, and a portrait cover with artist credit. Browse, favorites and the queue reuse matching covers. If the new image fails to load, the original catalog artwork is used when available. The app keeps up to 256 matches on this device. The catalog and download identifiers stay unchanged. Choose the SteamGridDB row in game details to refresh a match.

The ARM64 GitHub Actions preview for this branch installs as **Romgi3Ds Test** with separate data. Keep your signed installation. To replace a preview with a different development certificate, remove only the test app, which also removes its test data.

## Connect TorBox

Copy your API key from [TorBox settings](https://torbox.app/settings). Open **Settings → TorBox → Enter API key → Paste → Done**. The app masks the key during entry and verifies it before saving. Use **Test connection** to check it later.

<p align="center">
  <img src="docs/torbox.webp" width="46%" alt="TorBox account options in Romgi3Ds">
  <img src="docs/torbox-review.webp" width="46%" alt="Confirmation screen for a sample catalog file showing the size and cancel option">
</p>

| Where to start | What happens |
| --- | --- |
| **TorBox → My files** | Browse up to 250 compatible files from the 100 most recent torrents on your account. Choose a ready file and confirm its download. No catalog is required. |
| **Browse → Title → TorBox** | Confirming adds the torrent to your account only if TorBox already has it cached. Romgi3Ds checks the path and size, then requests just the selected file. If the file is ambiguous or unavailable, the transfer stops. |
| **TorBox → Disconnect** | Confirm to forget the saved key and pause TorBox transfers. Completed files stay on the device. Direct downloads continue. |

Romgi3Ds encrypts your API key using Android Keystore. It sends a catalog torrent hash to TorBox only after you confirm a transfer. The queue stores file references and requests fresh links on retry. [See privacy details and limits](upstream.md#torbox-transfers).

## Using two screens

Turn on both panels before launching the app. From **Browse** on the main menu, press **Left** once and **A** to open **Settings / Other**.

- Turn on **Dual screen**. The app tries a touchable window first on a Thor-sized lower screen and falls back to a second activity if needed. It waits for the companion to draw its first frame before moving controls there.
- On the test branch, tap **Swap screens** on the preview if the controls are hidden. Dismiss the Thor dashboard if visible. **Reconnect screen** switches between an activity and a Presentation when supported. Wait ten seconds, then [check the message under that row](docs/build.md#lower-screen-troubleshooting).
- Turn **Dual screen** off to keep everything on the main display. This also lets you run a different app on the lower panel without Romgi3Ds trying to bring its controls back.
- Once connected, choose **Swap screens** to exchange the preview and controls. **Refresh rate** requests up to 120 Hz or 60 Hz. The device chooses the actual mode.

<details>
<summary>See the Browse menu on both displays</summary>

<p align="center">
  <img src="docs/Hero-1920-home.webp" width="60%" alt="Upper Browse preview with the smiling bag">
  <img src="docs/Controls-1240-home.webp" width="38.75%" alt="Touchscreen with Browse selected, search field and shortcuts">
</p>

</details>

The screenshots come from the app’s offscreen renderer. The TorBox review uses a sample file.

## Controls

| Input | Action |
| --- | --- |
| D-pad, stick or swipe | Move through the carousel or list |
| A or tap | Select a tile or activate a row |
| B or Android Back | Return to the previous screen |
| X / Y | Open search / toggle a favorite in title details |
| L / R | Change pages in Browse |
| Select | Return to the main menu |
| Start, Enter or Done | Submit text |
| Left / right on volume | Adjust the music level |

Tap the music icon to mute **Tide Pool**, or open **Music** to adjust the volume. **Settings → Reduce motion** turns off wallpaper motion, carousel easing and page transitions.

## About this fork

Romgi3Ds is an independent Android fork of [Christian Prado’s Romgi](https://github.com/caprado/romgi). The [original Flutter client](https://github.com/FateChopper/romgi/tree/upstream-flutter) is preserved separately. The Rust client uses Android native APIs, SQLite and OpenGL ES. See [build instructions and test coverage](docs/build.md).

The original code is [MIT licensed](LICENSE). Nunito is distributed under the [SIL Open Font License](assets/OFL.txt). The [vector symbols](src/symbols.rs), wallpaper and original menu music were created for this fork.
