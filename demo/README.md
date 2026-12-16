# Demo media library

A legal media library to try Phenakistiscope and to demonstrate it: 6 films, 3 episodes of a series, and 21 music tracks in 3 albums, about 2.3 GB in all. Every file is under a Creative Commons license, and is downloaded from its official source or from the Internet Archive.

[`library.toml`](library.toml) lists every file: where to download it, the name to save it under, and its license. The demo library script reads it. Nothing in this folder is a media file: the media are downloaded, never committed.

## What's in it

| Kind | Title | License | Source |
| --- | --- | --- | --- |
| Film | Big Buck Bunny (2008) | CC BY 3.0 | Blender Foundation |
| Film | Elephants Dream (2006) | CC BY 2.5 | Blender Foundation |
| Film | Sintel (2010) | CC BY 3.0 | Blender Foundation |
| Film | Tears of Steel (2012) | CC BY 3.0 | Blender Foundation |
| Film | Cosmos Laundromat (2015) | CC BY 4.0 | Blender Foundation |
| Film | Caminandes: Gran Dillama (2013) | CC BY 3.0 | Blender Foundation |
| Series | Pioneer One, season 1, episodes 1 to 3 (2010) | CC BY-NC-SA 4.0 | VODO |
| Album | Jan Morgenstern, *Elephants Dream* (2006), 7 tracks, MP3 | CC BY-NC-ND 2.5 | Blender Foundation |
| Album | Joram Letwory, *Tears of Steel* (2012), 4 tracks, MP3 | CC BY-ND 3.0 | Blender Foundation |
| Album | Nine Inch Nails, *The Slip* (2008), 10 tracks, FLAC | CC BY-NC-SA 3.0 US | Nine Inch Nails |

The non-commercial (NC) and no-derivatives (ND) licenses allow this use: the demo is not sold, and the files are played as they are. Renaming a file doesn't change the work.

## Messy names, on purpose

The brief asks for deliberately hard file names, to show recognition and manual correction at work. Each one tests something different:

| Saved as | What makes it hard |
| --- | --- |
| `big_buck_bunny_720p_surround.avi` | Underscores, release tags after the title, no year |
| `elephantsdream-480-h264-st-aac.mov` | The title is glued into one word, so no search finds it: the user corrects it by hand |
| `Sintel.2010.2048.stereo.mp4` | 2048 is the picture width, but looks like a year |
| `tears_of_steel_720p.mov` | Lower case, underscores, no year |
| `Cosmos Laundromat - First Cycle (1080p).mp4` | A subtitle after a dash, and the resolution where the year usually goes |
| `02_gran_dillama_1080p.mp4` | Starts with a number and leaves out the series name: a film, or an episode? |
| `Pioneer.One.S01E01.720p.x264-VODO.mp4` | None: the usual naming of releases, as a reference |
| `pioneer one 1x02.mp4` | Lower case, `1x02` numbering |
| `Pioneer One - 103 - Alone in the Night.mp4` | Season and episode glued together as `103` |
| `Tears of Steel/01 40 years later.mp3` | No artist or album tags: they come from the folders |

[`demo_names.rs`](../crates/media-library/tests/demo_names.rs) checks that the parser reads each of these names as expected, and fails if a video file is added to the list without a test.

## The format of `library.toml`

The file is [TOML](https://toml.io). Each `[[media]]` table is one file:

| Field | For | Meaning |
| --- | --- | --- |
| `kind` | All | `film`, `episode` or `track` |
| `title`, `year` | Films and episodes | The real title and year, as TMDB knows them. The series name for an episode |
| `season`, `episode` | Episodes | The real season and episode numbers |
| `artist`, `album`, `track` | Tracks | The real artist, album and track number |
| `url` | All | Where to download the file |
| `size` | All | The size of the file, in bytes, to check that the download is complete |
| `save_as` | All | Where to save the file, relative to the demo library folder. The folders matter: `Films/`, `Series/` and `Music/<artist>/<album>/` |
| `license`, `license_url` | All | The license, and the link to its text |
| `credit` | All | The attribution the license asks for |
| `source` | All | The page the file comes from, to check its license |
| `why` | All | Why the file was saved under this name |

`title`, `year`, `season`, `episode`, `artist`, `album` and `track` are what recognition should find.

The licenses were checked on the source pages on 2026-12-14. If a link stops working, replace it with another official copy of the same file, and check its license again.
