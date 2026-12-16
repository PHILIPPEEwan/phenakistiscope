//! The screens of the TV app, and the layout they share.

mod home;
mod library;
mod player;
mod settings;

pub use home::HomeScreen;
pub use library::LibraryScreen;
pub use player::{PlayerScreen, Positions};
pub use settings::SettingsScreen;

use gtk::accessible::{Property, Relation};
use gtk::prelude::*;

/// A screen's frame: its heading at the top, and the screen's content under
/// it. Screen readers announce the heading when the focus enters the screen.
struct Frame {
    root: gtk::Box,
}

impl Frame {
    fn new(title: &str) -> Self {
        let heading = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .css_classes(["screen-heading"])
            .accessible_role(gtk::AccessibleRole::Heading)
            .build();
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(32)
            .css_classes(["screen"])
            .accessible_role(gtk::AccessibleRole::Group)
            .build();
        root.update_relation(&[Relation::LabelledBy(&[heading.upcast_ref()])]);
        root.append(&heading);
        Self { root }
    }

    fn append(&self, child: &impl IsA<gtk::Widget>) {
        self.root.append(child);
    }

    fn widget(&self) -> gtk::Widget {
        self.root.clone().upcast()
    }
}

/// A large button with a title and a line under it, as on the home screen.
fn tile(title: &str, caption: &str) -> gtk::Button {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .valign(gtk::Align::Center)
        .build();
    content.append(
        &gtk::Label::builder()
            .label(title)
            .css_classes(["tile-title"])
            .build(),
    );
    content.append(
        &gtk::Label::builder()
            .label(caption)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["tile-caption"])
            .build(),
    );
    let button = gtk::Button::builder()
        .child(&content)
        .css_classes(["tile"])
        .build();
    button.update_property(&[Property::Label(title), Property::Description(caption)]);
    button
}

/// A list row with a main line and a smaller line under it.
fn two_line_row(title: &str, detail: &str) -> gtk::ListBoxRow {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    content.append(
        &gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["row-title"])
            .build(),
    );
    content.append(
        &gtk::Label::builder()
            .label(detail)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .css_classes(["row-detail"])
            .build(),
    );
    let row = gtk::ListBoxRow::builder().child(&content).build();
    row.update_property(&[Property::Label(title), Property::Description(detail)]);
    row
}
