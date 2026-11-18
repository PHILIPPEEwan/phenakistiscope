mod gl;
mod player;
mod video_view;

use anyhow::Result;
use gtk::prelude::*;
use gtk::{gdk, glib};
use player::{EventsReady, PlaybackEnd, PlaybackStatus, Player};
use std::cell::Cell;
use std::rc::Rc;
use video_view::VideoView;

const APP_ID: &str = "org.phenakistiscope.Phenakistiscope";
const USAGE: &str = "Usage: phenakistiscope <file-or-url>

Plays one video fullscreen.
  Space, Enter    play / pause
  Left, Right     seek 10 s back / forward
  Down, Up        seek 1 min back / forward
  F11             toggle fullscreen
  Escape, Back    quit";

const STYLE: &str = "
window {
  background-color: black;
}

.playback-status {
  margin: 48px;
  padding: 16px 28px;
  border-radius: 12px;
  background-color: rgba(0, 0, 0, 0.75);
  color: white;
  font-size: 32px;
}
";

fn main() -> glib::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let media = match std::env::args_os()
        .nth(1)
        .map(|argument| argument.into_string())
    {
        Some(Ok(help)) if help == "-h" || help == "--help" => {
            println!("{USAGE}");
            return glib::ExitCode::SUCCESS;
        }
        Some(Ok(media)) => media,
        Some(Err(argument)) => {
            eprintln!("phenakistiscope: {argument:?} is not valid UTF-8");
            return glib::ExitCode::FAILURE;
        }
        None => {
            eprintln!("{USAGE}");
            return glib::ExitCode::FAILURE;
        }
    };

    let app = gtk::Application::builder().application_id(APP_ID).build();
    let exit = Exit::new(&app);
    app.connect_activate({
        let exit = exit.clone();
        move |app| {
            if let Err(error) = build_ui(app, &media, &exit) {
                log::error!("{error:#}");
                exit.quit(PlaybackEnd::Failed);
            }
        }
    });
    let code = app.run_with_args::<&str>(&[]);
    if exit.failed() {
        glib::ExitCode::FAILURE
    } else {
        code
    }
}

/// Quits the application and remembers whether it stopped because of an error,
/// so the process exit code reports it.
#[derive(Clone)]
struct Exit {
    app: glib::WeakRef<gtk::Application>,
    failed: Rc<Cell<bool>>,
}

impl Exit {
    fn new(app: &gtk::Application) -> Self {
        Self {
            app: app.downgrade(),
            failed: Rc::default(),
        }
    }

    fn quit(&self, end: PlaybackEnd) {
        if end == PlaybackEnd::Failed {
            self.failed.set(true);
        }
        if let Some(app) = self.app.upgrade() {
            app.quit();
        }
    }

    fn failed(&self) -> bool {
        self.failed.get()
    }
}

fn build_ui(app: &gtk::Application, media: &str, exit: &Exit) -> Result<()> {
    load_style();
    let (player, events_ready) = Player::new()?;

    let status = gtk::Label::builder()
        .css_classes(["playback-status"])
        .halign(gtk::Align::Start)
        .valign(gtk::Align::End)
        .build();
    let video = VideoView::new(player, {
        let exit = exit.clone();
        let media = media.to_owned();
        move || {
            if let Err(error) = player.load(&media) {
                log::error!("cannot load {media}: {error}");
                exit.quit(PlaybackEnd::Failed);
            }
        }
    });
    let overlay = gtk::Overlay::builder().child(video.widget()).build();
    overlay.add_overlay(&status);

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Phenakistiscope")
        .default_width(1280)
        .default_height(720)
        .child(&overlay)
        .build();
    window.add_controller(remote_keys(player, &window));
    // Closing the window destroys the video's render context, which mpv must not
    // lose in the middle of playback.
    window.connect_close_request(move |_| {
        if let Err(error) = player.stop() {
            log::warn!("cannot stop playback: {error}");
        }
        glib::Propagation::Proceed
    });

    show_playback(player, events_ready, &status, exit.clone());
    window.fullscreen();
    window.present();
    Ok(())
}

fn load_style() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(STYLE);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Arrow keys, Enter and Back only, like a TV remote.
fn remote_keys(
    player: &'static Player,
    window: &gtk::ApplicationWindow,
) -> gtk::EventControllerKey {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let window = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        let result = match key {
            gdk::Key::space | gdk::Key::Return | gdk::Key::KP_Enter => player.toggle_pause(),
            gdk::Key::Left => player.seek(-10.0),
            gdk::Key::Right => player.seek(10.0),
            gdk::Key::Down => player.seek(-60.0),
            gdk::Key::Up => player.seek(60.0),
            gdk::Key::F11 => {
                if let Some(window) = window.upgrade() {
                    window.set_fullscreened(!window.is_fullscreen());
                }
                Ok(())
            }
            gdk::Key::Escape | gdk::Key::BackSpace => {
                if let Some(window) = window.upgrade() {
                    window.close();
                }
                Ok(())
            }
            _ => return glib::Propagation::Proceed,
        };
        if let Err(error) = result {
            log::warn!("{key:?} failed: {error}");
        }
        glib::Propagation::Stop
    });
    keys
}

fn show_playback(
    player: &'static Player,
    events_ready: EventsReady,
    status_label: &gtk::Label,
    exit: Exit,
) {
    let status_label = status_label.downgrade();
    glib::spawn_future_local(async move {
        let mut status = PlaybackStatus::default();
        while events_ready.recv().await.is_ok() {
            let ended = player.process_events(&mut status);
            if let Some(label) = status_label.upgrade() {
                label.set_text(&status.summary());
            }
            if let Some(end) = ended {
                exit.quit(end);
                break;
            }
        }
    });
}
