# TV interface

How the TV app is put together: the shell that holds the screens, how the user moves between them with a remote, how the focus stays visible, and what screen readers announce.

## Screens and the shell

The app is one fullscreen window that shows one screen at a time.

| Screen | File | What it shows |
| --- | --- | --- |
| Home | `app/src/screens/home.rs` | Where the app opens: the way into the library and the settings. The "Continue watching" and "Recently added" rows come with #73. |
| Library | `app/src/screens/library.rs` | Every video in the library folders, as a list. The grids of films and series come with #72. |
| Settings | `app/src/screens/settings.rs` | The library folders, the remote keys and the version. Managing sources comes with #113. |
| Player | `app/src/screens/player.rs` | The video, with the playback status and the audio and subtitles menu. See [Playback](playback.md). |

The **shell** (`app/src/shell.rs`) holds the screens in a `GtkStack`, the history of where the user has been, and the dialog layer. Screens don't know each other: each one implements the `Screen` trait, and asks for another screen through a `Navigator` with a `Route`:

```rust
navigator.go(Route::Player(media)); // forward: Back returns here
navigator.close();                  // leave this screen, as Back does
navigator.ask(prompt, on_answer);   // a question in a dialog
```

`Route` names a screen and what it shows (`Route::Player` carries the media to play). Adding a screen means adding a `Route` variant, a `ScreenId`, and a type that implements `Screen`, then registering it in `main.rs`.

| `Screen` method | Called when |
| --- | --- |
| `enter(route, arrival)` | The screen is shown, going forward or coming back with Back |
| `leave()` | The screen is hidden, or the window closes while it shows: the player stops playback here |
| `focus_first()` | The screen needs the focus and has no remembered widget |
| `key_pressed(action)` | A key arrives, before the focused widget sees it: the player takes the arrows for seeking |
| `back()` | Back is pressed: a screen can handle it itself, as the player does to close its menu |

## Remote keys

Keys are turned into remote actions in one place, `app/src/remote.rs`, so that the phone remote (#81) can send the same actions as the keyboard.

| Action | Keys |
| --- | --- |
| Up, Down, Left, Right | The arrows, and the keypad's arrows |
| Activate | Enter, keypad Enter |
| Back | Escape, Backspace, and the Back key of multimedia keyboards and remotes |
| Play / pause | Space, and the Play and Pause media keys |
| Toggle fullscreen | F11 |

Outside the player, GTK moves the focus with the arrows and activates the focused item with Enter, as everywhere in GTK. Keys with Ctrl or Alt are left to the system, and Backspace still deletes text in a text field.

## Back and the history

The shell keeps a history of routes, whose first entry is the home screen. Back, in order:

1. answers the open dialog with its cancel choice
2. lets the screen handle it, as the player closes its menu
3. returns to the previous screen
4. on the home screen, asks "Quit Phenakistiscope?", with **Cancel** focused

Started with a file to play, the app opens the home screen and then the player, so Back from the player leads home.

## Focus

The brief requires a focus that is never lost and is clearly visible from 3 metres.

- **Always visible.** GTK hides the focus until a key is pressed, and again after a click. The shell keeps it visible at all times.
- **Clearly visible.** The focused item gets a 6-pixel white outline and a lighter background (`app/src/style.css`). Text is 22 to 48 pixels high, white or light grey on near black.
- **Placed on every screen change.** Going forward, the focus moves to the screen's first item. Coming back, it returns to the item that had it, such as the video just played in the library list.
- **Never lost.** Screens that aren't shown can't take the focus, even during the crossfade between screens. If the focus is ever cleared, as when a menu closes, the shell puts it back on the dialog or the screen's first item.
- **Trapped in dialogs.** While a dialog is open, the screens behind it can't take the focus, so the arrows only move between its buttons.

## Dialogs

`app/src/shell/dialog.rs` shows one dialog at a time, centred over a dimmed screen: a heading, an optional message, and buttons that each give an answer. A `Prompt` describes it:

```rust
Prompt {
    heading: "Quit Phenakistiscope?".to_owned(),
    message: String::new(),
    choices: vec![("Cancel".to_owned(), false), ("Quit".to_owned(), true)],
    focus: 0,     // the button focused first
    cancel: false, // the answer Back gives
}
```

When the dialog closes, the focus returns to where it was before it opened.

## Screen readers

GTK exposes the widgets to Orca through AT-SPI ([ADR-0002](../adr/0002-rust-and-gtk4-for-the-tv-app.md)). On top of that:

- Each screen is a group labelled by its visible heading, so Orca names the screen when the focus enters it ("Library", "Settings"). The window title also changes to the screen's name.
- Home tiles and list rows have a label and a description ("Library", "Films and series").
- In the player, the video itself takes the focus, labelled with the media's title and described with the player's keys.
- Dialogs have the alert dialog role, labelled by their heading and described by their message.
- The library's line "12 videos." has the status role.

## Testing

- `make test` runs the unit tests of the history (`shell/history.rs`), the key mapping (`remote.rs`), the command line (`cli.rs`), media titles (`media.rs`) and the library screen's summary, plus `media-library`'s tests for finding video files.
- The screens are checked by hand, with the keyboard only: open the library, play a video, go back, open the settings, go back, then press Back on the home screen and cancel, then quit. At each step, the focus must be visible, and with Orca running (`orca --replace`), the screen and the focused item must be announced.
