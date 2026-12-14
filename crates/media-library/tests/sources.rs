use media_library::{Error, InvalidSource, Library, SourceKind};

fn invalid(result: media_library::Result<media_library::Source>) -> InvalidSource {
    match result {
        Err(Error::InvalidSource(problem)) => problem,
        other => panic!("expected an invalid source, got {other:?}"),
    }
}

#[test]
fn adds_and_lists_local_folders() {
    let root = tempfile::tempdir().unwrap();
    let films = root.path().join("Films");
    let music = root.path().join("Music");
    std::fs::create_dir_all(&films).unwrap();
    std::fs::create_dir_all(&music).unwrap();
    let library = Library::open_in_memory().unwrap();

    let added = library.add_local_source(&music).unwrap();
    library.add_local_source(&films).unwrap();

    assert_eq!(added.kind, SourceKind::Local);
    assert_eq!(added.name, "Music");
    assert_eq!(
        added.folder(),
        Some(music.canonicalize().unwrap().as_path())
    );
    assert_eq!(added.scanned_at, None);
    let names: Vec<_> = library
        .sources()
        .unwrap()
        .into_iter()
        .map(|source| source.name)
        .collect();
    assert_eq!(names, ["Films", "Music"]);
}

#[test]
fn refuses_a_missing_folder_or_a_file() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("Sintel.mkv");
    std::fs::write(&file, b"").unwrap();
    let library = Library::open_in_memory().unwrap();

    assert!(matches!(
        invalid(library.add_local_source(&root.path().join("missing"))),
        InvalidSource::FolderNotFound(_)
    ));
    assert!(matches!(
        invalid(library.add_local_source(&file)),
        InvalidSource::NotAFolder(_)
    ));
    assert!(library.sources().unwrap().is_empty());
}

#[test]
fn refuses_the_same_folder_twice_even_through_another_path() {
    let root = tempfile::tempdir().unwrap();
    let films = root.path().join("Films");
    std::fs::create_dir_all(&films).unwrap();
    let library = Library::open_in_memory().unwrap();
    library.add_local_source(&films).unwrap();

    let same_folder = root.path().join("Films/../Films/");
    assert_eq!(
        invalid(library.add_local_source(&same_folder)),
        InvalidSource::AlreadyAdded {
            name: "Films".to_owned()
        }
    );
}

#[test]
fn refuses_folders_that_overlap_a_source() {
    let root = tempfile::tempdir().unwrap();
    let media = root.path().join("Media");
    let films = media.join("Films");
    std::fs::create_dir_all(&films).unwrap();
    let library = Library::open_in_memory().unwrap();
    library.add_local_source(&films).unwrap();

    assert!(matches!(
        invalid(library.add_local_source(&media)),
        InvalidSource::Overlaps { name, .. } if name == "Films"
    ));

    let mut library = Library::open_in_memory().unwrap();
    library.add_local_source(&media).unwrap();
    assert!(matches!(
        invalid(library.add_local_source(&films)),
        InvalidSource::Overlaps { name, .. } if name == "Media"
    ));
    let media_source = library.sources().unwrap()[0].id;
    library.remove_source(media_source).unwrap();
    library.add_local_source(&films).unwrap();
}

#[test]
fn every_refusal_tells_the_user_what_to_do() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::open_in_memory().unwrap();
    let message = library
        .add_local_source(&root.path().join("missing"))
        .unwrap_err()
        .to_string();
    assert!(message.contains("doesn't exist"), "{message}");
    assert!(message.contains("Check the path"), "{message}");
}

#[test]
fn removes_a_source() {
    let root = tempfile::tempdir().unwrap();
    let mut library = Library::open_in_memory().unwrap();
    let source = library.add_local_source(root.path()).unwrap();
    assert_eq!(library.source_file_count(source.id).unwrap(), 0);

    library.remove_source(source.id).unwrap();

    assert!(library.sources().unwrap().is_empty());
    assert_eq!(library.source(source.id).unwrap(), None);
    // Removing it again does nothing.
    library.remove_source(source.id).unwrap();
}
