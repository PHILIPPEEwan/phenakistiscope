# Phenakistiscope

[![CI](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/actions/workflows/ci.yml)

A media center for the living room. It organises your films, series and music, plays them on the TV, and is controlled from your phone's browser, with nothing to install on the phone.

> **Status:** early development. Today the app plays one video fullscreen, with remote-style keys. The media library, the phone remote and extensions are being built: see [What works today](#what-works-today).

![A film playing fullscreen in Phenakistiscope, with the playback status drawn over the video](docs/images/playback-spike.webp)

*The Sintel trailer playing in Phenakistiscope. Sintel © Blender Foundation, [durian.blender.org](https://durian.blender.org), under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).*

## What works today

| Part | State | Planned for |
| --- | --- | --- |
| Playback of a video file through libmpv, fullscreen, with keyboard controls | Works | |
| Recognition of films and episodes from file names | Works, with tests | |
| Media library: scanning folders and network shares, metadata, offline cache | Planned | Suivi 2 |
| Linux package (Flatpak) built by CI | Planned | Suivi 2 |
| Phone remote and pairing | Planned | Suivi 3 |
| Extensions | Planned | Suivi 3 |

The [project board](https://github.com/orgs/EpitechPGE3-2026/projects/603) tracks every task.

## Requirements

- **Linux**, with OpenGL graphics drivers. We develop on Fedora 44, and CI builds on Ubuntu 26.04.
- **GTK 4.12 or later and libmpv**, with their development files, plus a C compiler and `pkg-config`. Fedora 40 or later and Ubuntu 24.04 or later ship a recent enough GTK.

  ```sh
  # Fedora
  sudo dnf install gcc pkgconf-pkg-config gtk4-devel mpv-devel
  # Debian, Ubuntu
  sudo apt install build-essential pkg-config libgtk-4-dev libmpv-dev
  ```

- **Rust**, installed with [rustup](https://rustup.rs). The exact version is pinned in [`rust-toolchain.toml`](rust-toolchain.toml), and rustup installs it automatically the first time you run `cargo` in the repository. Don't install your distribution's `cargo` or `rustc` package instead: it is older than the pinned version, and the build fails.

## Install

There is no package yet: the Flatpak built by CI comes with Suivi 2. Until then, build from source.

1. Install the [requirements](#requirements) above. To install Rust:

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. Clone the repository:

   ```sh
   git clone https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49.git phenakistiscope
   cd phenakistiscope
   ```

3. Build the app:

   ```sh
   cargo build --release
   ```

   The first build downloads the pinned Rust version and every dependency, and takes a few minutes. The app is then at `target/release/phenakistiscope`.

There is nothing to configure yet. Later, metadata fetching will need a TheMovieDB token: copy [`.env.example`](.env.example) to `.env` and fill it in, as the comments in that file explain. Never commit `.env`.

## Run

For now, the app plays a single video fullscreen. Any MP4, MKV or WebM file works. To try it with a free film, download the Sintel trailer (Blender Foundation, CC BY 3.0):

```sh
curl -LO https://download.blender.org/durian/trailer/sintel_trailer-480p.mp4
./target/release/phenakistiscope sintel_trailer-480p.mp4
```

During development, `cargo run -p phenakistiscope -- path/to/video.mkv` builds and runs in one step.

| Key | Action |
| --- | --- |
| Space, Enter | Play / pause |
| Left, Right | Seek 10 s back / forward |
| Up, Down | Open the audio and subtitles menu |
| F11 | Toggle fullscreen |
| Escape, Backspace | Close the menu, or quit |

Subtitle files next to the video, or in a `Subs` folder, load by themselves when their name contains the video's name (`Film.en.srt`, `Film - French.srt`). [Playback](docs/technical/playback.md) explains how it works.

### The demo library

`make demo-media` downloads a legal demo library of about 1.6 GB: 7 Blender open films, the 3 episodes of the Caminandes series, and 23 music tracks, all under Creative Commons licenses. Videos go to `media/Videos`, music to `media/Music`, and each file gets its license next to it, in `<file>.license.txt`; `media/CREDITS.md` lists every work. Then show the videos in the app:

```sh
make demo-media
./target/release/phenakistiscope media/Videos
```

Some file names are messy on purpose (`elephants_dream_720p_h264.mov`, `caminandes 1x02 gran dillama.mp4`), to show the recognition of films and episodes. The script needs only Python 3.11 or later. It checks every file's SHA-256 checksum, resumes an interrupted download, and skips the files already in place, so running it again completes or repairs the library. `make demo-media DEST=~/Demo` saves it elsewhere; to use it with the Flatpak, save it under your Videos and Music folders, which the sandbox can read. The list of media and their licenses is [`scripts/demo-media.toml`](scripts/demo-media.toml).

## Tests

Run every test with one command:

```sh
make test
```

`make check` runs the linters and the tests, which is what CI checks on every pull request. The Python scripts have their own tests: `make test-scripts`. See [CI/CD pipeline](docs/technical/ci-cd.md) for details.

## Development setup

Install [pre-commit](https://pre-commit.com) once, then enable the hooks in your clone:

```sh
uv tool install pre-commit   # or: pipx install pre-commit
pre-commit install
```

The hooks then run automatically:

| When | What |
| --- | --- |
| `git commit` | `cargo fmt`, whitespace and file checks, secret-key detection |
| Commit message | [Conventional Commits](https://www.conventionalcommits.org) format, for example `feat(library): parse episode numbers` |
| `git push` | `cargo clippy` with warnings treated as errors |

To run every check on all files: `pre-commit run --all-files`.

## Documentation

The full documentation lives in [`docs/`](docs/README.md), and can also be read in the [wiki](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/wiki):

| For | Where |
| --- | --- |
| People who use the media center and the phone remote | [User guide](docs/user/README.md) |
| Developers who write an extension | [Extension developer guide](docs/extensions/README.md) |
| Developers who work on Phenakistiscope | [Technical documentation and architecture decisions](docs/README.md#technical-documentation) |

## Contributing

Every change goes through a pull request linked to an issue and reviewed by the other team member. See [CONTRIBUTING.md](CONTRIBUTING.md) for the full process, and [CHANGELOG.md](CHANGELOG.md) for what changed in each version.

By taking part, you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## AI usage

AI tools are allowed, under the rules in [CONTRIBUTING.md](CONTRIBUTING.md#using-ai-tools): generated work goes through the same tests and review as the rest, and each of us can explain every line we commit. Every member lists here the tools they use, and what for.

| Tool | Used for |
| --- | --- |
| Claude Code (Anthropic) | Code, tests, documentation, and CI scripts |

## License

Phenakistiscope is free software, released under the GNU General Public License, version 3 or later. See [LICENSE](LICENSE).
