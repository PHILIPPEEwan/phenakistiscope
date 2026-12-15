//! Finds the episode that follows another, from file names alone.
//!
//! The next episode is the one of the same show with the smallest season and
//! episode numbers after the current one's. It may be in the same folder, or,
//! when seasons have folders of their own (`Show/Season 1`, `Show/Season 2`),
//! in the next season's folder.
//!
//! Once the library stores series (#61, #63), it can answer the same question
//! from the database; [`next_episode`] stays the rule both use.

use crate::filename::{Recognition, recognize};
use crate::files::is_video;
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// A folder that holds one season, such as `Season 2`, `S02` or `Saison 2`.
static SEASON_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:season|saison|series|staffel|temporada|s)[ ._-]*\d{1,3}$")
        .expect("the season folder pattern is a valid regular expression")
});

/// An episode's place in its show.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    show: String,
    season: u32,
    episode: u32,
}

impl Place {
    fn of(path: &Path) -> Option<Self> {
        let file_name = path.file_name()?.to_str()?;
        match recognize(file_name) {
            Recognition::Episode {
                show,
                season,
                episode,
            } => Some(Self {
                show: show_key(&show),
                season,
                episode,
            }),
            _ => None,
        }
    }
}

/// Show names written differently in each file name, such as "Pioneer One"
/// and "pioneer one", compare equal.
fn show_key(show: &str) -> String {
    show.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The episode among `candidates` that follows `current`. `None` when
/// `current` is not an episode, or is the last one.
pub fn next_episode<'a>(current: &Path, candidates: &'a [PathBuf]) -> Option<&'a Path> {
    let current = Place::of(current)?;
    candidates
        .iter()
        .filter_map(|candidate| Some((Place::of(candidate)?, candidate)))
        .filter(|(place, _)| {
            place.show == current.show
                && (place.season, place.episode) > (current.season, current.episode)
        })
        .min()
        .map(|(_, path)| path.as_path())
}

/// Whether `folder` is named like one season of a show.
pub fn is_season_folder(folder: &Path) -> bool {
    folder
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| SEASON_FOLDER.is_match(name))
}

/// The video files where the episode after `current` could be: its own
/// folder, and if that is a season folder, the other season folders next to
/// it. Folders that can't be read are skipped.
pub fn episode_candidates(current: &Path) -> Vec<PathBuf> {
    let Some(folder) = current.parent() else {
        return Vec::new();
    };
    let mut folders = vec![folder.to_owned()];
    if is_season_folder(folder)
        && let Some(show_folder) = folder.parent()
        && let Ok(entries) = fs::read_dir(show_folder)
    {
        folders.extend(
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path != folder && path.is_dir() && is_season_folder(path)),
        );
    }
    folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
        .filter(|path| is_video(path) && path.is_file())
        .collect()
}

/// The file of the episode after `current`, looked for on disk.
pub fn find_next_episode(current: &Path) -> Option<PathBuf> {
    let candidates = episode_candidates(current);
    next_episode(current, &candidates).map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_season_folders() {
        for name in [
            "Season 1",
            "season 02",
            "S03",
            "Saison 2",
            "Series 4",
            "s_05",
        ] {
            assert!(is_season_folder(Path::new(name)), "{name}");
        }
        for name in ["Seasonal", "Specials", "Show", "2019"] {
            assert!(!is_season_folder(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn compares_show_names_loosely() {
        assert_eq!(show_key("Pioneer One"), show_key("pioneer one"));
        assert_eq!(show_key("Mr. Robot"), show_key("Mr Robot"));
        assert_ne!(show_key("Pioneer One"), show_key("Pioneer Two"));
    }
}
