//! MusicBrainz, for albums, and the Cover Art Archive, for their covers.
//!
//! MusicBrainz allows one request per second, and asks every application to
//! name itself in its User-Agent. See `docs/technical/external-apis.md`.

use crate::http::{Http, NetworkHttp, encode};
use serde::Deserialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const API: &str = "https://musicbrainz.org/ws/2";
const COVERS: &str = "https://coverartarchive.org";
/// A little more than the one second MusicBrainz asks for between requests.
const INTERVAL: Duration = Duration::from_millis(1100);
/// Search results scoring less than this, out of 100, are another album.
const MIN_SCORE: i64 = 90;
/// How many times a request refused with HTTP 503 is tried again, waiting
/// twice as long each time.
const RETRIES: u32 = 2;

/// A client of the MusicBrainz API.
#[derive(Clone)]
pub struct MusicBrainz {
    http: Arc<dyn Http>,
    interval: Duration,
    last_request: Arc<Mutex<Option<Instant>>>,
}

/// Why MusicBrainz couldn't answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MusicBrainzError {
    /// No network, or MusicBrainz didn't answer.
    Unreachable(String),
    /// MusicBrainz refused the request: too many requests from this address.
    RateLimited,
    /// Any other answer MusicBrainz shouldn't give.
    Unexpected(String),
}

impl MusicBrainzError {
    /// The message for the user, when fetching stops because of this error.
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Unreachable(error) => format!(
                "MusicBrainz couldn't be reached ({error}). Album covers will be fetched once the network is back."
            ),
            Self::RateLimited => {
                "MusicBrainz asked us to slow down. The other albums will be fetched next time."
                    .to_owned()
            }
            Self::Unexpected(error) => format!("MusicBrainz gave an unexpected answer ({error})."),
        }
    }
}

/// What MusicBrainz knows about an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlbumMetadata {
    /// The MusicBrainz release.
    pub release_id: String,
    /// The MusicBrainz artist.
    pub artist_id: Option<String>,
    pub year: Option<i64>,
    /// The front cover, 500 pixels wide, from the Cover Art Archive.
    pub cover_url: String,
}

impl MusicBrainz {
    /// A client that makes at most one request per second.
    pub fn new() -> Self {
        Self::with_http(Arc::new(NetworkHttp::new()), INTERVAL)
    }

    /// A client that makes its requests through `http`, waiting `interval`
    /// between two of them. Tests use no wait.
    pub fn with_http(http: Arc<dyn Http>, interval: Duration) -> Self {
        Self {
            http,
            interval,
            last_request: Arc::new(Mutex::new(None)),
        }
    }

    /// Finds the album called `album` by `artist`.
    pub(crate) fn find_album(
        &self,
        artist: &str,
        album: &str,
    ) -> Result<Option<AlbumMetadata>, MusicBrainzError> {
        let query = format!(
            "release:\"{}\" AND artist:\"{}\"",
            quoted(album),
            quoted(artist)
        );
        let url = format!("{API}/release/?query={}&fmt=json&limit=5", encode(&query));
        let mut attempt = 0;
        let response = loop {
            self.wait_for_turn();
            let response = self
                .http
                .get(&url, None)
                .map_err(|error| MusicBrainzError::Unreachable(error.0))?;
            if response.status != 503 || attempt == RETRIES {
                break response;
            }
            attempt += 1;
            std::thread::sleep(self.interval * 2_u32.pow(attempt));
        };
        let found: Releases = match response.status {
            200 => serde_json::from_slice(&response.body)
                .map_err(|error| MusicBrainzError::Unexpected(error.to_string()))?,
            503 => return Err(MusicBrainzError::RateLimited),
            500..=599 => {
                return Err(MusicBrainzError::Unreachable(format!(
                    "HTTP {}",
                    response.status
                )));
            }
            status => return Err(MusicBrainzError::Unexpected(format!("HTTP {status}"))),
        };
        let mut candidates: Vec<Release> = found
            .releases
            .into_iter()
            .filter(|release| release.score >= MIN_SCORE)
            .collect();
        // Official releases first; the search already sorts by score.
        candidates.sort_by_key(|release| release.status.as_deref() != Some("Official"));
        Ok(candidates.into_iter().next().map(|release| {
            // The release group's cover: any release of the album that has one.
            let cover_url = match &release.release_group {
                Some(group) => format!("{COVERS}/release-group/{}/front-500", group.id),
                None => format!("{COVERS}/release/{}/front-500", release.id),
            };
            AlbumMetadata {
                artist_id: release
                    .artist_credit
                    .into_iter()
                    .next()
                    .map(|credit| credit.artist.id),
                year: release
                    .date
                    .as_deref()
                    .and_then(|date| date.get(..4)?.parse().ok()),
                release_id: release.id,
                cover_url,
            }
        }))
    }

    /// Sleeps until the interval since the last request has passed.
    fn wait_for_turn(&self) {
        let mut last = self
            .last_request
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(previous) = *last {
            let elapsed = previous.elapsed();
            if elapsed < self.interval {
                std::thread::sleep(self.interval - elapsed);
            }
        }
        *last = Some(Instant::now());
    }
}

impl Default for MusicBrainz {
    fn default() -> Self {
        Self::new()
    }
}

/// Escapes a value for a quoted phrase in a MusicBrainz search.
fn quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[derive(Deserialize)]
struct Releases {
    #[serde(default)]
    releases: Vec<Release>,
}

#[derive(Deserialize)]
struct Release {
    id: String,
    #[serde(default)]
    score: i64,
    status: Option<String>,
    date: Option<String>,
    #[serde(rename = "artist-credit", default)]
    artist_credit: Vec<ArtistCredit>,
    #[serde(rename = "release-group")]
    release_group: Option<ReleaseGroup>,
}

#[derive(Deserialize)]
struct ArtistCredit {
    artist: Artist,
}

#[derive(Deserialize)]
struct Artist {
    id: String,
}

#[derive(Deserialize)]
struct ReleaseGroup {
    id: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{HttpResponse, NetworkError};

    struct Empty;

    impl Http for Empty {
        fn get(&self, _: &str, _: Option<&str>) -> Result<HttpResponse, NetworkError> {
            Ok(HttpResponse {
                status: 200,
                body: br#"{"releases": []}"#.to_vec(),
            })
        }
    }

    #[test]
    fn escapes_quotes_in_a_search() {
        assert_eq!(quoted(r#"Say "Hi" \o/"#), r#"Say \"Hi\" \\o/"#);
    }

    #[test]
    fn waits_between_two_requests() {
        let interval = Duration::from_millis(150);
        let client = MusicBrainz::with_http(Arc::new(Empty), interval);
        let start = Instant::now();
        for _ in 0..3 {
            client.find_album("Artist", "Album").unwrap();
        }
        assert!(start.elapsed() >= interval * 2, "{:?}", start.elapsed());
    }
}
