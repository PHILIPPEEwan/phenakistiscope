//! The library without a network: every API failing, and images kept in the
//! cache.

use media_library::http::{Http, HttpResponse, NetworkError};
use media_library::{ImageCache, Library, MetadataSources, MusicBrainz, Refetch, Tmdb};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

/// TMDB, MusicBrainz and the image servers, from recorded responses. Album
/// covers don't exist. `offline` makes every request fail.
#[derive(Default)]
struct FakeInternet {
    offline: AtomicBool,
    requests: Mutex<Vec<String>>,
}

impl FakeInternet {
    fn requests_to(&self, host: &str) -> usize {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|url| url.contains(host))
            .count()
    }
}

impl Http for FakeInternet {
    fn get(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, NetworkError> {
        self.requests.lock().unwrap().push(url.to_owned());
        if self.offline.load(Ordering::SeqCst) {
            return Err(NetworkError("network is unreachable".to_owned()));
        }
        let fixture = |file: &str| HttpResponse {
            status: 200,
            body: std::fs::read(Path::new(FIXTURES).join(file)).unwrap(),
        };
        Ok(if url.contains("/search/movie") {
            fixture("tmdb/search-movie-sintel.json")
        } else if url.contains("/movie/45745") {
            fixture("tmdb/movie-45745.json")
        } else if url.contains("musicbrainz.org") {
            fixture("musicbrainz/search-the-slip.json")
        } else if url.starts_with("https://image.tmdb.org/") {
            HttpResponse {
                status: 200,
                body: b"an image".to_vec(),
            }
        } else {
            HttpResponse {
                status: 404,
                body: Vec::new(),
            }
        })
    }
}

struct Fixture {
    root: tempfile::TempDir,
    library: Library,
    internet: Arc<FakeInternet>,
    images: ImageCache,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let media = root.path().join("media");
        std::fs::create_dir_all(media.join("Nine Inch Nails/The Slip")).unwrap();
        std::fs::write(media.join("Sintel (2010).mkv"), b"video").unwrap();
        std::fs::copy(
            Path::new(FIXTURES).join("audio/tagged.flac"),
            media.join("Nine Inch Nails/The Slip/01_999999.flac"),
        )
        .unwrap();
        let mut library = Library::open_in_memory().unwrap();
        let source = library.add_local_source(&media).unwrap().id;
        library.scan_source(source, &mut |_| {}).unwrap();
        let internet = Arc::new(FakeInternet::default());
        let images = ImageCache::with_http(root.path().join("images"), internet.clone());
        Self {
            root,
            library,
            internet,
            images,
        }
    }

    fn fetch(&mut self) -> media_library::MetadataReport {
        let sources = MetadataSources {
            tmdb: Some(Tmdb::with_http(self.internet.clone(), "token", "en-US")),
            musicbrainz: Some(MusicBrainz::with_http(
                self.internet.clone(),
                Duration::ZERO,
            )),
            images: Some(self.images.clone()),
        };
        self.library.fetch_metadata(&sources, &mut |_| {}).unwrap()
    }

    fn cached_files(&self) -> usize {
        walk(&self.root.path().join("images"))
    }
}

fn walk(folder: &Path) -> usize {
    std::fs::read_dir(folder).map_or(0, |entries| {
        entries
            .map(|entry| entry.unwrap().path())
            .map(|path| if path.is_dir() { walk(&path) } else { 1 })
            .sum()
    })
}

#[test]
fn the_library_works_with_every_api_failing() {
    let mut fixture = Fixture::new();
    fixture.internet.offline.store(true, Ordering::SeqCst);

    let report = fixture.fetch();

    assert_eq!(report.fetched, 0);
    assert_eq!(report.problems.len(), 2, "{:?}", report.problems);
    assert!(report.problems[0].starts_with("TMDB couldn't be reached"));
    assert!(report.problems[1].starts_with("MusicBrainz couldn't be reached"));
    let movies = fixture.library.movies().unwrap();
    assert_eq!(movies[0].title, "Sintel");
    assert_eq!(movies[0].year, Some(2010));
    let albums = fixture.library.albums().unwrap();
    assert_eq!(albums[0].title, "The Slip");
    assert_eq!(
        fixture.library.tracks(albums[0].id).unwrap()[0].title,
        "999,999"
    );
    assert!(fixture.library.file_path(movies[0].file).unwrap().is_some());
}

#[test]
fn downloads_images_and_shows_them_offline() {
    let mut fixture = Fixture::new();

    let report = fixture.fetch();

    // Sintel's poster, backdrop and 2 cast photos.
    assert_eq!(report.images_downloaded, 4, "{report:?}");
    assert_eq!(report.images_missing, 1, "The Slip's cover doesn't exist");
    let sintel = fixture.library.movies().unwrap()[0].clone();
    let poster = fixture
        .images
        .cached(sintel.poster_url.as_deref().unwrap())
        .unwrap();
    assert_eq!(std::fs::read(poster).unwrap(), b"an image");
    let cover = fixture.library.albums().unwrap()[0]
        .cover_url
        .clone()
        .unwrap();
    assert_eq!(
        fixture.images.cached(&cover),
        None,
        "a placeholder is shown"
    );

    fixture.internet.offline.store(true, Ordering::SeqCst);
    fixture.library.refetch(Refetch::Movie(sintel.id)).unwrap();
    let offline = fixture.fetch();

    assert!(offline.problems[0].starts_with("TMDB couldn't be reached"));
    let still = fixture.library.movies().unwrap()[0].clone();
    assert_eq!(
        still, sintel,
        "what was fetched stays when the refresh fails"
    );
    assert!(
        fixture
            .images
            .cached(still.poster_url.as_deref().unwrap())
            .is_some()
    );
}

#[test]
fn an_image_the_server_doesnt_have_is_not_asked_for_again() {
    let mut fixture = Fixture::new();
    fixture.fetch();
    let covers = fixture.internet.requests_to("coverartarchive.org");
    assert_eq!(covers, 1);

    fixture
        .library
        .refetch(Refetch::Album(fixture.library.albums().unwrap()[0].id))
        .unwrap();
    fixture.fetch();

    assert_eq!(fixture.internet.requests_to("coverartarchive.org"), covers);
}

#[test]
fn removes_the_images_no_item_uses_any_more() {
    let mut fixture = Fixture::new();
    fixture.fetch();
    assert_eq!(
        fixture.cached_files(),
        5,
        "4 images and 1 missing-image marker"
    );

    let source = fixture.library.sources().unwrap()[0].id;
    fixture.library.remove_source(source).unwrap();
    let removed = fixture.library.clean_image_cache(&fixture.images).unwrap();

    assert_eq!(removed, 5);
    assert_eq!(fixture.cached_files(), 0);
}
