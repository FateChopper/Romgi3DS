# Romgi3Ds user guide

[Home](../README.md) · [Catalogs and storage](../upstream.md) · [Troubleshooting](build.md#lower-screen-troubleshooting)

**Published beta 0.5.33** requires Android 11 or newer, ARM64 and OpenGL ES 3. [Download the signed APK](https://github.com/FateChopper/Romgi3DS/releases/download/v0.5.33/Romgi3Ds-arm64.apk) · [SHA-256](https://github.com/FateChopper/Romgi3DS/releases/download/v0.5.33/Romgi3Ds-arm64.apk.sha256) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.33)

[Installation](#installation) · [Moving from an older app](#moving-from-an-older-app) · [Future updates](#future-updates) · [First catalog](#get-started) · [Switch](#nintendo-switch-catalogs) · [ROMs folder](#copy-downloads-to-a-roms-folder-in-beta-058) · [API keys](#get-api-keys-in-beta-058) · [SteamGridDB](#steamgriddb-in-beta-058) · [TorBox](#connect-torbox) · [Displays](#using-two-screens) · [Controls](#controls)

**0.5.33 beta** (Android version code 39) changes [lower screen recovery](#using-two-screens), [file destination selection](#controls) and [TorBox progress checks](#torbox-catalog-downloads). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.33.md)

**0.5.32 beta** (Android version code 38) changes [lower screen recovery](#using-two-screens), [presses across page changes](#controls) and [TorBox error handling](#torbox-catalog-downloads). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.32.md)

**0.5.31 beta** (Android version code 37) changes [catalog reviews](#get-started), [lower screen recovery](#using-two-screens), [controller input](#controls), [TorBox timeouts](#torbox-catalog-downloads) and [cover searches](#steamgriddb-in-beta-058). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.31.md)

**0.5.30 beta** (Android version code 36) changes [cancellation and catalog removal](#controls), [unsaved pauses](#get-started), [wake recovery](#using-two-screens), [TorBox checks](#torbox-catalog-downloads) and [cover searches](#steamgriddb-in-beta-058). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.30.md)

**0.5.29 beta** (Android version code 35) changes [screen selection on reconnect](#using-two-screens), [TorBox confirmation and failed packs](#connect-torbox) and [cover searches](#steamgriddb-in-beta-058). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.29.md)

**0.5.28 beta** (Android version code 34) changes how [R3 reconnects](#using-two-screens), how [TorBox taps work during a resize](#controls) and when [a fetch stops waiting](#torbox-catalog-downloads). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.28.md)

**0.5.27 beta** (Android version code 33) changes how [TorBox taps](#controls), [duplicate torrent IDs](#connect-torbox) and [lower-screen recovery at launch](#using-two-screens) work. [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.27.md)

**0.5.26 beta** (Android version code 32) fixes missing [TorBox retry options](#torbox-catalog-downloads), [early confirmation presses](#controls) and [missing controls after a display disconnects](#using-two-screens). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.26.md)

**0.5.25 beta** (Android version code 31) changes how [the lower screen recovers](#using-two-screens), how [Select works across screens](#controls) and how [SteamGridDB searches](#steamgriddb-in-beta-058) handle filenames. [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.25.md)

Beta **0.5.24** (Android version code 30) lets you [retry a TorBox catalog download](#torbox-catalog-downloads) when the pack is missing from the cache. [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.24.md)

Beta **0.5.22** (Android version code 28) rechecks [file copies](#checking-a-file-copy) and improves [control recovery](#using-two-screens) when the lower display disconnects or Android recreates the main window. [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.22.md)

Beta **0.5.21** (Android version code 27) changes how you [reconnect from one screen](#using-two-screens). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.21.md)

Beta **0.5.20** (Android version code 26) fixes a delay in [automatic lower-screen recovery](#using-two-screens). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.20.md)

Beta **0.5.19** (Android version code 25) changes how [the lower screen wakes](#using-two-screens) and how [taps work when controls move](#controls). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.19.md)

Beta **0.5.18** (Android version code 24) changes how [touch works under an overlay](#controls) and adds a [lower-screen test](build.md#android-emulator). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.18.md)

Beta **0.5.17** (Android version code 23) changes how [taps after a resize](#controls) work and adds an [Activity wake test](build.md#android-emulator). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.17.md)

Beta **0.5.16** (Android version code 22) requires a fresh press for [app updates](#future-updates), [catalog imports](#get-started) and [TorBox downloads](#connect-torbox). It checks for standalone [Switch title IDs](#find-your-switch-games) in multilingual filenames and gives the [lower Activity](#using-two-screens) time to redraw after a pause. [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.16.md)

Beta **0.5.15** (Android version code 21) improves [lower-screen recovery](#using-two-screens) and [catalog review](#get-started). [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.15.md)

## Installation

Open `Romgi3Ds-arm64.apk` on your handheld. If Android asks, allow the browser or file manager you used to install the APK. Confirm **Install** and open **Romgi3Ds**. First time here? [Add your first catalog](#get-started).

## Moving from an older app

**Already on 0.5.8 through 0.5.32?** Skip this checklist and [update in place](#future-updates).

**Coming from 0.4.1 or Romgi3Ds Test?** Keep the old app installed. Since 0.5.8, Romgi3Ds uses a separate package and signing certificate. Both regular apps share the name **Romgi3Ds**. Look for the **navy border** on the new icon. Its Android application ID is `dev.fatechopper.romgi3ds`.

Use this checklist once. Android keeps each app’s private data separate, so the new app starts with an empty Library, favorites and queue.

1. **Finish and export files in the old app.** Finish any transfers you want to keep. For each completed file, open **Library → File details → Save to Downloads**. Check the copy in `Downloads/Romgi` using Android Files. Partial files and queued transfers stay in the old app.
2. **Import your catalogs again in the new app.** Choose **Catalog → Romgi catalog → Import catalog**, or [use the original database or address](../upstream.md#add-a-catalog). For another catalog, open **Catalog → Saved catalogs** and repeat. Recreate favorites with **Y** in title details.
3. **Choose a destination.** In the new app, select **Settings → Choose ROMs folder**. Grant access to the parent of your system folders on internal storage or an SD card. This sets the destination for [new eligible downloads](#copy-downloads-to-a-roms-folder-in-beta-058).
4. **Copy older exports with Android Files.** Copy each file from `Downloads/Romgi` into the matching system subfolder, such as `ROMs/gba`. Create that subfolder if needed. Check the copies before relying on them. Selecting a folder does not import these files into the new Library.
5. **Reconnect optional accounts.** Enter your [TorBox](#connect-torbox) or [SteamGridDB](#steamgriddb-in-beta-058) key again. Settings and saved keys remain private to each app.

## Future updates

The signed 0.5.33 APK (Android version code 39) updates 0.5.8 through 0.5.32 in place with the same package and certificate. Your catalogs, favorites, queue and Library stay in the app. If Android reports a signature conflict, keep the installed app and [verify the APK](build.md#verify-a-downloaded-apk). Uninstalling can erase private files.

On 0.5.14 through 0.5.32, open **Settings → App updates → Check now**. If you installed the unpublished 0.5.23 build with the same package and signing certificate, you can also update in place.

**After the GitHub rename**, versions 0.5.8 through 0.5.13 still check the old repository address and cannot follow its redirect. Download **Romgi3Ds-arm64.apk** from [Romgi3DS releases](https://github.com/FateChopper/Romgi3DS/releases). Verify it and install it over the existing 0.5.8 or later app. Keep the existing app installed. Beta 0.5.14 and later use the new address.

For in-app checks, open **Settings → App updates**. By default, the app checks GitHub at startup at most once every 12 hours. Choose **Check now** to check sooner, even if you have turned off **Automatic checks**.

When a newer release is available, choose **Download update**. If Android asks for permission to install apps from Romgi3Ds, allow it, return and choose **Continue installation**. Confirm the update in Android. The app only downloads an APK when you request it.

**0.5.16** · Wait for the version check to finish, then select **Download update**. A touch or button press that began while the row was disabled cannot start the download.

## Get started

1. Open **Catalog → Romgi catalog**, review the size and title count, then choose **Import catalog**. For your own v4 database, use **Add by address** or open a local `.db` or `.db.gz` file with **Romgi3Ds** in Android Files.
2. In **Browse**, filter by system and region. Use **Catalog → Sources** to narrow results to one provider. Open a title and press **Y** to save it to Favorites.
3. If the catalog offers files, choose one. Direct HTTPS downloads work without an account. TorBox entries require a connection and a separate confirmation. The APK includes no games. Only download files you have permission to use.
4. Manage transfers in **Downloads**. To keep a separate copy in the shared `Downloads/Romgi` folder, open a completed file in **Library** and choose **Save to Downloads**.

**0.5.31** · If the [v4 catalog manifest](../upstream.md#add-a-catalog) changes after you review it, Romgi3Ds stops before downloading the database. Open the catalog source again, check the version, size and title count, then confirm. You can keep using your existing catalog if an update stops.

**0.5.30** · “Pause not saved. May resume on restart.” means the transfer has stopped on this device. This warning appears in **Downloads** and **File details**. Check available storage before closing the app. Until the queue saves and the warning clears, the transfer may restart when you reopen Romgi3Ds.

**0.5.26** · In a custom v4 catalog, Romgi3Ds skips entries whose IDs (`slug`) are empty, exceed 512 characters or contain a NUL character. Malformed download and cover URLs containing a NUL character are ignored. Other entries stay available. Check older favorites saved under shortened IDs, as the app can’t tell which entry you meant.

**0.5.16** · If the transfer finishes while you hold **Pause**, lift your finger and select **Save to Downloads** to export a copy. The earlier press leaves the file in your private Library.

**0.5.16** · On **Review catalog**, a press that began while the app was checking the version cannot start an import. Once **Import catalog** appears, use a fresh tap or button press.

**0.5.15** · On **Review catalog**, the footer hides **A Select** on read-only rows. If you highlight **Cancel** while the app checks the catalog version, it stays highlighted when the result arrives. Wait for the import option to appear before confirming. When adding a Switch list, press **Down** from the description to highlight **Import catalog**, or move down again to **Cancel**.

**0.5.11 reliability fixes:** If cancelling a download reports a storage error, the app keeps the queue entry, partial file and resume information. Check app storage and try cancelling again. After an interrupted new import or refresh, the next startup can remove a private catalog candidate only when its staging marker confirms the file identity and the saved catalog list does not reference it. Saved catalogs and older unmarked numbered copies are excluded from this cleanup.

**0.5.13:** If a transfer finishes while **Pause** is focused, wait for **Save to Downloads** to appear before confirming with the controller. An old Pause press must not request an export.

Read the [catalog and storage guide](../upstream.md) for offline switching, updates, file limits and recovery.

<a id="nintendo-switch-catalogs-in-beta-058"></a>

## Nintendo Switch catalogs

Open **Catalog**, or **Catalog → Saved catalogs** if you already have a catalog. Choose a list, review it and select **Import catalog**. Search and favorites work offline after import. Betas 0.5.8 through 0.5.13 offer Switch listings only. The steps below apply to **0.5.14 (Android version code 20)** and later.

### Find your Switch games

1. Import **Switch games • US** or **Switch games • UK**. These English TitleDB lists are about 100 MB each. They provide game information without store downloads.
2. Completed Switch files in **Library** are matched automatically. Open **Browse → Source** to check either or both additional locations.
   - **Scan ROMs folder** checks filenames in the folder you granted through **Settings → Choose ROMs folder** and its immediate Switch subfolders, including `Nintendo Switch`, `Switch`, `NX` and `NSW`. The scan lists matches as **On device**. It does not open games or add them to Library. Run it again after changing files.
   - **Check my TorBox files** is optional and looks at recent ready files in [your connected account](#connect-torbox). Review a matched file’s name and size before confirming a transfer.
3. Use **Browse → Source → Matched games** to narrow the list. Choose **All sources** to see the full regional list again.

**Missing a match?** Use exactly one 16-digit hexadecimal ID in the filename. It must match the base **Title ID** in game details and stand alone, for example `Example [0100ABCDEF123000].nsp`. Supported extensions are `.nsp`, `.nsz`, `.xci` and `.xcz`. A game name alone, an update or DLC ID, or a ZIP containing the game will not match.

**0.5.16** · Keep letters and numbers in any script separate from the ID. For example, `遊び0100ABCDEF123000.xci` will no longer match. For a file in your ROMs folder, use a name like `遊び [0100ABCDEF123000].xci`, then run **Scan ROMs folder** again.

### Download Switch homebrew

**0.5.32** · If you touch **SteamGridDB** while the file list is loading and a download appears in its place, lift your finger. The same applies if you hold **Add to favorites** and scroll with the controller until a file moves under your finger. Tap the file again to download it.

1. Import **Switch homebrew**. If you have an older copy, activate it and choose **Catalog → Refresh catalog → Update catalog** to get the ZIP links. Refresh the same catalog to keep your favorites. Removing and reimporting creates a separate catalog.
2. Open **Browse → Source** and choose **Games • 4TU** or **Apps • 4TU**. Open a title with a **Download** row and select it to queue the ZIP directly from ForTheUsers. Some listings have no download. No TorBox account is required.
3. Check progress in **Downloads**. When ForTheUsers supplies a SHA-256 checksum, Romgi3Ds verifies it before marking the transfer complete. Legacy revisions without SHA-256 have no publisher checksum verification. Use **Library → File details → Save to Downloads** to export the intact ZIP. Romgi3Ds does not install it.

[Switch sources and licenses](../upstream.md#nintendo-switch-catalogs)

## Copy downloads to a ROMs folder in Beta 0.5.8

1. Open **Settings → Choose ROMs folder**. Check the suggested folder in Android’s picker, or open or create a writable folder such as `ROMs` on internal storage or an SD card. Select the parent of your system folders, then choose **Use this folder** and allow access.
2. Romgi3Ds remembers your choice. As eligible catalog downloads finish, it copies them into matching system folders or creates missing ones. The original stays in **Library**, so leave space for both copies.
3. For a game already in your **Library** or a retry, open **Library → File details → Copy to ROMs folder**. Use [Android Files for exports from earlier apps](#moving-from-an-older-app). [See supported files, conflicts and changing folders](../upstream.md#roms-folder-copies).

### Checking a file copy

**0.5.28** · If Android can’t identify a new temporary file in your ROMs folder, Romgi3Ds checks again before trying to remove it.

**Since 0.5.22** · If the catalog supplied a SHA-256 checksum for your download, Romgi3Ds checks the file against that original checksum as it copies. This applies to **Save to Downloads**, automatic ROMs folder copies and **Copy to ROMs folder**, including retries. Without a catalog checksum, the app still checks file size but cannot tell whether the original changed without changing size.

**“File changed. Copy not saved.”** means the file failed a check. Romgi3Ds leaves the Library file and any existing copy in place. Retrying the same file will fail if its contents changed. Check the catalog for an updated version or another trusted source. The app skips duplicate downloads.

## Get API keys in Beta 0.5.8

Open **Settings → TorBox** or **Settings → SteamGridDB**. Choose **Get API keys** in either menu or above the key-entry keyboard to open that provider’s page in your browser. On a controller, press **Up** from the top row of keys, then **A**. Copy your key and return to the app to paste it.

## SteamGridDB in Beta 0.5.8

Use **Settings → SteamGridDB → Enter API key** to paste your [own SteamGridDB key](https://www.steamgriddb.com/profile/preferences/api). The app checks it with a fixed search for “Portal”. It saves each provider’s API key in an encrypted private file. Android Keystore holds separate encryption keys for SteamGridDB and TorBox. **Disconnect** removes the saved key and cached matches.

When connected, opening a game without a cached match can send its title to SteamGridDB. The app skips titles that look like paths or links, including common relative paths and encoded URLs. Keep private information out of catalog titles. A single exact match can supply a name, release year, verification status, game ID, and a portrait cover with artist credit. Browse, favorites and the queue reuse matching covers. If the new image fails to load, the original catalog artwork is used when available. The app keeps up to 256 matches on this device. The catalog and download identifiers stay unchanged. Choose the SteamGridDB row in game details to refresh a match.

**0.5.31** · Romgi3Ds skips searches for paths with a query or fragment, such as `Games/Private.zip?download` or `Games/Private.zip#private`. Ordinary titles such as `Fate/stay night` remain eligible.

**0.5.30** · Romgi3Ds skips more searches for encoded paths and links, including `Games/Private%2Ezip (USA) [Europe]`. This can also skip a real title containing escape sequences.

**0.5.29** · A title such as `Games/Private.zip (USA) [Europe]` can hide a file path behind several region tags. Romgi3Ds now checks beneath all recognized tags and skips the search if it finds a path.

**0.5.25** · Romgi3Ds checks both the original title and the text it would send. For example, removing the region from `Games/Private.zip (USA)` reveals a file path, so the app skips the search. A slash alone can still be part of a game title.

## Connect TorBox

Copy your API key from [TorBox settings](https://torbox.app/settings). Open **Settings → TorBox → Enter API key → Paste → Done**. The app masks the key during entry and verifies it before saving. Use **Test connection** to check it later.

<p align="center">
  <img src="torbox.webp" width="46%" alt="TorBox account options in Romgi3Ds">
  <img src="torbox-review.webp" width="46%" alt="Confirmation screen for a sample catalog file showing the size and cancel option">
</p>

| Where to start | What happens |
| --- | --- |
| **TorBox → My files** | Browse up to 250 compatible files from the 100 most recent torrents on your account. Choose a ready file and confirm its download. No catalog is required. |
| **Browse → Title → TorBox** | Choose **Cached only** or **Fetch and download**. [Compare the options](#torbox-catalog-downloads) before confirming. |
| **TorBox → Disconnect** | Confirm to forget the saved key and pause TorBox transfers. Completed files stay on the device. Direct downloads continue. |

Review the filename and size, then tap the option you want or highlight it and press **A**. A press that starts before the review appears or during its first 200 ms cannot confirm a transfer, even if you release it later. Release and press again to confirm. **Back** and **Cancel** work immediately. This applies to **My files**, catalog links and matched Switch files.

**0.5.29** · For TorBox or SteamGridDB, wait 200 ms after the confirmation screen appears before choosing **Disconnect** or **Remove saved key**. Tap the action you want or highlight it and press **A**. A press that began too early can’t remove the key. Press **Back** at any time to keep it.

**My files** also hides failed packs even if TorBox adds spaces around the failure status and still marks the files as ready. If a fetch fails, check the pack in your TorBox account before retrying.

**0.5.27** · If TorBox returns the same torrent ID twice in its recent list, **My files** hides both entries, even if only one is ready. Other torrents remain available. Check your account and try **My files → Refresh** later. A [catalog fetch](../upstream.md#torbox-transfers) that needs this list to identify the pack also stops if the matching ID is repeated.

If Romgi3Ds cannot read or remove your TorBox key, choose **Settings → TorBox → Remove saved key** and confirm to retry. Check the result before closing the app. Reconnect and select **Resume** to restart paused transfers.

Romgi3Ds sends a catalog torrent hash to TorBox only after you confirm a transfer. The queue stores file references and requests fresh links on retry. [See privacy details and limits](../upstream.md#torbox-transfers).

**0.5.13:** A returned download URL that echoes the API key, including percent-escaped forms, is rejected. If a ready file changes size but keeps the same original filename and IDs, use **Refresh**, review the current size and explicitly confirm a separate job. The previous partial or completed file stays intact. The old job cannot resume against the changed size, and an unchanged exact duplicate is still blocked.

### TorBox catalog downloads

In **Browse**, open a title and select a **TorBox** file. The size on the review screen is for the file you’ll save to Android. The full pack on TorBox may be much larger.

- **Cached only** is selected first. Romgi3Ds asks TorBox to add the pack only if it’s already cached. If the item says **Not cached**, open it in **Downloads** and choose **Review download options**. Confirm either option to retry the same queue entry. Jobs from 0.5.22 and earlier stay cached-only until you approve a fetch.
- **Fetch and download** lets TorBox retrieve the whole pack if needed. This can use an account slot and is subject to your plan limits. After changing the selection, press **A** again to confirm. **My files** and matched Switch files offer only ready files from your account.

**0.5.26** · A rejected **Cached only** request now offers a retry even when TorBox reports a cache miss with an empty list. If TorBox accepts the pack but a later lookup or link request reports the same error, you’ll see “File unavailable on TorBox. Try again later.” Check your account before retrying. The pack may already be there.

For a saved failure marked **Check TorBox**, the earlier version couldn’t tell whether the pack was added. Check your account first. You can still choose **Review download options** for a previous **Cached only** attempt. **Resume** uses the original mode for a previously approved fetch.

**Follow the two stages in Downloads.** First you may see **Waiting for TorBox** or **TorBox caching** with a percentage for the pack. Once the pack is ready, Romgi3Ds looks for a unique match before requesting a download link. The display then switches to bytes transferred to Android.

**If you see “No unique TorBox file matches this catalog entry.”** Both options require the exact path and size. The catalog may omit only the first folder, and only if every file in the pack shares it. For example, if every path begins with `Pack/`, the catalog can list `Pack/fr/sample.zip` as `fr/sample.zip`. Romgi3Ds won’t substitute `Pack/backup/fr/sample.zip` or drop `fr/`, even if the size matches. Check the listing against the pack before retrying. The pack may remain in your TorBox account.

**0.5.28** · During **Fetch and download**, a newly added pack can take time to appear. Romgi3Ds keeps checking if the pack is missing from the list. If TorBox explicitly says the pack isn’t cached during a progress check, the app stops waiting and shows “File unavailable on TorBox. Try again later.” The remote fetch may still be running. Check your TorBox account before choosing **Resume**.

**0.5.33** · If TorBox [reports a cache refusal](../upstream.md#torbox-transfers) during a progress check, Romgi3Ds stops and shows “File unavailable on TorBox. Try again later.” This now works even with extra spaces around the error code. Check your TorBox account before choosing **Resume**. The remote fetch may continue.

**0.5.32** · If Romgi3Ds can’t read an [error response](../upstream.md#torbox-transfers) while checking a pack, it stops this attempt and shows “Unexpected reply from TorBox.” A new pack that simply takes time to appear can still show **Waiting for TorBox**.

**0.5.32** · If the fetch fails while you’re pressing **Pause** in **File details**, letting go won’t activate **Resume**. Check your TorBox account first. The pack may already be there. To retry, press **Resume** again.

**0.5.31** · A TorBox progress check can finish after the 30-minute limit. You may see the timeout when the reply arrives. Even if the pack is ready, that late reply cannot extend the wait or start a download link request.

**0.5.31** · “Timeout not saved. May retry on restart.” appears in **Downloads** and **File details** if the queue can’t save a timeout. Check available storage before closing the app. Reopening Romgi3Ds may retry the transfer until the [queue saves](../upstream.md#download-queue) and the warning clears.

**If progress stops**, check the pack in your TorBox account. After 30 minutes without an increase in reported progress, Romgi3Ds stops waiting. In **0.5.30**, it checks that limit before sending another poll. Choose **Resume** later to retry with the saved permission to fetch. A [saved pause](#get-started) survives a restart. If you disconnected, reconnect first.

**Cancel download affects this device only.** Confirming removes the queue entry and its local partial file. Pausing, cancelling or disconnecting in Romgi3Ds can leave TorBox fetching and the slot in use. To stop the remote fetch, manage the pack in your TorBox account.

### Older My files downloads

**Since 0.5.12.** This applies only to unfinished **TorBox → My files** jobs created before 0.5.12. Completed files stay available in **Library**. Direct HTTPS and catalog downloads, including cached TorBox packs, keep their usual recovery steps.

Older jobs recorded a local filename that could match several different remote names. You may see **Old TorBox selection. Refresh My files and select again.** The app keeps the partial file and its resume information, but neither automatic retry nor **Resume** can continue that job.

1. Open **Settings → TorBox → My files → Refresh**.
2. Select the ready file again. If the list changes while you select it, wait for the new row and select again.
3. Check the original filename, size, torrent ID and file ID. **Save as** shows the local name when it differs. Choose **Download** only after reviewing the details.

The new job starts from the beginning and needs space alongside the old partial. You can keep the old job in **Downloads** until you decide to cancel it. [How the app checks file identity](../upstream.md#torbox-transfers).

## Using two screens

Dual screen is experimental on the AYN Thor. Turn on both panels before launching the app. From **Browse** on the main menu, press **Left** once and **A** to open **Settings / Other**.

Turn on **Dual screen**. If the lower panel still shows Android, dismiss the Thor dashboard, choose **Reconnect screen** and wait ten seconds. [Check the display status](build.md#lower-screen-troubleshooting). Android can cover the lower window even when both displays report frames.

Use the buttons along the bottom of the preview if you cannot reach the controls. **Since 0.5.10**, you can also click a stick while Romgi3Ds has controller focus. If Android or the Thor dashboard has focus, return to Romgi3Ds first.

| Preview button | Controller since 0.5.10 | What it does |
| --- | --- | --- |
| **One screen** | Click the left stick (**L3**) | Brings the controls back to the main display and saves that choice across restarts. |
| **Reconnect** | Click the right stick (**R3**) | Tries the other display method when available. From one screen, **R3** or **Settings → Reconnect screen** turns **Dual screen** back on and looks for the lower panel. |
| **Swap screens** | **Settings → Swap screens** | Exchanges the preview and controls while keeping both screens active. |

Both shortcuts keep your selection, keyboard focus and typed text. Holding a stick down does not repeat the action. If you were reviewing a TorBox download or an app update, wait for the controls to reappear, check the details again and confirm separately. Neither shortcut confirms the action.

If Android pauses the lower activity, the main panel regains the controls while Romgi3Ds retries. If your launcher supports it, you can also leave the main window open and launch Romgi3Ds directly on the lower panel. That window takes priority over a pending automatic launch.

**Wake recovery since 0.5.12** · Automatic checks remember the last working display method for that session. In 0.5.14, wake both panels before pressing **R3** to try another method. If Android still covers the controls, use **L3** to continue on one screen. Physical Thor recovery remains unverified.

**0.5.33** · If a working lower screen goes blank, keep the main screen active. Android can remove the drawing surface just before pausing the lower Activity. Romgi3Ds checks for recovery three seconds after the pause or five seconds after the last frame, whichever comes first. If the controls stay hidden, press **R3** to reconnect or **L3** for one screen. Physical AYN Thor visibility remains unverified.

**0.5.32** · If the old lower window is an Android Activity, you can launch Romgi3Ds on another display before it closes. The main screen keeps the controls until the new window draws and takes them back if it pauses. This applies whether the app or your launcher opened the old Activity. Press **L3** for one screen or **R3** to reconnect. Physical AYN Thor visibility remains unverified.

**0.5.31** · If you open Romgi3Ds on another display, the app stops counting frames from the old lower Presentation window. The main screen keeps the controls until the new window draws and takes them back if that window pauses. Press **L3** to stay on one screen. Physical AYN Thor visibility remains unverified.

**0.5.30** · If the main screen wakes twice while the lower Activity stays paused, the second wake no longer restarts the one-second wait. Press **R3** to reconnect or **L3** for one screen. Physical AYN Thor visibility remains unverified.

**0.5.29** · Android may change the order of connected displays. If two displays are equally suitable, **R3** or **Reconnect screen** prefers the panel that was already drawing frames, even if Android covers it. This preference lasts for one reconnect attempt. Press **L3** to bring the controls back to the main screen.

**0.5.28** · Android can pause the lower Activity so quickly that the main screen misses its first frame. Romgi3Ds now remembers that the Activity drew a frame. Press **R3** to try a Presentation window first if the display supports it, or **L3** to keep the controls on one screen. Physical AYN Thor visibility remains unverified.

**0.5.27** · If Android covers and pauses the lower Activity just after it starts drawing, the main screen can now check for recovery three seconds after the pause. Keep the main screen active. If the lower Activity resumes before the check, it gets time to draw again. If the controls stay hidden, press **R3** to reconnect or **L3** for one screen. Physical AYN Thor visibility remains unverified.

**0.5.26** · If a display disconnects and the controls disappear, reopen Romgi3Ds on the remaining display. You can use the controls there while the previous lower window closes. Android may still cover the app. Physical AYN Thor visibility remains unverified.

**0.5.25** · If Android pauses a working lower Activity while the main screen stays active, Romgi3Ds can retry three seconds after the pause or five seconds after the last frame, whichever comes first. This can bring Romgi3Ds back over another app on the lower display. Use **L3** to keep Romgi3Ds on one screen. An overlay can still hide a window that keeps drawing.

When both screens wake, the lower Activity gets up to one second to resume if the main screen wakes just before the last frame expires. Press **R3** to skip the wait. Android can take longer to show the controls.

**Since 0.5.22** · If the lower display disconnects, Android may move its window over the main one. Romgi3Ds now closes the companion window it opened on the disconnected display. Leave **Dual screen** on to reconnect when the panel returns.

If Android recreates the main window while a lower Presentation is active, Romgi3Ds ignores the old window’s last frame. You can use the controls on the main screen until the lower window draws again.

**Since 0.5.21** · If Android covers the lower controls, press **L3** to use one screen. Once the controls appear on the main screen, press **R3** or turn **Dual screen** back on in Settings. If the lower panel was drawing before you switched, Romgi3Ds tries the other display method first. For example, after a Presentation window, it tries a separate Android activity. A full restart clears this memory and uses your **Lower screen startup** setting.

**Since 0.5.20** · If the lower screen stays active but stops drawing while the main screen stays active, Romgi3Ds schedules a check for five seconds after the last frame. An early check no longer restarts that wait. If the lower screen draws again in time, Romgi3Ds keeps the connection. Android may take longer to show the controls. Press **R3** to reconnect manually.

**Since 0.5.19** · If the main screen wakes first after a long pause, Romgi3Ds gives a previously working lower Activity up to one second to resume before trying to replace it. The controls stay on one screen until the lower panel draws again. Press **R3** to skip the wait.

**0.5.16** · When a previously working lower Activity resumes after a pause, give it five seconds to draw again. Automatic recovery waits during that interval. Controls stay on one screen until a fresh frame arrives. You can still press **R3** to reconnect immediately.

**0.5.15** · If the lower panel was connected earlier in this session, you can press **R3** or choose **Settings → Reconnect screen** while it is asleep or disconnected. Leave **Dual screen** on. Romgi3Ds remembers to try the other method when the panel returns. **One screen** cancels the request.

**0.5.13** · An automatic companion assigned to the wrong display is rejected. If Android moves the host onto its managed companion’s display, reconnect can retire that companion and look for another display. A failed periodic display lookup preserves the last known display ID. Android 13 emulator display checks passed; these changes do not establish physical Thor visibility.

**Lower screen startup in 0.5.9** · Leave **Auto** selected if the controls appear normally. If the Thor dashboard keeps covering them at launch, try these steps.

1. Choose **Settings → Lower screen startup → Activity first**. This tells Romgi3Ds to try a separate Android activity for the lower panel first. The current session stays unchanged.
2. With **Dual screen** enabled, fully close Romgi3Ds and reopen it with both screens awake. Returning from the Home screen can resume the same session.
3. If the activity fails to draw, Romgi3Ds can still try a Presentation window. Use **Reconnect screen** to switch methods now, or select **Auto** and fully restart to restore the default.

**Since 0.5.11** · The app improves launch recovery: if Android rejects the Presentation request or raises a Java/JNI error, Romgi3Ds tries an Activity on the same display. If that request also fails, it can try another eligible display. In Settings, **Frames arriving • Android may cover app** means rendering succeeded; it does not mean the controls are visible. The Reconnect row adds **R3 reconnect • L3 one screen** beneath the existing status. Android 13 emulator validation passed; physical AYN Thor routing is not yet verified.

**Refresh rate** requests up to 120 Hz or 60 Hz. The device chooses the actual mode.

<details>
<summary>See the Browse menu on both displays</summary>

<p align="center">
  <img src="Hero-1920-home.webp" width="60%" alt="Upper Browse preview with the smiling bag">
  <img src="Controls-1240-home.webp" width="38.75%" alt="Touchscreen with Browse selected, search field and shortcuts">
</p>

</details>

The screenshots come from the app’s offscreen renderer and predate the **One screen** and **Reconnect** buttons. The TorBox review uses a sample file.

## Controls

**0.5.33** · In **Library → File details**, wait for the highlight to reach **Save to Downloads** or **Copy to ROMs folder** before tapping the on-screen **Select** button or pressing **A**, **Start** or **Enter**. If the highlight moves during the press, try again. For a direct tap, touch and release on the same destination row. Sliding from one row to the other cancels the tap.

**0.5.32** · Wait for Settings to open before pressing **A** again to change **Dual screen**. Two presses that both start on Home only open Settings. If you hold a finger on the Search keypad and go **Back**, lifting your finger can’t activate **Swap screens**. Tap the setting again to change it.

**0.5.31** · After **One screen** or **Swap screens**, a delayed **A** or **Submit** press from the previous layout can’t undo your choice. Wait for the controls to appear, then press again. **Back** still works.

**0.5.30** · To confirm **Cancel download** or **Remove saved copy**, wait 200 ms after the prompt appears. Start and end a new tap on the same choice, or wait for the highlight to move to your choice and press **A**. **Keep download**, **Keep catalog** and **Back** work immediately.

**0.5.28** · If the TorBox review changes size while you’re tapping **Cached only**, **Fetch and download** may move under your finger. The old tap can’t start a fetch. Wait for the resized controls to appear, then tap your choice again. This applies on one screen and on the separate controls display.

**0.5.27** · On a TorBox review, touch and release on the same row. The rows stay in place as you move the highlight. For example, sliding from **Cancel** or **Cached only** onto **Fetch and download** won’t confirm a fetch. To confirm the highlighted choice with the on-screen **Select** button, start and end the tap inside that button.

**0.5.26** · If you move from **Cached only** to **Fetch and download**, wait until the controls show the new highlight. Then tap the on-screen **Select** button or press **A**, **Start** or **Enter**. A press that began too early won’t confirm the new choice, even if you release it after the highlight moves. Tapping a row still selects that row directly.

**0.5.25** · If you move the highlight with the controller, wait for the lower screen to catch up before tapping **Select**. A tap on the old button is ignored. For example, moving from **Fetch and download** to **Cached only** or **Cancel** prevents the old button from starting a fetch. You can still tap a row directly.

If you switch to **One screen** while editing, a delayed press from the previous layout can’t submit the text. Wait for the keyboard to reappear, check your text and press **Start** or tap **Done**.

**Since 0.5.19** · Lift your finger and tap again after a lower-screen disconnect, **One screen**, **Swap screens** or **Reconnect**. For example, if **Done** moves under your finger, lifting it won’t submit your search. Your text stays in the editor.

**Since 0.5.18**, if Android reports that another window covers the spot you’re touching, Romgi3Ds cancels the tap or swipe on either screen. For example, if that happens while you hold **Download**, lifting your finger after the overlay disappears won’t confirm the transfer. Check the file and size, then tap again. An overlay elsewhere on the screen alone won’t cancel a gesture. Controller input is unchanged.

**Since 0.5.17**, if the window resizes while your finger is down, lift it and tap again. For example, a press on **Dual screen** will no longer toggle **Swap screens** if that row moves under your finger. Controller input works as before.

| Input | Action |
| --- | --- |
| D-pad, stick or swipe | Move through the carousel or list |
| A or tap | Select a tile or activate a row |
| B or Android Back | Return to the previous screen |
| X / Y | Open search / toggle a favorite in title details |
| L / R | Change pages in Browse |
| L3 / R3 (0.5.10) | One screen / Reconnect, including from one screen |
| Select | Return to the main menu |
| Start, Enter or Done | Submit text |
| Left / right on volume | Adjust the music level |

Tap the music icon to mute **Tide Pool**, or open **Music** to adjust the volume. **Settings → Reduce motion** turns off wallpaper motion, carousel easing and page transitions.

## About this fork

Romgi3Ds is an independent Android fork of [Christian Prado’s Romgi](https://github.com/caprado/romgi). The [original Flutter client](https://github.com/FateChopper/Romgi3DS/tree/upstream-flutter) is preserved separately. The Rust client uses Android native APIs, SQLite and OpenGL ES. See [build instructions and test coverage](build.md).

The original code is [MIT licensed](../LICENSE). Nunito is distributed under the [SIL Open Font License](../assets/OFL.txt). The [vector symbols](../src/symbols.rs), wallpaper and original menu music were created for this fork.
