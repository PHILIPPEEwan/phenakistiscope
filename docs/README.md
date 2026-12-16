# Phenakistiscope documentation

The documentation has three parts, one for each kind of reader.

| Part | For | Where |
| --- | --- | --- |
| [User guide](user/) | People who use the media center and the phone remote | `docs/user/` |
| [Extension developer guide](extensions/) | Developers who write their own extension | `docs/extensions/` |
| [Technical documentation](#technical-documentation) | Developers who work on Phenakistiscope itself | `docs/technical/` and `docs/adr/` |

Everything is written in English, in Markdown, and lives next to the code: a pull request that changes how something works updates its documentation too. The same pages can be read in the [GitHub wiki](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/wiki), a copy rebuilt from this folder on every merge to `main` ([how](technical/ci-cd.md#wiki)). Never edit the wiki directly: your changes would be overwritten.

To install, build and run Phenakistiscope, start with the [README](../README.md). To contribute, read [CONTRIBUTING.md](../CONTRIBUTING.md).

## Technical documentation

| Page | What it covers |
| --- | --- |
| [Architecture](technical/architecture.md) | The components, how data moves between them, and the threads and processes they run in |
| [Data model](technical/data-model.md) | Every table of the library and its fields: sources, files, films, series, seasons, episodes, cast, artists, albums, tracks, playback state and corrections |
| [Media library](technical/media-library.md) | Sources and SMB shares, the scan algorithm, the recognition rules, and the metadata and image cache strategy |
| [CI/CD pipeline](technical/ci-cd.md) | What runs on every pull request and every merge, and how to reproduce it locally |
| [Performance](technical/performance.md) | The time to scan a 1,000-file library, and how to measure it again |
| [Playback](technical/playback.md) | The playback engine, supported formats, audio tracks and subtitles, and resuming |
| [External APIs](technical/external-apis.md) | TMDB, MusicBrainz and the Cover Art Archive: getting a token, their terms of use, and the attribution they require |

Pages still to write, as the matching parts are built:

| Page | What it will cover | Due |
| --- | --- | --- |
| Control API | Every command and event of the API, and pairing, with examples | Suivi 3 |
| Phone remote | How the page is built, how it connects to the media center, and browser support | Suivi 3 |
| Extensions and theme | The extension system, isolation, permissions, and the theme format | Suivi 3 |
| Operations | Packaging, installation, updates, and the results of the accessibility audit and the performance measurements | Suivi 4 |

## Architecture decisions

Each decision has its own architecture decision record (ADR) in [`adr/`](adr/). [ADR-0001](adr/0001-record-architecture-decisions.md) explains the format.

| ADR | Decision | Status |
| --- | --- | --- |
| [ADR-0001](adr/0001-record-architecture-decisions.md) | Record architecture decisions as Markdown files in the repository | Accepted |
| [ADR-0002](adr/0002-rust-and-gtk4-for-the-tv-app.md) | Rust and GTK 4 for the TV app | Accepted |
| [ADR-0003](adr/0003-libmpv-render-api-in-a-gtk-gl-area.md) | libmpv, drawn into a `GtkGLArea` through its render API | Accepted |
| [ADR-0004](adr/0004-sqlite-library-and-file-cache.md) | SQLite for the library, plain files for the image cache, the system keyring for passwords | Proposed |
| [ADR-0005](adr/0005-phone-remote-over-http-and-websocket.md) | The phone remote: an HTTP and WebSocket API, opened to phones paired with a code | Proposed |
| [ADR-0006](adr/0006-extensions-in-sandboxed-processes.md) | Extensions run as JavaScript, each in its own restricted process | Proposed |
| [ADR-0007](adr/0007-flatpak-as-the-linux-package.md) | Flatpak as the Linux package | Accepted |
| [ADR-0008](adr/0008-smb-shares-through-gvfs.md) | SMB shares, mounted through GVfs | Proposed |
