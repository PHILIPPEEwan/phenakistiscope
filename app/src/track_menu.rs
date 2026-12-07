//! The "Audio and subtitles" panel shown over the video. It chooses the audio
//! track and the subtitles, and adjusts the subtitles' size and delay, with the
//! arrows, Enter and Back only.
//!
//! It is built from standard GTK widgets (radio buttons and sliders, in groups
//! named by their headings), so screen readers announce each row, its state and
//! its group. It never talks to mpv itself: it asks for changes through
//! [`Request`], and shows mpv's state when given it through [`TrackMenu::update`].
//!
//! The rows are not a GTK radio group: in a group, every arrow key would select
//! the next track, switching the audio at each step. On a TV, the arrows move
//! the focus and Enter chooses, so the rows are separate check buttons that
//! present themselves as radio buttons, and the menu keeps one checked.

use crate::tracks::{
    SUBTITLE_DELAY_SECONDS, SUBTITLE_DELAY_STEP, SUBTITLE_SCALE_PERCENT, SUBTITLE_SCALE_STEP,
    SubtitleAdjustments, TrackKind, Tracks, format_subtitle_delay, format_subtitle_scale,
};
use gtk::accessible::{Property, Relation};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::ops::RangeInclusive;
use std::rc::{Rc, Weak};

/// A change the user asked for in the menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Request {
    /// `None` turns this kind of track off.
    SelectTrack(TrackKind, Option<i64>),
    /// A factor of the normal size.
    SubtitleScale(f64),
    /// In seconds; positive shows subtitles later.
    SubtitleDelay(f64),
}

/// Cheap to clone: every clone is the same menu.
#[derive(Clone)]
pub struct TrackMenu {
    inner: Rc<Inner>,
}

struct Inner {
    root: gtk::ScrolledWindow,
    audio: TrackSection,
    subtitles: TrackSection,
    scale: gtk::Scale,
    delay: gtk::Scale,
    /// What the menu shows, so that unchanged updates cost nothing.
    shown: RefCell<Option<(Tracks, SubtitleAdjustments)>>,
    /// Set while the menu shows mpv's state, so that it is not taken for the
    /// user's choice.
    syncing: Cell<bool>,
    on_request: Box<dyn Fn(Request)>,
}

impl TrackMenu {
    pub fn new(on_request: impl Fn(Request) + 'static) -> Self {
        let audio = TrackSection::new(TrackKind::Audio, "Audio");
        let subtitles = TrackSection::new(TrackKind::Subtitle, "Subtitles");
        let scale = slider(
            SUBTITLE_SCALE_PERCENT,
            SUBTITLE_SCALE_STEP,
            0,
            format_subtitle_scale,
        );
        let delay = slider(
            SUBTITLE_DELAY_SECONDS,
            SUBTITLE_DELAY_STEP,
            1,
            format_subtitle_delay,
        );
        subtitles.container.append(&labelled_row("Size", &scale));
        subtitles.container.append(&labelled_row("Delay", &delay));

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .build();
        content.append(&audio.container);
        content.append(&subtitles.container);
        let root = gtk::ScrolledWindow::builder()
            .child(&content)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            .max_content_height(600)
            .halign(gtk::Align::End)
            .valign(gtk::Align::Center)
            .css_classes(["track-menu"])
            .visible(false)
            .build();
        root.update_property(&[Property::Label("Audio and subtitles")]);

        let inner = Rc::new(Inner {
            root,
            audio,
            subtitles,
            scale,
            delay,
            shown: RefCell::default(),
            syncing: Cell::new(false),
            on_request: Box::new(on_request),
        });
        connect_slider(&inner, &inner.scale, |percent| {
            Request::SubtitleScale(percent / 100.0)
        });
        connect_slider(&inner, &inner.delay, Request::SubtitleDelay);
        Self { inner }
    }

    /// The widget to overlay on the video.
    pub fn widget(&self) -> &gtk::Widget {
        self.inner.root.upcast_ref()
    }

    pub fn is_open(&self) -> bool {
        self.inner.root.is_visible()
    }

    /// Shows the menu, with the focus on the audio track playing.
    pub fn open(&self) {
        let inner = &self.inner;
        inner.root.set_visible(true);
        if !inner.audio.focus_selected() {
            inner.subtitles.focus_selected();
        }
        if let Some(window) = inner.root.root().and_downcast::<gtk::Window>() {
            window.set_focus_visible(true);
        }
    }

    pub fn close(&self) {
        let root = &self.inner.root;
        root.set_visible(false);
        if let Some(window) = root.root() {
            window.set_focus(None::<&gtk::Widget>);
        }
    }

    /// Shows mpv's current tracks and subtitle adjustments.
    pub fn update(&self, tracks: &Tracks, subtitles: SubtitleAdjustments) {
        let inner = &self.inner;
        if matches!(&*inner.shown.borrow(), Some((shown_tracks, shown_subtitles))
            if shown_tracks == tracks && *shown_subtitles == subtitles)
        {
            return;
        }

        inner.syncing.set(true);
        inner.audio.show(tracks, inner);
        inner.subtitles.show(tracks, inner);
        inner.scale.set_value(subtitles.scale * 100.0);
        inner.delay.set_value(subtitles.delay);
        // Size and delay mean nothing without subtitles, and insensitive
        // sliders are skipped by the focus.
        let has_subtitles = tracks.selected(TrackKind::Subtitle).is_some();
        inner.scale.set_sensitive(has_subtitles);
        inner.delay.set_sensitive(has_subtitles);
        inner.syncing.set(false);

        *inner.shown.borrow_mut() = Some((tracks.clone(), subtitles));
    }
}

impl Inner {
    fn section(&self, kind: TrackKind) -> &TrackSection {
        match kind {
            TrackKind::Audio => &self.audio,
            TrackKind::Subtitle => &self.subtitles,
        }
    }
}

/// A heading and one radio button for each track of a kind.
struct TrackSection {
    kind: TrackKind,
    container: gtk::Box,
    rows: gtk::Box,
    /// The labels the rows were built from: rows are rebuilt only when they
    /// change, so that the focus stays where it is.
    labels: RefCell<Vec<(Option<i64>, String)>>,
    buttons: RefCell<Vec<(Option<i64>, gtk::CheckButton)>>,
}

impl TrackSection {
    fn new(kind: TrackKind, title: &str) -> Self {
        let heading = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .css_classes(["heading"])
            .accessible_role(gtk::AccessibleRole::Heading)
            .build();
        let rows = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .accessible_role(gtk::AccessibleRole::RadioGroup)
            .build();
        rows.update_relation(&[Relation::LabelledBy(&[heading.upcast_ref()])]);
        let container = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .accessible_role(gtk::AccessibleRole::Group)
            .build();
        container.update_relation(&[Relation::LabelledBy(&[heading.upcast_ref()])]);
        container.append(&heading);
        container.append(&rows);
        Self {
            kind,
            container,
            rows,
            labels: RefCell::default(),
            buttons: RefCell::default(),
        }
    }

    fn show(&self, tracks: &Tracks, menu: &Rc<Inner>) {
        let mut labels: Vec<_> = tracks
            .labels(self.kind)
            .into_iter()
            .map(|(id, label)| (Some(id), label))
            .collect();
        if self.kind == TrackKind::Subtitle {
            labels.insert(0, (None, "Off".to_owned()));
        }
        if *self.labels.borrow() != labels {
            self.rebuild(&labels, &Rc::downgrade(menu));
            *self.labels.borrow_mut() = labels;
        }
        self.check_only(tracks.selected(self.kind), &menu.syncing);
    }

    /// Checks the row of `selected` and unchecks the others, without taking
    /// it for the user's choice.
    fn check_only(&self, selected: Option<i64>, syncing: &Cell<bool>) {
        let was_syncing = syncing.replace(true);
        for (id, button) in self.buttons.borrow().iter() {
            button.set_active(*id == selected);
        }
        syncing.set(was_syncing);
    }

    fn rebuild(&self, labels: &[(Option<i64>, String)], menu: &Weak<Inner>) {
        let had_focus = self.rows.focus_child().is_some();
        while let Some(row) = self.rows.first_child() {
            self.rows.remove(&row);
        }

        let mut buttons = Vec::with_capacity(labels.len());
        for (id, label) in labels {
            let button = gtk::CheckButton::builder()
                .label(label)
                .accessible_role(gtk::AccessibleRole::Radio)
                .build();
            let (kind, id, menu) = (self.kind, *id, menu.clone());
            button.connect_toggled(move |button| {
                let Some(menu) = menu.upgrade() else {
                    return;
                };
                if menu.syncing.get() {
                    return;
                }
                if button.is_active() {
                    menu.section(kind).check_only(id, &menu.syncing);
                    // Show mpv's state again at the next update, even if the
                    // change fails and mpv's tracks stay the same.
                    menu.shown.take();
                    (menu.on_request)(Request::SelectTrack(kind, id));
                } else {
                    // Enter on the track already chosen keeps it chosen, as a
                    // radio button does.
                    menu.syncing.set(true);
                    button.set_active(true);
                    menu.syncing.set(false);
                }
            });
            self.rows.append(&button);
            buttons.push((id, button));
        }
        if buttons.is_empty() {
            self.rows.append(
                &gtk::Label::builder()
                    .label("No audio track")
                    .xalign(0.0)
                    .build(),
            );
        }
        *self.buttons.borrow_mut() = buttons;

        if had_focus {
            self.focus_selected();
        }
    }

    /// Puts the focus on the selected row, or the first one. Returns whether
    /// the section had a row to focus.
    fn focus_selected(&self) -> bool {
        let buttons = self.buttons.borrow();
        buttons
            .iter()
            .find(|(_, button)| button.is_active())
            .or_else(|| buttons.first())
            .is_some_and(|(_, button)| button.grab_focus())
    }
}

fn slider(
    range: RangeInclusive<f64>,
    step: f64,
    digits: i32,
    format: fn(f64) -> String,
) -> gtk::Scale {
    let adjustment = gtk::Adjustment::new(
        *range.start(),
        *range.start(),
        *range.end(),
        step,
        step * 5.0,
        0.0,
    );
    let scale = gtk::Scale::builder()
        .adjustment(&adjustment)
        .digits(digits)
        .round_digits(digits)
        .draw_value(true)
        .value_pos(gtk::PositionType::Right)
        .hexpand(true)
        .build();
    scale.set_format_value_func(move |_, value| format(value));
    scale.connect_value_changed(move |scale| {
        // Screen readers read this instead of the bare number.
        scale.update_property(&[Property::ValueText(&format(scale.value()))]);
    });
    leave_vertical_arrows_to_navigation(&scale);
    scale
}

fn connect_slider(inner: &Rc<Inner>, scale: &gtk::Scale, request: fn(f64) -> Request) {
    let menu = Rc::downgrade(inner);
    scale.connect_value_changed(move |scale| {
        if let Some(menu) = menu.upgrade()
            && !menu.syncing.get()
        {
            (menu.on_request)(request(scale.value()));
        }
    });
}

/// A slider changes its value with every arrow key. In the menu, Up and Down
/// must move between rows instead, as they do everywhere else.
fn leave_vertical_arrows_to_navigation(scale: &gtk::Scale) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let scale_ref = scale.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        let direction = match key {
            gdk::Key::Up | gdk::Key::KP_Up => gtk::DirectionType::Up,
            gdk::Key::Down | gdk::Key::KP_Down => gtk::DirectionType::Down,
            _ => return glib::Propagation::Proceed,
        };
        if let Some(window) = scale_ref.upgrade().and_then(|scale| scale.root()) {
            window.child_focus(direction);
        }
        glib::Propagation::Stop
    });
    scale.add_controller(keys);
}

fn labelled_row(title: &str, control: &gtk::Scale) -> gtk::Box {
    let label = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .width_chars(6)
        .build();
    control.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
    let row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(16)
        .build();
    row.append(&label);
    row.append(control);
    row
}
