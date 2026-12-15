# Phenakistiscope

[![CI](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/actions/workflows/ci.yml)

A media center for the living room. It organises your films, series and music, plays them on the TV, and is controlled from your phone's browser, with nothing to install on the phone.

> **Status:** early development. Today the app opens fullscreen on a home screen, lists the videos of a folder and plays them, all with remote-style keys. The media library, the phone remote and extensions are being built: see [What works today](#what-works-today).

![A film playing fullscreen in Phenakistiscope, with the playback status drawn over the video](docs/images/playback-spike.webp)

*The Sintel trailer playing in Phenakistiscope. Sintel © Blender Foundation, [durian.blender.org](https://durian.blender.org), under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).*

## What works today

| Part | State | Planned for |
| --- | --- | --- |
| Playback of a video file through libmpv, fullscreen, with keyboard controls | Works | |
| TV interface: home, library list, settings and player screens, navigated with the arrows, Enter and Back | Works | |
| Resuming where you stopped, and playing the next episode after a countdown | Works, with tests | |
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

The app opens fullscreen on its home screen. **Library** lists every video in your Videos folder and its subfolders; choose one with Enter to play it. Any MP4, MKV or WebM file works. To try it with a free film, download the Sintel trailer (Blender Foundation, CC BY 3.0) into your Videos folder:

```sh
curl -L -o ~/Videos/sintel_trailer-480p.mp4 https://download.blender.org/durian/trailer/sintel_trailer-480p.mp4
./target/release/phenakistiscope
```

To show other folders in the library, give them on the command line. A file given on the command line plays right away, and Back then leads to the home screen:

```sh
./target/release/phenakistiscope ~/Films ~/Series   # these folders in the library
./target/release/phenakistiscope Film.mkv           # play this file first
```

During development, `cargo run -p phenakistiscope -- path/to/video.mkv` builds and runs in one step. `phenakistiscope --help` lists the options and keys.

| Key | Everywhere | In the player |
| --- | --- | --- |
| Arrows | Move the focus | Left, Right: seek 10 s back / forward. Up, Down: open the audio and subtitles menu |
| Enter | Choose the focused item | Play / pause |
| Space | | Play / pause |
| Escape, Backspace | Go back; on the home screen, asks before quitting | Close the menu, or stop and go back |
| F11 | Toggle fullscreen | |

Subtitle files next to the video, or in a `Subs` folder, load by themselves when their name contains the video's name (`Film.en.srt`, `Film - French.srt`). [Playback](docs/technical/playback.md) explains how it works.

A script that downloads a full legal demo library (films, a series and music, with their licenses) comes with Suivi 2.

## Tests

Run every test with one command:

```sh
make test
```

`make check` runs the linters and the tests, which is what CI checks on every pull request. See [CI/CD pipeline](docs/technical/ci-cd.md) for details.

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
