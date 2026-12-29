# Catalogs, downloads and storage

[Romgi3Ds](README.md) reads the [Romgi v4 catalog format](https://github.com/caprado/romgi/blob/main/db/CATALOG.md). The upstream project maintains its own database and does not provide support for this fork. Catalog availability and contents can change.

## Add a catalog

On a fresh install, open **Catalog**. If you already have a database, open **Catalog → Saved catalogs** to find the same import options.

| Source | How to import | How to refresh |
| --- | --- | --- |
| Weekly Romgi database | Choose **Romgi catalog** and review the version, size and title count. | Choose **Check for updates**. |
| Your own versioned database | Use **Add by address** with a trusted HTTPS URL or accessible local path to `version.json`. Put `romdb.db.gz` alongside it. | Choose **Check for updates**. |
| Direct database | Use **Add by address** with a v4 SQLite database or gzip archive. | Choose **Refresh catalog**. |
| Android Files | Open a local `.db` or `.db.gz` and select **Open with → Romgi3Ds**. | Reopen the original file from Files. |

Confirm **Import catalog** after checking the details. A version check reads only the manifest. The app validates the new database and builds indexes before replacing a working copy. A failed refresh leaves the previous database in place. Choose a trusted publisher because a manifest alone cannot authenticate a download.

The uncompressed limit is **1 GiB per catalog**. Leave space for the old and new copies plus indexes during updates. Android Files must grant read access to a regular file. If a cloud provider supplies only a stream or hides the file type, save a local copy first. Romgi3Ds removes its temporary input after processing or cancellation.

## Find a source

<p align="center">
  <img src="docs/sources.webp" width="465" alt="Catalog sources with publisher status and title counts">
</p>

**Catalog → Sources** lists the status and counts recorded by the database publisher. A source may be unavailable even when its recorded status looks healthy. One title can appear in several sources, so counts can overlap.

Choose a source to filter **Browse** and title details. System, region and text filters work alongside it. Choose **All sources** to remove only the source filter. If a title has no compatible files, try a different source.

## Switch or remove a saved copy

In **Saved catalogs**, select an inactive copy and choose **Use this catalog** to switch offline. To remove it, confirm **Remove saved copy**. This leaves your original file, downloads and favorites in place. Switch to another catalog before removing the active one.

A favorite belongs to the catalog where you saved it. Refreshing the same address keeps this association. Changing the address or filename can create a separate entry. Removing a catalog and adding it again gives it a new identity, so old favorites cannot silently pick up links from another copy.

## TorBox transfers

[Connect TorBox in Settings](README.md#connect-torbox) to browse recent completed torrents or use compatible catalog entries. Your account plan, service limits and cached file availability still apply.

- **My files** requests up to 100 recent torrents and shows up to 250 eligible files. Use **Refresh** to check again. Torrent and file IDs distinguish similar filenames. Entries flagged as infected or packaged as a whole-torrent ZIP are skipped.
- **Catalog entries** need a public v1 torrent hash, a safe file path and an exact byte size. After confirmation, Romgi3Ds asks TorBox to add the torrent only if cached. No uncached torrent starts. A cached pack can appear in your TorBox account even if file matching later fails.
- **File selection** checks the torrent identity, filename, path and size. A pack’s outer folder may be present in only one listing. If more than one file matches, the app stops instead of guessing. Only the chosen file transfers to Android.
- **Disconnect** removes this device’s saved key and pauses TorBox jobs. Reconnect and use **Resume** to retry them. Disconnecting leaves your TorBox account and its remote files intact. If a key has been exposed, reset it in TorBox settings.

The app encrypts the saved API key in private storage using Android Keystore. It uses TorBox’s authenticated API for account checks, listing and cached adds. TorBox requires the key as an HTTPS query parameter for its download-link request. The app disables redirects for that request and fetches the returned file separately. Saved jobs contain a torrent hash and file path or a pair of TorBox IDs. The key and temporary link stay out of the queue. See TorBox’s [authentication](https://api-docs.torbox.app/docs/authentication) and [torrent](https://api-docs.torbox.app/docs/torrents) references.

## Download queue

Up to **two files** can transfer at once. The limit is **128 GiB per file**. Catalog addresses and direct HTTPS URLs are stored on the device, so keep credentials and tokens out of these addresses.

- A partial download can resume if the server supports ranges and supplies a usable strong ETag or Last-Modified date. TorBox links are requested again for each attempt. If the server can no longer verify a partial file, choose **Resume** again to restart from the beginning.
- A TorBox file that changed name, size or readiness, or has an ambiguous file ID, cannot resume. Refresh **My files** and review the current entry. Pausing or disconnecting prevents follow-up requests. A request already in progress may finish.
- Interrupted transfers requeue on launch. Paused downloads stay paused. Android can suspend the app in the background because this preview has no persistent foreground download service.
- Completed files live under `Roms/<platform>/<job-id>/` in the app’s files directory. Android may restrict other apps’ access and remove these files on uninstall. Select **Library → File details → Save to Downloads** to keep a separate copy in `Downloads/Romgi`.

This preview supports public HTTPS files and TorBox torrents. It skips source-specific account logins and license files. It leaves downloaded archives intact. On-device BitTorrent, TorBox Usenet and web downloads, automatic extraction and per-system shared folders are outside this build.

For a new source, try a small authorized file. Check its size, pause the transfer, restart the app and confirm that the completed file appears once in **Library**. For automated catalog and queue checks, see [Build and test](docs/build.md).
