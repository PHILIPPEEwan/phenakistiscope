# Data model

The library is one SQLite database, `library.sqlite3` in the app's data folder ([ADR-0004](../adr/0004-sqlite-library-and-file-cache.md)). This page describes its tables and every field. The schema itself is in [`crates/media-library/migrations/`](../../crates/media-library/migrations/), and only `crates/media-library` reads or writes it.

## Entities

```mermaid
erDiagram
    source ||--o{ file : "holds"
    file ||--o| movie : "is"
    file ||--o| episode : "is"
    file ||--o| track : "is"
    file ||--o| playback_state : "has"
    file ||--o| correction : "has"
    series ||--|{ season : "has"
    season ||--|{ episode : "has"
    movie ||--o{ cast_member : "has"
    series ||--o{ cast_member : "has"
    artist ||--|{ album : "has"
    album ||--|{ track : "has"

    source {
        integer id
        text kind "local or smb"
        text location "folder path or smb:// address"
        text username "SMB only"
    }
    file {
        integer id
        text path "inside the source"
        integer size
        integer modified_ns
        integer missing_since
    }
    movie {
        text title "from the file name"
        integer year
        integer tmdb_id
        text tmdb_title "from TMDB"
    }
    series {
        text name "from the file names"
        text match_key
        integer tmdb_id
    }
    season {
        integer number
    }
    episode {
        integer number
        text tmdb_title
    }
    artist {
        text name
        text musicbrainz_id
    }
    album {
        text title
        text cover_url
        text musicbrainz_id
    }
    track {
        integer number
        text title
    }
```

- A **file** is a media file found on a **source**. Each file is exactly one film, one episode or one track.
- **Series**, **seasons**, **artists** and **albums** group files. They are created by the scan, and deleted as soon as nothing is left in them.
- **Playback state** and **corrections** are the user's own data. They belong to a file, and stay as long as the file does.
- Extensions and paired phones get their own tables when those features are built, in new migrations.

## Conventions

- Every `*_at` field is a Unix time in seconds, in UTC.
- Fields read from a file, its name or its tags have plain names: `title`, `year`. Fields fetched from TMDB or MusicBrainz say so, as in `tmdb_title`, or are listed as metadata below. Deleting fetched metadata never loses what was read from the file.
- What the interface shows is the fetched value when there is one, or else the one read from the file: a film's title is `tmdb_title`, or else `title`.
- `genres` fields hold a JSON array of strings, such as `["Animation", "Fantasy"]`.
- Image fields hold an address (`https://…`). The image itself is in the [image cache](media-library.md#image-cache), found again from its address.
- IDs are integers, wrapped in a distinct Rust type for each table (`SourceId`, `MovieId`…), so one can't be passed for another.

## Fields

### `source`

A local folder or an SMB share that media files are read from.

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | integer | |
| `kind` | text | `local` or `smb` |
| `name` | text | The name shown to the user: the folder's name |
| `location` | text | An absolute folder path, or an `smb://host/share/folder` address. Unique |
| `username` | text | The user name of an SMB share. Its password is in the system keyring, never here |
| `added_at` | integer | When the user added the source |
| `scanned_at` | integer | When it was last scanned |
| `scan_status` | text | How the last scan ended: `complete`, `incomplete` (some folders couldn't be read) or `unreachable` |
| `scan_error` | text | Why the last scan was incomplete or failed, in words for the user |

### `file`

A media file found on a source.

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | integer | |
| `source_id` | integer | The source it was found on. Deleting the source deletes its files |
| `path` | text | Its path inside the source, with `/` separators. Unique within the source |
| `kind` | text | `video` or `audio`, from its extension |
| `size` | integer | Its size, in bytes |
| `modified_ns` | integer | Its modification time, in nanoseconds since the Unix epoch |
| `added_at` | integer | When a scan first found it |
| `missing_since` | integer | Set when a complete scan didn't find it. The file is deleted if the next complete scan doesn't find it either |

### `movie`

A film: one video file.

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | integer | |
| `file_id` | integer | Its file. Unique |
| `title` | text | The title read from the file name, or from the user's correction |
| `year` | integer | The year read from the file name, if any |
| `favorite` | integer | 1 if the user marked it as a favorite |
| `tmdb_id` | integer | Its ID on TMDB, once matched. Kept when the rest of the metadata expires |
| `tmdb_title` | text | Metadata: its title on TMDB |
| `original_title` | text | Metadata |
| `overview` | text | Metadata: the summary |
| `genres` | text | Metadata: a JSON array |
| `runtime_minutes` | integer | Metadata |
| `release_date` | text | Metadata: `YYYY-MM-DD` |
| `rating` | real | Metadata: the average rating on TMDB, out of 10 |
| `poster_url` | text | Metadata: the poster, 500 pixels wide |
| `backdrop_url` | text | Metadata: the backdrop, 1280 pixels wide |
| `fetched_at` | integer | When the metadata was fetched, or when TMDB was last asked and didn't know the film. Empty: not asked yet |

### `series`, `season` and `episode`

A series groups the episodes whose file names give the same series name.

| Table | Field | Type | Meaning |
| --- | --- | --- | --- |
| `series` | `id` | integer | |
| | `name` | text | The series name read from the file names |
| | `match_key` | text | The name in lower-case letters and digits only, so that `Pioneer.One` and `pioneer one` are one series. Unique |
| | `favorite` | integer | |
| | `tmdb_id` | integer | Its ID on TMDB |
| | `tmdb_name`, `overview`, `genres`, `first_aired`, `rating`, `poster_url`, `backdrop_url` | | Metadata, as for a film |
| | `fetched_at` | integer | As for a film |
| `season` | `id` | integer | |
| | `series_id` | integer | Its series |
| | `number` | integer | Unique within the series |
| | `tmdb_name`, `overview`, `poster_url` | text | Metadata |
| | `fetched_at` | integer | Emptied when an episode is added to the season, so its title gets fetched |
| `episode` | `id` | integer | |
| | `season_id` | integer | Its season |
| | `file_id` | integer | Its file. Unique |
| | `number` | integer | Its number in the season |
| | `favorite` | integer | |
| | `tmdb_title`, `overview`, `runtime_minutes`, `aired`, `still_url` | | Metadata. `still_url` is an image of the episode, 300 pixels wide |

### `cast_member`

The first 10 people in the cast of a film or a series, from TMDB.

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | integer | |
| `movie_id` or `series_id` | integer | The film or the series: exactly one of them is set |
| `position` | integer | Billing order, from 0 |
| `name` | text | |
| `character` | text | The part they play |
| `profile_url` | text | Their photo, 185 pixels wide |

### `artist`, `album` and `track`

| Table | Field | Type | Meaning |
| --- | --- | --- | --- |
| `artist` | `id` | integer | |
| | `name` | text | The album artist from the tags, or the artist, or the folder name |
| | `match_key` | text | As for a series. Unique |
| | `musicbrainz_id` | text | Its ID on MusicBrainz |
| `album` | `id` | integer | |
| | `artist_id` | integer | The album's artist |
| | `title` | text | From the tags, or the folder name |
| | `match_key` | text | Unique for the artist |
| | `year` | integer | From the tags, or else from MusicBrainz |
| | `favorite` | integer | |
| | `musicbrainz_id` | text | The MusicBrainz release it was matched with |
| | `cover_url` | text | Its cover from the Cover Art Archive, 500 pixels wide |
| | `fetched_at` | integer | When MusicBrainz was asked. Albums aren't asked again unless the user asks |
| `track` | `id` | integer | |
| | `album_id` | integer | Its album |
| | `file_id` | integer | Its file. Unique |
| | `disc_number`, `number` | integer | From the tags, or the number at the start of the file name |
| | `title` | text | From the tags, or the file name |
| | `artist_name` | text | The track's own artist, when it differs from the album's, as on a compilation |
| | `duration_seconds` | real | From the file |

### `playback_state`

Where the user stopped in a file. One row per file played.

| Field | Type | Meaning |
| --- | --- | --- |
| `file_id` | integer | The file |
| `position_seconds` | real | Where to resume |
| `duration_seconds` | real | The file's duration, to show the progress |
| `watched` | integer | 1 once watched to the end |
| `play_count` | integer | |
| `last_played_at` | integer | For the "continue watching" row of the home screen |

### `correction`

What the user said a file is, when recognition got it wrong. It wins over the file name on every later scan.

| Field | Type | Meaning |
| --- | --- | --- |
| `file_id` | integer | The file |
| `kind` | text | `movie` or `episode` |
| `title` | text | The film's title, or the series' name |
| `year` | integer | |
| `season`, `episode` | integer | Set for an episode, and only then |
| `tmdb_id` | integer | The TMDB result the user picked, if any |
| `corrected_at` | integer | |

## Changing the schema

Each change is a new numbered file in `crates/media-library/migrations/`, added to the `MIGRATIONS` list in `src/library.rs`. Opening a library applies the migrations it lacks, in order, and records how many it has in SQLite's `user_version`. Never change a migration once it is merged: libraries already created with it would no longer match. A library created by a newer version of the app is refused rather than damaged.
