//! The library screen: every video found in the library folders, as a list.
//!
//! Until the scanner (#63) stores the library, this screen reads the folders
//! each time it opens, on a background thread. The library views (#72)
//! replace the list with grids of films and series.

use super::{Frame, two_line_row};
use crate::media::Media;
use crate::shell::{Arrival, Navigator, Route, Screen};
use gtk::prelude::*;
use gtk::{gio, glib};
use media_library::files::find_videos;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How many folders below a library folder are searched, enough for
/// `Series/Show/Season 1/episode.mkv`.
const MAX_DEPTH: usize = 4;

pub struct LibraryScreen {
    inner: Rc<Inner>,
}

struct Inner {
    frame: Frame,
    folders: Vec<PathBuf>,
    status: gtk::Label,
    refresh: gtk::Button,
    list: gtk::ListBox,
    media: RefCell<Vec<Media>>,
    /// Counts the searches, so that only the latest one fills the list.
    search: Cell<u64>,
}

/// What a search of the library folders found.
struct Found {
    videos: Vec<(PathBuf, PathBuf)>,
    unreadable: Vec<PathBuf>,
}

impl LibraryScreen {
    pub fn new(navigator: &Navigator, folders: Vec<PathBuf>) -> Self {
        let frame = Frame::new("Library");
        let status = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .hexpand(true)
            .css_classes(["screen-status"])
            .accessible_role(gtk::AccessibleRole::Status)
            .build();
        let refresh = gtk::Button::builder()
            .label("Look again")
            .css_classes(["screen-button"])
            .build();
        let header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(32)
            .build();
        header.append(&status);
        header.append(&refresh);
        frame.append(&header);

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["media-list"])
            .build();
        list.update_property(&[gtk::accessible::Property::Label("Videos")]);
        frame.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .build(),
        );

        let inner = Rc::new(Inner {
            frame,
            folders,
            status,
            refresh,
            list,
            media: RefCell::default(),
            search: Cell::new(0),
        });

        let weak = Rc::downgrade(&inner);
        inner.refresh.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                Inner::search(&inner);
            }
        });
        let weak = Rc::downgrade(&inner);
        let navigator = navigator.clone();
        inner.list.connect_row_activated(move |_, row| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let media = usize::try_from(row.index())
                .ok()
                .and_then(|index| inner.media.borrow().get(index).cloned());
            if let Some(media) = media {
                navigator.go(Route::Player(media));
            }
        });
        Self { inner }
    }
}

impl Inner {
    fn search(self: &Rc<Self>) {
        let search = self.search.get() + 1;
        self.search.set(search);
        self.status.set_label("Looking for videos…");

        let folders = self.folders.clone();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(move || search_folders(&folders)).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if inner.search.get() != search {
                return;
            }
            match found {
                Ok(found) => inner.show(found),
                Err(_) => {
                    log::error!("the search of the library folders panicked");
                    inner
                        .status
                        .set_label("The library folders could not be read.");
                }
            }
        });
    }

    fn show(&self, found: Found) {
        let mut media: Vec<_> = found
            .videos
            .iter()
            .filter_map(|(folder, path)| {
                let media = Media::from_path(path);
                if media.is_none() {
                    log::warn!("skipped {}: its name is not valid UTF-8", path.display());
                }
                Some((media?, relative_name(folder, path)))
            })
            .collect();
        media.sort_by_cached_key(|(media, detail)| (media.title().to_lowercase(), detail.clone()));

        self.list.remove_all();
        for (item, detail) in &media {
            self.list.append(&two_line_row(item.title(), detail));
        }
        *self.media.borrow_mut() = media.into_iter().map(|(media, _)| media).collect();

        self.status.set_label(&summary(
            self.media.borrow().len(),
            &self.folders,
            &found.unreadable,
        ));
        // The rows the focus was on are gone: the focus moves to the first
        // one, unless the user has left the screen meanwhile.
        let window = self.list.root();
        let focus = window.as_ref().and_then(|window| window.focus());
        let focus_here = focus.is_none_or(|widget| widget.is_ancestor(&self.frame.widget()));
        if self.list.is_mapped() && focus_here {
            self.focus_first();
        }
    }

    fn focus_first(&self) -> bool {
        self.list
            .row_at_index(0)
            .is_some_and(|row| row.grab_focus())
            || self.refresh.grab_focus()
    }
}

impl Screen for LibraryScreen {
    fn widget(&self) -> gtk::Widget {
        self.inner.frame.widget()
    }

    fn title(&self) -> String {
        "Library".to_owned()
    }

    fn enter(&self, _route: &Route, arrival: Arrival) {
        // Coming back from the player, the list is as it was left, with the
        // focus on the video just played.
        if arrival == Arrival::Forward {
            Inner::search(&self.inner);
        }
    }

    fn focus_first(&self) -> bool {
        self.inner.focus_first()
    }
}

/// Runs on a background thread: reading folders can take a while, on a slow
/// disk or a network share.
fn search_folders(folders: &[PathBuf]) -> Found {
    let mut found = Found {
        videos: Vec::new(),
        unreadable: Vec::new(),
    };
    for folder in folders {
        match find_videos(folder, MAX_DEPTH) {
            Ok(videos) => found
                .videos
                .extend(videos.into_iter().map(|video| (folder.clone(), video))),
            Err(error) => {
                log::warn!("cannot read {}: {error}", folder.display());
                found.unreadable.push(folder.clone());
            }
        }
    }
    found
}

/// The video's path within its library folder, which tells apart videos with
/// the same title.
fn relative_name(folder: &Path, path: &Path) -> String {
    path.strip_prefix(folder)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn summary(count: usize, folders: &[PathBuf], unreadable: &[PathBuf]) -> String {
    let folder_list = |folders: &[PathBuf]| {
        folders
            .iter()
            .map(|folder| folder.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut summary = match count {
        0 => format!("No videos in {}.", folder_list(folders)),
        1 => "1 video.".to_owned(),
        count => format!("{count} videos."),
    };
    if !unreadable.is_empty() {
        summary.push_str(&format!(
            " Not found or not readable: {}.",
            folder_list(unreadable)
        ));
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_videos_found() {
        let folders = [PathBuf::from("/videos")];
        assert_eq!(summary(0, &folders, &[]), "No videos in /videos.");
        assert_eq!(summary(1, &folders, &[]), "1 video.");
        assert_eq!(summary(12, &folders, &[]), "12 videos.");
    }

    #[test]
    fn names_the_folders_it_could_not_read() {
        let folders = [PathBuf::from("/videos"), PathBuf::from("/films")];
        assert_eq!(
            summary(3, &folders, &[PathBuf::from("/films")]),
            "3 videos. Not found or not readable: /films."
        );
    }

    #[test]
    fn shows_paths_within_their_folder() {
        assert_eq!(
            relative_name(Path::new("/videos"), Path::new("/videos/Show/S01E01.mkv")),
            "Show/S01E01.mkv"
        );
    }
}
