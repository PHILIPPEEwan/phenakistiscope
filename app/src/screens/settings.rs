//! The settings screen. For now it shows what the app runs with: the library
//! folders, the remote keys and the version. Managing sources (#113) adds its
//! sections here.

use super::{Frame, two_line_row};
use crate::shell::{Arrival, Route, Screen};
use gtk::accessible::Relation;
use gtk::prelude::*;
use std::path::PathBuf;

const KEYS: [(&str, &str); 5] = [
    (
        "Arrows",
        "Move the focus. In the player, Left and Right seek 10 s.",
    ),
    ("Enter", "Choose. In the player, play or pause."),
    ("Back, Escape", "Go back, or close what is open."),
    ("Space", "Play or pause."),
    ("F11", "Leave or return to fullscreen."),
];

pub struct SettingsScreen {
    frame: Frame,
    first: gtk::ListBox,
}

impl SettingsScreen {
    pub fn new(folders: &[PathBuf]) -> Self {
        let frame = Frame::new("Settings");
        let sections = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(32)
            .build();

        let folder_rows: Vec<_> = folders
            .iter()
            .map(|folder| {
                (
                    folder.display().to_string(),
                    "Shown in the library".to_owned(),
                )
            })
            .collect();
        let first = section(&sections, "Library folders", &folder_rows);
        let key_rows: Vec<_> = KEYS
            .iter()
            .map(|(key, use_)| ((*key).to_owned(), (*use_).to_owned()))
            .collect();
        section(&sections, "Remote keys", &key_rows);
        section(
            &sections,
            "About",
            &[(
                format!("Phenakistiscope {}", env!("CARGO_PKG_VERSION")),
                format!("Licensed under {}", env!("CARGO_PKG_LICENSE")),
            )],
        );

        frame.append(
            &gtk::ScrolledWindow::builder()
                .child(&sections)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .build(),
        );
        Self { frame, first }
    }
}

/// A heading and its rows. The rows can take the focus, so that every line
/// can be reached and read out, but choosing them does nothing yet.
fn section(parent: &gtk::Box, title: &str, rows: &[(String, String)]) -> gtk::ListBox {
    let heading = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .css_classes(["section-heading"])
        .accessible_role(gtk::AccessibleRole::Heading)
        .build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["media-list"])
        .build();
    list.update_relation(&[Relation::LabelledBy(&[heading.upcast_ref()])]);
    for (line, detail) in rows {
        let row = two_line_row(line, detail);
        row.set_activatable(false);
        list.append(&row);
    }
    parent.append(&heading);
    parent.append(&list);
    list
}

impl Screen for SettingsScreen {
    fn widget(&self) -> gtk::Widget {
        self.frame.widget()
    }

    fn title(&self) -> String {
        "Settings".to_owned()
    }

    fn enter(&self, _route: &Route, _arrival: Arrival) {}

    fn focus_first(&self) -> bool {
        self.first
            .row_at_index(0)
            .is_some_and(|row| row.grab_focus())
    }
}
