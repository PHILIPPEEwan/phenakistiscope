use media_library::{Album, Library, Track};
use std::path::Path;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/audio");

/// Copies the fixture `name` to `relative` under `root`.
fn place(root: &Path, name: &str, relative: &str) {
    let target = root.join(relative);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::copy(Path::new(FIXTURES).join(name), target).unwrap();
}

fn scan(root: &Path) -> Library {
    let mut library = Library::open_in_memory().unwrap();
    let source = library.add_local_source(root).unwrap().id;
    library.scan_source(source, &mut |_| {}).unwrap();
    library
}

fn only_album(library: &Library) -> (Album, Vec<Track>) {
    let albums = library.albums().unwrap();
    assert_eq!(albums.len(), 1, "{albums:?}");
    let tracks = library.tracks(albums[0].id).unwrap();
    (albums[0].clone(), tracks)
}

#[test]
fn reads_mp3_tags() {
    let root = tempfile::tempdir().unwrap();
    place(root.path(), "tagged.mp3", "Some folder/1-TheWires.mp3");

    let library = scan(root.path());

    let (album, tracks) = only_album(&library);
    assert_eq!(
        (album.artist_name.as_str(), album.title.as_str(), album.year),
        ("Jan Morgenstern", "Elephants Dream", Some(2006))
    );
    assert_eq!(tracks[0].title, "The Wires");
    assert_eq!(tracks[0].number, Some(1));
    assert_eq!(tracks[0].artist_name, "Jan Morgenstern");
    let duration = tracks[0].duration_seconds.unwrap();
    assert!((0.3..0.8).contains(&duration), "{duration}");
}

#[test]
fn reads_flac_tags() {
    let root = tempfile::tempdir().unwrap();
    place(root.path(), "tagged.flac", "01_999999.flac");

    let library = scan(root.path());

    let (album, tracks) = only_album(&library);
    assert_eq!(
        (album.artist_name.as_str(), album.title.as_str(), album.year),
        ("Nine Inch Nails", "The Slip", Some(2008))
    );
    assert_eq!(
        (
            tracks[0].title.as_str(),
            tracks[0].number,
            tracks[0].disc_number
        ),
        ("999,999", Some(1), Some(1))
    );
}

#[test]
fn groups_a_compilation_under_its_album_artist() {
    let root = tempfile::tempdir().unwrap();
    place(root.path(), "tagged.ogg", "track.ogg");

    let library = scan(root.path());

    let (album, tracks) = only_album(&library);
    assert_eq!(
        (album.artist_name.as_str(), album.title.as_str()),
        ("Various Artists", "Sampler")
    );
    assert_eq!(
        (
            tracks[0].title.as_str(),
            tracks[0].artist_name.as_str(),
            tracks[0].number
        ),
        ("Sneaky Snitch", "Kevin MacLeod", Some(4))
    );
}

#[test]
fn untagged_files_fall_back_to_their_folders() {
    let root = tempfile::tempdir().unwrap();
    let album = "Music/Joram Letwory/Tears of Steel";
    place(
        root.path(),
        "untagged.mp3",
        &format!("{album}/02 The dome.mp3"),
    );
    place(
        root.path(),
        "untagged.mp3",
        &format!("{album}/01 40 years later.mp3"),
    );

    let library = scan(root.path());

    let (album, tracks) = only_album(&library);
    assert_eq!(
        (album.artist_name.as_str(), album.title.as_str()),
        ("Joram Letwory", "Tears of Steel")
    );
    let titles: Vec<_> = tracks
        .iter()
        .map(|track| (track.number, track.title.as_str()))
        .collect();
    assert_eq!(titles, [(Some(1), "40 years later"), (Some(2), "The dome")]);
}

#[test]
fn a_file_that_isnt_really_audio_falls_back_too() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Artist/Album/03 - Broken.mp3");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"not an mp3").unwrap();

    let library = scan(root.path());

    let (album, tracks) = only_album(&library);
    assert_eq!(album.title, "Album");
    assert_eq!(tracks[0].title, "Broken");
}

#[test]
fn retagging_moves_a_track_and_removes_the_empty_album() {
    let root = tempfile::tempdir().unwrap();
    place(root.path(), "untagged.mp3", "Unknown/Untitled/01.mp3");
    let mut library = Library::open_in_memory().unwrap();
    let source = library.add_local_source(root.path()).unwrap().id;
    library.scan_source(source, &mut |_| {}).unwrap();
    assert_eq!(library.albums().unwrap()[0].title, "Untitled");

    // The file is replaced by a tagged one, of another size.
    place(root.path(), "tagged.flac", "Unknown/Untitled/01.mp3");
    let report = library.scan_source(source, &mut |_| {}).unwrap();

    assert_eq!(report.changed, 1);
    let (album, _) = only_album(&library);
    assert_eq!(album.title, "The Slip");
}
