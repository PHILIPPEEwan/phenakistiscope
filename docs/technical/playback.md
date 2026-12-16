# Playback

How the TV app plays media: the engine, the formats it reads, audio tracks and subtitles, how the on-screen menu talks to the player, resuming, and the next episode.

## Engine

Playback goes through **libmpv**, drawn into a `GtkGLArea` with mpv's OpenGL render API. [ADR-0003](../adr/0003-libmpv-render-api-in-a-gtk-gl-area.md) explains the choice.

| File | Role |
| --- | --- |
| `app/src/player.rs` | `Player`, the only code that talks to libmpv: commands (load, pause, seek, choose a track, adjust subtitles) and the `PlaybackStatus` the interface shows |
| `app/src/video_view.rs` | Draws mpv's frames into the `GtkGLArea` |
| `app/src/tracks.rs` | The audio and subtitle tracks, and how each one is named on screen. Plain Rust, with no mpv or GTK, so it is unit-tested |
| `app/src/track_menu.rs` | The "Audio and subtitles" menu drawn over the video |
| `app/src/screens/player.rs` | The player screen: starts and stops playback, maps the remote's keys to player commands, and connects the menu to the player. See [TV interface](tv-interface.md) for the screens around it |

mpv never sees the keyboard and never draws its own interface (`osc=no`, `input-default-bindings=no`). Every key goes through GTK, so the remote behaves the same over the video as everywhere else.

### Events

mpv runs its own threads. When it has events waiting, it wakes a future on the GTK main thread through an `async_channel`. That future drains every pending event at once (`Player::process_events`), then updates the status label and the menu.

The player observes these properties:

| Property | Used for |
| --- | --- |
| `media-title`, `time-pos`, `duration`, `pause` | The status label |
| `sub-scale`, `sub-delay` | The size and delay sliders |
| `track-list/count`, `current-tracks/audio/id`, `current-tracks/sub/id` | Knowing when to read the track list again |

The `libmpv2` crate can't decode mpv's `track-list` node, so the list is read field by field (`track-list/N/type`, `…/lang`, `…/title`). That costs about ten property reads a track. The list is read only when one of the three track properties above changes, or when a file finishes loading, and at most once for each batch of events.

## Formats

mpv decodes through FFmpeg, so the app reads any container and codec FFmpeg supports. The ones the project requires:

| Container | Video | Audio | Subtitles inside the file | Tested with |
| --- | --- | --- | --- | --- |
| MKV | H.264, H.265, VP9, AV1 | AAC, AC-3, E-AC-3, DTS, Opus, FLAC | SRT, ASS, PGS | 3 audio tracks, 3 subtitle tracks, forced and hearing-impaired flags |
| MP4 | H.264, H.265, AV1 | AAC, AC-3 | `mov_text` | 2 audio tracks, 1 subtitle track |
| WebM | VP8, VP9, AV1 | Opus, Vorbis | WebVTT | 1 audio track, 1 subtitle track |

In the Flatpak, FFmpeg comes from the GNOME runtime and its `codecs-extra` extension ([CI/CD](ci-cd.md#what-the-manifest-builds)).

## Audio tracks and subtitles

### Choosing a track

While a video plays, **Up** or **Down** opens the "Audio and subtitles" menu on the right of the screen:

| Key | In the menu |
| --- | --- |
| Up, Down | Move between rows |
| Enter, Space | Choose the focused track |
| Left, Right | Change the focused slider |
| Escape, Backspace | Close the menu; without the menu, stop and go back to the screen before |

Moving the focus never changes the track: only Enter does. GTK's radio buttons select the next button as the focus moves, which suits a mouse but not a remote, so each row is a check button with the accessibility role of a radio button, and the menu keeps one row checked in each section.

The menu stays open until it is closed. It has no timeout, so nobody has to read and choose against the clock.

### Track names

mpv gives each track a language code, a title, a codec and a few flags. `Track::label` turns them into a name a person can read from the sofa:

| What mpv reports | Shown as |
| --- | --- |
| `lang=fre`, AC-3, 6 channels | French · 5.1 · AC-3 |
| `lang=eng`, Opus, 1 channel, visual-impaired flag | English · Mono · Audio description · Opus |
| `lang=eng`, hearing-impaired flag | English · Hard of hearing |
| `lang=fre`, forced flag | French · Forced |
| External file `Film.it.srt` | Italian · External file |
| No language, no title | Track 3 |

- Language codes (ISO 639-1 and 639-2, `en`, `eng` or `fre`) become English names, and a region is kept: `pt-BR` gives "Portuguese (BR)". Codes that mean "no language" (`und`, `zxx`) are dropped. An unknown code is shown as it is.
- mpv titles external files after their file name. The app removes what the label already says (the extension, the language code, tags like `sdh` or `forced`), so `Film.en.sdh.srt` shows as "English · Hard of hearing · External file", not "English · en.sdh".
- If two tracks would get the same name, each gets its number: "English · Track 3".

The subtitle section starts with **Off**. The size and delay sliders are only enabled when a subtitle track is shown.

## Subtitles

### Loading subtitle files

mpv loads subtitle files on its own when a video starts (`sub-auto=fuzzy`). A file is loaded when it has a subtitle extension (`.srt`, `.ass`, `.vtt`, …) and its name **contains** the video's name:

| Next to `Film.mkv` | Loaded |
| --- | --- |
| `Film.srt`, `Film.en.srt`, `Film.en.forced.srt` | Yes |
| `Film - French.srt` | Yes |
| `Subs/Film.it.srt` | Yes: the `subs`, `Subs`, `subtitles` and `Subtitles` folders are searched too |
| `Other.srt` | No |

The language code in the file name (`en`, `fr`, `eng`) becomes the track's language.

### Character encoding

Many older SRT files are not UTF-8: Windows-1252 for Western European languages, Windows-1251 for Russian, and so on. When a file is not valid UTF-8, mpv guesses its encoding with the uchardet library and converts the text.

Without uchardet, mpv reads the invalid bytes as Latin-1. Plain accents survive, but the typographic apostrophe, `œ` and `€` of a Windows-1252 file, common in French, turn into blanks or boxes, and a Cyrillic or Greek file turns into Latin gibberish. The Flatpak builds uchardet for that reason ([CI/CD](ci-cd.md#what-the-manifest-builds)).

Subtitles inside a video file are always UTF-8, as the container formats require.

### Size and delay

The menu has two sliders, which apply to the subtitle track shown:

| Slider | Range | Step | mpv property |
| --- | --- | --- | --- |
| Size | 50 % to 200 % | 10 % | `sub-scale` |
| Delay | −10 s to +10 s | 0.1 s | `sub-delay`: a positive delay shows subtitles later |

The value is read back from mpv, so the sliders always show what mpv applies.

### Placement

The status label sits over the bottom of the video, and its background would dim the subtitles under it. The app measures how much of the video the label covers and sets mpv's bottom margin (`sub-margin-y`) so subtitles stay just above it. The margin is measured again after each batch of player events, so it follows changes of the window size, such as going fullscreen, within a second while playing.

### In the Flatpak

The sandbox only sees the Videos and Music folders. A video and its subtitle files must both be in one of them: subtitles in a folder the sandbox can't read are silently skipped.

## Accessibility

- The menu's sections are groups labelled by their heading ("Audio", "Subtitles"), so a screen reader announces where the focus is.
- Rows are announced as radio buttons, checked or not. Sliders are labelled "Size" and "Delay", and announce their value as text ("120 %", "+0.5 s").
- The focused row has a 4-pixel white outline, visible from across the room.
- Text in the menu is 28 pixels high, white on a nearly opaque black background.

## Resuming playback

When the user opens a video they stopped in the middle of, the player asks first:

> **Resume Sintel (2010)?**
> You stopped at 12:34 of 14:48.
> [ Resume from 12:29 ]  [ Start over ]

**Resume** is focused, so Enter resumes. Back leaves the player without playing. Playback resumes 5 seconds before where it stopped, to pick up the thread.

### When a position is kept

The rules live in `crates/media-library/src/resume.rs` (`ResumePolicy`), with no player or storage behind them:

| Where playback stopped | What is kept |
| --- | --- |
| In the first 30 seconds | Nothing: starting over loses nothing |
| In the last 5 % of the video, and at least in its last 30 seconds (the credits) | Nothing: the video counts as finished |
| Anywhere else | The position and the duration |
| Played to the end | Nothing: the point is removed |

### When it is saved

The position is saved while the video plays, so that a crash or a power cut loses little, and whenever playback stops (`ResumeTracker`):

- every 10 seconds of playback, and after a seek of 10 seconds or more
- as soon as playback pauses
- when the user stops with Back, or the window closes

mpv sends the events of every file through one stream, so after a new file starts, events about the file before can still be waiting. The player only trusts positions and ends once mpv has reported the new file as loaded (`PlaybackStatus::loaded`), so a position from one video is never saved for another.

### Where it is stored

The player only uses the `PositionStore` trait (`crates/media-library/src/positions.rs`), keyed by the media's location: its absolute path, or its URL.

- **Today**, `FileStore` keeps the points in `<data dir>/phenakistiscope/resume-points.tsv` (`~/.local/share/` by default, `~/.var/app/org.phenakistiscope.Phenakistiscope/data/` in the Flatpak). The file is a header line, then one line per media: position, duration and location, separated by tabs. Each change writes a new file and puts it in place of the old one in one step, so a crash never leaves it half-written. It keeps the 1,000 most recently saved points.
- **Once the library database exists** (#61, [ADR-0004](../adr/0004-sqlite-library-and-file-cache.md)), `Library` implements `PositionStore`, next to the rest of the user's state, and `main.rs` hands it to the player instead. Nothing else changes.

If the file can't be read, the app logs why and keeps the points in memory until it quits (`MemoryStore`).

## Next episode

When an episode plays to its end, the player announces the next one and starts it after 10 seconds:

> **Up next: Caminandes · S01E03**
> Starts in 7 seconds.
> [ Play now ]  [ Cancel ]

**Play now** is focused. Back or **Cancel** stops there and returns to the screen before. The next episode takes the place of the one that ended, so Back from it leads to the library, not to the episode before. It is offered to resume like any video.

The next episode is found from file names (`crates/media-library/src/episodes.rs`): the episode of the same show (compared without case or punctuation) with the smallest season and episode numbers after the current one's. The player looks for it on a background thread as soon as an episode starts, in:

- the episode's own folder
- if that folder is a season folder (`Season 2`, `S02`, `Saison 2`), the other season folders next to it, so the last episode of a season moves on to the first of the next

A video that is not an episode, or the last episode, returns to the screen before when it ends. Once the library stores series (#63), the same rule (`next_episode`) can run on the database instead of the folders.

## Testing

- `make test` runs the unit tests of `tracks.rs` (track names, languages, file-name tags, duplicates) and of `player.rs` (status updates, when the track list is read again, subtitle margins, positions from the file before).
- Resuming is tested at three levels: the rules and the save schedule (`crates/media-library/tests/resume.rs`), saving and restoring through both stores, including after a restart, odd file names and a damaged file (same file), and the player's session, which ignores positions from the file before (`app/src/screens/player/session.rs`).
- The next episode is tested on names (next episode, missing episode, next season, show names written differently, last episode, films) and on folders (same folder, season folders, never outside a season folder) in `crates/media-library/tests/next_episode.rs`. The prompts' wording is tested in `app/src/screens/player/prompts.rs`.
- The menu and the subtitles are checked by hand, with files like those in the [Formats](#formats) table: open the menu, move through every row, choose each track, change both sliders, then close the menu and go back.
