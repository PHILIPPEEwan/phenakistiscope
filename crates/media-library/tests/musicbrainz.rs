//! Fetching album metadata from MusicBrainz, against recorded responses.

use media_library::http::{Http, HttpResponse, NetworkError};
use media_library::{Library, MetadataSources, MusicBrainz};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const AUDIO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/audio");
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/musicbrainz");

/// MusicBrainz, answering from the files in `tests/fixtures/musicbrainz`.
#[derive(Default)]
struct FakeMusicBrainz {
    requests: Mutex<Vec<String>>,
    busy: AtomicBool,
}

impl Http for FakeMusicBrainz {
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse, NetworkError> {
        assert_eq!(bearer, None, "MusicBrainz needs no token");
        self.requests.lock().unwrap().push(url.to_owned());
        if self.busy.load(Ordering::SeqCst) {
            return Ok(HttpResponse {
                status: 503,
                body: Vec::new(),
            });
        }
        let file = if url.contains("The%20Slip") {
            "search-the-slip.json"
        } else if url.contains("Elephants%20Dream") {
            "search-elephants-dream.json"
        } else {
            "search-unknown.json"
        };
        Ok(HttpResponse {
            status: 200,
            body: std::fs::read(Path::new(FIXTURES).join(file)).unwrap(),
        })
    }
}

struct Fixture {
    _root: tempfile::TempDir,
    library: Library,
    musicbrainz: Arc<FakeMusicBrainz>,
}

impl Fixture {
    /// A library with The Slip, Elephants Dream, an album MusicBrainz doesn't
    /// know, and a file with no artist or album at all.
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let place = |fixture: &str, relative: &str| {
            let target = root.path().join(relative);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::copy(Path::new(AUDIO).join(fixture), target).unwrap();
        };
        place("tagged.flac", "Nine Inch Nails/The Slip/01_999999.flac");
        place(
            "tagged.mp3",
            "Jan Morgenstern/Elephants Dream/1-TheWires.mp3",
        );
        place(
            "untagged.mp3",
            "Nobody Knows This Band/Holiday Tapes Volume Zero/01 Song.mp3",
        );
        place("untagged.mp3", "loose track.mp3");
        let mut library = Library::open_in_memory().unwrap();
        let source = library.add_local_source(root.path()).unwrap().id;
        library.scan_source(source, &mut |_| {}).unwrap();
        Self {
            _root: root,
            library,
            musicbrainz: Arc::new(FakeMusicBrainz::default()),
        }
    }

    fn fetch(&mut self) -> media_library::MetadataReport {
        let sources = MetadataSources {
            tmdb: None,
            musicbrainz: Some(MusicBrainz::with_http(
                self.musicbrainz.clone(),
                Duration::ZERO,
            )),
            images: None,
        };
        self.library.fetch_metadata(&sources, &mut |_| {}).unwrap()
    }

    fn album(&self, title: &str) -> media_library::Album {
        self.library
            .albums()
            .unwrap()
            .into_iter()
            .find(|album| album.title == title)
            .unwrap()
    }
}

#[test]
fn fetches_albums_and_the_address_of_their_cover() {
    let mut fixture = Fixture::new();

    let report = fixture.fetch();

    assert_eq!((report.fetched, report.not_found), (2, 1));
    assert!(report.problems.is_empty());
    let slip = fixture.album("The Slip");
    assert_eq!(
        slip.musicbrainz_id.as_deref(),
        Some("12b57d46-a192-499e-a91f-7da66790a1c1")
    );
    assert_eq!(
        slip.cover_url.as_deref(),
        Some(
            "https://coverartarchive.org/release-group/5990b23f-6412-3eaf-989c-a4831f4f95f7/front-500"
        )
    );
    let elephants = fixture.album("Elephants Dream");
    assert_eq!(elephants.year, Some(2006));
    assert!(elephants.cover_url.is_some());
    assert_eq!(fixture.album("Holiday Tapes Volume Zero").cover_url, None);
}

#[test]
fn searches_each_album_by_its_title_and_artist() {
    let mut fixture = Fixture::new();
    fixture.fetch();

    let requests = fixture.musicbrainz.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 3, "the album without a name isn't searched");
    let slip = requests
        .iter()
        .find(|url| url.contains("The%20Slip"))
        .unwrap();
    assert!(slip.starts_with("https://musicbrainz.org/ws/2/release/?query="));
    assert!(
        slip.contains("artist%3A%22Nine%20Inch%20Nails%22"),
        "{slip}"
    );
    assert!(slip.contains("fmt=json"));
}

#[test]
fn an_album_is_fetched_only_once() {
    let mut fixture = Fixture::new();
    fixture.fetch();

    let report = fixture.fetch();

    assert_eq!((report.fetched, report.not_found), (0, 0));
    assert_eq!(fixture.musicbrainz.requests.lock().unwrap().len(), 3);
}

#[test]
fn stops_when_musicbrainz_asks_to_slow_down() {
    let mut fixture = Fixture::new();
    fixture.musicbrainz.busy.store(true, Ordering::SeqCst);

    let report = fixture.fetch();

    assert_eq!(report.fetched, 0);
    assert!(report.problems[0].contains("slow down"));
    assert_eq!(
        fixture.musicbrainz.requests.lock().unwrap().len(),
        3,
        "the first album is tried 3 times, the others not at all"
    );

    fixture.musicbrainz.busy.store(false, Ordering::SeqCst);
    assert_eq!(fixture.fetch().fetched, 2, "tried again next time");
}
