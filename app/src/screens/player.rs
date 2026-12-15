//! The player screen: the video, fullscreen, with the playback status and the
//! audio and subtitles menu over it.
//!
//! Playback starts when the screen opens, from where the user stopped if they
//! choose to resume, and stops when it closes. The position is saved while
//! the video plays and when it stops. When an episode ends, the next one
//! starts after a countdown; anything else returns to the screen before.

mod prompts;
mod session;

use crate::media::Media;
use crate::player::{EventsReady, PlaybackEnd, PlaybackStatus, Player};
use crate::remote::Action;
use crate::shell::{Arrival, Navigator, Prompt, Route, Screen};
use crate::track_menu::{Request, TrackMenu};
use crate::video_view::VideoView;
use gtk::accessible::Property;
use gtk::prelude::*;
use gtk::{gio, glib};
use media_library::episodes::find_next_episode;
use media_library::positions::PositionStore;
use media_library::resume::{Decision, ResumePolicy};
use prompts::{NEXT_EPISODE_DELAY, NextChoice, ResumeChoice};
use session::Session;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// Read by screen readers when the video gets the focus.
const KEYS_HELP: &str = "Enter: play or pause. Left, Right: seek. Up, Down: audio and subtitles.";
/// How far Left and Right seek, in seconds.
const SEEK_STEP: f64 = 10.0;

/// The resume points, shared with whatever else reads them.
pub type Positions = Rc<RefCell<dyn PositionStore>>;

pub struct PlayerScreen {
    inner: Rc<Inner>,
}

struct Inner {
    player: &'static Player,
    navigator: Navigator,
    positions: Positions,
    policy: ResumePolicy,
    root: gtk::Overlay,
    video: VideoView,
    status_label: gtk::Label,
    menu: TrackMenu,
    status: RefCell<PlaybackStatus>,
    /// The media playing, or waiting for the video surface.
    session: RefCell<Option<Session>>,
    /// The title of the media the screen was opened for, kept after playback
    /// stops.
    title: RefCell<String>,
    /// Whether the session's media was handed to mpv already.
    loaded: Cell<bool>,
    /// The share of the video the status label covers, last given to mpv.
    covered: Cell<Option<f64>>,
}

impl PlayerScreen {
    pub fn new(
        player: &'static Player,
        events_ready: EventsReady,
        navigator: &Navigator,
        positions: Positions,
    ) -> Self {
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
                positions,
                policy: ResumePolicy::default(),
                root,
                video,
                status_label,
                menu,
                status: RefCell::default(),
                session: RefCell::default(),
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
    /// Offers to resume `media` if the user stopped in the middle of it, then
    /// plays it.
    fn open(self: &Rc<Self>, media: Media) {
        let point = self.positions.borrow().resume_point(media.location());
        let Some(point) = point.filter(|point| {
            matches!(
                self.policy.decide(point.position, point.duration),
                Decision::Save(_)
            )
        }) else {
            self.play(media, None);
            return;
        };

        let resume_at = self.policy.start_position(&point);
        let weak = Rc::downgrade(self);
        let navigator = self.navigator.clone();
        self.navigator.ask(
            prompts::resume(media.title(), &point, resume_at),
            move |choice| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                match choice {
                    ResumeChoice::Resume => inner.play(media, Some(resume_at)),
                    ResumeChoice::StartOver => inner.play(media, None),
                    ResumeChoice::Cancel => navigator.close(),
                }
            },
        );
    }

    /// Starts a session for `media`, from `start` seconds in.
    fn play(self: &Rc<Self>, media: Media, start: Option<f64>) {
        if let Some(path) = media.path() {
            self.look_for_next_episode(media.location().to_owned(), path);
        }
        *self.session.borrow_mut() = Some(Session::new(media, start, self.policy));
        self.load_pending();
    }

    /// Looks for the episode after this one on a background thread, as the
    /// folders may be on a slow disk.
    fn look_for_next_episode(self: &Rc<Self>, location: String, path: PathBuf) {
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let next = gio::spawn_blocking(move || find_next_episode(&path))
                .await
                .ok()
                .flatten();
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let mut session = inner.session.borrow_mut();
            // The user may have moved on to another media meanwhile.
            if let Some(session) = session
                .as_mut()
                .filter(|session| session.media().location() == location)
            {
                session.set_next(next.as_deref().and_then(Media::from_path));
            }
        });
    }

    /// Hands the session's media to mpv, once the video surface exists.
    fn load_pending(&self) {
        let request = self
            .session
            .borrow()
            .as_ref()
            .map(|session| (session.media().location().to_owned(), session.start()));
        let Some((location, start)) = request else {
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
        if let Err(error) = self.player.load(&location, start) {
            log::error!("cannot load {location}: {error}");
            self.failed();
        }
    }

    /// Stops playback and saves where it stopped.
    fn stop(&self) {
        let session = self.session.take();
        if let Some(mut session) = session
            && self.loaded.get()
            && let Some(decision) = session.stopped(&self.status.borrow())
        {
            self.store(session.media(), decision);
        }
        self.halt();
    }

    /// Stops playback without touching the saved position, as when the file
    /// could not be played.
    fn halt(&self) {
        self.session.take();
        if self.loaded.replace(false)
            && let Err(error) = self.player.stop()
        {
            log::warn!("cannot stop playback: {error}");
        }
    }

    fn store(&self, media: &Media, decision: Decision) {
        let stored = self
            .positions
            .borrow_mut()
            .apply(media.location(), decision);
        if let Err(error) = stored {
            log::warn!("{}: {error}", media.location());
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
        if !self.loaded.get() {
            return;
        }
        self.save_progress();
        match ended {
            // An end that arrives before mpv opened the file belongs to the
            // file before.
            Some(PlaybackEnd::Finished) if self.status.borrow().loaded => self.finished(),
            Some(PlaybackEnd::Failed) => self.failed(),
            _ => {}
        }
    }

    fn save_progress(&self) {
        let progress = {
            let mut session = self.session.borrow_mut();
            session.as_mut().and_then(|session| {
                let decision = session.observe(&self.status.borrow())?;
                Some((session.media().clone(), decision))
            })
        };
        if let Some((media, decision)) = progress {
            self.store(&media, decision);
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

    /// The media played to its end: nothing is left to resume, and an episode
    /// is followed by the next one.
    fn finished(&self) {
        let session = self.session.take();
        self.halt();
        let Some(session) = session else {
            return;
        };
        self.store(session.media(), Decision::Forget);
        match session.next() {
            Some(next) => self.offer_next_episode(next.clone()),
            None => self.navigator.close(),
        }
    }

    /// Plays `next` after a countdown, unless the user stops it.
    fn offer_next_episode(&self, next: Media) {
        let navigator = self.navigator.clone();
        let prompt = prompts::next_episode(next.title());
        let answered = move |choice| match choice {
            NextChoice::PlayNow => navigator.replace(Route::Player(next)),
            NextChoice::Stop => navigator.close(),
        };
        let Some(dialog) = self.navigator.ask(prompt, answered) else {
            return;
        };
        let remaining = Cell::new(NEXT_EPISODE_DELAY);
        glib::timeout_add_local(Duration::from_secs(1), move || {
            if !dialog.is_open() {
                return glib::ControlFlow::Break;
            }
            remaining.set(remaining.get().saturating_sub(1));
            if remaining.get() == 0 {
                dialog.answer(NextChoice::PlayNow);
                return glib::ControlFlow::Break;
            }
            dialog.set_message(&prompts::starts_in(remaining.get()));
            glib::ControlFlow::Continue
        });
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
        self.halt();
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
        inner.open(media.clone());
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
