<h1 align="center">Romgi3Ds</h1>
<p align="center">
  Browse Romgi catalogs, save favorites and manage downloads on an Android handheld.<br>
  Built in Rust for touch and controller input, with optional TorBox support.
</p>

<p align="center">
  <a href="https://github.com/FateChopper/romgi/actions/workflows/android.yml?query=branch%3Achatgpt%2Freview-058"><img src="https://github.com/FateChopper/romgi/actions/workflows/android.yml/badge.svg?branch=chatgpt%2Freview-058" alt="Rust and Android build status"></a>
  <a href="https://github.com/FateChopper/romgi/actions/workflows/device.yml?query=branch%3Achatgpt%2Freview-058"><img src="https://github.com/FateChopper/romgi/actions/workflows/device.yml/badge.svg?branch=chatgpt%2Freview-058" alt="Android emulator display test status"></a>
</p>

<p align="center">
  <strong><a href="https://github.com/FateChopper/romgi/releases/download/v0.4.1/Romgi3Ds-arm64.apk">Download the official Romgi3Ds 0.4.1 beta · ARM64 APK</a></strong><br>
  <a href="https://github.com/FateChopper/romgi/releases/download/v0.4.1/Romgi3Ds-arm64.apk.sha256">SHA-256 checksum</a> ·
  <a href="https://github.com/FateChopper/romgi/releases/tag/v0.4.1">Release notes</a> ·
  <a href="docs/build.md">Build and test</a><br>
  <sub>Requires Android 11 or newer, ARM64 and OpenGL ES 3</sub>
</p>

<p align="center">
  <img src="docs/Hero-1920-options.webp" width="60%" alt="Settings preview with floating tools and a smiling shopping bag">
  <img src="docs/Controls-1240-options.webp" width="38.75%" alt="Settings / Other selected in the touchscreen carousel">
</p>

> [!IMPORTANT]
> **Beta 0.5.8 (code 14) is under review.** The badges track [the review branch](https://github.com/FateChopper/romgi/tree/chatgpt/review-058). The official release is still **0.4.1**. Signing is blocked until the original signing key is available. Keep your existing installation and wait for a signed update.
>
> **Dual screen is experimental on the AYN Thor.** If the lower panel stays blank or shows Android, [check the display status or switch to one screen](#using-two-screens). Physical Thor verification is still needed.

## Update the original app

Install the [signed release](https://github.com/FateChopper/romgi/releases/tag/v0.4.1) over an older official build to keep your catalogs, favorites and downloads. If Android reports a signature conflict, **keep the installed app** and [verify the APK](docs/build.md#verify-a-downloaded-apk). Uninstalling erases local data.

**In the 0.5.8 candidate**, open **Settings → App updates**. By default, the app checks GitHub at startup at most once every 12 hours. Choose **Check now** to check sooner, even if you have turned off **Automatic checks**.

When a newer release is available, choose **Download update**. If Android asks for permission to install apps from Romgi3Ds, allow it, return and choose **Continue installation**. Confirm the update in Android. The app only downloads an APK when you request it.

## Get started

1. Open **Catalog → Romgi catalog**, review the size and title count, then choose **Import catalog**. For your own v4 database, use **Add by address** or open a local `.db` or `.db.gz` file with **Romgi3Ds** in Android Files.
2. In **Browse**, filter by system and region. Use **Catalog → Sources** to narrow results to one provider. Open a title and press **Y** to save it to Favorites.
3. If the catalog offers files, choose one. Direct HTTPS downloads work without an account. TorBox entries require a connection and a separate confirmation. The APK includes no games. Only download files you have permission to use.
4. Manage transfers in **Downloads**. To keep a separate copy in the shared `Downloads/Romgi` folder, open a completed file in **Library** and choose **Save to Downloads**.

Read the [catalog and storage guide](upstream.md) for offline switching, updates, file limits and recovery.

## Nintendo Switch catalogs in Beta 0.5.8

Open **Catalog** (or **Catalog → Saved catalogs** if you already have one). Choose **Switch games • US** or **Switch games • UK** for English TitleDB listings, about 100 MB each. **Switch homebrew** lists community apps from ForTheUsers (4TU).

Review **Metadata only**, then choose **Import catalog** to download the list. All three lists support offline search and favorites. They contain no game files, homebrew packages or download links. See [Switch sources and licenses](upstream.md#nintendo-switch-catalogs).

## Copy downloads to a ROMs folder in Beta 0.5.8

1. Open **Settings → Choose ROMs folder**. Check the suggested folder in Android’s picker, or open or create a writable folder such as `ROMs` on internal storage or an SD card. Select the parent of your system folders, then choose **Use this folder** and allow access.
2. Romgi3Ds remembers your choice. As eligible catalog downloads finish, it copies them into matching system folders or creates missing ones. The original stays in **Library**, so leave space for both copies.
3. For an older game or a retry, open **Library → File details → Copy to ROMs folder**. Choosing a folder leaves existing Library items in place. [See supported files, conflicts and changing folders](upstream.md#roms-folder-copies).

## Get API keys in Beta 0.5.8

Open **Settings → TorBox** or **Settings → SteamGridDB**. Choose **Get API keys** in either menu or above the key-entry keyboard to open that provider’s page in your browser. On a controller, press **Up** from the top row of keys, then **A**. Copy your key and return to the app to paste it.

## SteamGridDB in Beta 0.5.8

Use **Settings → SteamGridDB → Enter API key** to paste your [own SteamGridDB key](https://www.steamgriddb.com/profile/preferences/api). The app checks it with a fixed search for “Portal”. It saves each provider’s API key in an encrypted private file. Android Keystore holds separate encryption keys for SteamGridDB and TorBox. **Disconnect** removes the saved key and cached matches.

When connected, opening a game without a cached match can send its title to SteamGridDB. The app skips titles that look like paths or links, including common relative paths and encoded URLs. Keep private information out of catalog titles. A single exact match can supply a name, release year, verification status, game ID, and a portrait cover with artist credit. Browse, favorites and the queue reuse matching covers. If the new image fails to load, the original catalog artwork is used when available. The app keeps up to 256 matches on this device. The catalog and download identifiers stay unchanged. Choose the SteamGridDB row in game details to refresh a match.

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

If Beta 0.5.8 cannot read or remove your TorBox key, choose **Settings → TorBox → Remove saved key** and confirm to retry. Check the result before closing the app. Reconnect and select **Resume** to restart paused transfers.

Romgi3Ds sends a catalog torrent hash to TorBox only after you confirm a transfer. The queue stores file references and requests fresh links on retry. [See privacy details and limits](upstream.md#torbox-transfers).

## Using two screens

Turn on both panels before launching the app. From **Browse** on the main menu, press **Left** once and **A** to open **Settings / Other**.

Turn on **Dual screen**. If the lower panel still shows Android, dismiss the Thor dashboard, choose **Reconnect screen** and wait ten seconds. [Check the display status](docs/build.md#lower-screen-troubleshooting). Android can cover the lower window even when both displays report frames.

**In the 0.5.8 candidate**, use the buttons along the bottom of the preview if you cannot reach the controls.

| Button | What it does |
| --- | --- |
| **One screen** | Brings the controls back to the main display and saves that choice across restarts. Choose **Settings → Reconnect screen** to use both panels again. |
| **Reconnect** | Tries the other display method when available. |
| **Swap screens** | Exchanges the preview and controls while keeping both screens active. |

If Android pauses the lower activity, the main panel regains the controls while Romgi3Ds retries. If your launcher supports it, you can also leave the main window open and launch Romgi3Ds directly on the lower panel. That window takes priority over a pending automatic launch.

**Refresh rate** requests up to 120 Hz or 60 Hz. The device chooses the actual mode.

<details>
<summary>See the Browse menu on both displays</summary>

<p align="center">
  <img src="docs/Hero-1920-home.webp" width="60%" alt="Upper Browse preview with the smiling bag">
  <img src="docs/Controls-1240-home.webp" width="38.75%" alt="Touchscreen with Browse selected, search field and shortcuts">
</p>

</details>

The screenshots come from the app’s offscreen renderer and predate the **One screen** and **Reconnect** buttons. The TorBox review uses a sample file.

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
