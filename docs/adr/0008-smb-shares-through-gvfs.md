# ADR-0008: SMB shares, mounted through GVfs

- **Status:** Proposed. It becomes Accepted once the app scans and plays a share served by the Samba demo server.
- **Date:** 2026-12-14
- **Deciders:** Alexandre, Ewan

## Context

Media usually live on a NAS, another computer or an internet box, shared over SMB. The project brief requires (part 02-C):

- SMB shares as sources, added by the user from the interface with their address and, if needed, a user name and password
- a slow, unreachable or deleted share handled cleanly: the library stays usable, and the user is told
- share credentials stored securely, never in plain text

Two parts of the app read a share's files:

- **the scanner** ([ADR-0004](0004-sqlite-library-and-file-cache.md)), which lists folders and reads music tags, on its own thread
- **mpv** ([ADR-0003](0003-libmpv-render-api-in-a-gtk-gl-area.md)), which plays a file and seeks in it

The app is a Flatpak ([ADR-0007](0007-flatpak-as-the-linux-package.md)). It can't mount file systems itself: mounting needs privileges a sandboxed app doesn't have.

ADR-0004 already decided that passwords go to the system keyring, through the `oo7` crate.

## Options considered

1. **GVfs, through GIO**: ask GNOME's virtual file system to mount the share, then read it through the folder GVfs exposes with FUSE
2. **libsmbclient**, the Samba client library, called from Rust
3. **A pure Rust SMB client**, such as the `smb` crate
4. **A kernel mount**, with `mount.cifs`

## Decision

We mount shares through **GVfs**, with GIO, and read their files through **GVfs's FUSE folder**, as plain paths.

- To mount `smb://nas/media`, the library calls GIO's `mount_enclosing_volume` on it, and answers GVfs's password request with the source's credentials. A mount times out after 20 seconds.
- Once mounted, GIO gives the share's local path, under `$XDG_RUNTIME_DIR/gvfs/`. The scanner lists that folder exactly like a local one. mpv plays the files from it.
- Before mounting, the library checks that the server accepts connections on the SMB port, 445. GVfs reports a missing server in words, in the user's language: this check tells "the server didn't answer" apart from "wrong password" reliably, and fails within 5 seconds.
- The password is stored in the system keyring by the library, with `oo7`, as ADR-0004 decides, and given to GVfs at each mount. GVfs is told not to save its own copy, so that removing a source also removes its password.
- The database stores the share's address and user name, never the password.
- The mounting and the keyring are behind two traits, `ShareMounter` and `PasswordStore`, so the tests use a fake server and a fake keyring.

In the Flatpak, the app needs three more permissions: talking to the GVfs daemons (`--talk-name=org.gtk.vfs.*`), their private sockets (`--filesystem=xdg-run/gvfsd`), and reading the FUSE folder (`--filesystem=xdg-run/gvfs:ro`). The keyring goes through the Secret portal, which needs no permission.

### Why

- **mpv plays a plain path.** It has no SMB support of its own: libsmbclient support was removed from mpv. With the FUSE folder, seeking in a film on a share works like on a local disk.
- **The scanner needs no second code path.** A share is a folder once it is mounted.
- **No new C library in the package.** GIO is already there with GTK, and the GVfs daemons run on the host, outside the sandbox, where mounting is allowed.
- **It is what the desktop does.** A share mounted by the app shows up in the file manager, and a share the user mounted there is reused.

## Consequences

### Positive

- Adding SMB support costs about 400 lines, most of them messages for the user.
- Every SMB version and authentication that the host's Samba client supports works, with no work on our side.
- The tests cover the whole flow (adding, scanning, a share going down, a password changing, removing) with a fake server, without network.

### Negative

- **The host must have GVfs with its SMB backend and FUSE**: the `gvfs-backends` and `gvfs-fuse` packages on Debian and Ubuntu, `gvfs-smb` and `gvfs-fuse` on Fedora. GNOME installs them by default. On a desktop without them, the user is told which package is missing.
- **Reading through FUSE is slower** than a native client: each read crosses the FUSE layer and the GVfs daemon. It is enough to play a film, and the incremental scan reads very little.
- **The mount is shared with the desktop.** If the user unmounts the share in the file manager, the library mounts it again at the next scan or playback, which takes a few seconds.

### Neutral

- The real mount can't run in CI, which has no SMB server and no GVfs session. It is checked by hand with the Samba demo server, as [`demo/samba/README.md`](../../demo/samba/README.md) explains.

## Rejected options

### libsmbclient

The reference SMB client. We rejected it because the Flatpak would have to build Samba, a large C project, and because mpv can't read from it: we would have to serve every file to mpv through our own stream, with seeking.

### A pure Rust SMB client

No C library to build. We rejected it for the same reason as libsmbclient: mpv can't read from it. The crates are also young, and support few authentication methods.

### A kernel mount

The most efficient. We rejected it because mounting needs root, or an entry in `/etc/fstab` written by the user, which the brief's "the user adds a network source from the interface" rules out, and because a Flatpak app can't do it.
