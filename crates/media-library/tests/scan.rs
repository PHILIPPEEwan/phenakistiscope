use media_library::{Library, ScanProgress, ScanReport, ScanStatus, SourceId, spawn_scan};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

struct Fixture {
    root: tempfile::TempDir,
    library: Library,
    source: SourceId,
}

impl Fixture {
    fn new(files: &[&str]) -> Self {
        let root = tempfile::tempdir().unwrap();
        for file in files {
            write(&root.path().join(file), b"video");
        }
        let library = Library::open_in_memory().unwrap();
        let source = library.add_local_source(root.path()).unwrap().id;
        Self {
            root,
            library,
            source,
        }
    }

    fn path(&self, file: &str) -> PathBuf {
        self.root.path().join(file)
    }

    fn scan(&mut self) -> ScanReport {
        self.library.scan_source(self.source, &mut |_| {}).unwrap()
    }

    fn movie_titles(&self) -> Vec<String> {
        self.library
            .movies()
            .unwrap()
            .into_iter()
            .map(|movie| movie.title)
            .collect()
    }
}

fn write(path: &Path, content: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

#[test]
fn the_first_scan_adds_films_and_episodes() {
    let mut fixture = Fixture::new(&[
        "Films/Sintel (2010).mkv",
        "Films/tears_of_steel_720p.mov",
        "Series/Pioneer One/Pioneer.One.S01E01.720p.mp4",
        "Series/Pioneer One/pioneer one 1x02.mp4",
        "Films/notes.txt",
        "Films/Sintel (2010).srt",
    ]);

    let report = fixture.scan();

    assert_eq!(report.status, ScanStatus::Complete);
    assert_eq!((report.found, report.added), (4, 4));
    assert!(report.problems.is_empty());
    assert_eq!(fixture.movie_titles(), ["Sintel", "tears of steel"]);
    let sintel = &fixture.library.movies().unwrap()[0];
    assert_eq!(sintel.year, Some(2010));
    assert_eq!(
        fixture.library.file_path(sintel.file).unwrap(),
        Some(
            fixture
                .path("Films/Sintel (2010).mkv")
                .canonicalize()
                .unwrap()
        )
    );

    let series = fixture.library.series().unwrap();
    assert_eq!(series.len(), 1, "both spellings are the same series");
    assert_eq!(series[0].name, "Pioneer One");
    assert_eq!(series[0].episode_count, 2);
    let seasons = fixture.library.seasons(series[0].id).unwrap();
    assert_eq!(seasons.len(), 1);
    assert_eq!(seasons[0].number, 1);
    let numbers: Vec<_> = fixture
        .library
        .episodes(seasons[0].id)
        .unwrap()
        .iter()
        .map(|episode| episode.number)
        .collect();
    assert_eq!(numbers, [1, 2]);

    let source = fixture.library.source(fixture.source).unwrap().unwrap();
    assert_eq!(source.scan_status, Some(ScanStatus::Complete));
    assert!(source.scanned_at.is_some());
}

#[test]
fn a_second_scan_only_processes_what_changed() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv", "Big.Buck.Bunny.2008.mkv"]);
    fixture.scan();

    let unchanged = fixture.scan();
    assert_eq!(
        (unchanged.found, unchanged.added, unchanged.changed),
        (2, 0, 0)
    );

    write(&fixture.path("Tears of Steel (2012).mov"), b"video");
    write(&fixture.path("Sintel (2010).mkv"), b"a longer video");
    let changed = fixture.scan();
    assert_eq!((changed.found, changed.added, changed.changed), (3, 1, 1));
    assert_eq!(
        fixture.movie_titles(),
        ["Big Buck Bunny", "Sintel", "Tears of Steel"]
    );
}

#[test]
fn a_file_changed_without_changing_size_is_seen_by_its_date() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv"]);
    fixture.scan();
    let file = std::fs::File::options()
        .write(true)
        .open(fixture.path("Sintel (2010).mkv"))
        .unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(60))
        .unwrap();

    assert_eq!(fixture.scan().changed, 1);
}

#[test]
fn a_missing_file_is_kept_once_then_removed() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv", "Pioneer One/Pioneer.One.S01E01.mkv"]);
    fixture.scan();
    std::fs::remove_file(fixture.path("Sintel (2010).mkv")).unwrap();
    std::fs::remove_dir_all(fixture.path("Pioneer One")).unwrap();

    let first = fixture.scan();
    assert_eq!((first.marked_missing, first.removed), (2, 0));
    let movies = fixture.library.movies().unwrap();
    assert_eq!(movies.len(), 1);
    assert!(movies[0].missing, "still listed, as missing");
    assert_eq!(fixture.library.series().unwrap().len(), 1);

    let second = fixture.scan();
    assert_eq!((second.marked_missing, second.removed), (0, 2));
    assert!(fixture.library.movies().unwrap().is_empty());
    assert!(
        fixture.library.series().unwrap().is_empty(),
        "a series without episodes is removed too"
    );
}

#[test]
fn a_file_that_comes_back_is_no_longer_missing() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv"]);
    fixture.scan();
    let moved = fixture.root.path().join("../sintel-moved-away.mkv");
    std::fs::rename(fixture.path("Sintel (2010).mkv"), &moved).unwrap();
    fixture.scan();
    assert!(fixture.library.movies().unwrap()[0].missing);

    std::fs::rename(&moved, fixture.path("Sintel (2010).mkv")).unwrap();
    let report = fixture.scan();

    assert_eq!((report.added, report.removed), (0, 0));
    assert!(!fixture.library.movies().unwrap()[0].missing);
}

#[test]
fn an_unreachable_source_keeps_what_the_library_knew() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv"]);
    fixture.scan();
    std::fs::remove_dir_all(fixture.root.path()).unwrap();

    for _ in 0..2 {
        let report = fixture.scan();
        assert_eq!(report.status, ScanStatus::Unreachable);
        assert_eq!((report.marked_missing, report.removed), (0, 0));
        assert!(report.problems[0].contains("no longer exists"));
    }

    let movies = fixture.library.movies().unwrap();
    assert_eq!(movies.len(), 1);
    assert!(!movies[0].missing);
    let source = fixture.library.source(fixture.source).unwrap().unwrap();
    assert_eq!(source.scan_status, Some(ScanStatus::Unreachable));
    assert!(source.scan_error.unwrap().contains("no longer exists"));
}

#[test]
fn an_incomplete_scan_marks_nothing_as_missing() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv", "Series/Pioneer.One.S01E01.mkv"]);
    fixture.scan();
    std::fs::remove_file(fixture.path("Sintel (2010).mkv")).unwrap();
    // A link back to a parent folder: the walk can't go through it.
    std::os::unix::fs::symlink("..", fixture.path("Series/loop")).unwrap();

    let report = fixture.scan();

    assert_eq!(report.status, ScanStatus::Incomplete);
    assert_eq!(report.marked_missing, 0);
    assert!(
        report.problems[0].contains("leads back"),
        "{:?}",
        report.problems
    );
    assert_eq!(fixture.library.movies().unwrap().len(), 1);
}

#[test]
fn hidden_files_and_samples_are_skipped() {
    let mut fixture = Fixture::new(&[
        "Pioneer.One.S01E01.720p.x264-VODO.mp4",
        "Sample/Pioneer.One.S01E01.720p.x264.Sample-VODO.mp4",
        "Pioneer.One.S01E02.sample.mkv",
        ".trash/Sintel (2010).mkv",
        ".hidden.mkv",
    ]);

    assert_eq!(fixture.scan().found, 1);
}

#[test]
fn an_unrecognized_file_is_listed_under_its_name() {
    let mut fixture = Fixture::new(&["S01E01.mkv"]);
    fixture.scan();
    assert_eq!(fixture.movie_titles(), ["S01E01"]);
}

#[test]
fn a_renamed_episode_moves_to_its_new_series() {
    let mut fixture = Fixture::new(&["Pioneer.One.S01E01.mkv"]);
    fixture.scan();
    // Same size and date, new name: the old path is missing, the new one is added.
    std::fs::rename(
        fixture.path("Pioneer.One.S01E01.mkv"),
        fixture.path("Pioneer.One.S02E05.mkv"),
    )
    .unwrap();
    fixture.scan();
    fixture.scan();

    let series = fixture.library.series().unwrap();
    let seasons = fixture.library.seasons(series[0].id).unwrap();
    let numbers: Vec<_> = seasons.iter().map(|season| season.number).collect();
    assert_eq!(numbers, [2], "the empty season 1 is removed");
}

#[test]
fn scans_on_its_own_thread_and_reports_progress() {
    let root = tempfile::tempdir().unwrap();
    for number in 1..=450 {
        write(
            &root.path().join(format!("Show.S01E{number:03}.mkv")),
            b"video",
        );
    }
    let database = root.path().join("data/library.sqlite3");
    let source = Library::open(&database)
        .unwrap()
        .add_local_source(root.path())
        .unwrap()
        .id;
    let (sender, receiver) = std::sync::mpsc::channel();

    let report = spawn_scan(database.clone(), source, None, move |progress| {
        sender.send(progress).unwrap();
    })
    .join()
    .unwrap()
    .unwrap();

    assert_eq!(report.added, 450);
    let progress: Vec<ScanProgress> = receiver.iter().collect();
    assert_eq!(progress.first().unwrap().processed, 0);
    assert_eq!(progress.last().unwrap().processed, 450);
    assert!(progress.len() > 2, "progress is reported along the way");
    let library = Library::open(&database).unwrap();
    assert_eq!(library.series().unwrap()[0].episode_count, 450);
}
