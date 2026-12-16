//! Measures how long scanning a library of 1,000 files takes, as the brief
//! asks (part 03-B). Run it in release mode:
//!
//! ```sh
//! make bench
//! ```
//!
//! It builds a library in a temporary folder of `target/`: 400 films, 10 series of 30
//! episodes, and 30 albums of 10 tracks with real tags. Video files are empty:
//! the scan never reads them, only their names, sizes and dates. Then it
//! times, 5 times each, a first scan into an empty library, a scan where
//! nothing changed, and a scan after 30 files were added, changed or removed.

use media_library::Library;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const RUNS: usize = 5;
const AUDIO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/audio");

fn main() -> anyhow::Result<()> {
    // On disk, in the build folder: /tmp is often in memory, which would
    // hide the cost of the disk.
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let root = tempfile::tempdir_in(target)?;
    let media = root.path().join("media");
    let count = build_library(&media)?;
    println!("Library: {count} files in {}", media.display());
    println!("Machine: {}", machine());
    println!();

    let mut first = Vec::new();
    let mut unchanged = Vec::new();
    let mut changes = Vec::new();
    for run in 0..RUNS {
        let database = root.path().join(format!("library-{run}.sqlite3"));
        let mut library = Library::open(&database)?;
        let source = library.add_local_source(&media)?.id;

        let started = Instant::now();
        let report = library.scan_source(source, &mut |_| {})?;
        first.push(started.elapsed());
        assert_eq!(report.added, count, "every file is added");

        let started = Instant::now();
        let report = library.scan_source(source, &mut |_| {})?;
        unchanged.push(started.elapsed());
        assert_eq!(report.added + report.changed, 0);

        change_30_files(&media, run)?;
        let started = Instant::now();
        let report = library.scan_source(source, &mut |_| {})?;
        changes.push(started.elapsed());
        assert_eq!(
            (report.added, report.changed, report.marked_missing),
            (10, 10, 10)
        );
        undo_changes(&media, run)?;
    }

    println!("| Scan | Median | Fastest | Slowest |");
    println!("| --- | --- | --- | --- |");
    for (name, times) in [
        ("First scan of 1,000 files", first),
        ("Nothing changed", unchanged),
        ("10 files added, 10 changed, 10 removed", changes),
    ] {
        let (median, fastest, slowest) = summary(times);
        println!("| {name} | {median} | {fastest} | {slowest} |");
    }
    Ok(())
}

/// Writes the library, and returns how many media files it holds.
fn build_library(media: &Path) -> anyhow::Result<usize> {
    let mut count = 0;
    for index in 0..400 {
        write(&film(media, index), b"")?;
        count += 1;
    }
    for series in 0..10 {
        for season in 1..=3 {
            for episode in 1..=10 {
                write(
                    &media.join(format!(
                        "Series/Show {series}/Season {season}/Show.{series}.S{season:02}E{episode:02}.1080p.mkv"
                    )),
                    b"",
                )?;
                count += 1;
            }
        }
    }
    let fixtures = ["tagged.mp3", "tagged.flac", "tagged.ogg", "untagged.mp3"];
    for album in 0..30 {
        for track in 1..=10 {
            let fixture = fixtures[(album + track) % fixtures.len()];
            let extension = fixture.rsplit('.').next().unwrap_or("mp3");
            let content = std::fs::read(Path::new(AUDIO).join(fixture))?;
            write(
                &media.join(format!(
                    "Music/Artist {}/Album {album}/{track:02} Track {track}.{extension}",
                    album % 12
                )),
                &content,
            )?;
            count += 1;
        }
    }
    Ok(count)
}

/// The film number `index`.
fn film(media: &Path, index: usize) -> PathBuf {
    media.join(format!(
        "Films/Film Number {index} ({}).mkv",
        1950 + index % 75
    ))
}

/// A film added by run number `run`.
fn new_film(media: &Path, run: usize, index: usize) -> PathBuf {
    media.join(format!("Films/New Film {run} {index} (2020).mkv"))
}

/// Adds 10 films, rewrites 10 and removes 10.
fn change_30_files(media: &Path, run: usize) -> anyhow::Result<()> {
    for index in 0..10 {
        write(&new_film(media, run, index), b"")?;
        write(&film(media, index), b"re-encoded")?;
        let removed = film(media, 100 + index);
        std::fs::rename(&removed, removed.with_extension("bak"))?;
    }
    Ok(())
}

/// Puts the library back as it was, for the next run.
fn undo_changes(media: &Path, run: usize) -> anyhow::Result<()> {
    for index in 0..10 {
        std::fs::remove_file(new_film(media, run, index))?;
        write(&film(media, index), b"")?;
        let removed = film(media, 100 + index);
        std::fs::rename(removed.with_extension("bak"), &removed)?;
    }
    Ok(())
}

fn write(path: &Path, content: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().expect("files are in a folder"))?;
    std::fs::write(path, content)
}

fn summary(mut times: Vec<Duration>) -> (String, String, String) {
    times.sort();
    let show = |time: Duration| format!("{:.0} ms", time.as_secs_f64() * 1000.0);
    (
        show(times[times.len() / 2]),
        show(times[0]),
        show(times[times.len() - 1]),
    )
}

/// The processor and system, from `/proc/cpuinfo` and `/etc/os-release`.
fn machine() -> String {
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|info| {
            info.lines()
                .find(|line| line.starts_with("model name"))
                .and_then(|line| line.split_once(':'))
                .map(|(_, name)| name.trim().to_owned())
        })
        .unwrap_or_else(|| "unknown processor".to_owned());
    let threads = std::thread::available_parallelism().map_or(0, usize::from);
    let system = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|release| {
            release
                .lines()
                .find_map(|line| line.strip_prefix("PRETTY_NAME="))
                .map(|name| name.trim_matches('"').to_owned())
        })
        .unwrap_or_else(|| "unknown system".to_owned());
    format!("{cpu}, {threads} threads, {system}")
}
