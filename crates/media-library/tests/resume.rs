//! Saving and restoring where the user stopped (#75).

mod common;

use common::TempDir;
use media_library::positions::{FileStore, MemoryStore, PositionStore};
use media_library::resume::{Decision, ResumePoint, ResumePolicy, ResumeTracker, SAVE_INTERVAL};
use std::fs;

const FILM: &str = "/videos/Sintel (2010).mkv";
const FILM_LENGTH: Option<f64> = Some(888.0);

fn point(position: f64) -> ResumePoint {
    ResumePoint {
        position,
        duration: FILM_LENGTH,
    }
}

// The policy: when a position is worth resuming from.

#[test]
fn keeps_a_position_in_the_middle() {
    let policy = ResumePolicy::default();
    assert_eq!(
        policy.decide(400.0, FILM_LENGTH),
        Decision::Save(point(400.0))
    );
}

#[test]
fn forgets_a_position_near_the_start() {
    let policy = ResumePolicy::default();
    assert_eq!(policy.decide(0.0, FILM_LENGTH), Decision::Forget);
    assert_eq!(policy.decide(29.0, FILM_LENGTH), Decision::Forget);
    assert_eq!(
        policy.decide(30.0, FILM_LENGTH),
        Decision::Save(point(30.0))
    );
}

#[test]
fn forgets_a_position_in_the_credits() {
    let policy = ResumePolicy::default();
    // 5 % of a two-hour film: the last six minutes.
    let two_hours = Some(7200.0);
    assert!(matches!(
        policy.decide(6800.0, two_hours),
        Decision::Save(_)
    ));
    assert_eq!(policy.decide(6850.0, two_hours), Decision::Forget);
    // For a short video, never less than the last 30 seconds: 5 % of five
    // minutes would only be 15 s.
    let five_minutes = Some(300.0);
    assert!(matches!(
        policy.decide(269.0, five_minutes),
        Decision::Save(_)
    ));
    assert_eq!(policy.decide(270.0, five_minutes), Decision::Forget);
}

#[test]
fn keeps_a_position_when_the_length_is_unknown() {
    let policy = ResumePolicy::default();
    let expected = Decision::Save(ResumePoint {
        position: 4000.0,
        duration: None,
    });
    assert_eq!(policy.decide(4000.0, None), expected);
    // mpv reports 0 before it knows the length.
    assert_eq!(policy.decide(4000.0, Some(0.0)), expected);
}

#[test]
fn ignores_impossible_positions() {
    let policy = ResumePolicy::default();
    assert_eq!(policy.decide(f64::NAN, FILM_LENGTH), Decision::Forget);
    assert_eq!(policy.decide(f64::INFINITY, None), Decision::Forget);
}

#[test]
fn resumes_a_little_before_the_saved_point() {
    let policy = ResumePolicy::default();
    assert_eq!(policy.start_position(&point(400.0)), 395.0);
    assert_eq!(policy.start_position(&point(2.0)), 0.0);
}

// The tracker: when to save while playing.

#[test]
fn saves_every_interval_of_playback() {
    let mut tracker = ResumeTracker::new(ResumePolicy::default(), 0.0);
    assert_eq!(tracker.progress(5.0, FILM_LENGTH), None);
    // The first save comes after one interval, and forgets: 10 s is too early
    // to offer resuming.
    assert_eq!(
        tracker.progress(SAVE_INTERVAL, FILM_LENGTH),
        Some(Decision::Forget)
    );
    assert_eq!(tracker.progress(15.0, FILM_LENGTH), None);
    assert_eq!(
        tracker.progress(40.0, FILM_LENGTH),
        Some(Decision::Save(point(40.0)))
    );
}

#[test]
fn saves_after_a_seek_backwards() {
    let mut tracker = ResumeTracker::new(ResumePolicy::default(), 600.0);
    assert_eq!(tracker.progress(595.0, FILM_LENGTH), None);
    assert_eq!(
        tracker.progress(300.0, FILM_LENGTH),
        Some(Decision::Save(point(300.0)))
    );
}

#[test]
fn does_not_save_at_once_when_resuming() {
    // Resumed at 395 s: the point is already stored.
    let mut tracker = ResumeTracker::new(ResumePolicy::default(), 395.0);
    assert_eq!(tracker.progress(396.0, FILM_LENGTH), None);
}

#[test]
fn checkpoints_always_decide() {
    let mut tracker = ResumeTracker::new(ResumePolicy::default(), 0.0);
    assert_eq!(
        tracker.checkpoint(120.0, FILM_LENGTH),
        Decision::Save(point(120.0))
    );
    // The checkpoint counts as the last save.
    assert_eq!(tracker.progress(125.0, FILM_LENGTH), None);
}

// The stores: saving and restoring.

#[test]
fn memory_store_saves_and_forgets() {
    let mut store = MemoryStore::default();
    assert_eq!(store.resume_point(FILM), None);
    store.save(FILM, point(400.0)).expect("memory never fails");
    assert_eq!(store.resume_point(FILM), Some(point(400.0)));
    store
        .apply(FILM, Decision::Forget)
        .expect("memory never fails");
    assert_eq!(store.resume_point(FILM), None);
}

#[test]
fn file_store_restores_points_after_a_restart() {
    let folder = TempDir::new("resume-restart");
    let path = folder.path().join("state/resume-points.tsv");
    {
        let mut store = FileStore::open(&path).expect("a missing file is an empty store");
        store
            .save(FILM, point(400.0))
            .expect("the file can be written");
        store
            .save(
                "https://example.org/live.webm",
                ResumePoint {
                    position: 75.5,
                    duration: None,
                },
            )
            .expect("the file can be written");
    }

    let store = FileStore::open(&path).expect("the file can be read");
    assert_eq!(store.resume_point(FILM), Some(point(400.0)));
    assert_eq!(
        store.resume_point("https://example.org/live.webm"),
        Some(ResumePoint {
            position: 75.5,
            duration: None
        })
    );
    assert_eq!(store.skipped_lines(), 0);
}

#[test]
fn file_store_keeps_the_latest_position() {
    let folder = TempDir::new("resume-latest");
    let path = folder.path().join("resume-points.tsv");
    let mut store = FileStore::open(&path).expect("a missing file is an empty store");
    store
        .save(FILM, point(100.0))
        .expect("the file can be written");
    store
        .save(FILM, point(200.0))
        .expect("the file can be written");

    let store = FileStore::open(&path).expect("the file can be read");
    assert_eq!(store.resume_point(FILM), Some(point(200.0)));
}

#[test]
fn file_store_forgets_after_a_restart() {
    let folder = TempDir::new("resume-forget");
    let path = folder.path().join("resume-points.tsv");
    let mut store = FileStore::open(&path).expect("a missing file is an empty store");
    store
        .save(FILM, point(400.0))
        .expect("the file can be written");
    store.forget(FILM).expect("the file can be written");

    let store = FileStore::open(&path).expect("the file can be read");
    assert_eq!(store.resume_point(FILM), None);
}

#[test]
fn file_store_drops_the_oldest_points_past_its_limit() {
    let folder = TempDir::new("resume-limit");
    let path = folder.path().join("resume-points.tsv");
    let mut store = FileStore::open(&path)
        .expect("a missing file is an empty store")
        .with_max_points(2);
    for film in ["/a.mkv", "/b.mkv", "/a.mkv", "/c.mkv"] {
        store
            .save(film, point(100.0))
            .expect("the file can be written");
    }

    // /b.mkv was saved least recently: /a.mkv was saved again after it.
    let store = FileStore::open(&path).expect("the file can be read");
    assert_eq!(store.resume_point("/b.mkv"), None);
    assert!(store.resume_point("/a.mkv").is_some());
    assert!(store.resume_point("/c.mkv").is_some());
}

#[test]
fn file_store_keeps_odd_locations() {
    let folder = TempDir::new("resume-odd");
    let path = folder.path().join("resume-points.tsv");
    let odd = "/videos/tab\there/new\nline/back\\slash.mkv";
    FileStore::open(&path)
        .expect("a missing file is an empty store")
        .save(odd, point(400.0))
        .expect("the file can be written");

    let store = FileStore::open(&path).expect("the file can be read");
    assert_eq!(store.resume_point(odd), Some(point(400.0)));
}

#[test]
fn file_store_skips_broken_lines() {
    let folder = TempDir::new("resume-broken");
    let path = folder.path().join("resume-points.tsv");
    fs::write(
        &path,
        "# phenakistiscope resume points v1\n400\t888\t/good.mkv\nnot a line\n-1\t-\t/negative.mkv\n",
    )
    .expect("the file can be written");

    let store = FileStore::open(&path).expect("the file can be read");
    assert_eq!(store.resume_point("/good.mkv"), Some(point(400.0)));
    assert_eq!(store.skipped_lines(), 2);
}

#[test]
fn file_store_refuses_a_file_it_does_not_know() {
    let folder = TempDir::new("resume-unknown");
    let path = folder.path().join("resume-points.tsv");
    fs::write(&path, "# phenakistiscope resume points v2\n").expect("the file can be written");
    assert!(FileStore::open(&path).is_err());
}
