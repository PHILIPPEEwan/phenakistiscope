mod gl;
mod player;
mod track_menu;
mod tracks;
mod video_view;

use anyhow::Result;
use gtk::prelude::*;
use gtk::{gdk, glib};
use player::{EventsReady, PlaybackEnd, PlaybackStatus, Player};
use std::cell::Cell;
use std::rc::Rc;
use track_menu::{Request, TrackMenu};
use video_view::VideoView;

const APP_ID: &str = "org.phenakistiscope.Phenakistiscope";
const USAGE: &str = "Usage: phenakistiscope <file-or-url>

Plays one video fullscreen.
  Space, Enter    play / pause
  Left, Right     seek 10 s back / forward
  Up, Down        audio and subtitles menu
  F11             toggle fullscreen
  Escape, Back    close the menu, or quit

Subtitle files next to the video are loaded when their name contains the
video's name (Film.en.srt, Film - French.srt), also from a Subs folder.";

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

/* Readable from across the room: large text, white on near black. */
.track-menu {
  margin: 48px;
  padding: 24px 32px;
  border-radius: 16px;
  background-color: rgba(0, 0, 0, 0.85);
  color: white;
  font-size: 28px;
}

.track-menu .heading {
  font-size: 32px;
  font-weight: bold;
}

.track-menu checkbutton,
.track-menu scale {
  padding: 8px 12px;
  border-radius: 8px;
}

.track-menu scale {
  min-width: 360px;
}

/* One choice per section, so round marks, sized for the text. */
.track-menu check {
  min-width: 24px;
  min-height: 24px;
  margin-right: 12px;
  border-radius: 50%;
}

.track-menu scale value {
  color: white;
}

/* The focus must be obvious from 3 metres away. */
.track-menu checkbutton:focus-visible,
.track-menu scale:focus-visible {
  outline: 4px solid white;
  outline-offset: 2px;
  background-color: rgba(255, 255, 255, 0.2);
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
    // Dark widgets suit a screen watched in a dark room, and match the panels
    // drawn over the video.
    if let Some(settings) = gtk::Settings::default() {
        prefer_dark(&settings);
    }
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
    let menu = TrackMenu::new(move |request| {
        let result = match request {
            Request::SelectTrack(kind, id) => player.select_track(kind, id),
            Request::SubtitleScale(scale) => player.set_subtitle_scale(scale),
            Request::SubtitleDelay(delay) => player.set_subtitle_delay(delay),
        };
        if let Err(error) = result {
            log::warn!("{request:?} failed: {error}");
        }
    });
    let overlay = gtk::Overlay::builder().child(video.widget()).build();
    overlay.add_overlay(&status);
    overlay.add_overlay(menu.widget());

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Phenakistiscope")
        .default_width(1280)
        .default_height(720)
        .child(&overlay)
        .build();
    window.add_controller(remote_keys(player, &window, menu.clone()));
    // Closing the window destroys the video's render context, which mpv must not
    // lose in the middle of playback.
    window.connect_close_request(move |_| {
        if let Err(error) = player.stop() {
            log::warn!("cannot stop playback: {error}");
        }
        glib::Propagation::Proceed
    });

    show_playback(player, events_ready, &status, menu, exit.clone());
    window.fullscreen();
    window.present();
    Ok(())
}

/// GTK 4.20 replaced gtk-application-prefer-dark-theme with an enum setting,
/// and warns when the old one is used. The app builds against an older GTK
/// API, so the new setting is looked up by name.
fn prefer_dark(settings: &gtk::Settings) {
    const COLOR_SCHEME: &str = "gtk-interface-color-scheme";
    let dark = settings
        .find_property(COLOR_SCHEME)
        .and_then(|property| glib::EnumClass::with_type(property.value_type()))
        .and_then(|scheme| scheme.to_value_by_nick("dark"));
    match dark {
        Some(dark) => settings.set_property_from_value(COLOR_SCHEME, &dark),
        None => settings.set_gtk_application_prefer_dark_theme(true),
    }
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
    menu: TrackMenu,
) -> gtk::EventControllerKey {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let window = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::F11 {
            if let Some(window) = window.upgrade() {
                window.set_fullscreened(!window.is_fullscreen());
            }
            return glib::Propagation::Stop;
        }
        if menu.is_open() {
            // GTK moves the focus between the menu's rows and activates them;
            // only Back is ours.
            if matches!(key, gdk::Key::Escape | gdk::Key::BackSpace) {
                menu.close();
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }

        let result = match key {
            gdk::Key::space | gdk::Key::Return | gdk::Key::KP_Enter => player.toggle_pause(),
            gdk::Key::Left => player.seek(-10.0),
            gdk::Key::Right => player.seek(10.0),
            gdk::Key::Up | gdk::Key::Down => {
                menu.open();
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
    menu: TrackMenu,
    exit: Exit,
) {
    let status_label = status_label.downgrade();
    glib::spawn_future_local(async move {
        let mut status = PlaybackStatus::default();
        let mut covered = None;
        while events_ready.recv().await.is_ok() {
            let ended = player.process_events(&mut status);
            if let Some(label) = status_label.upgrade() {
                label.set_text(&status.summary());
                // The label sits on the video: subtitles under it would be
                // dimmed by its background. Its share of the height changes
                // with the window, as when going fullscreen.
                if let Some(share) = covered_share(&label)
                    && covered != Some(share)
                {
                    covered = Some(share);
                    if let Err(error) = player.keep_subtitles_above(share) {
                        log::warn!("cannot move the subtitles: {error}");
                    }
                }
            }
            menu.update(&status.tracks, status.subtitles);
            if let Some(end) = ended {
                exit.quit(end);
                break;
            }
        }
    });
}

/// The share of its parent's height that `widget` covers, from its top to the
/// parent's bottom; None before it is laid out.
fn covered_share(widget: &impl IsA<gtk::Widget>) -> Option<f64> {
    let parent = widget.parent()?;
    let height = f64::from(parent.height());
    let bounds = widget.compute_bounds(&parent)?;
    (height > 0.0 && bounds.height() > 0.0).then(|| (height - f64::from(bounds.y())) / height)
}
