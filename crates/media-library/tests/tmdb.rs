//! Fetching metadata from TMDB, against recorded responses: no network, no
//! token needed.

use media_library::http::{Http, HttpResponse, NetworkError};
use media_library::{Library, MetadataSources, Tmdb};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tmdb");
const API: &str = "https://api.themoviedb.org/3";

/// TMDB, answering from the files in `tests/fixtures/tmdb`.
#[derive(Default)]
struct FakeTmdb {
    requests: Mutex<Vec<(String, Option<String>)>>,
    offline: AtomicBool,
    refuse_token: AtomicBool,
}

impl FakeTmdb {
    fn requests(&self) -> Vec<(String, Option<String>)> {
        self.requests.lock().unwrap().clone()
    }

    fn fixture(url: &str) -> Option<&'static str> {
        let path = url.strip_prefix(API)?;
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let has = |part: &str| query.split('&').any(|pair| pair == part);
        Some(match path {
            "/search/movie" if has("query=Sintel") => "search-movie-sintel.json",
            "/search/movie" if has("query=elephantsdream") => "search-movie-elephantsdream.json",
            "/movie/45745" => "movie-45745.json",
            "/search/tv" if has("query=Pioneer%20One") => "search-tv-pioneer-one.json",
            "/tv/33050" => "tv-33050.json",
            "/tv/33050/season/1" => "tv-33050-season-1.json",
            _ => return None,
        })
    }
}

impl Http for FakeTmdb {
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse, NetworkError> {
        self.requests
            .lock()
            .unwrap()
            .push((url.to_owned(), bearer.map(str::to_owned)));
        if self.offline.load(Ordering::SeqCst) {
            return Err(NetworkError("network is unreachable".to_owned()));
        }
        if self.refuse_token.load(Ordering::SeqCst) {
            return Ok(HttpResponse {
                status: 401,
                body: br#"{"status_code":7}"#.to_vec(),
            });
        }
        Ok(match Self::fixture(url) {
            Some(file) => HttpResponse {
                status: 200,
                body: std::fs::read(Path::new(FIXTURES).join(file)).unwrap(),
            },
            None => HttpResponse {
                status: 404,
                body: br#"{"status_code":34}"#.to_vec(),
            },
        })
    }
}

struct Fixture {
    _root: tempfile::TempDir,
    library: Library,
    tmdb: Arc<FakeTmdb>,
}

impl Fixture {
    fn new(files: &[&str]) -> Self {
        let root = tempfile::tempdir().unwrap();
        for file in files {
            let path = root.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"video").unwrap();
        }
        let mut library = Library::open_in_memory().unwrap();
        let source = library.add_local_source(root.path()).unwrap().id;
        library.scan_source(source, &mut |_| {}).unwrap();
        Self {
            _root: root,
            library,
            tmdb: Arc::new(FakeTmdb::default()),
        }
    }

    fn sources(&self) -> MetadataSources {
        MetadataSources {
            tmdb: Some(Tmdb::with_http(self.tmdb.clone(), "test-token", "en-US")),
            musicbrainz: None,
            images: None,
        }
    }

    fn fetch(&mut self) -> media_library::MetadataReport {
        let sources = self.sources();
        self.library.fetch_metadata(&sources, &mut |_| {}).unwrap()
    }
}

#[test]
fn fetches_a_film() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv"]);

    let report = fixture.fetch();

    assert_eq!((report.fetched, report.not_found), (1, 0));
    assert!(report.problems.is_empty());
    let sintel = &fixture.library.movies().unwrap()[0];
    assert_eq!(sintel.title, "Sintel");
    assert_eq!(sintel.year, Some(2010));
    assert_eq!(sintel.tmdb_id, Some(45745));
    assert_eq!(sintel.runtime_minutes, Some(14));
    assert_eq!(sintel.genres, ["Animation", "Fantasy", "Adventure"]);
    assert!(sintel.overview.as_deref().unwrap().contains("dragon"));
    assert!(sintel.rating.unwrap() > 7.0);
    assert_eq!(
        sintel.poster_url.as_deref(),
        Some("https://image.tmdb.org/t/p/w500/l98Zns4oQe1BSvbF4hJ8oL6VSf0.jpg")
    );
    assert!(
        sintel
            .backdrop_url
            .as_deref()
            .unwrap()
            .starts_with("https://image.tmdb.org/t/p/w1280/")
    );
    let cast = fixture.library.movie_cast(sintel.id).unwrap();
    assert_eq!(cast[0].name, "Halina Reijn");
    assert_eq!(cast[0].character.as_deref(), Some("Sintel (voice)"));
}

#[test]
fn sends_the_token_in_a_header_never_in_the_url() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv"]);
    fixture.fetch();

    let requests = fixture.tmdb.requests();
    assert!(!requests.is_empty());
    for (url, bearer) in requests {
        assert_eq!(bearer.as_deref(), Some("test-token"));
        assert!(!url.contains("test-token"), "{url}");
        assert!(url.contains("language=en-US"), "{url}");
    }
}

#[test]
fn fetches_a_series_its_seasons_and_episodes() {
    let mut fixture = Fixture::new(&[
        "Pioneer One/Pioneer.One.S01E01.720p.x264-VODO.mp4",
        "Pioneer One/pioneer one 1x02.mp4",
    ]);

    let report = fixture.fetch();

    assert_eq!(report.fetched, 1);
    assert!(report.problems.is_empty());
    let series = &fixture.library.series().unwrap()[0];
    assert_eq!(series.name, "Pioneer One");
    assert_eq!(series.tmdb_id, Some(33050));
    assert_eq!(series.first_aired.as_deref(), Some("2010-06-16"));
    assert!(series.genres.contains(&"Drama".to_owned()));
    assert!(!fixture.library.series_cast(series.id).unwrap().is_empty());
    let season = &fixture.library.seasons(series.id).unwrap()[0];
    assert_eq!(season.name.as_deref(), Some("Season 1"));
    let episodes = fixture.library.episodes(season.id).unwrap();
    let titles: Vec<_> = episodes
        .iter()
        .map(|episode| episode.title.as_deref().unwrap())
        .collect();
    assert_eq!(titles, ["Earthfall", "The Man From Mars"]);
    assert_eq!(episodes[0].runtime_minutes, Some(35));
    assert_eq!(episodes[0].aired.as_deref(), Some("2010-06-16"));
}

#[test]
fn an_unknown_title_is_not_searched_again_right_away() {
    let mut fixture = Fixture::new(&["elephantsdream.mov"]);

    let first = fixture.fetch();
    assert_eq!((first.fetched, first.not_found), (0, 1));
    assert!(first.problems.is_empty());
    let movie = &fixture.library.movies().unwrap()[0];
    assert_eq!(movie.title, "elephantsdream");
    assert_eq!(movie.tmdb_id, None);

    let requests = fixture.tmdb.requests().len();
    let second = fixture.fetch();
    assert_eq!((second.fetched, second.not_found), (0, 0));
    assert_eq!(fixture.tmdb.requests().len(), requests);
}

#[test]
fn what_was_fetched_is_not_fetched_again() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv", "Pioneer One/Pioneer.One.S01E01.mkv"]);
    fixture.fetch();
    let requests = fixture.tmdb.requests().len();

    let report = fixture.fetch();

    assert_eq!(report.fetched, 0);
    assert_eq!(fixture.tmdb.requests().len(), requests, "no request at all");
}

#[test]
fn a_new_episode_of_a_known_series_only_fetches_its_season() {
    let root = tempfile::tempdir().unwrap();
    let write = |name: &str| std::fs::write(root.path().join(name), b"video").unwrap();
    write("Pioneer.One.S01E01.mkv");
    let mut library = Library::open_in_memory().unwrap();
    let source = library.add_local_source(root.path()).unwrap().id;
    library.scan_source(source, &mut |_| {}).unwrap();
    let tmdb = Arc::new(FakeTmdb::default());
    let sources = MetadataSources {
        tmdb: Some(Tmdb::with_http(tmdb.clone(), "test-token", "en-US")),
        musicbrainz: None,
        images: None,
    };
    library.fetch_metadata(&sources, &mut |_| {}).unwrap();
    let before = tmdb.requests().len();

    write("Pioneer.One.S01E03.mkv");
    library.scan_source(source, &mut |_| {}).unwrap();
    library.fetch_metadata(&sources, &mut |_| {}).unwrap();

    let new_requests: Vec<_> = tmdb.requests()[before..]
        .iter()
        .map(|(url, _)| url.clone())
        .collect();
    assert_eq!(new_requests.len(), 1, "{new_requests:?}");
    assert!(new_requests[0].contains("/tv/33050/season/1"));
    let season = library.seasons(library.series().unwrap()[0].id).unwrap()[0].id;
    let titles: Vec<_> = library
        .episodes(season)
        .unwrap()
        .into_iter()
        .map(|episode| episode.title.unwrap())
        .collect();
    assert_eq!(titles, ["Earthfall", "Alone in the Night"]);
}

#[test]
fn without_network_the_library_keeps_working_and_tries_later() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv", "Pioneer One/Pioneer.One.S01E01.mkv"]);
    fixture.tmdb.offline.store(true, Ordering::SeqCst);

    let offline = fixture.fetch();

    assert_eq!(offline.fetched, 0);
    assert!(offline.problems[0].contains("couldn't be reached"));
    assert_eq!(
        fixture.tmdb.requests().len(),
        1,
        "stops at the first failure"
    );
    assert_eq!(fixture.library.movies().unwrap()[0].title, "Sintel");

    fixture.tmdb.offline.store(false, Ordering::SeqCst);
    let online = fixture.fetch();
    assert_eq!(online.fetched, 2);
    assert!(online.problems.is_empty());
}

#[test]
fn a_refused_token_stops_with_a_clear_message() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv"]);
    fixture.tmdb.refuse_token.store(true, Ordering::SeqCst);

    let report = fixture.fetch();

    assert!(report.problems[0].contains("TMDB_API_TOKEN"));
    assert_eq!(fixture.library.movies().unwrap()[0].tmdb_id, None);
}

#[test]
fn without_a_token_nothing_is_fetched() {
    let mut fixture = Fixture::new(&["Sintel (2010).mkv"]);

    let report = fixture
        .library
        .fetch_metadata(&MetadataSources::default(), &mut |_| {})
        .unwrap();

    assert_eq!(report, media_library::MetadataReport::default());
    assert_eq!(fixture.library.movies().unwrap()[0].title, "Sintel");
}
