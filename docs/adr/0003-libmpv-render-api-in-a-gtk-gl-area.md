# ADR-0003: libmpv, drawn into a GtkGLArea through its render API

- **Status:** Accepted
- **Date:** 2026-11-12
- **Deciders:** Ewan, Alexandre

## Context

The project brief requires playback through a real playback library (libmpv, VLC, GStreamer), never through a browser's built-in player. Playback must cover:

- MP4, MKV and WebM files
- choosing the audio track, and SRT subtitles
- music by album, with a queue
- resuming where the user stopped, and playing the next episode automatically

Our interface must draw on top of the video (playback status, controls, menus), and keyboard focus must stay in our GTK interface, so that the arrow keys, Enter and Back behave the same everywhere.

The TV app is written in Rust with GTK 4 ([ADR-0002](0002-rust-and-gtk4-for-the-tv-app.md)).

## Options considered

1. **libmpv, drawing into a `GtkGLArea` through mpv's OpenGL render API**
2. **libmpv, drawing into its own native window** (the `wid` option)
3. **GStreamer**, with `playbin3` and the `gtk4paintablesink` element
4. **libVLC**, with video callbacks

## Decision

We use **libmpv through its OpenGL render API**, drawing into a `GtkGLArea`. We call it through the `libmpv2` crate, kept behind our own `Player` type so the rest of the code never depends on the crate directly.

### Why

- **mpv already does what we need.** Formats, audio tracks, subtitles (SRT and others), seeking, playlists and hardware decoding are all mpv properties and commands. Our features map directly onto them: `track-list`, `aid`, `sid`, `sub-add`, `time-pos`, `playlist-next`.
- **Our widgets draw on top of the video.** The video is just another GTK widget, so a GTK overlay can sit on top of it. With option 2, the native video window would cover anything we draw.
- **Focus stays in GTK.** mpv never sees the keyboard; our code decides what each key does.

## Spike results

The playback spike (#8, pull request #19) plays a video fullscreen with a GTK label overlaid on it, controlled with remote-style keys.

| Setup | Result |
| --- | --- |
| Wayland, hardware EGL (NVIDIA RTX 4060), under Weston | Video and overlay drawn correctly |
| X11, software OpenGL (Mesa llvmpipe), under Xvfb | Video and overlay drawn; pause, seek while paused, resume and quit all work |
| Missing file | Clear error, non-zero exit code |

The spike found three problems, which are now rules for the player:

1. **libmpv refuses to start under a non-C numeric locale**, and GTK applies the user's locale at startup (a French locale writes `0,5`). We reset `LC_NUMERIC` to `C` just before creating mpv.
2. **A file loaded before the render context exists plays without video.** We load media only once the `GtkGLArea` is realized.
3. **Destroying the render context during playback breaks mpv's video output.** We stop playback before the widget is destroyed.

We also allow software OpenGL rendering (`gpu-sw`). On a machine without GPU drivers, slow video is better than a black screen, and mpv still logs a warning.

## Consequences

### Positive

- One library covers every playback feature in the brief.
- The on-screen interface is ordinary GTK, so it is themable and accessible like the rest of the app.

### Negative

- The render context borrows the mpv handle for as long as it exists, so the `Player` lives for the whole process and is never freed.
- The render API only supports OpenGL. That is enough on Linux, but it rules out a Vulkan path.
- `libmpv2` is a thin community crate. If it falls behind mpv, we can replace it with direct calls to the C API behind the same `Player` interface.
- Hardware decoding with zero-copy display needs the Wayland or X11 display passed to the render context (`MPV_RENDER_PARAM_WL_DISPLAY`, `MPV_RENDER_PARAM_X11_DISPLAY`). The spike does not do that yet.

### Follow-ups for Suivi 2

- Pass the display to the render context, then measure CPU use with hardware decoding on the demo machine.
- Audio track and subtitle selection through mpv properties.
- Resume position: store `time-pos`, and start playback with the `start` option.
- Next episode: mpv's playlist, or our own queue that loads the next file.

## Rejected options

### libmpv in its own native window (`wid`)

GTK 4 cannot embed a foreign native window, and Wayland has no equivalent of X11 window embedding. Even on X11, the video window would cover our interface.

### GStreamer with `gtk4paintablesink`

This is the most native GTK 4 option: the video becomes a `GdkPaintable`, overlays are trivial, and the Rust bindings are maintained by the GStreamer project. We did not choose it because track selection, subtitles and resume take more of our own code than with mpv, and the formats that play depend on which GStreamer plugins the system has. **It is our fallback** if the render API approach hits a blocking problem.

### libVLC with video callbacks

There are no maintained Rust bindings, and video callbacks copy every frame through the CPU before it can be displayed.
