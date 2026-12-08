# CI/CD pipeline

The pipeline runs on GitHub Actions, in three workflows:

- **CI**, [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml): lint, tests and build, on every pull request.
- **CD**, [`.github/workflows/cd.yml`](../../.github/workflows/cd.yml): the installable Linux package, on every merge to `main` (see [Continuous delivery](#continuous-delivery)).
- **Wiki**, [`.github/workflows/wiki.yml`](../../.github/workflows/wiki.yml): publishes the documentation to the GitHub wiki, on every merge to `main` that changes it (see [Wiki](#wiki)).

## When it runs

| Event | CI | CD | Wiki |
| --- | --- | --- | --- |
| A pull request is opened or updated, whatever its target branch | Every job | Only if it changes the packaging: `packaging/flatpak/`, `Cargo.lock`, the `Makefile` or `cd.yml` | Only if it changes a Markdown file, the script, the `Makefile` or `wiki.yml`: checks the links, publishes nothing |
| A commit lands on `main` (a merged pull request) | Every job | Always | With the same changes as above |
| Run by hand from the **Actions** tab | No | Yes | Yes |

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

The target rules for `main`: a pull request can only be merged once `Lint`, `Test` and `Build` pass and one other member approves it, and nobody pushes to `main` directly. Only a repository admin can enforce them, with the ruleset in issue #3 (which also covers #7). Until then, we follow them by convention.

## Reproducing a job locally

Install the system libraries and Rust listed in the README's [requirements](../../README.md#requirements), then run the job's command from the repository root: `make lint`, `make test` or `make build`. `make check` runs lint and tests together.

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

## Wiki

The [GitHub wiki](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/wiki) is a read-only copy of the documentation, easier to browse than the repository. The Markdown files stay the source: they are reviewed in pull requests like the code, and the wiki is rebuilt from them on every merge to `main`.

`make wiki` runs [`scripts/docs_to_wiki.py`](../../scripts/docs_to_wiki.py), which writes the wiki to `dist/wiki/` (or `WIKI_DIR`):

- Every Markdown file of `docs/`, plus the README, `CONTRIBUTING.md`, `CHANGELOG.md` and `CODE_OF_CONDUCT.md`, becomes one page, named after its title up to the first colon: `docs/technical/ci-cd.md` becomes *CI-CD-pipeline*, ADR-0003 becomes *ADR-0003*. `docs/README.md` becomes *Home*.
- Links between those files become links between wiki pages. Images are copied into the wiki. Links to any other file of the repository point to that file on GitHub.
- A relative link to a file that doesn't exist stops the script with an error, so a pull request with a broken link fails the `Wiki` job.
- `_Sidebar.md` lists every page by section, and each page ends with a link to its source file.

The `Wiki` job checks out the wiki's own git repository next to the code, runs `make wiki` into it, and pushes the result with the workflow's `GITHUB_TOKEN` if anything changed. Each run replaces every page, so a page edited or created by hand in the wiki is overwritten or removed. To add a page, add a Markdown file under `docs/`, and its directory's entry in the script's `SECTIONS` if it starts a new section.
