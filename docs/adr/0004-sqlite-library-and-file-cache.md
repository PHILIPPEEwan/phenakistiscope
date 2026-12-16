# ADR-0004: SQLite for the library, plain files for the image cache, the system keyring for passwords

- **Status:** Proposed. It becomes Accepted once the scanner stores a library and the app reloads it without network (Suivi 2).
- **Date:** 2026-11-19
- **Deciders:** Alexandre, Ewan

## Context

The media center keeps a library of what it found on its sources, enriched with metadata from public APIs. The project brief sets these requirements on how it is stored:

- **Offline use.** A local cache of the metadata and images keeps the library usable without internet, and when an external API doesn't answer (parts 02-C and 03-B).
- **Incremental scan.** After the first scan, only added, changed or removed files are processed (part 02-C).
- **Organisation.** Views by films, series (seasons, episodes) and albums; search; favorites; watched and unwatched (part 02-C).
- **Resuming playback** where the user stopped (part 02-D).
- **Manual correction.** The user can fix a wrong recognition, and the fix must survive the next scan (part 02-C).
- **Share passwords stored securely,** never in plain text (part 02-C).
- **Measured performance:** the time to scan 1,000 files (part 03-B).
- **A documented data model:** source, media, film, series, season, episode, artist, album, track, extension (part 03-C).

Several parts of the app read the library at the same time: the TV interface on the GTK main thread, the scanner on its own thread, and the control API server that answers the phone remote ([ADR-0005](0005-phone-remote-over-http-and-websocket.md)).

The app is written in Rust ([ADR-0002](0002-rust-and-gtk4-for-the-tv-app.md)) and ships as a Flatpak ([ADR-0007](0007-flatpak-as-the-linux-package.md)). Inside the Flatpak sandbox, the app's data and cache folders are redirected to `~/.var/app/<app id>/`.

The library code lives in `crates/media-library`, next to the file-name parser.

## Options considered

1. **SQLite through `rusqlite`**, with images stored as plain files in a cache folder
2. **An embedded key-value store** (`redb`), with our own indexes
3. **JSON files**, one per media item or one for the whole library
4. **SQLite through an ORM or an async driver** (`diesel`, `sqlx`)

## Decision

### The library: one SQLite database, through `rusqlite`

- The database file is `<data dir>/phenakistiscope/library.sqlite3`, where `<data dir>` is `$XDG_DATA_HOME`, `~/.local/share` by default.
- We use `rusqlite` with its `bundled` feature: SQLite is compiled into the app, so every machine and the Flatpak run the same version, with the same features.
- The database runs in **WAL mode**, so readers never wait for the scanner's writes, and the scanner never waits for readers.
- Each thread opens its own connection. The scanner writes in one transaction per batch of files.
- The schema is versioned with SQLite's `user_version`. Migrations are numbered SQL files embedded in the binary, applied in order at startup.
- Search uses SQLite's **FTS5** full-text index on titles, cast and album names.
- `crates/media-library` owns the schema and every query, behind a `Library` type. The rest of the app never writes SQL. The crate takes the database path as a parameter, so it doesn't depend on GTK, and tests run against an in-memory database.

What the database holds:

| Kind | Examples |
| --- | --- |
| Sources | Local folders and SMB shares, with a reference to their password in the keyring |
| Files | Path inside the source, size, modification time, and the media they belong to |
| Media | Films, series, seasons, episodes, artists, albums, tracks |
| Metadata | Titles, summaries, cast, genres, durations, provider IDs (TMDB, MusicBrainz), date of the last fetch |
| User state | Watched, favorites, resume positions, manual corrections |
| Extensions | Installed extensions, their granted permissions, and their stored data ([ADR-0006](0006-extensions-in-sandboxed-processes.md)) |
| Paired phones | Phone names and a hash of their token ([ADR-0005](0005-phone-remote-over-http-and-websocket.md)) |

The library is **data, not a cache**: it holds the user's state and corrections, which can't be rebuilt. That is why it lives in the data folder.

### Incremental scan

For each source, the scanner lists the files and compares each one's size and modification time with what the database holds:

- A new file is recognized and added.
- A file whose size or modification time changed is recognized again. A manual correction on it is kept.
- A missing file is marked as missing, but not deleted, so that a share that is temporarily unreachable doesn't wipe the user's state. It is removed once the source has been scanned successfully again without it.

### Images: plain files in the cache folder

- Posters, backdrops and album covers are stored in `<cache dir>/phenakistiscope/images/`, where `<cache dir>` is `$XDG_CACHE_HOME`, `~/.cache` by default.
- Each file is named after the SHA-256 hash of its source URL, in subfolders named after the first two characters of the hash: `images/3f/3fa9….jpg`.
- The database stores the image's URL. The file is found again from that URL, so the database never points to a file path.
- A missing image is downloaded again when the network is back. Until then, the interface shows a placeholder with the title.

### Metadata fetching

- Metadata is fetched once, when a media item is added, and stored in the database.
- It is refreshed only on request (the user asks for it, or corrects a recognition), or once it is older than 30 days and the network is available.
- If the API doesn't answer, the app keeps what it has and tries again later. Nothing in the interface waits for the network.
- TMDB's terms forbid keeping its data for more than 6 months. TMDB data that couldn't be refreshed for 6 months is deleted, images included, and the item falls back to what was read from its file. The user's own state stays. See [External APIs](../technical/external-apis.md).
- Albums are not refreshed after 30 days, only on request: MusicBrainz asks applications not to poll it for changes.

### Share passwords: the system keyring

- SMB passwords are stored in the system keyring through the **Secret Service API**, with the `oo7` crate. Outside the Flatpak it talks to GNOME Keyring or KWallet. Inside, it uses the Secret portal, which needs no extra Flatpak permission.
- The database only stores the source's ID. The password is looked up in the keyring when the scanner or the player connects to the share.

### Why

- **SQLite answers the queries we need** (by genre, unwatched, sorted by date added, full-text search) without us writing indexes by hand.
- **Transactions keep the library consistent** if the app is stopped in the middle of a scan.
- **WAL mode lets the interface, the scanner and the API server work at the same time.**
- **One file** is easy to back up, to delete for a fresh start, and to inspect with the `sqlite3` command during development.
- **In-memory databases make tests fast** and need no setup, which fits the single test command.
- **Images as files** keep the database small, and can be served directly to the phone remote.
- **The keyring** is the standard place for passwords on Linux, already encrypted and unlocked with the user's session.

## Consequences

### Positive

- Every view the brief asks for is a SQL query. Search uses FTS5.
- The library stays fully usable offline.
- The scan of 1,000 files can be measured in a test that fills a database from generated file names.
- The data model doc can be written straight from the schema.

### Negative

- **SQL queries are only checked at runtime.** A typo in a query is found by a test, not by the compiler, so every query needs a test.
- **We maintain migrations.** Every schema change is a new numbered migration. Changing an existing migration breaks the databases already created.
- **SQLite connections can't be shared between threads,** so each thread keeps its own.
- **The image cache grows** with the library. A cleanup of images no longer used by any media item is needed before the defense.
- **The bundled SQLite is compiled from C source,** which adds some build time. CI caches it.
- **The cache folder can be emptied** by the user or a cleaning tool. Images then come back only with the network.

### Neutral

- The data and cache folders follow the XDG specification. GLib's `user_data_dir()` and `user_cache_dir()` give the right folders, inside and outside the Flatpak. The app passes them to `crates/media-library`.

## Rejected options

### An embedded key-value store (`redb`)

`redb` is pure Rust, with transactions and good performance. We rejected it because it has no query language: every view (by genre, unwatched, search) would need an index that we build and keep in sync by hand.

### JSON files

Simple, with no dependency, and easy to read. We rejected them because they offer no transactions (a crash during a scan can leave a broken file), no concurrent access between threads, and every search or view would read the whole library.

### `diesel` or `sqlx`

Both add compile-time checks of queries. `sqlx` checks them against a live database at build time, which complicates CI and the offline Flatpak build, and it is async-only while we don't need async to read a local file. `diesel` brings its own heavy macro system to learn, on top of gtk-rs. `rusqlite` is the simplest way to use SQLite from Rust, and our tests cover the queries.
