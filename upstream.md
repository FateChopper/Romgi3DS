# Using Romgi catalogs

This Rust client reads the [Romgi v4 catalog format](https://github.com/caprado/romgi/blob/main/db/CATALOG.md). The [original app](https://github.com/caprado/romgi) is by Christian Prado. See [LICENSE](LICENSE). The upstream project does not support third-party clients. Its schema and hosted files can change.

## First use

1. For the weekly database, choose **Catalog → Romgi catalog**. For a trusted private collection, use **Add by address** and supply an accessible local path or HTTPS URL. Accepted formats are a v4 SQLite database, a gzip archive of that database, or a version.json file with a sibling romdb.db.gz. Once you have a catalog, additional imports are under **Saved catalogs**.
2. Review the catalog, select **Import catalog** and wait for validation and indexing. Use **Check for updates** for a versioned database or **Refresh catalog** for a direct address. The manifest check reads metadata only. Romgi checks the schema, compatibility, expected sizes and title count during installation. A manifest is not a digital signature. Choose a trusted source.
3. Choose **Browse** and combine system, region and source filters with a title search. Source status and counts come from the database publisher and can include unavailable files. They are not live probes. Only use direct links for content you have permission to access.
4. Use **Downloads** to pause, resume or cancel. Open **Library** to find completed files and their on-device paths.

## Saved copies

- For local files, open a .db or .db.gz in the Android Files app and select **Open with → Romgi**. Confirm or cancel the import. The file manager must grant access to a regular local file. For a cloud-only document, first save a local copy. Some file managers omit the file type or hide its name. In that case Romgi may be missing from the chooser.
- Reopen the same file from Files to refresh it. Changing its address or filename may create a separate entry. The app removes the temporary input after processing or cancellation.
- Select an inactive database in **Saved catalogs** to switch to it offline. Selecting **Remove saved copy** requires confirmation and leaves the original file alone. Switch to another catalog before removing the active one.
- Favorites are associated with their original installed catalog. Matching titles from a different catalog cannot supply download links for an old favorite. Removing and later re-adding a catalog gives it a new identity.

## What to expect

- The APK contains no games. Catalog import is manual. On refresh the previous catalog stays on disk until the new copy passes schema and SQLite checks. Indexes are built on the staging copy. Keep space for both copies and their indexes. The uncompressed import limit is 1 GiB.
- Network sources, artwork and downloads use HTTPS. Use public links without credentials. Catalog addresses and queue URLs are stored on device. Keep tokens out of these URLs.
- The queue runs up to two direct downloads at a time. A partial download can resume when the server supports ranges and supplies a strong ETag or Last-Modified date. Otherwise a retry starts at the beginning. Downloads interrupted by process termination requeue on launch. Paused downloads stay paused.
- Files live under `Roms/<platform>/<job-id>/` in the app’s files directory. Android may restrict other apps’ access and remove these files on uninstall. Use **Save to Downloads** on a completed file to keep a separate copy in Downloads/Romgi.
- Some titles have no usable links. This build skips account-protected sources, license files and torrents. It leaves archives intact. The original app’s account login, custom public download folders and Android foreground service are outside this build.

## Verification

Run `cargo test --lib backend::` on a desktop host. Tests create a small v4 SQLite fixture, gzip it, exercise FTS4 and fallback search, and check that a failed refresh preserves the previous database. Loopback tests use six synthetic bytes to exercise range handling. Additional checks cover path validation, queue recovery and a cancellation racing the last packet. The tests require no live catalogs or game downloads.

For a full offline import check, put version.json and romdb.db.gz in the same folder and run the test below. It imports the database into temporary storage, verifies the source filters, performs a search and reopens the saved copy. It requires a populated v4 catalog with entries under each source. It never requests game data.

```sh
ROMGI_TEST_MANIFEST=/path/to/version.json cargo test --locked --lib check_full_catalog_offline -- --ignored --nocapture
```

Before relying on a new source, verify a small authorized file on your device. Check its size, pause and restart the app mid-transfer, then confirm that the completed file appears once in **Library**.
