# Phenakistiscope

[![CI](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/actions/workflows/ci.yml)

A media center for the living room. It organises your films, series and music, plays them on the TV, and is controlled from your phone's browser, with nothing to install on the phone.

> **Status:** early development. Today the app plays one video fullscreen, with remote-style keys, and the media library works on its own, from the command line. The TV views of the library, the phone remote and extensions are being built: see [What works today](#what-works-today).

![A film playing fullscreen in Phenakistiscope, with the playback status drawn over the video](docs/images/playback-spike.webp)

*The Sintel trailer playing in Phenakistiscope. Sintel © Blender Foundation, [durian.blender.org](https://durian.blender.org), under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).*

## What works today

| Part | State | Planned for |
| --- | --- | --- |
| Playback of a video file through libmpv, fullscreen, with keyboard controls, and a menu to choose the audio track and subtitles | Works | |
| Media library: local folders and SMB shares, incremental scan, recognition of films, series and music, metadata from TMDB and MusicBrainz, offline image cache | Works, with tests, from the [command line](#try-the-media-library). See [Media library](docs/technical/media-library.md) | |
| TV views of the library, and settings to add sources | Planned | |
| Linux package (Flatpak) built by CI on every merge | Works | |
| Phone remote and pairing | Planned | Suivi 3 |
| Extensions | Planned | Suivi 3 |

The [project board](https://github.com/orgs/EpitechPGE3-2026/projects/603) tracks every task.

## Requirements

To install the package:

- **Linux**, with OpenGL graphics drivers, and [Flatpak](https://flatpak.org/setup/) with the Flathub repository. We develop on Fedora 44, and CI builds on Ubuntu 26.04.
- **For SMB shares:** GVfs with its SMB backend and FUSE: `gvfs-backends` and `gvfs-fuse` on Debian and Ubuntu, `gvfs-smb` and `gvfs-fuse` on Fedora. GNOME installs them by default.

To build from source, instead of Flatpak:

- **GTK 4.12 or later and libmpv**, with their development files, plus a C compiler and `pkg-config`. Fedora 40 or later and Ubuntu 24.04 or later ship a recent enough GTK.

  ```sh
  # Fedora
  sudo dnf install gcc pkgconf-pkg-config gtk4-devel mpv-devel
  # Debian, Ubuntu
  sudo apt install build-essential pkg-config libgtk-4-dev libmpv-dev
  ```

- **Rust**, installed with [rustup](https://rustup.rs). The exact version is pinned in [`rust-toolchain.toml`](rust-toolchain.toml), and rustup installs it automatically the first time you run `cargo` in the repository. Don't install your distribution's `cargo` or `rustc` package instead: it is older than the pinned version, and the build fails.

## Install

### From the package

Every merge to `main` builds a Flatpak package.

1. On GitHub, open the **Actions** tab, select the **CD** workflow, then its latest run on `main`.
2. Download the `phenakistiscope-x86_64.flatpak` artifact at the bottom of the run's page. GitHub delivers it as a zip: unzip it to get `phenakistiscope.flatpak`.
3. Install it. The first time, Flatpak also downloads the GNOME runtime from Flathub, which takes a few minutes.

   ```sh
   flatpak install --user phenakistiscope.flatpak
   ```

4. Play a video from your `Videos` folder:

   ```sh
   flatpak run org.phenakistiscope.Phenakistiscope ~/Videos/film.mkv
   ```

The package can read your `Videos` and `Music` folders. [CI/CD pipeline](docs/technical/ci-cd.md#getting-the-package) explains how to play a file from anywhere else.

### From source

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

### Your TMDB token

Posters, summaries and cast come from TMDB, which needs your own free token. [External APIs](docs/technical/external-apis.md#getting-a-token) explains how to get one in 5 minutes. Then put it in `.env`, at the root of the repository:

```sh
cp .env.example .env
```

Paste the token after `TMDB_API_TOKEN=`. Never commit `.env`: it is in `.gitignore`. Without a token, the library still works, with the titles read from the file names.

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

### Try the media library

Until the TV app shows the library, a command-line tool builds one and lists it. Add a folder, scan it, fetch its metadata, then list what was found:

```sh
cargo run -p media-library --example library -- add ~/Videos
cargo run -p media-library --example library -- scan
cargo run -p media-library --example library -- fetch
cargo run -p media-library --example library -- list
```

The library and its images are written to `target/library/`. `fetch` reads your TMDB token from `.env`. Run `scan` again after adding or removing files: only the changes are processed.

### The demo library

The [demo library](demo/README.md) is a set of legal media to try Phenakistiscope with: 6 films, 3 episodes of a series and 21 music tracks, under Creative Commons licenses, with deliberately messy file names. [`demo/library.toml`](demo/library.toml) lists every file with its address, its license and the name to save it under. The script that downloads it all is not written yet.

To try a network share without a NAS, [`demo/samba/`](demo/samba/README.md) starts a Samba server in Docker that shares a folder, such as the demo library. Then add it with the tool:

```sh
cargo run -p media-library --example library -- add-share smb://localhost/media demo demo-password
```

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
