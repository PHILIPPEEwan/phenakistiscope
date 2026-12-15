//! The player screen: the video, fullscreen, with the playback status and the
//! audio and subtitles menu over it.
//!
//! Playback starts when the screen opens and stops when it closes. When the
//! video ends, the screen goes back to where the user came from.

use crate::media::Media;
use crate::player::{EventsReady, PlaybackEnd, PlaybackStatus, Player};
use crate::remote::Action;
use crate::shell::{Arrival, Navigator, Prompt, Route, Screen};
use crate::track_menu::{Request, TrackMenu};
use crate::video_view::VideoView;
use gtk::accessible::Property;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// Read by screen readers when the video gets the focus.
const KEYS_HELP: &str = "Enter: play or pause. Left, Right: seek. Up, Down: audio and subtitles.";
/// How far Left and Right seek, in seconds.
const SEEK_STEP: f64 = 10.0;

pub struct PlayerScreen {
    inner: Rc<Inner>,
}

struct Inner {
    player: &'static Player,
    navigator: Navigator,
    root: gtk::Overlay,
    video: VideoView,
    status_label: gtk::Label,
    menu: TrackMenu,
    status: RefCell<PlaybackStatus>,
    /// The media playing, or waiting for the video surface.
    current: RefCell<Option<Media>>,
    /// The title of the media the screen was opened for, kept after playback
    /// stops.
    title: RefCell<String>,
    /// Whether `current` was handed to mpv already.
    loaded: Cell<bool>,
    /// The share of the video the status label covers, last given to mpv.
    covered: Cell<Option<f64>>,
}

impl PlayerScreen {
    pub fn new(player: &'static Player, events_ready: EventsReady, navigator: &Navigator) -> Self {
        let inner = Rc::new_cyclic(|weak: &Weak<Inner>| {
            let on_change = || {
                let weak = weak.clone();
                move || {
                    if let Some(inner) = weak.upgrade() {
                        inner.load_pending();
                    }
                }
            };
            let video = VideoView::new(player, on_change(), on_change());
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
            let status_label = gtk::Label::builder()
                .css_classes(["playback-status"])
                .halign(gtk::Align::Start)
                .valign(gtk::Align::End)
                .build();
            let root = gtk::Overlay::builder()
                .child(video.widget())
                .css_classes(["player"])
                .build();
            root.add_overlay(&status_label);
            root.add_overlay(menu.widget());
            Inner {
                player,
                navigator: navigator.clone(),
                root,
                video,
                status_label,
                menu,
                status: RefCell::default(),
                current: RefCell::default(),
                title: RefCell::default(),
                loaded: Cell::new(false),
                covered: Cell::new(None),
            }
        });
        follow_playback(Rc::downgrade(&inner), events_ready);
        Self { inner }
    }
}

impl Inner {
    /// Hands the current media to mpv, once the video surface exists.
    fn load_pending(&self) {
        let Some(media) = self.current.borrow().clone() else {
            return;
        };
        if self.video.has_failed() {
            self.cannot_show_video();
            return;
        }
        if self.loaded.get() || !self.video.is_ready() {
            return;
        }
        self.loaded.set(true);
        if let Err(error) = self.player.load(media.location()) {
            log::error!("cannot load {}: {error}", media.location());
            self.failed();
        }
    }

    /// Stops playback, if anything plays.
    fn stop(&self) {
        let had_media = self.current.take().is_some();
        if had_media
            && self.loaded.replace(false)
            && let Err(error) = self.player.stop()
        {
            log::warn!("cannot stop playback: {error}");
        }
    }

    /// Applies mpv's latest events to the screen.
    fn update(&self) {
        let ended = {
            let mut status = self.status.borrow_mut();
            let ended = self.player.process_events(&mut status);
            self.status_label.set_text(&status.summary());
            self.menu.update(&status.tracks, status.subtitles);
            ended
        };
        self.keep_subtitles_visible();
        // An end that arrives after the screen stopped playback, or before a
        // new media was handed to mpv, belongs to the media before.
        if !self.loaded.get() {
            return;
        }
        match ended {
            Some(PlaybackEnd::Finished) => self.finished(),
            Some(PlaybackEnd::Failed) => self.failed(),
            None => {}
        }
    }

    /// The status label sits on the video: subtitles under it would be dimmed
    /// by its background. Its share of the height changes with the window, as
    /// when going fullscreen.
    fn keep_subtitles_visible(&self) {
        if let Some(share) = covered_share(&self.status_label)
            && self.covered.get() != Some(share)
        {
            self.covered.set(Some(share));
            if let Err(error) = self.player.keep_subtitles_above(share) {
                log::warn!("cannot move the subtitles: {error}");
            }
        }
    }

    fn finished(&self) {
        self.stop();
        self.navigator.close();
    }

    fn failed(&self) {
        let title = self.title.borrow().clone();
        self.give_up(
            "This video can't be played",
            format!(
                "{title} could not be opened. The file may have moved, be \
                 damaged, or use a format the player can't read."
            ),
        );
    }

    fn cannot_show_video(&self) {
        self.give_up(
            "Video can't be shown",
            "The graphics driver could not set up video drawing (OpenGL). The \
             app's log says why."
                .to_owned(),
        );
    }

    /// Stops, explains why, and returns to the screen before once the user
    /// has read it.
    fn give_up(&self, heading: &str, message: String) {
        self.stop();
        let navigator = self.navigator.clone();
        self.navigator.ask(
            Prompt {
                heading: heading.to_owned(),
                message,
                choices: vec![("Back".to_owned(), ())],
                focus: 0,
                cancel: (),
            },
            move |()| navigator.close(),
        );
    }

    fn perform(&self, action: Action) -> glib::Propagation {
        let result = match action {
            Action::PlayPause | Action::Activate => self.player.toggle_pause(),
            Action::Left => self.player.seek(-SEEK_STEP),
            Action::Right => self.player.seek(SEEK_STEP),
            Action::Up | Action::Down => {
                self.menu.open();
                Ok(())
            }
            Action::Back | Action::ToggleFullscreen => return glib::Propagation::Proceed,
        };
        if let Err(error) = result {
            log::warn!("{action:?} failed: {error}");
        }
        glib::Propagation::Stop
    }
}

impl Screen for PlayerScreen {
    fn widget(&self) -> gtk::Widget {
        self.inner.root.clone().upcast()
    }

    fn title(&self) -> String {
        self.inner.title.borrow().clone()
    }

    fn enter(&self, route: &Route, _arrival: Arrival) {
        let Route::Player(media) = route else {
            return;
        };
        let inner = &self.inner;
        inner.stop();
        inner.menu.close();
        *inner.status.borrow_mut() = PlaybackStatus::default();
        inner.status_label.set_text("");
        inner.video.widget().update_property(&[
            Property::Label(media.title()),
            Property::Description(KEYS_HELP),
        ]);
        media.title().clone_into(&mut inner.title.borrow_mut());
        *inner.current.borrow_mut() = Some(media.clone());
        inner.load_pending();
    }

    fn leave(&self) {
        self.inner.menu.close();
        self.inner.stop();
    }

    fn focus_first(&self) -> bool {
        self.inner.video.widget().grab_focus()
    }

    fn key_pressed(&self, action: Action) -> glib::Propagation {
        if self.inner.menu.is_open() {
            // GTK moves the focus between the menu's rows and activates them.
            return glib::Propagation::Proceed;
        }
        self.inner.perform(action)
    }

    fn back(&self) -> bool {
        if !self.inner.menu.is_open() {
            return false;
        }
        self.inner.menu.close();
        self.inner.video.widget().grab_focus();
        true
    }
}

/// Applies mpv's events to the screen for as long as the app runs.
fn follow_playback(screen: Weak<Inner>, events_ready: EventsReady) {
    glib::spawn_future_local(async move {
        while events_ready.recv().await.is_ok() {
            let Some(inner) = screen.upgrade() else {
                break;
            };
            inner.update();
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
