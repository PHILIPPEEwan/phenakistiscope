# CI/CD pipeline

The pipeline runs on GitHub Actions, in two workflows:

- **CI**, [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml): lint, tests and build, on every pull request.
- **CD**, [`.github/workflows/cd.yml`](../../.github/workflows/cd.yml): the installable Linux package, on every merge to `main` (see [Continuous delivery](#continuous-delivery)).

## When it runs

| Event | CI | CD |
| --- | --- | --- |
| A pull request is opened or updated, whatever its target branch | Every job | Only if it changes the packaging: `packaging/flatpak/`, `Cargo.lock`, the `Makefile` or `cd.yml` |
| A commit lands on `main` (a merged pull request) | Every job | Always |
| Run by hand from the **Actions** tab | No | Yes |

A new push to a pull request cancels the run still in progress for that pull request, so only the latest commit is checked.

## CI jobs

All three jobs run in parallel on `ubuntu-26.04`. Each job calls one `make` target, so you can run exactly the same command on your machine.

| Job | Command | What it checks |
| --- | --- | --- |
| `Lint` | `make lint` | Formatting (`cargo fmt --check`), then `cargo clippy` with every warning treated as an error |
| `Test` | `make test` | Every unit and integration test in the workspace |
| `Build` | `make build` | The release build of the whole workspace |

Before running its command, each job goes through the shared setup action, [`.github/actions/setup`](../../.github/actions/setup/action.yml):

1. Installs the system libraries the app links against: GTK 4 (`libgtk-4-dev`) and libmpv (`libmpv-dev`).
2. Installs the Rust toolchain pinned in [`rust-toolchain.toml`](../../rust-toolchain.toml), with `rustfmt` and `clippy`.
3. Restores the Cargo cache ([Swatinem/rust-cache](https://github.com/Swatinem/rust-cache)), so unchanged dependencies are not rebuilt.

Every Cargo command uses `--locked`: if `Cargo.lock` is out of date with the manifests, the job fails instead of silently resolving new versions.

## Merge rules

`Lint`, `Test` and `Build` are required checks on `main`: a pull request cannot be merged until all three pass, and it also needs one approving review. These rules are set by a repository admin (see issues #3 and #7).

## Reproducing a job locally

Install the same system libraries as CI:

```sh
# Fedora
sudo dnf install gtk4-devel mpv-devel
# Debian, Ubuntu
sudo apt install libgtk-4-dev libmpv-dev
```

Then run the job's command from the repository root: `make lint`, `make test` or `make build`. `make check` runs lint and tests together.

## Reading a failure

Open the pull request's **Checks** tab, select the red job, then the red step.

- **`make lint` fails on `cargo fmt`**: run `make fmt` and commit the result. The pre-commit hook does this for you if it is installed.
- **`make lint` fails on `cargo clippy`**: each error names the lint and links to its explanation. Fix the code; only silence a lint with `#[allow(...)]` and a written reason if the lint is wrong for that case.
- **`make test` fails**: the log shows the failing test and, for the file-name tests, the exact input that failed.
- **`--locked` error ("the lock file needs to be updated")**: run `cargo build` locally and commit the updated `Cargo.lock`.
- **The setup step fails on `apt-get`**: usually a temporary mirror outage. Re-run the job from the Checks tab.

## Secrets

The pipeline needs no secrets today, and tests must keep it that way: a test never calls an external API. Calls to TheMovieDB and MusicBrainz are replaced with mocks, so tests pass without a network connection or API keys.

When a job needs a secret, it is stored in the repository's **Settings → Secrets and variables → Actions** and read with `${{ secrets.NAME }}`. Secrets never go in the code, in the workflow files, or in `.env.example`.

## Continuous delivery

Every merge to `main` builds the app as a Flatpak bundle, the package format chosen in [ADR-0007](../adr/0007-flatpak-as-the-linux-package.md).

### Getting the package

1. Open the **Actions** tab, select the **CD** workflow, then the run for the commit you want.
2. Download the `phenakistiscope-x86_64.flatpak` artifact at the bottom of the run's page. GitHub delivers it as a zip: unzip it to get `phenakistiscope.flatpak`.
3. Install and run it. Flatpak downloads the GNOME runtime from Flathub the first time.

   ```sh
   flatpak install --user phenakistiscope.flatpak
   flatpak run org.phenakistiscope.Phenakistiscope ~/Videos/film.mkv
   ```

The app can read the `Videos` and `Music` folders. To play a file from anywhere else, let Flatpak pass it in:

```sh
flatpak run --file-forwarding org.phenakistiscope.Phenakistiscope @@ ~/Downloads/film.mkv @@
```

### The `Flatpak` job

It runs in the `ghcr.io/flathub-infra/flatpak-github-actions` container, which has `flatpak-builder` and the GNOME runtime already installed, in three steps:

1. **Free disk space.** The container image alone takes 6 GB, and the runner's disk is too small for it and the build. The job empties SDKs preinstalled on the runner that it never uses (.NET, Android, GHC, the tool cache), and logs the free space before and after.
2. `make flatpak-sources` lists every crate of `Cargo.lock` in `packaging/flatpak/cargo-sources.json`, with its checksum. `flatpak-builder` has no network access during the build, so Cargo reads the crates from these downloads instead of crates.io.
3. The [official Flatpak action](https://github.com/flatpak/flatpak-github-actions) builds the manifest, [`packaging/flatpak/org.phenakistiscope.Phenakistiscope.yml`](../../packaging/flatpak/org.phenakistiscope.Phenakistiscope.yml), bundles it, and uploads the bundle as an artifact of the run.

`cargo-sources.json` is generated on every build and never committed. A committed copy would go stale with every `Cargo.lock` change, which means every weekly Dependabot pull request.

The job is not a required check: it doesn't run on most pull requests, and GitHub would wait forever for a required check that never starts.

### What the manifest builds

| Module | Why it is built rather than taken from the runtime |
| --- | --- |
| libass | Subtitle rendering, needed by mpv. The runtime doesn't ship it. |
| uchardet | Detects the character encoding of subtitle files that are not UTF-8. Without it, mpv reads them as Latin-1, which garbles the Windows-1252 punctuation of many older French files (`’`, `œ`, `€`) and every non-Western encoding, such as Cyrillic or Greek. The runtime doesn't ship it. |
| libplacebo | mpv's video renderer. The runtime doesn't ship it. Built with OpenGL only, since that is how the app renders ([ADR-0003](../adr/0003-libmpv-render-api-in-a-gtk-gl-area.md)). |
| LuaJIT | Lua for mpv. The runtime doesn't ship it. The app turns mpv's Lua scripts off with the `osc` and `ytdl` options, and mpv only has those options when it is built with Lua, as every distribution's libmpv is. |
| mpv | Built as libmpv only, without the `mpv` command. The options the app relies on (OpenGL, EGL, Lua, PulseAudio, uchardet) are set to `enabled`, so the build fails rather than silently dropping them. |
| phenakistiscope | The app, built with `cargo build --release --locked`. |

FFmpeg comes from the GNOME runtime. Flatpak adds the runtime's `codecs-extra` extension by itself, which provides the codecs the base runtime leaves out, such as H.264.

The app is compiled with the exact Rust version of [`rust-toolchain.toml`](../../rust-toolchain.toml). The manifest downloads the official Rust release, checked against its SHA-256, because the Flatpak SDK's own Rust extension is older than the workspace's `rust-version`.

Every download in the manifest is pinned to a version and checked against a SHA-256 or a git commit, so the same commit always builds the same package.

Binaries are stripped of their debug symbols. By default `flatpak-builder` would move them into a separate `.Debug` extension, which we don't ship, and which makes the build too large for the CI runner's disk.

### Sandbox permissions

The manifest's `finish-args` list everything the app can reach outside its sandbox:

| Permission | Why |
| --- | --- |
| `--socket=wayland`, `--socket=fallback-x11`, `--share=ipc` | Show the window, on Wayland or X11 |
| `--device=dri` | OpenGL rendering and hardware video decoding |
| `--socket=pulseaudio` | Sound, through PulseAudio or PipeWire's PulseAudio server |
| `--share=network` | Play URLs |
| `--filesystem=xdg-videos:ro`, `--filesystem=xdg-music:ro` | Read the media folders, never write to them |

A feature that needs more access, such as the keyring for share passwords, adds its permission and its line to this table in the same pull request.

### Speed

The first build compiles libass, uchardet, libplacebo, LuaJIT and mpv, which takes several minutes. The action caches the build in the GitHub Actions cache, keyed on the manifest, so later runs only rebuild the app. Changing the manifest starts a new cache.

### Building the package locally

Run the same container as CI, from the repository root:

```sh
podman run --rm --privileged \
  -v phenakistiscope-flatpak:/var/lib/flatpak \
  -v "$PWD":/src:Z -w /src \
  ghcr.io/flathub-infra/flatpak-github-actions:gnome-51 make flatpak
```

- The bundle is written to `dist/phenakistiscope.flatpak`.
- The build cache stays in `.flatpak-builder/`, so the next build only recompiles what changed.
- The `phenakistiscope-flatpak` volume holds the container's Flatpak runtimes. Without it, rootless podman can't update them, and the build stops on `Invalid cross-device link`. Remove it with `podman volume rm phenakistiscope-flatpak` when you no longer need it.
- Docker works too: replace `podman` with `docker` and drop the `:Z`.

### Updating the package

- **GNOME runtime**: change `runtime-version` in the manifest and the container's `gnome-<version>` tag in `cd.yml` together.
- **Rust**: when `rust-toolchain.toml` changes, update the version in the three Rust archive URLs of the manifest, and their SHA-256: each archive has it in a `.sha256` file at the same URL. If you forget, the build fails, because Cargo refuses a compiler older than the workspace's `rust-version`.
- **libass, uchardet, libplacebo, LuaJIT, mpv**: change the version and its SHA-256 or commit, then build locally before opening the pull request.
- **Cargo dependencies**: nothing to do. `cargo-sources.json` is regenerated from `Cargo.lock` on every build.
