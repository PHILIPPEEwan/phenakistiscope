# ADR-0005: The phone remote is a web page served by the app, talking to an HTTP and WebSocket API opened only to phones paired with a code

- **Status:** Proposed. It becomes Accepted once a phone pairs and controls playback on the demo machine (Suivi 3).
- **Date:** 2026-11-19
- **Deciders:** Alexandre, Ewan

## Context

The project brief describes the remote this way (parts 02-F and 03-B):

- **No app to install.** The remote is a web page served by the media center. The phone opens it in its browser by scanning a QR code shown on the TV.
- **A control API on the local network,** over HTTP and WebSocket: navigation, playback, volume, library, and the state in real time.
- **Secure pairing.** A phone must be authorized with a code shown on the TV before it can control anything. The API only accepts paired phones, and every exchange is authenticated.
- **The remote itself:** a directional pad with Enter and Back, play and pause, seeking, volume; browsing films, series and albums, searching, and starting a media item on the TV; what's playing, with its progress, in real time.
- **Browsers:** at least Safari on iOS and Chrome on Android.
- **Accessibility:** semantic HTML, a heading hierarchy, a label on every control, a text alternative on every poster and cover, form errors tied to their field.
- **Tests** for the control API and pairing, and tests of the remote in CI.

The TV app is written in Rust and GTK 4 ([ADR-0002](0002-rust-and-gtk4-for-the-tv-app.md)). GTK runs on a single thread: only the main thread may touch widgets or the player. The playback spike already sends mpv's events to the main thread through an `async_channel`, drained by a future on the main loop (`app/src/player.rs`).

The library is a SQLite database in WAL mode, which other threads can read with their own connection ([ADR-0004](0004-sqlite-library-and-file-cache.md)).

## Options considered

For the server:

1. **`axum` on a Tokio runtime, in its own thread**
2. **libsoup's server, on the GTK main loop**
3. **`actix-web`**

For the remote page:

1. **Svelte 5 with TypeScript, built with Vite**
2. **Plain TypeScript, without a framework**
3. **React**
4. **Pages rendered by the server, with htmx**

For security on the local network:

1. **Plain HTTP, with a per-phone token obtained by pairing**
2. **HTTPS with a self-signed certificate**

## Decision

### The server: `axum` on its own thread

- A Tokio runtime runs on a background thread, started with the app. `axum` serves three things on the same port:
  - the remote page at `/`, embedded in the app's binary at build time
  - the HTTP API under `/api/v1/`
  - the WebSocket under `/api/v1/events`
- The server listens on all network interfaces, on port 8642 by default, configurable. If the port is taken, it falls back to a free port. The QR code always shows the actual address.
- The TV shows the address as a QR code and as text, for anyone who can't scan it.

### How the server talks to the GTK main thread

```text
phone ──HTTP──▶ axum handler ──command + reply channel──▶ main thread ──▶ interface, player
phone ◀──WebSocket── axum ◀──────── state updates (broadcast) ◀──────── main thread
```

- **Commands** (a key press, play, pause, seek, volume, play this media) go from the server to the main thread through an `async_channel`, drained by a `glib::spawn_future_local` future, like mpv's events today. Each command carries a one-shot channel for the reply, so the HTTP handler can answer with the result.
- **State updates** (what's playing, the position, the volume, the current screen) go from the main thread to the server through a Tokio `broadcast` channel. Sending never blocks the main thread. Each open WebSocket subscribes to it.
- **Library queries** (lists, details, search) don't go through the main thread at all: the server reads the library with its own read-only SQLite connection.

### The API

- JSON over HTTP for requests, versioned under `/api/v1/`. For example:
  - `POST /api/v1/input` with `{"key": "up"}`: `up`, `down`, `left`, `right`, `enter`, `back`
  - `POST /api/v1/playback` with `{"action": "seek", "seconds": 30}`
  - `PUT /api/v1/volume` with `{"level": 70}`
  - `GET /api/v1/library/films`, `GET /api/v1/search?q=…`
  - `POST /api/v1/play` with `{"media": 42}`
- The WebSocket only carries events from the TV to the phone: a full state when it connects, then every change, and the playback position once per second while playing.
- Errors are JSON objects with a stable `code` and a readable `message`.
- Every command and event is documented, with examples, in the Control API page of the technical docs.

### Pairing

1. A phone without a token opens the page, which asks for a name for the phone, then calls `POST /api/v1/pairing` with it.
2. The TV shows a **6-digit code**, drawn from a cryptographic random generator, with the phone's name. The code expires after 2 minutes.
3. The user types the code on the phone, which sends it with `POST /api/v1/pairing/confirm`.
4. If it matches, the server returns a **token**: 32 random bytes, encoded in base64url. The phone keeps it in its `localStorage`. The server stores only its SHA-256 hash, with the phone's name and the date it was last seen ([ADR-0004](0004-sqlite-library-and-file-cache.md)).

Limits against guessing:

- one pairing in progress at a time
- 5 wrong attempts cancel the pairing
- codes and tokens are compared in constant time

The TV settings list the paired phones. The user can remove one, which revokes its token at once and closes its WebSocket.

### Authentication of every exchange

- Every API request, except the two pairing endpoints, must carry `Authorization: Bearer <token>`. Otherwise the server answers `401`.
- Browsers can't add headers to a WebSocket, so the phone sends its token in the **first message** after connecting. Without a valid token within 5 seconds, the server closes the connection.
- The server rejects requests whose `Host` header is not one of its own addresses, and API requests whose `Origin` is not its own page. This blocks other web pages open on the phone, and DNS rebinding attacks.

### The remote page: Svelte 5 and TypeScript

- The page lives in `remote/`, written in **Svelte 5 with TypeScript**, built with **Vite** into static files.
- The build output is embedded into the app's binary, so the media center serves it without any extra file to install.
- Tests: **Vitest** for the logic and components, and **Playwright** for the main path (pair, control playback, start a film) in **WebKit**, Safari's engine, and **Chromium**.
- CI gets a job for the remote: type checks, Svelte's accessibility checks, unit tests and end-to-end tests.

### Why

- **One server thread, apart from GTK:** a slow phone or a long library query never freezes the TV interface.
- **Channels to the main thread** reuse the pattern the playback spike already proved. All widget and player code stays on the main thread, as GTK requires.
- **`axum`** builds on Tokio and the `tower` ecosystem, handles HTTP and WebSocket in the same server, and its handlers are plain async functions, easy to test without a network.
- **Pairing by a code shown on the TV** proves that the person holding the phone can see the TV, which is the brief's requirement. The phone's name lets the user see which phone is asking.
- **A long random token, stored hashed,** can't be guessed, and a copy of the database doesn't give access.
- **Svelte compiles to small plain JavaScript,** loads fast on a phone, and its compiler warns about accessibility mistakes: missing labels, missing text alternatives, wrong roles.
- **Playwright's WebKit** lets CI test with Safari's engine, without an iPhone.

## Consequences

### Positive

- The phone needs nothing but a browser on the same network.
- The API is plain JSON, so it can be tested with `curl` and with Rust tests that call the handlers directly.
- Several phones can be paired and connected at the same time.

### Negative

- **Exchanges are not encrypted.** Someone capturing the Wi-Fi traffic could read a token and control the TV. We accept this for a device on a home network: the token only gives control of the media center, the user can revoke it, and the accessibility statement and security docs will say so.
- **A second toolchain:** the remote needs Node.js and npm to build and test. CI and the Flatpak build must build the remote before the app.
- **The Flatpak needs network access** to accept connections from phones (`--share=network`), which ADR-0007 already plans.
- **A firewall on the TV machine can block the port.** The user guide must explain how to open it, and the TV must show the address even when no phone connects.
- **Two runtimes in one process:** GLib's main loop and Tokio. Their only contact points are the channels described above.

### Neutral

- The phone and the media center must be on the same network. If the Wi-Fi isolates devices from each other, the demo uses a phone hotspot, as the brief suggests.

## Rejected options

### libsoup's server on the GTK main loop

libsoup is the HTTP library of the GNOME platform, with WebSocket support, and it runs on the GTK main loop, so no channels would be needed. We rejected it because every request would run on the main thread, competing with the interface, and its Rust bindings are much less used and documented than `axum`.

### `actix-web`

Mature and fast. We rejected it because it runs its own actor-based runtime model, while `axum` is plain Tokio, which we also use for metadata requests and extension processes.

### Plain TypeScript, without a framework

No framework to learn, and the smallest page. We rejected it because keeping every view in sync with the real-time state by hand is error-prone, and we would lose Svelte's accessibility checks.

### React

The most widely known option. We rejected it because its runtime is heavier on a phone than Svelte's compiled output, and accessibility checks need extra linting setup.

### Pages rendered by the server, with htmx

Very little JavaScript, and the HTML is generated in Rust. We rejected it because real-time state updates and immediate feedback on button presses are harder to do well, and the remote's logic would be split between Rust templates and scripts.

### HTTPS with a self-signed certificate

It would encrypt the traffic. We rejected it because Safari and Chrome show a full-page security warning for self-signed certificates, which most users would not get past, and installing our own certificate authority on a phone is far beyond "nothing to install". A real certificate can't be issued for a local IP address.
