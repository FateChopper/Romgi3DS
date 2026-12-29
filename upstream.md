# Using Romgi catalogs

This Rust client reads the [Romgi v4 catalog format](https://github.com/caprado/romgi/blob/main/db/CATALOG.md). The [original app](https://github.com/caprado/romgi) is by Christian Prado. See [LICENSE](LICENSE). The upstream project does not support third-party clients. Its schema and hosted files can change.

## First use

1. Open **Catalog**. Check **Edit address** and choose a trusted HTTPS source or a local file the app can read. Use a SQLite database or its gzip archive. The address must point to the database itself.
2. Select **Import catalog**. Wait for validation and indexing, then open **Browse**. To update the local copy, select **Refresh catalog**.
3. Filter by system or region, search by title and open a game. Select a direct download only for content you have permission to use.
4. Use **Downloads** to pause, resume or cancel. Open **Library** to find completed files and their on-device paths.

## What to expect

- The APK contains no games. Catalog import is manual. On refresh the previous catalog stays on disk until the new copy passes schema and SQLite checks. Indexes are built on the staging copy. Keep space for both copies and their indexes. The uncompressed import limit is 1 GiB.
- Network sources, artwork and downloads use HTTPS. Use public links without credentials. Catalog addresses and queue URLs are stored on device. Keep tokens out of these URLs.
- The queue runs up to two direct downloads at a time. A partial download can resume when the server supports ranges and supplies a strong ETag or Last-Modified date. Otherwise a retry starts at the beginning. Downloads interrupted by process termination requeue on launch. Paused downloads stay paused.
- Files live under `Roms/<platform>/<job-id>/` in the app’s files directory. Android may restrict other apps’ access and remove these files on uninstall. Use **Save to Downloads** on a completed file to keep a separate copy in Downloads/Romgi.
- Some titles have no usable links. This build skips account-protected sources, license files and torrents. It leaves archives intact. The original app’s account login, custom public download folders and Android foreground service are outside this build.

## Verification

Run `cargo test --lib backend::` on a desktop host. Tests create a small v4 SQLite fixture, gzip it, exercise FTS4 and fallback search, and check that a failed refresh preserves the previous database. Loopback tests use six synthetic bytes to exercise range handling. Additional checks cover path validation, queue recovery and a cancellation racing the last packet. The tests require no live catalogs or game downloads.

Before relying on a new source, verify a small authorized file on your device. Check its size, pause and restart the app mid-transfer, then confirm that the completed file appears once in **Library**.
