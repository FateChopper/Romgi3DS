# Catalogs, downloads and storage

[Romgi3Ds](README.md) reads the [Romgi v4 catalog format](https://github.com/caprado/romgi/blob/main/db/CATALOG.md). The upstream project maintains its own database and does not provide support for this fork. Catalog availability and contents can change.

**Updating from 0.5.8 through 0.5.32?** Install the [signed 0.5.33 beta](docs/guide.md#future-updates) (Android version code 39) in place. Use **Settings → App updates → Check now** on 0.5.14 through 0.5.32. If you installed the unpublished 0.5.23 build with the same package and signing certificate, you can also update in place. Install the signed APK manually on versions 0.5.8 through 0.5.13. Your catalogs, favorites, queue and private downloads stay in the app. You can skip the migration steps below.

## Moving from 0.4.1 or Test

**Keep the old app installed.** The new Romgi3Ds icon has a navy border. The new app has its own storage, so [follow the one-time setup guide](docs/guide.md#moving-from-an-older-app) to import catalogs again, recreate favorites and reconnect accounts. The old queue, private downloads and API keys stay with the old app.

For each completed file in the old app, choose **Library → File details → Save to Downloads**. In the new app, [choose a ROMs folder](#roms-folder-copies) for future copies. Use Android Files to copy existing exports from `Downloads/Romgi` into the appropriate system subfolders. The new Library tracks downloads made in the new app.

## Add a catalog

On a fresh install, open **Catalog**. If you already have a database, open **Catalog → Saved catalogs** to find the same import options.

| Source | How to import | How to refresh |
| --- | --- | --- |
| Weekly Romgi database | Choose **Romgi catalog** and review the version, size and title count. | Choose **Check for updates**. |
| [Nintendo Switch catalogs](#nintendo-switch-catalogs) since Beta 0.5.8 | Select a regional game list or **Switch homebrew**, then **Import catalog**. | Choose **Refresh catalog → Update catalog**. |
| Your own versioned database | Use **Add by address** with a trusted HTTPS URL or accessible local path to `version.json`. Put `romdb.db.gz` alongside it. | Choose **Check for updates**. |
| Direct database | Use **Add by address** with a v4 SQLite database or gzip archive. | Choose **Refresh catalog**. |
| Android Files | Open a local `.db` or `.db.gz` and select **Open with → Romgi3Ds**. | Reopen the original file from Files. |

Confirm **Import catalog** after checking the details. Since 0.5.16, **Import catalog** requires a fresh press after the version check. Since 0.5.15, **Cancel** stays highlighted if the version check finishes while you have it selected. A version check reads only the manifest. The app validates the new database and builds indexes before replacing a working copy. A failed refresh leaves the previous database in place. Choose a trusted publisher because a manifest alone cannot authenticate a download.

**0.5.31** · For the Romgi catalog and custom v4 `version.json` sources, Romgi3Ds rechecks the manifest before opening `romdb.db.gz`. If the version, title count, download size, uncompressed size or minimum reader version changes, the import stops. Open the source again, review the new details and confirm. A failed update keeps your saved catalog available.

The uncompressed limit for a v4 database is **1 GiB**. Leave space for the old and new copies plus indexes during updates. Android Files must grant read access to a regular file. If a cloud provider supplies only a stream or hides the file type, save a local copy first. Romgi3Ds removes its temporary input after processing or cancellation.

**0.5.31** · A query or fragment after a relative filename can hide its extension. Romgi3Ds skips SteamGridDB searches for titles such as `Games/Private.zip?download` and `Games/Private.zip#private`.

**0.5.30** · Romgi3Ds also skips [cover searches](docs/guide.md#steamgriddb-in-beta-058) for more encoded paths and links. A genuine title containing escape sequences can miss a match.

**0.5.29** · Romgi3Ds skips a SteamGridDB search if removing several recognized region tags reveals a file path, as in `Games/Private.zip (USA) [Europe]`.

**0.5.25** · Keep private information out of game titles. When [SteamGridDB](docs/guide.md#steamgriddb-in-beta-058) is connected, Romgi3Ds checks for paths both in the catalog title and after removing region tags and trademark symbols.

## Nintendo Switch catalogs

Open **Catalog** on a fresh install or **Catalog → Saved catalogs** with a catalog active. Each list is a separate saved catalog. Opening its review makes no request to the source. Choose **Import catalog** to fetch the list, or **Cancel** to keep the current catalog. No game files transfer during import.

| List | What it contains | Catalog download |
| --- | --- | --- |
| **Switch games • US** | US English titles from TitleDB | About 100 MB |
| **Switch games • UK** | UK English titles from TitleDB | About 100 MB |
| **Switch homebrew** | Community games and apps from [ForTheUsers (4TU)](https://fortheusers.org/) | Up to 16 MiB |

Romgi3Ds filters the MIT-licensed data from [blawar/titledb](https://github.com/blawar/titledb) for original Switch base titles, skipping updates, DLC, marked demos and Switch 2 entries. Each regional feed has a 128 MiB limit. For homebrew, Romgi3Ds extracts package IDs and titles from the [4TU Switch catalog](https://switch.cdn.fortheusers.org/repo.json) and indexes them locally. This adapted metadata is credited to ForTheUsers under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

After import, choose **Browse Nintendo Switch**, use **X** to search and press **Y** in title details to save a favorite. Search and favorites work offline. To refresh the active list, choose **Catalog → Refresh catalog → Update catalog**. Allow space for both database copies and indexes while updating.

Betas 0.5.8 through 0.5.13 provide Switch listings only. **0.5.14 (Android version code 20)** adds [file matching and homebrew downloads](docs/guide.md#nintendo-switch-catalogs).

- **Regional lists.** TitleDB provides listings and artwork, with no store downloads. Open **Browse → Source** and choose **Scan ROMs folder** or **Check my TorBox files**. **Matched games** filters the active list by the exact base title ID in a filename such as `Example [0100ABCDEF123000].xci`. Include only one separate 16-digit hexadecimal ID. Since 0.5.16, adjacent letters or numbers in any script prevent a match. Completed **Library** files match automatically. Supported files end in `.nsp`, `.nsz`, `.xci` or `.xcz`.
- **Local matches.** The scan checks names in the [selected Android ROMs folder](#roms-folder-copies) and its immediate Switch subfolders, including `Nintendo Switch`, `Switch`, `NX` and `NSW`. It does not read game contents or unpack archives. If a folder is too large, narrow the selection. The scan limits are 16 Switch subfolders, 32,768 directory entries and 4,096 eligible files.
- **TorBox matches.** The optional check compares names from recent ready [My files](#torbox-transfers) entries in your account. Selecting a match opens a review before download.
- **Homebrew.** Refresh the existing **Switch homebrew** list to keep its favorites and get package links. Choose **Games • 4TU** or **Apps • 4TU** under **Browse → Source**. Each available package downloads directly from 4TU as a ZIP. When 4TU supplies SHA-256, Romgi3Ds checks the downloaded ZIP against it. A legacy MD5 value identifies a revision only. It provides no integrity check. Listings without a usable link remain searchable. A changed SHA-256 or legacy revision permits a separate download. Archives remain intact in Library.

## Find a source

<p align="center">
  <img src="docs/sources.webp" width="465" alt="Catalog sources with publisher status and title counts">
</p>

**Catalog → Sources** lists the status and counts recorded by the database publisher. A source may be unavailable even when its recorded status looks healthy. One title can appear in several sources, so counts can overlap.

Choose a source to filter **Browse** and title details. System, region and text filters work alongside it. Choose **All sources** to remove only the source filter. If a title has no compatible files, try a different source.

## Switch or remove a saved copy

In **Saved catalogs**, select an inactive copy and choose **Use this catalog** to switch offline. To remove it, confirm **Remove saved copy**. This leaves your original file, downloads and favorites in place. Switch to another catalog before removing the active one.

**0.5.30** · Wait 200 ms after the prompt appears and [confirm removal with a fresh press](docs/guide.md#controls). Choose **Keep catalog** or **Back** immediately to leave the copy in place.

A favorite belongs to the catalog where you saved it. Refreshing the same address keeps this association. Changing the address or filename can create a separate entry. Removing a catalog and adding it again gives it a new identity, so old favorites cannot silently pick up links from another copy.

## TorBox transfers

[Connect TorBox in Settings](README.md#connect-torbox) to browse recent completed torrents or use compatible catalog entries. Your account plan, service limits and cached file availability still apply.

Check the filename and size, then confirm your choice with a fresh tap or button press. A press begun before the review appears or during its first 200 ms cannot start a transfer. This applies to My files, catalog links and matched Switch files.

- **My files** requests up to 100 recent torrents and shows up to 250 eligible files. Use **Refresh** to check again. Torrent and file IDs distinguish similar filenames. Entries flagged as infected or packaged as a whole-torrent ZIP are skipped.
- **Catalog entries** need a public v1 torrent hash, a safe file path and an exact byte size. A pack can appear in your account even if file matching later fails.
- **File selection** checks the torrent identity and requires a ready pack. The app stops on an ambiguous match, a size mismatch or a duplicate file ID. Only the selected file transfers to Android.
- **Disconnect** removes this device’s saved key and pauses TorBox jobs. Reconnect and use **Resume** to retry them. Disconnecting leaves your TorBox account and its remote files intact. If a key has been exposed, reset it in TorBox settings.

**0.5.33 beta** (Android version code 39) · During [Fetch and download](docs/guide.md#torbox-catalog-downloads), a plain HTTP 404 can mean a new pack has yet to appear. If the item or list lookup returns a refusal, Romgi3Ds trims whitespace around the error code. An exact `DOWNLOAD_NOT_CACHED` match stops polling before the app requests a download link. The pack may already be in your TorBox account. Check there before choosing **Resume**. [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.33.md)

**0.5.32 beta** (Android version code 38) · During [Fetch and download](docs/guide.md#torbox-catalog-downloads), an HTTP 400 or 404 error body that exceeds 16 KiB or fails to read stops the lookup with “Unexpected reply from TorBox.” This applies whether the app checks a single pack or the recent list. A newly added pack can still take time to appear. Check your TorBox account before retrying because the remote fetch may continue. [Review and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.32.md)

**0.5.31** · A TorBox progress check may still be running when the 30-minute limit expires. Romgi3Ds waits for the reply, then ignores late progress and stops before requesting a download link. The remote fetch may continue. Check your account before choosing **Resume**.

**0.5.30** · After 30 minutes without progress, **Fetch and download** stops before sending another poll. TorBox may still be fetching the pack. Check your account before choosing **Resume**.

**0.5.29 beta** (Android version code 35) · Wait for the [confirmation screen](docs/guide.md#connect-torbox), then press again to **Disconnect** or **Remove saved key**. A tap held from Settings can’t remove the key.

Romgi3Ds now ignores extra spaces around TorBox’s `failed`, `error` and `dead` states. Even if the pack still has a ready flag, **My files** hides its files and Romgi3Ds won’t request a download link.

**0.5.28 beta** (Android version code 34) · If the [TorBox review](docs/guide.md#controls) resizes during a tap, wait for the new layout and tap again. The old tap can’t approve a different download option.

During **Fetch and download**, the pack may be absent from the recent list at first. Romgi3Ds keeps checking in that case. An explicit `DOWNLOAD_NOT_CACHED` rejection during an item or list lookup stops the checks immediately. The app reports the file as unavailable. TorBox may still be fetching the pack, so check your account before choosing **Resume**.

**0.5.27 beta** (Android version code 33) · Start and end a tap on the [same TorBox review row](docs/guide.md#controls) or inside the on-screen **Select** button. Sliding from **Cached only** onto **Fetch and download** won’t approve a fetch.

If TorBox repeats a torrent ID in the recent list, **My files** hides every entry with that ID, even if the hashes differ or only one entry is ready. When **Fetch and download** needs the recent list to find a pack by hash, both the hash and its torrent ID must be unique in that list. Otherwise the app won’t request a download link. File IDs only need to be unique within their own torrent.

**0.5.26 beta** · Wait for the controls to highlight your [TorBox choice](docs/guide.md#controls) before pressing **A** or tapping **Select**. If TorBox rejects **Cached only** because the pack is missing from its cache, **Review download options** appears even when the reply includes an empty list. A later lookup or download link failure can leave the pack in your account.

**0.5.25** · If you move the controller highlight away from **Fetch and download**, the previous on-screen **Select** button can’t approve a fetch. Wait for the new highlight before tapping **Select**.

**Since 0.5.24** [TorBox catalog download options](docs/guide.md#torbox-catalog-downloads)

- Both options require the exact path and size. The catalog may omit only the first folder, and only if every file in the pack shares it. A request for `fr/sample.zip` can match `Pack/fr/sample.zip` under a shared `Pack/` folder. A nested `Pack/backup/fr/sample.zip` or a bare `sample.zip` cannot replace it.
- **Cached only** is the default, including for jobs saved in 0.5.22 and earlier. If TorBox rejects the request because the pack isn’t cached, select **Review download options** in **Downloads** to retry that job. A cache miss alone never authorizes an uncached fetch.
- **Fetch and download** allows TorBox to retrieve the whole pack and may use an account slot. The queue remembers this choice across pauses and restarts. Romgi3Ds submits the pack once per attempt, then waits between checks, starting at two seconds and backing off to 30 seconds. After 30 minutes without reported progress, choose **Resume** to start another attempt.
- **Cancel download** removes the local job and partial file only. TorBox can continue fetching after a pause, cancellation or disconnect. Manage the remote pack in your TorBox account.

The app encrypts the saved API key in private storage using Android Keystore. It uses TorBox’s authenticated API for account checks, listing and confirmed adds. TorBox requires the key as an HTTPS query parameter for its download-link request. The app disables redirects for that request and fetches the returned file separately. Saved jobs contain a torrent hash and file path or a pair of TorBox IDs. The key and temporary link stay out of the queue. See TorBox’s [authentication](https://api-docs.torbox.app/docs/authentication) and [torrent](https://api-docs.torbox.app/docs/torrents) references.

**Since 0.5.13:** The returned download URL is rejected if it echoes the bearer key in literal or percent-escaped form (including path and query names or values). This checks the reply before handing the URL to the transfer worker; it is not a guarantee about all remote service behavior.

### My files identity checks since 0.5.12

Each new **My files** selection records the exact final component of the remote filename, including punctuation, alongside the torrent and file IDs. For example, `sample!.zip` and `sample?.zip` can both save as `sample.zip`. Romgi3Ds checks the original name before requesting a link on the first attempt and each retry. A change to that name blocks the transfer even if the local name, IDs and size still match.

**Since 0.5.13:** If a ready account file changes size but retains the same IDs and original name, refreshing the list and explicitly reviewing and confirming the new size can start a distinct private job without removing the old partial, validator or completed file. The old job cannot retry against the different size. Exact duplicates are still blocked.

**Exception to normal queue recovery below.** Incomplete **My files** jobs saved before 0.5.12 lack this original name. They keep their partial bytes and resume validator, but cannot requeue or resume. [Refresh and select again](docs/guide.md#older-my-files-downloads) to start a separate download from zero. Completed Library files, catalog packs and direct downloads are unaffected.

## Download queue

Up to **two files** can transfer at once. The limit is **128 GiB per file**. Catalog addresses and direct HTTPS URLs are stored on the device, so keep credentials and tokens out of these addresses.

- A partial download can resume if the server supports ranges and supplies a usable strong ETag or Last-Modified date. TorBox links are requested again for each attempt. If the server can no longer verify a partial file, choose **Resume** again to restart from the beginning.
- A TorBox file that changed name, size or readiness, or has an ambiguous file ID, cannot resume. Refresh **My files** and review the current entry. Pausing or disconnecting prevents follow-up requests. A request already in progress may finish.
- Interrupted transfers requeue on launch. Saved pauses survive a restart. Android can suspend the app in the background because the app has no persistent foreground download service.
- Completed files live under `Roms/<platform>/<job-id>/` in the app’s files directory. Android may restrict other apps’ access and remove these files on uninstall. Select **Library → File details → Save to Downloads** to keep a separate copy in `Downloads/Romgi`.

**0.5.32** · If **Pause** changes to **Resume** when a fetch fails, the original press can’t retry the job. Check your TorBox account before choosing **Resume** with a fresh press. The retry uses your earlier permission to fetch.

**0.5.31** · A saved TorBox timeout leaves the job stopped until you choose **Resume**. If the queue can’t save the timeout, **Downloads** and **File details** show “Timeout not saved. May retry on restart.” Check available storage. Until the queue saves and the warning clears, reopening Romgi3Ds can retry the transfer using your earlier permission to fetch.

**0.5.30** · If a pause fails to save, **Downloads** and **File details** show “Pause not saved. May resume on restart.” This also applies when disconnecting TorBox pauses a job. Check available storage. The warning clears when the queue saves.

To cancel in **0.5.30**, wait 200 ms after the prompt appears and confirm **Cancel download** with a fresh press. Cancelling deletes the local partial file. Choose **Keep download** or **Back** to keep it.

Romgi3Ds supports public HTTPS files and TorBox torrents. It skips source-specific account logins and license files. Archives stay intact. The app does not extract them or support on-device BitTorrent, TorBox Usenet or TorBox web downloads.

## ROMs folder copies

Open **Settings → Choose ROMs folder** once. Romgi3Ds looks for common spellings of `Roms` at the top level and under `Download` on mounted internal storage and removable cards. If Android hides these directories or there are multiple matches, the app suggests the original Romgi location, `Download/Roms`. Android decides which starting location it can show.

In Android’s picker, choose internal storage or your SD card, then open or create the folder that should contain all systems. For example, if you have `ROMs/gba` and `ROMs/psx`, select `ROMs`. Choose **Use this folder** and grant read and write access. If Android disables that button at the top of a drive, choose a writable subfolder.

- **New downloads.** The app copies completed catalog ROMs, disc images and archives in supported formats (for example, `.gba`, `.chd` and `.zip`) into their system folders. Catalog transfers can use direct HTTPS or TorBox. Personal **TorBox → My files** transfers, partial files and unknown systems are skipped. The app keeps the original in **Library**. Budget space for a second full copy, even on the same drive.
- **Folder matching.** A single matching name wins regardless of case. Otherwise the app can reuse a recognized alias, such as `Game Boy Advance` for `gba`. If neither exists, it creates the system folder, for example `gba`. If several aliases match without an exact match, the app stops. Resolve the ambiguity before retrying.
- **File integrity.** Since 0.5.22, when the original download includes a catalog SHA-256 checksum, Romgi3Ds checks it again before saving to Downloads, filing a new ROM or accepting a duplicate. [What to do if a file changed](docs/guide.md#checking-a-file-copy).
- **Duplicates and conflicts.** For a matching filename the app checks file length and SHA-256. Identical contents produce **Already filed**. Different contents stop the copy without overwriting the existing file. Resolve a name conflict in Android Files and retry. A new copy is verified before it receives its final name.
- **Earlier downloads in this app and retries.** Selecting a folder does not copy the whole Library. Open an eligible item in **Library → File details → Copy to ROMs folder**. If prompted to choose a folder here, select it first and then choose **Copy to ROMs folder**. For a failed copy, check free space, card availability and folder access. **Save to Downloads** remains a separate option.
- **Change folders.** Choose **Settings → Disconnect ROMs folder**, then **Choose ROMs folder**. Disconnecting leaves your downloads and previously copied games intact. If Android revokes access, select the folder again.

For a new source, try a small authorized file. Check its size, pause the transfer, restart the app, select **Resume** and confirm that the completed file appears once in **Library**. For automated catalog and queue checks, see [Build and test](docs/build.md).
