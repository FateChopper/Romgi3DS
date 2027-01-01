<p align="center">
  <a href="https://fatechopper.github.io/Romgi3DS/"><img src="docs/ui/cover.svg" width="100%" alt="Romgi3Ds · Catalogs and downloads for Android handhelds"></a>
</p>

<p align="center">
  <a href="https://github.com/FateChopper/Romgi3DS/releases/download/v0.5.33/Romgi3Ds-arm64.apk"><img src="docs/ui/download.svg" width="306" alt="Download the signed Romgi3Ds 0.5.33 beta APK for ARM64"></a>
  <br>
  <strong>Published beta 0.5.33</strong> &nbsp;·&nbsp; Android 11+ &nbsp;·&nbsp; ARM64 &nbsp;·&nbsp; OpenGL ES 3
  <br>
  <a href="https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.33">Release notes</a> &nbsp;·&nbsp;
  <a href="https://github.com/FateChopper/Romgi3DS/releases/download/v0.5.33/Romgi3Ds-arm64.apk.sha256">SHA-256</a> &nbsp;·&nbsp;
  <a href="docs/build.md#verify-a-downloaded-apk">Verify the APK</a>
</p>

**Romgi3Ds** is a catalog and download manager for Android handhelds. Search your collection offline, save favorites and manage transfers with a controller or touchscreen. Use one display or try the experimental dual-screen layout on an AYN Thor.

<p align="center">
  <a href="https://fatechopper.github.io/Romgi3DS/">Interactive preview</a> &nbsp;·&nbsp;
  <a href="#get-started">Quick start</a> &nbsp;·&nbsp;
  <a href="#nintendo-switch">Switch</a> &nbsp;·&nbsp;
  <a href="#using-two-screens">AYN Thor</a> &nbsp;·&nbsp;
  <a href="#controls">Controls</a> &nbsp;·&nbsp;
  <a href="#connect-torbox">TorBox</a> &nbsp;·&nbsp;
  <a href="#new-in-0533">New in 0.5.33</a> &nbsp;·&nbsp;
  <a href="#new-in-0532">New in 0.5.32</a> &nbsp;·&nbsp;
  <a href="#new-in-0531">New in 0.5.31</a> &nbsp;·&nbsp;
  <a href="#new-in-0530">New in 0.5.30</a> &nbsp;·&nbsp;
  <a href="#new-in-0529">New in 0.5.29</a> &nbsp;·&nbsp;
  <a href="#new-in-0528">New in 0.5.28</a> &nbsp;·&nbsp;
  <a href="#new-in-0527">New in 0.5.27</a> &nbsp;·&nbsp;
  <a href="#new-in-0526">New in 0.5.26</a> &nbsp;·&nbsp;
  <a href="#new-in-0525">New in 0.5.25</a> &nbsp;·&nbsp;
  <a href="#new-in-0524">New in 0.5.24</a> &nbsp;·&nbsp;
  <a href="#new-in-0522">New in 0.5.22</a> &nbsp;·&nbsp;
  <a href="#new-in-0521">New in 0.5.21</a> &nbsp;·&nbsp;
  <a href="#new-in-0520">New in 0.5.20</a> &nbsp;·&nbsp;
  <a href="#new-in-0519">New in 0.5.19</a> &nbsp;·&nbsp;
  <a href="#new-in-0518">New in 0.5.18</a> &nbsp;·&nbsp;
  <a href="#new-in-0517">New in 0.5.17</a> &nbsp;·&nbsp;
  <a href="#new-in-0516">New in 0.5.16</a> &nbsp;·&nbsp;
  <a href="#new-in-0515">New in 0.5.15</a> &nbsp;·&nbsp;
  <a href="#new-in-0514">New in 0.5.14</a> &nbsp;·&nbsp;
  <a href="#new-in-0513">New in 0.5.13</a> &nbsp;·&nbsp;
  <a href="#new-in-0512">New in 0.5.12</a> &nbsp;·&nbsp;
  <a href="#new-in-0511">New in 0.5.11</a> &nbsp;·&nbsp;
  <a href="#new-in-0510">New in 0.5.10</a> &nbsp;·&nbsp;
  <a href="docs/build.md">Build</a>
</p>

> **Updating from 0.5.8 through 0.5.13?** Install the signed 0.5.33 APK over your existing app to preserve your data. Versions 0.5.8 through 0.5.13 still check the old repository address. [Use a manual update](docs/guide.md#future-updates).
>
> **Coming from 0.4.1 or Romgi3Ds Test?** Keep the old app installed. The new app installs alongside it. Look for the **navy border** on the Romgi3Ds icon. Follow the [one-time setup guide](docs/guide.md#moving-from-an-older-app) to export files and import your catalogs again. Favorites, pending transfers, API keys and private files stay in the old app.

## Get started

1. **Install the [ARM64 APK](https://github.com/FateChopper/Romgi3DS/releases/download/v0.5.33/Romgi3Ds-arm64.apk).** Open the file and confirm in Android. If Android reports a signature conflict, keep the installed app and [check the signature](docs/build.md#verify-a-downloaded-apk).
2. **Add a catalog.** Select **Catalog → Romgi catalog**, review the size and title count, then select **Import catalog**. You can also [import your own v4 database](upstream.md#add-a-catalog) from a trusted address or open a local `.db` or `.db.gz` file from Android Files.
3. **Find a title.** Open **Browse**, filter by system or region, and press **X** to search. Press **Y** in title details to save a favorite. Imported listings work offline.
4. **Save a file.** Choose an available file and check progress in **Downloads**. Direct HTTPS transfers need no account. To export a completed item, open **Library → File details → Save to Downloads**. Find the copy in `Downloads/Romgi`.

The app includes no games or emulator. Only download files you have permission to use. [Catalogs, storage and transfer recovery](upstream.md)

## Nintendo Switch

Since **beta 0.5.14**, Romgi3Ds offers homebrew downloads and matches your files by title ID. [Open the Switch catalog guide](docs/guide.md#nintendo-switch-catalogs).

- **Switch games • US** and **Switch games • UK** match exact base title IDs in filenames. Completed **Library** files appear automatically. Under **Browse → Source**, scan your selected ROMs folder or optionally check recent ready files in your TorBox account. Choose **Matched games** to see results. TitleDB supplies no store downloads.
- **Switch homebrew** offers direct ZIP downloads from ForTheUsers. Refresh an existing list with **Catalog → Refresh catalog → Update catalog** to retain favorites. Filter by **Games • 4TU** or **Apps • 4TU** under **Browse → Source**. Romgi3Ds verifies SHA-256 when supplied.

## Using two screens

<p align="center">
  <img src="docs/Hero-1920-home.webp" width="60%" alt="Upper screen shows the selected Browse tile and its description">
  <img src="docs/Controls-1240-home.webp" width="38.75%" alt="Lower screen shows the navigation carousel, search and Library shortcuts">
  <br><sub>Browse in the app renderer. The left image is the upper preview and the right image is the touch panel.</sub>
</p>

Wake both screens before launching. From **Browse** on the main menu, press **Left**, then **A** to open **Settings / Other**. Enable **Dual screen**.

**Still seeing Android on the lower panel?** Dismiss the Thor dashboard, choose **Reconnect screen** and wait ten seconds. Check the status under that row. “Frames on 0 and 4” confirms rendering, not that the app is visible. 0.5.11 makes that distinction explicit in Settings. [Troubleshoot the lower screen](docs/build.md#lower-screen-troubleshooting).

**New in 0.5.9** · If Android keeps covering the controls at launch, try **Settings → Lower screen startup → Activity first**. Fully close and reopen Romgi3Ds with both panels awake. [Auto is the default](docs/guide.md#using-two-screens). Both modes can fall back to the other display method.

On the preview, tap **One screen** to bring controls back to the main display, **Reconnect** to try another display method or **Swap screens** to exchange the two views. In 0.5.10, you can also [recover the controls with the sticks](#new-in-0510). A physical Thor still needs testing.

## Controls

| Action | Controller or touch |
| --- | --- |
| Move through menus | D-pad, stick or swipe |
| Select / go back | **A** or tap / **B** or Android Back |
| Search / save a favorite | **X** / **Y** in title details |
| Page through results | **L** / **R** |
| One screen / Reconnect (0.5.10) | Click the left stick (**L3**) / right stick (**R3**) |
| Return home / submit text | **Select** / **Start**, Enter or Done |

Tap the music icon to mute the menu. **Settings → Reduce motion** turns off wallpaper motion, carousel easing and page transitions.

## Connect TorBox

TorBox is optional. Copy your key from [TorBox settings](https://torbox.app/settings), then open **Settings → TorBox → Enter API key → Paste → Done**. Use **Test connection** to check it.

- **My files** lists ready files from your account without a catalog.
- **Browse → Title → TorBox** defaults to **Cached only**. Choose **Fetch and download** only if you want TorBox to fetch a missing pack.
- **Disconnect** removes the saved key and pauses TorBox transfers. Completed files stay on the device.

[TorBox limits and privacy](upstream.md#torbox-transfers) · [Connection and recovery guide](docs/guide.md#connect-torbox)

## New in 0.5.33

**0.5.33 beta** (Android version code 39) updates versions 0.5.8 through 0.5.32 in place. On 0.5.14 through 0.5.32, open **Settings → App updates → Check now**.

- **Lower screen.** If Android removes the lower drawing surface just before pausing its window, keep the main screen active. Romgi3Ds can [check for recovery](docs/guide.md#using-two-screens) three seconds after the pause. Physical AYN Thor visibility remains unverified.
- **File details.** If the highlight moves between **Save to Downloads** and **Copy to ROMs folder** during a press, [press again](docs/guide.md#controls) once the destination you want is highlighted. For a direct tap, touch and release on the same row.
- **TorBox.** Extra spaces around a cache refusal no longer keep [Fetch and download](docs/guide.md#torbox-catalog-downloads) waiting. Check your TorBox account before retrying. The pack may already be there.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.33.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.33)

## New in 0.5.32

**0.5.32 beta** (Android version code 38) updates versions 0.5.8 through 0.5.31 in place. On 0.5.14 through 0.5.31, open **Settings → App updates → Check now**.

- **Lower screen.** If you launch Romgi3Ds on another display while the old lower Activity is still open, the main screen keeps the controls until the new window draws. It gets them back if that window pauses. [Press L3 for one screen or R3 to reconnect](docs/guide.md#using-two-screens). Physical AYN Thor visibility remains unverified.
- **Controls.** If you press **A** twice before Settings opens, the second press no longer toggles **Dual screen**. A touch held in Search and released after **Back** can’t trigger **Swap screens**. [Press again on the new page](docs/guide.md#controls).
- **Switch homebrew.** If a file replaces **SteamGridDB** or scrolls under your finger, lift your finger and [tap the file](docs/guide.md#download-switch-homebrew) to start the transfer.
- **Downloads.** If a fetch fails while you’re pressing **Pause**, releasing it won’t retry the transfer. Choose **Resume** with a fresh press to retry.
- **TorBox.** If the app can’t read an error response while checking a pack, it stops [Fetch and download](docs/guide.md#torbox-catalog-downloads) and shows “Unexpected reply from TorBox.” The remote fetch may continue. Check your account before retrying.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.32.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.32)

## New in 0.5.31

**0.5.31 beta** (Android version code 37) updates versions 0.5.8 through 0.5.30 in place. On 0.5.14 through 0.5.30, open **Settings → App updates → Check now**.

- **Lower screen.** When a new window takes over on another display, an old Presentation frame can no longer keep the controls off the main screen while the new window waits to draw. Press **L3** for one screen or **R3** to reconnect. Physical AYN Thor visibility remains unverified.
- **Controls.** A delayed **A** or **Submit** press from the previous layout can no longer undo **One screen** or **Swap screens**. Wait for the new layout and press again.
- **Catalogs.** If the [v4 catalog details](upstream.md#add-a-catalog) change after preview, Romgi3Ds stops before downloading the database. Review the new details and confirm again.
- **TorBox.** After 30 minutes without progress, a late [fetch reply](docs/guide.md#torbox-catalog-downloads) can no longer restart the timer or trigger a download link request. Check your account before choosing **Resume**.
- **Downloads.** If the queue can’t save a TorBox timeout, [Downloads and File details](upstream.md#download-queue) warn that the app may retry when you reopen it. Check available storage before closing the app.
- **Cover art.** Romgi3Ds skips [SteamGridDB searches](docs/guide.md#steamgriddb-in-beta-058) for paths such as `Games/Private.zip?download` and `Games/Private.zip#private`.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.31.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.31)

## New in 0.5.30

**0.5.30 beta** (Android version code 36) updates versions 0.5.8 through 0.5.29 in place. On 0.5.14 through 0.5.29, open **Settings → App updates → Check now**.

- **Cancel or remove.** Wait 200 ms after the [confirmation appears](docs/guide.md#controls), then tap **Cancel download** or **Remove saved copy** again. Holding a tap from the previous screen can’t confirm either action.
- **Pause.** If the app can’t save a pause, [Downloads and File details](upstream.md#download-queue) warn that the job may resume on restart. The warning clears when the queue saves.
- **Lower screen.** Waking the main screen twice in quick succession no longer extends the wait for a paused lower Activity. Press **R3** to reconnect or **L3** for one screen. Physical AYN Thor visibility remains unverified.
- **TorBox.** After 30 minutes without progress, Romgi3Ds stops [checking for progress](docs/guide.md#torbox-catalog-downloads) without sending another request. TorBox may keep fetching the pack. Check your account before choosing **Resume**.
- **Cover art.** Romgi3Ds skips more [SteamGridDB searches](docs/guide.md#steamgriddb-in-beta-058) for encoded paths and links. Some genuine titles with escape sequences may lose automatic cover matching.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.30.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.30)

## New in 0.5.29

**0.5.29 beta** (Android version code 35) updates versions 0.5.8 through 0.5.28 in place. On 0.5.14 through 0.5.28, open **Settings → App updates → Check now**.

- **Reconnect screen.** If Android lists two equally suitable displays in a different order, [**R3**](docs/guide.md#using-two-screens) prefers the one that was already drawing frames. Press **L3** for one screen. Physical AYN Thor visibility remains unverified.
- **Saved keys.** Disconnecting SteamGridDB or TorBox requires a fresh confirmation. Wait for [Disconnect or Remove saved key](docs/guide.md#connect-torbox) to appear, then confirm with a new tap or button press. **My files** also hides failed packs when TorBox adds spaces around the failure status and still marks the files as ready.
- **Cover art.** Romgi3Ds skips [SteamGridDB searches](docs/guide.md#steamgriddb-in-beta-058) for file paths hidden by several region tags, such as `Games/Private.zip (USA) [Europe]`.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.29.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.29)

## New in 0.5.28

**0.5.28 beta** (Android version code 34) updates versions 0.5.8 through 0.5.27 in place. On 0.5.14 through 0.5.27, open **Settings → App updates → Check now**.

- **Lower screen.** If Android pauses the lower Activity before the main screen notices its first frame, [**R3**](docs/guide.md#using-two-screens) now tries the other display method first where available. Press **L3** for one screen. Physical AYN Thor visibility remains unverified.
- **TorBox review.** If the controls resize during a tap, the old tap can’t approve a different choice. [Tap again](docs/guide.md#controls) once the new layout appears.
- **Fetch and download.** If TorBox explicitly reports that the pack isn’t cached during a [progress check](docs/guide.md#torbox-catalog-downloads), Romgi3Ds stops waiting and reports the file as unavailable. Check your TorBox account before choosing **Resume**. The remote fetch may still be running.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.28.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.28)

## New in 0.5.27

**0.5.27 beta** (Android version code 33) updates versions 0.5.8 through 0.5.26 in place. On 0.5.14 through 0.5.26, open **Settings → App updates → Check now**.

- **TorBox review.** Start and end a tap on the [same choice](docs/guide.md#controls). Sliding from **Cached only** or **Cancel** onto **Fetch and download** won’t start a fetch.
- **TorBox files.** If the recent list repeats a torrent ID, **My files** hides the conflicting entries. A [fetch that looks up a pack by hash](upstream.md#torbox-transfers) stops before requesting a link if the matching ID is ambiguous.
- **Lower screen.** If Android pauses the lower Activity just after its first frame while the main screen stays active, Romgi3Ds schedules a recovery check for three seconds after the pause. If Android still covers the controls, try [**L3** for one screen or **R3** to reconnect](docs/guide.md#using-two-screens). Physical AYN Thor visibility remains unverified.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.27.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.27)

## New in 0.5.26

**0.5.26 beta** (Android version code 32) updates versions 0.5.8 through 0.5.25 in place. On 0.5.14 through 0.5.25, open **Settings → App updates → Check now**.

- **TorBox retries.** Some cache misses hid the retry option. Open the **Not cached** item in **Downloads** and choose [Review download options](docs/guide.md#torbox-catalog-downloads). **Cached only** stays selected by default. **Fetch and download** may use a TorBox slot for the whole pack.
- **Controller and touch.** Wait for the controls to highlight your TorBox choice, then press **A** or tap **Select**. A press that began before the new highlight appeared can’t confirm that choice.
- **Two screens.** If one display disconnects, reopening Romgi3Ds on the remaining display restores controls even while the old lower window closes. Android may still cover the app. Try [**L3** for one screen or **R3** to reconnect](docs/guide.md#using-two-screens). Physical AYN Thor visibility remains unverified.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.26.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.26)

## New in 0.5.25

**0.5.25 beta** (Android version code 31) updates versions 0.5.8 through 0.5.24 in place. On 0.5.14 through 0.5.24, open **Settings → App updates → Check now**. If you installed the unpublished 0.5.23 build with the same package and signing certificate, you can also update in place.

- **Lower screen.** If Android pauses the lower Activity while the main screen stays active, Romgi3Ds can [retry sooner](docs/guide.md#using-two-screens). Press **R3** to reconnect manually. Physical AYN Thor visibility remains unverified.
- **Controller and touch.** After you move away from **Fetch and download** with the controller, tapping the old on-screen **Select** button can no longer start a TorBox fetch. Wait for the highlight to move, then tap again. Switching to one screen also discards delayed presses that could submit your search.
- **SteamGridDB.** Before requesting artwork, Romgi3Ds [checks the search text](docs/guide.md#steamgriddb-in-beta-058) again for file paths that become apparent after it removes region tags or trademark symbols.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.25.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.25)

## New in 0.5.24

**0.5.24 beta** (Android version code 30) updates versions 0.5.8 through 0.5.22 in place. On 0.5.14 through 0.5.22, open **Settings → App updates → Check now**. If you installed the unpublished 0.5.23 build with the same package and signing certificate, you can also update in place.

- **Cached only** is the default for catalog files. If TorBox reports **Not cached**, open the item in **Downloads → Review download options**. You can try the cache again or confirm **Fetch and download** on the same queue entry.
- **Fetch and download** lets TorBox fetch the whole pack and may use an account slot. Only the selected file downloads to Android. After 30 minutes without reported progress, choose **Resume** to try again.
- Both options require the exact path and size. The catalog may omit only the first folder, and only if every file in the pack shares it. This prevents a file in a backup folder from replacing the one you selected.
- **Cancel download** removes the local job and partial file. TorBox may keep fetching. [Manage a stalled or cancelled transfer](docs/guide.md#torbox-catalog-downloads).

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.24.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.24)

## New in 0.5.22

**0.5.22 beta** (Android version code 28) updates versions 0.5.8 through 0.5.21 in place. On 0.5.14 through 0.5.21, open **Settings → App updates → Check now**.

- **File copies.** If the catalog supplied a SHA-256 checksum, Romgi3Ds checks it again when copying a completed download to [Downloads or your ROMs folder](docs/guide.md#checking-a-file-copy). A mismatch stops the copy even if the file size stays the same.
- **Lower screen.** If the lower display disconnects, Romgi3Ds closes the companion window it opened there to keep the main window accessible. When Android recreates the main window, Romgi3Ds keeps the [controls on the main screen](docs/guide.md#using-two-screens) until the lower screen draws again. Physical AYN Thor visibility remains unverified.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.22.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.22)

## New in 0.5.21

**0.5.21 beta** (Android version code 27) updates versions 0.5.8 through 0.5.20 in place. On 0.5.14 through 0.5.20, open **Settings → App updates → Check now**.

**Reconnecting from one screen.** If Android covers the lower controls, press **L3** to bring them back to the main screen. Romgi3Ds now remembers how the lower panel connected. [Press R3](docs/guide.md#using-two-screens) in the same session to try the other display method first. Physical AYN Thor visibility remains unverified.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.21.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.21)

## New in 0.5.20

**0.5.20 beta** (Android version code 26) updates versions 0.5.8 through 0.5.19 in place. On 0.5.14 through 0.5.19, open **Settings → App updates → Check now**.

**Lower-screen recovery.** If the lower screen stops drawing while the main screen stays active, an early check could delay the next attempt by almost five seconds. Romgi3Ds now checks again when the five-second wait expires. [Press R3](docs/guide.md#using-two-screens) to reconnect manually. Physical AYN Thor visibility remains unverified.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.20.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.20)

## New in 0.5.19

**0.5.19 beta** (Android version code 25) updates versions 0.5.8 through 0.5.18 in place. On 0.5.14 through 0.5.18, open **Settings → App updates → Check now**.

- **Waking both screens.** If the main screen wakes first after a long pause, Romgi3Ds gives the lower Activity up to one second to resume before trying to replace it. [Reconnect with R3](docs/guide.md#using-two-screens) to skip the wait. Physical AYN Thor visibility remains unverified.
- **Taps when controls move.** If the lower screen disconnects while you’re holding a finger on the preview, lifting it over **Done** won’t submit your search. [Tap again](docs/guide.md#controls) in the new layout.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.19.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.19)

## New in 0.5.18

**0.5.18 beta** (Android version code 24) updates versions 0.5.8 through 0.5.17 in place. On 0.5.14 through 0.5.17, open **Settings → App updates → Check now**.

- **Touch under an overlay.** If Android reports that another window covers the point under your finger, Romgi3Ds cancels the tap or swipe on either screen. Even if the window disappears before you lift your finger, you’ll need to [start the gesture again](docs/guide.md#controls).
- **Lower-screen tests.** The [Android emulator test](docs/build.md#android-emulator) now waits while another app’s overlay sits above the lower window. Display recovery in the app is unchanged. Physical AYN Thor visibility remains unverified.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.18.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.18)

## New in 0.5.17

**0.5.17 beta** (Android version code 23) updates versions 0.5.8 through 0.5.16 in place. On 0.5.14 through 0.5.16, open **Settings → App updates → Check now**.

- **Touch after a resize.** If the window resizes while you hold **Dual screen**, **Swap screens** can move under your finger. Lifting your finger now leaves that setting unchanged. Tap again in the new layout.
- **Lower screen after wake.** A new [Android emulator test](docs/build.md#android-emulator) checks that both screens redraw after sleep with **Activity first** selected. Physical AYN Thor visibility remains unverified.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.17.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.17)

## New in 0.5.16

**0.5.16 beta** (Android version code 22) updates versions 0.5.8 through 0.5.15 in place. On 0.5.14 or 0.5.15, open **Settings → App updates → Check now**.

- **TorBox.** Check the file and size, then tap **Download** or press **A** with that row selected. A touch or button press that began before the review was ready can no longer start the transfer.
- **App updates and catalogs.** Wait for the version check to finish, then select **Download update** or **Import catalog**. A press that began while the action was unavailable no longer activates it.
- **File details.** If a download finishes while you’re pressing **Pause**, releasing it no longer saves a copy to public Downloads.
- **Lower screen.** When a previously working lower Activity resumes, it gets five seconds to draw again before automatic recovery can replace it. Press **R3** to request a manual reconnect. Physical AYN Thor visibility remains unverified.
- **Switch.** Separate the base title ID from letters and numbers in any script. For example, `遊び [0100ABCDEF123000].xci` can match, but `遊び0100ABCDEF123000.xci` cannot.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.16.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.16)

## New in 0.5.15

**0.5.15 beta** (Android version code 21) updates versions 0.5.8 through 0.5.14 in place. On 0.5.14, open **Settings → App updates → Check now**.

- **Reconnect** remembers a request to switch display methods if a previously connected lower panel is asleep or disconnected. Leave **Dual screen** on and wake the panel in the same session.
- **Review catalog** shows **A Select** only when the highlighted row has an action. If a version check finishes while **Cancel** is selected, the selection stays on **Cancel**.

[Peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.15.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.15)

## New in 0.5.14

**0.5.14 beta** (Android version code 20) brings 4TU Games and Apps filters, verified ZIP downloads when a SHA-256 is available, and **Browse → Source → Matched games** for your own Switch files. Large collections now render only the visible rows on Switch title screens. This version checks the renamed GitHub repository for updates.

[90 peer reviews and test results](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.14.md) · [Release notes](https://github.com/FateChopper/Romgi3DS/releases/tag/v0.5.14)

## New in 0.5.13

**0.5.13 beta** (Android version code 19) is signed with the permanent certificate. All 90 directed peer reviews passed. Android 13 emulator checks passed for lower-screen cover and restore, matched automatic companion launches, detachment and reattachment, both orientations, wake, touch, controller recovery and single-screen fallback. Physical AYN Thor visibility remains unverified. [Review and test evidence](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.13.md).

- **Display recovery.** Reject an automatic companion assigned to a display other than the requested one, retire a managed companion sharing the host’s display, and keep the last known display ID if a periodic lookup fails. Physical Thor behavior remains unverified.
- **Transfer controls.** If the focused **Pause** row changes to **Save to Downloads** on completion, a controller confirmation must wait for the refreshed row to draw.
- **TorBox.** Reject returned download URLs containing the API key even when percent-escaped. If a ready My files selection changes size, refreshing and explicitly confirming a new job can keep the previous partial or completed file intact; unchanged duplicates stay blocked.

The [0.5.12 migration for older unfinished My files jobs](docs/guide.md#older-my-files-downloads) still applies.

## New in 0.5.12

**0.5.12 beta** (Android version code 18) is signed with the permanent certificate. All 90 directed peer reviews passed. Android 13 emulator checks covered both orientations, wake, lower-screen cover and restore, extended detachment and reconnection, touch, controller recovery and single-screen fallback. Physical AYN Thor verification remains outstanding. [Review and test evidence](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.12.md).

- **Lower screen after sleep.** If the second display disappears, Romgi3Ds remembers how it last connected during that session. It can try that method again when the panel wakes. Visibility on a physical AYN Thor remains unverified.
- **Refreshed lists.** If a catalog or TorBox entry changes under your finger or controller focus, wait for the new row to appear and select it again.
- **TorBox → My files.** Review the original filename, torrent and file IDs, and **Save as** if the local name differs. A rename that only changes punctuation can now block a retry.

**Have an unfinished My files download?** Older jobs lack the exact remote filename. After updating, [refresh and select the file again](docs/guide.md#older-my-files-downloads) to start fresh. The old partial stays separate. Completed files stay in Library.

## New in 0.5.11

**0.5.11 beta** (Android version code 17) is signed with the permanent certificate and updates 0.5.8, 0.5.9 and 0.5.10 in place.

- If Android rejects a Presentation request or raises a Java/JNI error when opening it, the app can try an Activity on that same display immediately. If the Activity fails too, it continues with the remaining eligible display candidates instead of abandoning the search.
- Settings now distinguishes successful rendering from visible controls: **Frames arriving • Android may cover app**. The Reconnect row still reports the route and display IDs and also reminds you of **R3 reconnect • L3 one screen**.
- If a cancellation cannot be saved, the download stays in the queue with its partial file and resume information. Check app storage before retrying.
- Startup can recover newly staged, private catalog files left by an interrupted import or refresh. Cleanup requires proof that the file is unregistered and matches a staging marker; it does not remove older unmarked numbered catalog copies.

The [recovery shortcuts from 0.5.10](#new-in-0510) remain available. Android 13 emulator checks passed for cold launch, both orientations, wake, cover and restore, touch and controller recovery. Physical AYN Thor support remains experimental. [View the 90 peer reviews and emulator evidence](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.11.md).

## New in 0.5.10

If the lower panel is blank or covered, give Romgi3Ds controller focus and click **L3** for **One screen**. The app remembers this choice after restart. Click **R3** for **Reconnect** to try both screens again, even from one screen. Your selection and text stay in place. [See how the shortcuts work during a download or update review](docs/guide.md#using-two-screens).

For problems at launch, try the [startup options added in 0.5.9](#new-in-059).

[View the 0.5.10 review and emulator captures](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.10.md)

## New in 0.5.9

You can now [choose how the lower screen opens](#using-two-screens) without interrupting the current session. [See the emulator checks and peer review](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.9.md).

## New in 0.5.8

| Feature | How it works in 0.5.8 |
| --- | --- |
| [Nintendo Switch catalogs](upstream.md#nintendo-switch-catalogs) | Browse US, UK and homebrew metadata offline. In 0.5.8 these lists supplied metadata only. |
| [ROMs folder](upstream.md#roms-folder-copies) | Select your internal or SD card folder once. New eligible downloads are copied into matching system folders. Your Library original stays in place. |
| [SteamGridDB](docs/guide.md#steamgriddb-in-beta-058) | Opt in to title matching, release years and credited covers. |
| [Get API keys](docs/guide.md#get-api-keys-in-beta-058) | Open the provider’s key page from the SteamGridDB or TorBox menu or keyboard. |
| [App updates](docs/build.md#in-app-updates-in-beta-058) | Automatic and manual checks debuted in 0.5.8. See [updates after the rename](docs/guide.md#future-updates). |

<details>
<summary>Preview the Switch catalog and ROMs folder screens</summary>

<p align="center">
  <img src="docs/switch-us-review.png" width="49%" alt="Switch games US catalog review, marked metadata only">
  <img src="docs/rom-folder-settings.png" width="49%" alt="Choose ROMs folder highlighted in Settings">
</p>

These screenshots come from the Android 13 emulator. [See the folder picker and display recovery checks](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.8.md).

</details>

## Build and project information

[Build and test](docs/build.md) · [Complete user guide](docs/guide.md) · [0.5.8 migration review](https://github.com/FateChopper/Romgi3DS/blob/chatgpt/review-records/reviews/0.5.8-migration.md) · [Release history](https://github.com/FateChopper/Romgi3DS/releases)

[![Rust and Android build](https://github.com/FateChopper/Romgi3DS/actions/workflows/android.yml/badge.svg?branch=main)](https://github.com/FateChopper/Romgi3DS/actions/workflows/android.yml?query=branch%3Amain)
[![Android display tests](https://github.com/FateChopper/Romgi3DS/actions/workflows/device.yml/badge.svg?branch=main)](https://github.com/FateChopper/Romgi3DS/actions/workflows/device.yml?query=branch%3Amain)

Romgi3Ds is an independent Rust fork of [Christian Prado’s Romgi](https://github.com/caprado/romgi). The [original Flutter client](https://github.com/FateChopper/Romgi3DS/tree/upstream-flutter) is preserved separately. The client uses Android native APIs, SQLite and OpenGL ES.

[MIT license](LICENSE) · [Nunito font license](assets/OFL.txt) · [Catalog credits](upstream.md#nintendo-switch-catalogs)
