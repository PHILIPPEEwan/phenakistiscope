# Media library

How the library is built: sources, the scan, recognition, metadata and the image cache. The tables are described in the [data model](data-model.md). The decisions behind it are in [ADR-0004](../adr/0004-sqlite-library-and-file-cache.md) (storage) and [ADR-0008](../adr/0008-smb-shares-through-gvfs.md) (SMB shares).

All of it is in `crates/media-library`, which doesn't depend on GTK:

| File | Role |
| --- | --- |
| `src/library.rs` | `Library`: opens the database and applies its migrations |
| `src/sources.rs` | Adding, listing and removing sources |
| `src/shares.rs` | SMB addresses, mounting shares, their passwords in the keyring |
| `src/scan.rs` | The scan, and storing what each file is |
| `src/filename.rs` | Recognizing films and episodes from file names |
| `src/music.rs` | Recognizing music from tags and folders |
| `src/metadata.rs` | Fetching metadata, refreshing it, letting it expire |
| `src/tmdb.rs`, `src/musicbrainz.rs` | The clients of TMDB and MusicBrainz |
| `src/http.rs` | HTTP, behind a trait the tests replace |
| `src/images.rs` | The image cache |
| `src/media.rs` | Reading the library: films, series, albums, as the interface shows them |

## Using it from the app

```rust
let mut library = Library::open(&data_dir.join("phenakistiscope/library.sqlite3"))?;
library.use_shares(Shares::system());

// When the user adds a folder or a share, from the settings screen:
let films = library.add_local_source(Path::new("/home/me/Videos"))?;
let nas = library.add_smb_source("smb://nas/media", "me", "password")?;

// On its own thread, with its own connection:
spawn_scan(database.clone(), films.id, Some(Shares::system()), |progress| { /* to the UI */ });
spawn_fetch_metadata(database.clone(), sources, |progress| { /* to the UI */ });

// On the main thread:
for movie in library.movies()? { /* title, year, poster, missing… */ }
let path = library.file_path(movie.file)?; // what mpv opens
```

Every refusal of a source the user typed is an error tied to the form's field (`InvalidSource`, `InvalidShare`), with a message that says what to do: the settings screen shows it next to the field.

Each thread opens its own `Library` on the same file. The database is in WAL mode: the interface reads while the scanner writes.

## Sources

- **A local folder** is stored with its canonical path, so the same folder can't be added twice through another path. A folder inside another source, or containing one, is refused, so no file is counted twice.
- **An SMB share** is mounted through GVfs, then read through its local FUSE folder, like a local folder ([ADR-0008](../adr/0008-smb-shares-through-gvfs.md)). Before mounting, the library checks that the server accepts connections on port 445, which tells an absent server from a refused password in any language, within 5 seconds. Its password is saved in the system keyring, never in the database, and forgotten when the source is removed.
- **Removing a source** removes its files, their media, the user's state on them, and the series, seasons, albums and artists left empty. The interface asks first, and shows how many files will go (`source_file_count`).

## The scan

A scan makes the library match what is on a source. The first scan processes every file. Later ones only process what was added, changed or removed.

1. **Reach the source.** A local folder must be readable. An SMB share is mounted. If the source can't be reached, the scan stops there: nothing in the library changes, and the source records why (`scan_status` is `unreachable`).
2. **List the media files**, in name order, so that two scans always give the same result. Videos and audio files are recognized by their extension. Skipped: hidden files and folders (`.trash`), release samples (`Sample/` folders and `*sample.mkv` files), and other files such as subtitles, which mpv finds next to their video. Links are followed. A folder that can't be read, or a link back to a parent folder, makes the scan **incomplete**.
3. **Compare each file** with the library, by path, size and modification time:
   - a new file is recognized and added;
   - a file whose size or modification time changed is recognized again;
   - an unchanged file is left alone, and is no longer missing if it was.
4. **Handle the files not found**, only if the scan was complete: a file not found is marked missing, but stays in the library with its state. If the next complete scan doesn't find it either, it is deleted. A disk or a share that is briefly gone never wipes the user's watched status or resume positions.
5. **Delete what is left empty**: series, seasons, albums and artists without any file.

Files are written in batches of 200, one transaction each, and the scan reports its progress after each batch. `spawn_scan` runs it on its own thread. A scan of 1,000 files takes about 26 ms, and 2 ms when nothing changed ([performance](performance.md)).

When a file is recognized again:

- a manual correction always wins over the file name;
- if it is still the same film, its metadata stays;
- if it is now another film, its metadata and cast are deleted, to be fetched again for the right one;
- an episode moved to another season or series takes its new place, and the old one is deleted if it is left empty.

## Recognition

### Films and episodes, from the file name

The file name is cleaned first: the extension, `.` and `_` become spaces, bracketed parts are dropped, except a year in brackets.

An **episode** is recognized from its numbering, and the series name is what comes before it:

| Numbering | Example |
| --- | --- |
| `S01E02`, `s1e2`, `S01 E02`, `S01.E02` | `Pioneer.One.S01E02.720p.mkv` |
| `1x02` | `pioneer one 1x02.mp4` |
| `Season 1 Episode 2` | `Pioneer One Season 1 Episode 2.mkv` |
| `- 102 -`, between dashes | `Pioneer One - 102 - The Man From Mars.mp4` |

Anything else is a **film**:

- **The year** is the last year in the name, from 1900 up to next year. A year at the very start is part of the title (`2001 A Space Odyssey`). A year in the future is not a year: it is part of the title (`Blade Runner 2049`) or a resolution (`Sintel.2010.2048.stereo`).
- **The title** is what comes before the year, cut at the first release tag (`1080p`, `x264`, `BluRay`, `WEB-DL`…), without a resolution left at its end (`elephantsdream-480`).
- A file whose name gives no title at all (`S01E01.mkv`) is listed as a film named after the file, so the user can find it and correct it.

### Several readings

Some names can be read in more than one way. `candidates()` returns every reading, the most likely first, and the manual correction offers them to the user. The scan uses the first one.

| Name | Readings |
| --- | --- |
| `Pioneer One - 103 - Alone in the Night.mp4` | Episode 3 of season 1 of *Pioneer One*, or a film with that whole title |
| `02_gran_dillama_1080p.mp4` | A film called *gran dillama*, or *02 gran dillama*: a zero-padded number is often a position in a collection. Without a leading zero, the number stays part of the title (*12 Monkeys*) |

The tests in `crates/media-library/tests/` cover these rules, with a set of hard cases, and every video file name of the demo library.

### Music, from tags and folders

- The tags are read with `lofty`, which guesses the format from the content, not only the extension: MP3, FLAC, Ogg, Opus, M4A, WAV and others.
- Read: the artist, the album artist, the album, the title, the track and disc numbers, the year, and the duration.
- **A missing tag** falls back to the folders, laid out as `<artist>/<album>/<track>`, and to the track number at the start of the file name (`01 Title`, `07. Title`, `1-Title`, `Artist - 01 - Title`). With no folder, the artist and album are `Unknown artist` and `Unknown album`.
- **Albums are grouped under their album artist** when the tags give one: a compilation stays one album, and each track keeps its own artist.

## Metadata

`fetch_metadata` fetches what the library is missing, from each source the app gives it, and `spawn_fetch_metadata` runs it on its own thread. Nothing in the interface waits for it.

| | Films and series | Albums |
| --- | --- | --- |
| From | TMDB, with the user's token | MusicBrainz, and covers from the Cover Art Archive |
| Matched by | Title, preferring a result from the year in the file name, or a year off. Searched again without the year if nothing matches | Album title and artist. The best official release scoring at least 90 out of 100 |
| Stored | Title, original title, summary, genres, runtime, release date, rating, poster, backdrop, and the first 10 cast members. Each season's name, summary and poster, and each episode's title, summary, runtime, air date and image | Its MusicBrainz IDs, its year if the tags have none, and its cover |
| Fetched again | After 30 days, when the network is available. A season, when an episode is added to it | Only when the user asks, since MusicBrainz asks applications not to poll it |
| Not found | Asked again after 30 days, or when the user corrects it | Not asked again |
| Kept at most | 6 months without a refresh, as TMDB's terms require. Then it is deleted, and the item shows what was read from its file | No limit: MusicBrainz data is in the public domain |

- A correction's TMDB ID is used as it is, without searching.
- When a source doesn't answer, refuses the token or asks to slow down, fetching from it stops, and the others go on. The report gives a message for the user for each source that stopped. The next run tries again.
- MusicBrainz allows one request per second: requests are 1.1 seconds apart, and a request refused with HTTP 503 is tried twice more, waiting twice as long each time.
- `refetch` asks for an item again at the next run, as when the user asks for it.
- Without a TMDB token, films and series keep the titles read from their files.

The terms of each API, the User-Agent the app sends and the attribution it shows are in [External APIs](external-apis.md).

## Image cache

- Every image the library uses (posters, backdrops, covers, episode images, cast photos) is downloaded once, at the end of a metadata run, into the cache folder: `<cache dir>/phenakistiscope/images/`.
- Each file is named after the SHA-256 hash of its address, in a subfolder named after the hash's first two characters: `images/3f/3fa9….jpg`. The database only stores the address.
- An image is written to a temporary file, then renamed, so a crash never leaves half an image.
- An image the server doesn't have is remembered for 30 days with a small marker file, so it isn't asked for again. `ImageCache::cached` then returns nothing, and the interface shows a placeholder with the title.
- After each run, the images no item uses any more are deleted, including those of TMDB data that expired.

## Offline

Everything is local: the library, the user's state and the images. Without a network, or when an API doesn't answer:

- every view, and every image already downloaded, still shows;
- a new file appears with the title read from its name, and gets its metadata once the network is back;
- an unreachable share keeps its media in the library, and the source says why.

A test (`tests/offline.rs`) checks that the library keeps working with every API failing.

## Trying it

Before the TV interface shows the library, a command-line tool does:

```sh
cargo run -p media-library --example library -- add ~/Videos
cargo run -p media-library --example library -- add-share smb://localhost/media demo demo-password
cargo run -p media-library --example library -- scan
cargo run -p media-library --example library -- fetch
cargo run -p media-library --example library -- list
```

It stores the library in `target/library/library.sqlite3`, or in the file named by `LIBRARY`, and its images in an `images` folder next to it. `fetch` reads the TMDB token from `TMDB_API_TOKEN`, or else from the `.env` file.

## Testing

`make test` runs every test, without network and without a token:

- the database tests run on an in-memory library, or on a temporary file;
- the scan tests build folders of empty files in a temporary folder;
- the music tests copy small tagged audio files from `tests/fixtures/audio/`;
- the TMDB and MusicBrainz tests answer from real responses recorded in `tests/fixtures/`, through a fake `Http`;
- the share tests use a fake server and a fake keyring, through the `ShareMounter` and `PasswordStore` traits.
