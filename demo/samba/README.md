# A network share for the demo

The brief allows simulating a NAS with a Samba server in a container. [`compose.yaml`](compose.yaml) shares a folder over SMB, read-only: the demo library, or any folder of media.

1. Install Docker, and GVfs with its SMB backend and FUSE, which the app uses to mount shares: `gvfs-backends` and `gvfs-fuse` on Debian and Ubuntu, `gvfs-smb` and `gvfs-fuse` on Fedora. GNOME installs them by default.
2. Start the server, with the folder to share:

   ```sh
   DEMO_LIBRARY="$HOME/Videos/Phenakistiscope demo" docker compose -f demo/samba/compose.yaml up
   ```

3. In Phenakistiscope, add a network source:

   | Field | Value |
   | --- | --- |
   | Address | `smb://localhost/media`, or `smb://<this computer's IP address>/media` from another machine |
   | User name | `demo` |
   | Password | `demo-password` |

The server listens on port 445, so it can't start if this computer already shares folders over SMB.

Stop the server with `Ctrl+C` to see how the library handles an unreachable share: it keeps showing what it knew, and tells the user that the share didn't answer.

Why the app mounts shares through GVfs: [ADR-0008](../../docs/adr/0008-smb-shares-through-gvfs.md).
