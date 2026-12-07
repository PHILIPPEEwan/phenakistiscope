# ADR-0007: Flatpak as the Linux package

- **Status:** Accepted. CI builds the package on every merge to `main` (#15).
- **Date:** 2026-11-12
- **Deciders:** Ewan, Alexandre

## Context

The project brief requires that every merge to `main` automatically produces an installable Linux package (AppImage, Flatpak or .deb), downloadable from the pipeline.

What the package has to carry or reach:

- GTK 4.12 or later ([ADR-0002](0002-rust-and-gtk4-for-the-tv-app.md)), and libmpv with FFmpeg ([ADR-0003](0003-libmpv-render-api-in-a-gtk-gl-area.md))
- OpenGL drivers from the host machine
- later: the system keyring for share credentials, SMB shares on the network, and a local web server for the phone remote

Where it has to run:

- our demo machine, which runs Fedora 44
- any machine a reviewer uses, typically Ubuntu or Fedora

CI runs on Ubuntu 26.04.

## Options considered

1. **Flatpak**, as a single-file `.flatpak` bundle
2. **AppImage**
3. **.deb**, built with `cargo-deb`

## Decision

We ship a **Flatpak bundle**, built in CI with `flatpak-builder` on the GNOME runtime.

- GTK 4 comes from the GNOME runtime.
- libmpv and the libraries it needs that the runtime lacks (such as libass and libplacebo) are built as modules in our manifest, the way other mpv-based Flatpaks do it. FFmpeg comes from the runtime's codecs extension.
- The pipeline uploads the `.flatpak` file as an artifact. It installs with `flatpak install --user phenakistiscope.flatpak`.

### Why

- **It installs the same way on Fedora and Ubuntu.** A .deb does not install on our own Fedora demo machine.
- **We don't bundle GTK ourselves.** The GNOME runtime ships a current GTK 4. An AppImage would have to bundle GTK and its whole stack, which is fragile with graphics drivers and system libraries.
- **Access is explicit.** The manifest lists exactly what the app can reach: the display, the GPU, audio, the network, read-only media folders, and the keyring. That list doubles as documentation for the accessibility statement and the security review.
- **CI support exists**: an official GitHub Action runs `flatpak-builder` in a container.

## Consequences

### Positive

- One package format for every distribution with Flatpak installed (preinstalled on Fedora, one `apt install flatpak` away on Ubuntu).
- The same GTK version everywhere, whatever the host distribution ships.

### Negative

- **The first build is long**, since mpv and its libraries are compiled from source. CI caches the build between runs.
- **No network during the build.** `flatpak-builder` builds offline, so Cargo dependencies must be listed in a `cargo-sources.json` made from `Cargo.lock` with `flatpak-cargo-generator`. To keep it from going stale, it is generated before every build (`make flatpak-sources`) and never committed: a committed copy would need regenerating on every Dependabot pull request.
- **The SDK's Rust is older than ours.** The Flatpak SDK's Rust extension lags behind the version pinned in `rust-toolchain.toml`, so the manifest downloads that exact official Rust release instead. The manifest's Rust version has to be updated with `rust-toolchain.toml`.
- **Sandbox limits.** Folders outside the ones the manifest grants must be opened through the file chooser portal. Network shares have to be read by the app itself rather than through a system mount, which matches how we plan to read SMB anyway.
- **The app ID** `org.phenakistiscope.Phenakistiscope` uses a domain we don't own. That is acceptable because the product is not distributed outside the project, but it must change before any public release.

## Rejected options

### AppImage

A single file with nothing to install, which is attractive for a demo. We rejected it because we would have to bundle GTK 4 and its dependencies ourselves, GTK AppImages often break against the host's graphics drivers or system libraries, and there is no sandbox.

### .deb with `cargo-deb`

The simplest to build: it takes minutes in CI and links against the system's GTK and libmpv. We rejected it because it only installs on Debian and Ubuntu, not on our Fedora demo machine, and because libmpv versions differ between distribution releases.
