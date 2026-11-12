# ADR-0002: Rust and GTK 4 for the TV app

- **Status:** Accepted
- **Date:** 2026-11-09
- **Deciders:** Ewan, Alexandre

## Context

The TV app is the part of Phenakistiscope that runs on the computer plugged into the television. The project brief sets these constraints on it:

- A Linux desktop application, launched fullscreen.
- Playback through a real playback library (libmpv, VLC, GStreamer), never a browser's built-in player, even in an app built on a web engine.
- A "10-foot" interface: readable from 3 m, fully usable with the arrow keys, Enter and Back, with a focus that is always clearly visible.
- Usable with a screen reader: Orca, or built-in speech for the selected item.
- A control API on the local network (HTTP and WebSocket) for the phone remote.
- Extensions running in separate processes, limited to the permissions the user granted.
- Network shares (SMB), with credentials stored securely.
- Tests that run with one command, and a Linux package built by CI.
- Each of us must be able to explain any part of the code at the defense.

## Options considered

1. **Rust with GTK 4** (gtk-rs bindings)
2. **C++ with Qt 6 and QML**
3. **Python with PySide6** (Qt 6 and QML)
4. **Electron or Tauri with TypeScript**

## Decision

We use **Rust with GTK 4**, through the gtk-rs bindings (`gtk4` crate). GTK 4.12 is the minimum version.

### Why

- **Accessibility comes with the toolkit.** GTK 4 widgets expose roles, names and states to Orca through AT-SPI. Our own widgets only need the right accessible role and label.
- **libmpv fits.** libmpv is a C library with a small API, and mpv can draw into a `GtkGLArea`. The playback spike (#8) confirmed it, see [ADR-0003](0003-libmpv-render-api-in-a-gtk-gl-area.md).
- **Memory safety where it counts.** Several parts handle untrusted input: the control API on the network, messages from extensions, file names and tags from shared drives. Rust rules out buffer overflows and use-after-free bugs there.
- **One language and one toolchain** for the TV app, the control API server and the extension host. Cargo gives us the single test command, a lockfile, `rustfmt` and `clippy`.
- **A single native binary**, which keeps packaging simpler than shipping an interpreter or a browser engine.

## Consequences

### Positive

- Most memory and threading bugs are caught at compile time.
- The theme can be applied through GTK CSS at runtime, without touching the interface code.
- Unit and integration tests run without a display for everything except the widgets themselves.

### Negative

- gtk-rs has a learning curve: GObject reference counting, signal closures and widget subclassing all need care with Rust ownership. Both of us must practise it early, not just the person writing the UI.
- GTK is designed for desktop applications. A 10-foot interface (large text, focus-driven grids, no pointer) needs our own widgets and styles. We do not use libadwaita, whose patterns target desktop and mobile apps.
- The brief requires the theme to be described in a documented format, independent of the interface code. GTK CSS is an implementation detail, so we need our own theme format, translated to CSS at runtime. That decision gets its own ADR.
- Rust builds of GTK applications are slow from scratch. CI relies on the Cargo cache.

### Neutral

- GTK 4.12 or later is required (`CssProvider::load_from_string`). Fedora 44 ships 4.22, and CI's Ubuntu 26.04 ships a newer version than 4.12.

## Rejected options

### C++ with Qt 6 and QML

QML is well suited to animated, focus-driven TV interfaces, and mpv has an official QML example. We rejected it because the network-facing parts would be written with manual memory management, and because dependency management with CMake is heavier than Cargo.

### Python with PySide6

Python is the fastest to write. We rejected it because packaging means shipping an interpreter, Qt and libmpv together, there are no compile-time type guarantees, and extension isolation would still need OS-level sandboxing.

### Electron or Tauri with TypeScript

An HTML interface makes accessibility straightforward, and the phone remote could share code with it. We rejected it because the brief forbids the browser's video player. Showing libmpv video inside a web view requires a separate native window stacked with the web view, which is fragile, especially on Wayland. It also means running two runtimes.
