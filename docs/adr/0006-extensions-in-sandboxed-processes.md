# ADR-0006: Extensions run as JavaScript, each in its own restricted process, and reach the outside only through the app

- **Status:** Proposed. It becomes Accepted once the host stops a crashing test extension and refuses a request outside a test extension's permissions, without the app being affected (Suivi 3).
- **Date:** 2026-11-19
- **Deciders:** Alexandre, Ewan

## Context

An extension is an independent module that adds a feature to the media center without changing its code. The project brief asks us to build the system that hosts them, so that any developer can write one (parts 02-E and 03-B):

- **A package** holds a manifest (name, version, author, description, type, requested permissions) and the extension's code.
- **An API for extensions,** with at least: adding a media source, and showing an item on the home screen.
- **From the interface,** the user installs an extension from a file, disables it or uninstalls it, **without restarting or recompiling** the media center.
- **A system designed by us.** Reusing a browser's or a framework's extension mechanism doesn't count.
- **Permissions.** Each extension declares what it needs (internet access, reading the library…). The user sees and accepts them at install time, and the product **refuses everything else**.
- **Isolation.** Each extension runs **in a separate process**. If it crashes or hangs, it is stopped without crashing the media center, and the user is told. A broken or **malicious** extension can neither crash the product nor go beyond its permissions.
- **Two extensions to ship:** a media source (for example a catalog of public-domain films) and a home screen widget (weather, sleep timer…).
- **Tests** for the extensions' lifecycle and permissions, and an extension developer guide with a tutorial from scratch.

[ADR-0002](0002-rust-and-gtk4-for-the-tv-app.md) already decided that the extension host is written in Rust, and that extensions run in separate processes limited to the permissions the user granted.

The app ships as a Flatpak ([ADR-0007](0007-flatpak-as-the-linux-package.md)). Inside the Flatpak sandbox, tools that build their own sandbox, such as bubblewrap, can't run.

## Options considered

1. **JavaScript run by an embedded engine (QuickJS), one process per extension, with no access to files or the network of its own**
2. **Native executables in a separate process,** with permissions checked only by the app's API
3. **Native executables in an operating system sandbox** (bubblewrap, `flatpak-spawn --sandbox`)
4. **WebAssembly components** run by `wasmtime`, one process per extension
5. **Lua run by an embedded engine** (`mlua`), one process per extension
6. **Native libraries loaded into the app's own process**

## Decision

### Extensions are written in JavaScript

An extension is JavaScript code (an ES module), run by **QuickJS**, a small embeddable JavaScript engine, through the `rquickjs` crate. QuickJS gives the code no way to reach files, the network or other processes: the only functions it can call are the ones we define.

### One runner process per extension

- The app's **extension host** (`crates/extension-host`) starts one **extension runner** process per enabled extension. The runner is a separate small binary, `phenakistiscope-extension-runner` (`crates/extension-runner`), that doesn't link GTK.
- The host sends the extension's code to the runner over its standard input, so the runner never needs to open a file.
- The host runs on the app's background Tokio runtime, and talks to the GTK main thread through channels, like the control API server ([ADR-0005](0005-phone-remote-over-http-and-websocket.md)).

### Messages: JSON-RPC 2.0 over standard input and output

- Host and runner exchange **JSON-RPC 2.0** messages, one per line, over the runner's standard input and output. The runner's standard error goes to the app's log.
- Calls go both ways: the host calls the extension (`start`, `refresh`, `stop`), and the extension calls the API (`sources.addMedia`, `home.setWidget`, `http.fetch`…).
- A message is limited to 1 MiB. A message that is too long or isn't valid JSON-RPC stops the extension.

### Permissions are checked twice, and the outside is reached only through the host

1. **In the runner**, the API functions are defined only for the permissions the user granted. Without `library:read`, the library functions don't exist in the extension.
2. **In the host**, every incoming call is checked again against the granted permissions before anything happens. This is the check that counts: even a runner that has been taken over can only send messages, and the host refuses what isn't allowed.

**The extension has no network access of its own.** `http.fetch` is a call to the host, which checks the URL against the domains declared in the manifest, makes the HTTPS request, and returns the response.

As a second layer, the runner locks itself down at startup, before running any extension code:

- **Landlock** removes all access to the file system.
- A **seccomp** filter allows only the system calls the runner needs: reading and writing its standard streams, managing memory, threads and time. Opening a network socket or another file is refused by the kernel.

Both work without privileges, inside and outside the Flatpak. On a kernel without Landlock, the runner logs a warning and keeps the seccomp filter.

### Limits against crashes and hangs

| Limit | Value | When it's exceeded |
| --- | --- | --- |
| Memory of the JavaScript engine | 64 MiB | The call fails; the extension is stopped if it keeps going |
| CPU time of a single call into the extension | 1 s | QuickJS interrupts the call |
| Answer to any call from the host | 10 s | The extension is considered hung |
| Answer to the host's `ping`, sent every 5 s | 10 s | The extension is considered hung |

When an extension crashes, hangs or breaks the protocol, the host **kills its process**, marks it as stopped, and the TV shows a message naming the extension. The user can restart it. After 3 crashes in 10 minutes, the extension is disabled until the user enables it again.

### Package and manifest

An extension package is a ZIP file with the `.phext` extension, holding a `manifest.json`, its JavaScript files and an optional icon:

```json
{
  "id": "org.example.public-domain-films",
  "name": "Public Domain Films",
  "version": "1.0.0",
  "author": "Jane Doe",
  "description": "Films from the public domain, streamed from the Internet Archive.",
  "type": "source",
  "api": 1,
  "main": "main.js",
  "permissions": ["network:archive.org", "storage"]
}
```

| Field | Rule |
| --- | --- |
| `id` | Reverse domain name, unique among installed extensions |
| `version` | Semantic version |
| `type` | `source` (adds media sources) or `widget` (adds an item to the home screen). The type decides which part of the API the extension gets. |
| `api` | The API version it was written for. The host refuses versions it doesn't support. |
| `permissions` | The permissions below. Nothing else is granted. |

| Permission | What it allows |
| --- | --- |
| `network:<domain>` | HTTPS requests, through the host, to that domain and its subdomains |
| `library:read` | Reading the library: titles, metadata, watched state |
| `playback:control` | Reading the playback state, pausing and stopping (for example, a sleep timer) |
| `notifications` | Showing a short message on the TV |
| `storage` | Keeping up to 1 MiB of its own data between runs |

### Lifecycle, without restarting the app

- **Install:** the user picks a `.phext` file. The host checks it: size, manifest, `id` and `version`, `api` version, no file paths escaping the package. The TV then lists the requested permissions in plain words, and the user accepts or cancels. Once accepted, the package is unpacked into `<data dir>/phenakistiscope/extensions/<id>/`, the granted permissions are stored in the library ([ADR-0004](0004-sqlite-library-and-file-cache.md)), and the extension starts.
- **Update:** installing a newer version of an installed extension asks again only if it requests new permissions.
- **Disable:** the host stops the process. Files, permissions and stored data are kept.
- **Uninstall:** the host stops the process, then deletes the files, the permissions and the stored data. Media the extension added disappear from the library.

### Tests

`crates/extension-host` is tested with small fixture extensions, without a display or a network:

- an extension that works, through its whole lifecycle
- one that throws an error at start, one that loops forever, one that allocates without limit, one that sends invalid messages
- one that calls an API it has no permission for, and one that fetches a domain it didn't declare

Each test checks that the host refuses or stops the extension, keeps running, and reports the right state. Network requests go through a fake HTTP client.

### Why

- **Isolation comes first from the language, not the operating system.** QuickJS code can only call what we give it, so permissions are enforced the same way in development and inside the Flatpak, where bubblewrap can't run.
- **One process per extension** turns a crash, a hang or a memory leak into a killed process, never a crashed media center.
- **Network access through the host** makes `network:<domain>` an exact rule we can enforce, test and show to the user.
- **Landlock and seccomp** cover the case where the JavaScript engine itself has a bug that an extension exploits.
- **JavaScript is the language most developers already know,** and a `.phext` package is just text files in a ZIP: the tutorial needs no compiler and no toolchain.
- **QuickJS is small**, supports modern JavaScript (modules, `async` and `await`), and has a memory limit and an interrupt handler built in.
- **JSON-RPC over standard streams** needs no network port and no shared file, and every message can be logged when debugging.

## Consequences

### Positive

- An extension that crashes, hangs or misbehaves only loses its own process.
- Every permission is enforced in one place, the host, and covered by tests.
- Writing an extension needs only a text editor and the developer guide.
- Extensions are the same file on every machine: no build per architecture.

### Negative

- **Extensions can only be written in JavaScript.** Developers who want another language can't, unless we move to WebAssembly later (see below).
- **No npm packages:** extensions have no Node.js APIs, and libraries must be plain JavaScript, bundled into the package.
- **QuickJS is slower than V8.** It is enough for fetching a catalog or updating a widget, not for heavy computation.
- **A process per extension costs memory,** a few megabytes each. Fine for a handful of extensions.
- **Landlock and seccomp need careful testing:** a missing system call in the allow-list kills the runner. The seccomp filter is built and tested before the first bundled extension.
- **Two binaries to package:** the app and the runner. Both go into the Flatpak.

### Neutral

- Media from a `source` extension are played by the app, from the URLs the extension returns, through mpv. The extension never touches the player.
- The extension developer guide (`docs/extensions/`) documents the manifest, the permissions, the API and the lifecycle, with a tutorial.

## Rejected options

### Native executables, with permissions checked only by the app's API

Any language, and simple to build. We rejected it because a native process can open files and network connections directly, without asking the host, so "the product refuses everything else" would not be true.

### Native executables in an operating system sandbox

bubblewrap can cut a native process off from the network and the file system, for any language. We rejected it because bubblewrap can't run inside our Flatpak, `flatpak-spawn --sandbox` only exists inside it, and we would need two code paths. Native extensions would also have to be compiled for each processor architecture.

### WebAssembly components with `wasmtime`

The strongest and most flexible option: no access to anything by default, extensions in Rust, JavaScript, Python or Go. We rejected it for now because writing an extension needs a heavier toolchain (the component model, WIT interface files, language-specific build tools), which makes the from-scratch tutorial much longer, and `wasmtime` adds a lot of build time. It stays our upgrade path: the manifest's `api` field and the host's JSON-RPC protocol would not change.

### Lua with `mlua`

Lua is designed to be embedded and is easy to restrict. We rejected it because far fewer developers know Lua than JavaScript, and asynchronous code (waiting for a web request) is more natural with JavaScript's `async` and `await`.

### Native libraries loaded into the app's process

The fastest option. We rejected it because a crash in an extension would crash the media center, which the brief forbids, and nothing could stop it from doing anything the app can do.
