//! The home screen, where the app opens: the way into every other screen.
//!
//! For now it only leads to the library and the settings. The rows of the
//! home screen (#73), "Continue watching" and "Recently added", come with the
//! library database.

use super::{Frame, tile};
use crate::shell::{Arrival, Navigator, Route, Screen};
use gtk::prelude::*;

pub struct HomeScreen {
    frame: Frame,
    first: gtk::Button,
}

impl HomeScreen {
    pub fn new(navigator: &Navigator) -> Self {
        let frame = Frame::new("Phenakistiscope");
        let entries = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(48)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .vexpand(true)
            .build();

        let library = tile("Library", "Films and series");
        let settings = tile("Settings", "Library folders and keys");
        for (button, route) in [(&library, Route::Library), (&settings, Route::Settings)] {
            let navigator = navigator.clone();
            button.connect_clicked(move |_| navigator.go(route.clone()));
            entries.append(button);
        }
        frame.append(&entries);

        Self {
            frame,
            first: library,
        }
    }
}

impl Screen for HomeScreen {
    fn widget(&self) -> gtk::Widget {
        self.frame.widget()
    }

    fn title(&self) -> String {
        "Home".to_owned()
    }

    fn enter(&self, _route: &Route, _arrival: Arrival) {}

    fn focus_first(&self) -> bool {
        self.first.grab_focus()
    }
}
