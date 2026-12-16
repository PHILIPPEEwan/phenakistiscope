# Architecture

This page is the map of Phenakistiscope: its components, how data moves between them, and which thread or process each one runs in. The reasons behind each choice are in the [architecture decision records](../adr/).

The code has two parts so far:

- `app/`: the TV app. It opens a fullscreen GTK 4 window and plays one video through libmpv.
- `crates/media-library/`: the library. It scans local folders and SMB shares, recognizes films, episodes and music, fetches their metadata and images, and stores everything in SQLite. See [Media library](media-library.md).

Everything else on this page is **planned**, and marked as such.

## Components

```mermaid
flowchart LR
    subgraph phone["Phone browser"]
        remote["Remote page<br/>(planned)"]
    end

    subgraph tv["Phenakistiscope process"]
        subgraph main["GTK main thread"]
            ui["TV interface<br/>(planned)"]
            player["Player<br/>libmpv in a GtkGLArea"]
        end
        subgraph bg["Background threads (planned)"]
            api["Control API server<br/>HTTP + WebSocket"]
            scanner["Scanner and<br/>metadata fetcher"]
            host["Extension host"]
        end
        library[("Library<br/>SQLite + image cache")]
    end

    subgraph ext["One process per extension (planned)"]
        runner["Extension runner<br/>JavaScript engine"]
    end

    sources["Local folders<br/>SMB shares"]
    web["TMDB<br/>MusicBrainz"]
    keyring["System keyring"]

    remote <-->|"HTTP + WebSocket,<br/>paired token"| api
    api <-->|"commands and state,<br/>channels"| ui
    api -->|"read-only queries"| library
    ui --> player
    ui <--> library
    player -->|"reads media"| sources
    scanner -->|"lists files"| sources
    scanner -->|"fetches metadata"| web
    scanner -->|"writes"| library
    scanner -->|"share passwords"| keyring
    ui <-->|"channels"| host
    host <-->|"JSON-RPC over<br/>stdin and stdout"| runner
    host -->|"fetch on the extension's behalf,<br/>if permitted"| web
```

| Component | Code | Status | Responsibility | Decision |
| --- | --- | --- | --- | --- |
| TV interface | `app/` | Planned: Suivi 2 and 3 | Home screen, library views, settings. Navigation with arrows, Enter and Back, with a visible focus. Applies the theme. | [ADR-0002](../adr/0002-rust-and-gtk4-for-the-tv-app.md) |
| Player | `app/src/player.rs`, `app/src/video_view.rs`, `app/src/tracks.rs`, `app/src/track_menu.rs` | **Exists** | Plays video and music through libmpv, with a choice of audio and subtitle tracks. Our GTK widgets draw on top of the video. See [Playback](playback.md). | [ADR-0003](../adr/0003-libmpv-render-api-in-a-gtk-gl-area.md) |
| File-name recognition | `crates/media-library/src/filename.rs` | **Exists** | Finds the title, year, season and episode in a file name. | |
| Library | `crates/media-library/` | **Exists** | Stores sources, media, metadata and the user's state (watched, favorites, resume positions) in SQLite. Caches images as files. Mounts SMB shares. See [Data model](data-model.md). | [ADR-0004](../adr/0004-sqlite-library-and-file-cache.md), [ADR-0008](../adr/0008-smb-shares-through-gvfs.md) |
| Scanner and metadata fetcher | `crates/media-library/` | **Exists** | Lists the files in each source, keeps only what changed, recognizes each file, and fetches its metadata and images. See [Media library](media-library.md). | [ADR-0004](../adr/0004-sqlite-library-and-file-cache.md) |
| Control API server | `crates/control-api/` | Planned: Suivi 3 | Serves the remote page, the HTTP API and the WebSocket events. Pairs phones and checks their token on every request. | [ADR-0005](../adr/0005-phone-remote-over-http-and-websocket.md) |
| Remote page | `remote/` | Planned: Suivi 3 | The page the phone opens: directional pad, playback controls, library browsing, what's playing. | [ADR-0005](../adr/0005-phone-remote-over-http-and-websocket.md) |
| Extension host | `crates/extension-host/` | Planned: Suivi 3 | Installs, starts, stops and uninstalls extensions. Answers their requests, after checking their permissions. | [ADR-0006](../adr/0006-extensions-in-sandboxed-processes.md) |
| Extension runner | `crates/extension-runner/` | Planned: Suivi 3 | Runs one extension's JavaScript, with no access to files or the network of its own. | [ADR-0006](../adr/0006-extensions-in-sandboxed-processes.md) |
| Bundled extensions | `extensions/` | Planned: Suivi 4 | A media source extension and a home screen widget. | [ADR-0006](../adr/0006-extensions-in-sandboxed-processes.md) |

## Threads and processes

GTK only runs on one thread, the main thread. Anything slow (network, disk, scanning) runs elsewhere and sends its results to the main thread through channels. The playback spike already works this way: mpv signals new events through an `async_channel`, and a future on the main thread drains them (`app/src/player.rs`).

| Where | What runs there |
| --- | --- |
| GTK main thread | The TV interface, the player, and anything that touches a widget |
| mpv's own threads | Decoding, audio output, demuxing. Started and managed by libmpv. |
| Background runtime (planned) | A Tokio runtime with a few threads: the control API server, and the extension host's communication with extension processes |
| Scanner thread | Walks a source and writes to the library, so that a long scan never freezes the interface (`spawn_scan`) |
| Metadata thread | Fetches metadata and images from the network after a scan, with blocking requests, so that the interface never waits for the network (`spawn_fetch_metadata`) |
| One process per extension (planned) | The extension runner. If it crashes or hangs, only that process is stopped. |

## Data flows

### Scanning a source

1. The user adds a folder or an SMB share in the settings. A share's password goes to the system keyring, never to the database.
2. The scanner lists the files in the source and compares each file's size and modification time with the library. Only new, changed and removed files are processed.
3. Each new or changed file goes through recognition: title, year, season and episode from the file name, or artist, album and track from the audio tags.
4. The metadata fetcher asks TMDB (films, series) or MusicBrainz (music) for the matching entry, and stores its details in the library and its images in the cache.
5. The scanner tells the main thread what changed, and the interface updates.

If a source is unreachable, the scan of that source stops, the library keeps what it already knew, and the interface says so.

### Browsing and playing on the TV

1. The interface reads the library: lists of films, series and albums, details, images from the cache. No network is needed.
2. The user picks a media item. The interface asks the player to load the file, from the local disk or the network share.
3. The player sends playback events (position, pause, end of file) back to the main thread. The interface updates its overlay, and saves the resume position in the library.

### Controlling from the phone (planned, Suivi 3)

1. The TV shows a QR code with the remote's address. The phone opens the page.
2. The first time, the phone asks to pair. The TV shows a code, the user types it on the phone, and the phone receives a token. Every later request carries that token.
3. A key press or a playback command goes from the phone to the API server over HTTP, then to the main thread through a channel. The main thread applies it and replies.
4. Changes on the TV (what's playing, its progress, the volume) go from the main thread to the API server, which pushes them to every connected phone over its WebSocket.
5. Browsing the library from the phone reads the library directly from the API server's thread, without going through the main thread.

### Running an extension (planned, Suivi 3)

1. The user installs an extension from a file. The TV shows the permissions it asks for, and the user accepts or refuses.
2. The extension host starts one extension runner process per enabled extension, and sends it the extension's code.
3. The extension calls the API (add media to a source, update a home screen widget, fetch a web page). Each call is a JSON-RPC message to the host, which checks it against the granted permissions before doing anything.
4. If the extension crashes, stops answering, or uses too much memory, the host kills its process and the TV tells the user.

### Without internet

The library, the images and the user's state are all local. Without internet, or when TMDB or MusicBrainz don't answer, everything already in the library stays available. Metadata for new files is fetched later.

## Decisions still to make

These questions will get their own ADRs before the matching work starts:

- **Reading SMB shares and playing from them:** through FFmpeg's SMB support in mpv, or through our own SMB client feeding mpv. To decide in Suivi 2.
- **The theme format:** the brief requires a documented format, independent of the interface code, which we translate to GTK CSS at runtime ([ADR-0002](../adr/0002-rust-and-gtk4-for-the-tv-app.md)). To decide in Suivi 3.
