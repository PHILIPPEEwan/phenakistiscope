mod common;

use common::TempDir;
use media_library::files::{find_videos, is_video};
use std::path::{Path, PathBuf};

#[test]
fn recognizes_video_extensions_in_any_case() {
    assert!(is_video(Path::new("Film.mkv")));
    assert!(is_video(Path::new("/videos/Film.MP4")));
    assert!(!is_video(Path::new("Film.srt")));
    assert!(!is_video(Path::new("Film")));
    assert!(!is_video(Path::new("mkv")));
}

#[test]
fn finds_videos_in_subfolders_sorted_by_path() {
    let root = TempDir::new("finds-videos");
    root.touch("b.mkv");
    root.touch("a.mp4");
    root.touch("notes.txt");
    root.touch("Show/Season 1/Show.S01E01.webm");

    let found = find_videos(root.path(), 2).expect("the folder is readable");
    assert_eq!(
        relative(&root, &found),
        ["Show/Season 1/Show.S01E01.webm", "a.mp4", "b.mkv"]
    );
}

#[test]
fn stops_at_the_maximum_depth() {
    let root = TempDir::new("max-depth");
    root.touch("top.mkv");
    root.touch("one/two/deep.mkv");

    let found = find_videos(root.path(), 1).expect("the folder is readable");
    assert_eq!(relative(&root, &found), ["top.mkv"]);
}

#[test]
fn skips_hidden_files_and_folders() {
    let root = TempDir::new("hidden");
    root.touch(".partial.mkv");
    root.touch(".trash/old.mkv");
    root.touch("kept.mkv");

    let found = find_videos(root.path(), 3).expect("the folder is readable");
    assert_eq!(relative(&root, &found), ["kept.mkv"]);
}

#[test]
fn reports_a_missing_root() {
    let root = TempDir::new("missing-root");
    assert!(find_videos(&root.path().join("nowhere"), 1).is_err());
}

fn relative(root: &TempDir, paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| {
            path.strip_prefix(root.path())
                .expect("found under the root")
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}
