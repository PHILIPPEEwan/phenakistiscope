//! Finding the episode to play next (#76).

mod common;

use common::TempDir;
use media_library::episodes::{find_next_episode, next_episode};
use std::path::{Path, PathBuf};

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn plays_the_following_episode() {
    let episodes = paths(&["Show.S01E03.mkv", "Show.S01E01.mkv", "Show.S01E02.mkv"]);
    assert_eq!(
        next_episode(Path::new("Show.S01E01.mkv"), &episodes),
        Some(Path::new("Show.S01E02.mkv"))
    );
}

#[test]
fn skips_a_missing_episode() {
    let episodes = paths(&["Show.S01E01.mkv", "Show.S01E04.mkv"]);
    assert_eq!(
        next_episode(Path::new("Show.S01E01.mkv"), &episodes),
        Some(Path::new("Show.S01E04.mkv"))
    );
}

#[test]
fn moves_on_to_the_next_season() {
    let episodes = paths(&["Show.S01E09.mkv", "Show.S02E02.mkv", "Show.S02E01.mkv"]);
    assert_eq!(
        next_episode(Path::new("Show.S01E09.mkv"), &episodes),
        Some(Path::new("Show.S02E01.mkv"))
    );
}

#[test]
fn matches_the_show_however_it_is_written() {
    let episodes = paths(&["pioneer one 1x02.avi", "Other.Show.S01E02.mkv"]);
    assert_eq!(
        next_episode(Path::new("Pioneer.One.S01E01.mkv"), &episodes),
        Some(Path::new("pioneer one 1x02.avi"))
    );
}

#[test]
fn has_nothing_after_the_last_episode() {
    let episodes = paths(&["Show.S01E01.mkv", "Show.S01E02.mkv"]);
    assert_eq!(next_episode(Path::new("Show.S01E02.mkv"), &episodes), None);
}

#[test]
fn has_nothing_after_a_film() {
    let episodes = paths(&["Show.S01E01.mkv"]);
    assert_eq!(
        next_episode(Path::new("Sintel (2010).mkv"), &episodes),
        None
    );
}

#[test]
fn finds_the_next_episode_in_the_same_folder() {
    let folder = TempDir::new("next-same-folder");
    let first = folder.touch("Show/Show.S01E01.mkv");
    let second = folder.touch("Show/Show.S01E02.mkv");
    folder.touch("Show/Show.S01E02.en.srt");
    assert_eq!(find_next_episode(&first), Some(second));
}

#[test]
fn finds_the_next_season_in_its_own_folder() {
    let folder = TempDir::new("next-season-folder");
    let last = folder.touch("Show/Season 1/Show.S01E03.mkv");
    folder.touch("Show/Season 1/Show.S01E02.mkv");
    let first_of_next = folder.touch("Show/Season 2/Show.S02E01.mkv");
    folder.touch("Show/Season 2/Show.S02E02.mkv");
    assert_eq!(find_next_episode(&last), Some(first_of_next));
}

#[test]
fn looks_in_other_folders_only_next_to_a_season_folder() {
    // The Videos folder is not a season folder: its neighbours, such as the
    // whole home folder, are never searched.
    let folder = TempDir::new("next-not-season");
    let current = folder.touch("Videos/Show.S01E01.mkv");
    folder.touch("Elsewhere/Show.S01E02.mkv");
    assert_eq!(find_next_episode(&current), None);
}
