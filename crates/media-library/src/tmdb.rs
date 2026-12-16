//! TMDB, for films and series: posters, backdrops, summaries, cast, genres
//! and durations.
//!
//! Its terms of use, and the attribution they require, are in
//! `docs/technical/external-apis.md`.

use crate::http::{Http, NetworkHttp};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;

/// The notice TMDB's terms require, word for word, next to TMDB's logo.
pub const TMDB_NOTICE: &str = "This product uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB.";

const API: &str = "https://api.themoviedb.org/3";
const IMAGES: &str = "https://image.tmdb.org/t/p";
/// Image sizes: large enough for a TV, never the original.
const POSTER_SIZE: &str = "w500";
const BACKDROP_SIZE: &str = "w1280";
const STILL_SIZE: &str = "w300";
const PROFILE_SIZE: &str = "w185";
/// How many cast members are kept for each film or series.
const CAST_SIZE: usize = 10;

/// A client of the TMDB API.
#[derive(Clone)]
pub struct Tmdb {
    http: Arc<dyn Http>,
    token: String,
    language: String,
}

/// Why TMDB couldn't answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TmdbError {
    /// No network, or TMDB didn't answer.
    Unreachable(String),
    /// The token was refused.
    Unauthorized,
    /// Too many requests: try again later.
    RateLimited,
    /// What was asked for doesn't exist.
    NotFound,
    /// Any other answer TMDB shouldn't give.
    Unexpected(String),
}

impl TmdbError {
    /// The message for the user, when fetching stops because of this error.
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Unreachable(error) => format!(
                "TMDB couldn't be reached ({error}). The library is still usable, and the missing information will be fetched once the network is back."
            ),
            Self::Unauthorized => "TMDB refused the token. Check TMDB_API_TOKEN: it must be the API Read Access Token from your TMDB account settings.".to_owned(),
            Self::RateLimited => "TMDB asked us to slow down. The missing information will be fetched next time.".to_owned(),
            Self::NotFound => "TMDB doesn't know this item.".to_owned(),
            Self::Unexpected(error) => format!("TMDB gave an unexpected answer ({error})."),
        }
    }
}

/// The metadata of a film.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MovieMetadata {
    pub tmdb_id: i64,
    pub title: String,
    pub original_title: Option<String>,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub runtime_minutes: Option<i64>,
    pub release_date: Option<String>,
    pub rating: Option<f64>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub cast: Vec<CastMemberMetadata>,
}

/// The metadata of a series.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SeriesMetadata {
    pub tmdb_id: i64,
    pub name: String,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub first_aired: Option<String>,
    pub rating: Option<f64>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub cast: Vec<CastMemberMetadata>,
}

/// The metadata of a season, with its episodes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SeasonMetadata {
    pub name: Option<String>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub episodes: Vec<EpisodeMetadata>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EpisodeMetadata {
    pub number: i64,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub runtime_minutes: Option<i64>,
    pub aired: Option<String>,
    pub still_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CastMemberMetadata {
    pub name: String,
    pub character: Option<String>,
    pub profile_url: Option<String>,
}

impl Tmdb {
    /// A client that sends `token`, the API Read Access Token, and asks for
    /// text in `language`, such as `en-US` or `fr-FR`.
    pub fn new(token: impl Into<String>, language: impl Into<String>) -> Self {
        Self::with_http(Arc::new(NetworkHttp::new()), token, language)
    }

    /// A client that makes its requests through `http`, for tests.
    pub fn with_http(
        http: Arc<dyn Http>,
        token: impl Into<String>,
        language: impl Into<String>,
    ) -> Self {
        Self {
            http,
            token: token.into(),
            language: language.into(),
        }
    }

    /// Finds the film called `title`, released in `year` if it is known.
    pub(crate) fn find_movie(
        &self,
        title: &str,
        year: Option<i64>,
    ) -> Result<Option<i64>, TmdbError> {
        let search = |year: Option<i64>| {
            let mut query = vec![
                ("query", title.to_owned()),
                ("include_adult", "false".to_owned()),
            ];
            if let Some(year) = year {
                query.push(("year", year.to_string()));
            }
            self.get::<Page<MovieResult>>("/search/movie", &query)
        };
        let mut results = search(year)?.results;
        if results.is_empty() && year.is_some() {
            // The year in the file name may be wrong.
            results = search(None)?.results;
        }
        let year_of = |result: &MovieResult| year_of(result.release_date.as_deref());
        let best = year
            .and_then(|year| {
                results
                    .iter()
                    .find(|result| year_of(result) == Some(year))
                    .or_else(|| {
                        results.iter().find(|result| {
                            year_of(result).is_some_and(|found| (found - year).abs() <= 1)
                        })
                    })
            })
            .or(results.first());
        Ok(best.map(|result| result.id))
    }

    /// The details and cast of the film with this TMDB ID.
    pub(crate) fn movie(&self, id: i64) -> Result<MovieMetadata, TmdbError> {
        let details: MovieDetails = self.get(
            &format!("/movie/{id}"),
            &[("append_to_response", "credits".to_owned())],
        )?;
        Ok(MovieMetadata {
            tmdb_id: details.id,
            title: details.title,
            original_title: text(details.original_title),
            overview: text(details.overview),
            genres: details.genres.into_iter().map(|genre| genre.name).collect(),
            runtime_minutes: details.runtime.filter(|minutes| *minutes > 0),
            release_date: text(details.release_date),
            rating: details.vote_average.filter(|rating| *rating > 0.0),
            poster_url: image(POSTER_SIZE, details.poster_path),
            backdrop_url: image(BACKDROP_SIZE, details.backdrop_path),
            cast: cast(details.credits),
        })
    }

    /// Finds the series called `name`.
    pub(crate) fn find_series(&self, name: &str) -> Result<Option<i64>, TmdbError> {
        let page: Page<SeriesResult> = self.get(
            "/search/tv",
            &[
                ("query", name.to_owned()),
                ("include_adult", "false".to_owned()),
            ],
        )?;
        Ok(page.results.first().map(|result| result.id))
    }

    /// The details and cast of the series with this TMDB ID.
    pub(crate) fn series(&self, id: i64) -> Result<SeriesMetadata, TmdbError> {
        let details: SeriesDetails = self.get(
            &format!("/tv/{id}"),
            &[("append_to_response", "credits".to_owned())],
        )?;
        Ok(SeriesMetadata {
            tmdb_id: details.id,
            name: details.name,
            overview: text(details.overview),
            genres: details.genres.into_iter().map(|genre| genre.name).collect(),
            first_aired: text(details.first_air_date),
            rating: details.vote_average.filter(|rating| *rating > 0.0),
            poster_url: image(POSTER_SIZE, details.poster_path),
            backdrop_url: image(BACKDROP_SIZE, details.backdrop_path),
            cast: cast(details.credits),
        })
    }

    /// A season of the series with this TMDB ID, with its episodes.
    pub(crate) fn season(&self, series: i64, number: i64) -> Result<SeasonMetadata, TmdbError> {
        let details: SeasonDetails = self.get(&format!("/tv/{series}/season/{number}"), &[])?;
        Ok(SeasonMetadata {
            name: text(details.name),
            overview: text(details.overview),
            poster_url: image(POSTER_SIZE, details.poster_path),
            episodes: details
                .episodes
                .into_iter()
                .map(|episode| EpisodeMetadata {
                    number: episode.episode_number,
                    title: text(episode.name),
                    overview: text(episode.overview),
                    runtime_minutes: episode.runtime.filter(|minutes| *minutes > 0),
                    aired: text(episode.air_date),
                    still_url: image(STILL_SIZE, episode.still_path),
                })
                .collect(),
        })
    }

    fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, TmdbError> {
        let mut url = format!("{API}{path}?language={}", encode(&self.language));
        for (key, value) in query {
            url.push('&');
            url.push_str(key);
            url.push('=');
            url.push_str(&encode(value));
        }
        let response = self
            .http
            .get(&url, Some(&self.token))
            .map_err(|error| TmdbError::Unreachable(error.0))?;
        match response.status {
            200 => serde_json::from_slice(&response.body)
                .map_err(|error| TmdbError::Unexpected(error.to_string())),
            401 => Err(TmdbError::Unauthorized),
            404 => Err(TmdbError::NotFound),
            429 => Err(TmdbError::RateLimited),
            500..=599 => Err(TmdbError::Unreachable(format!("HTTP {}", response.status))),
            status => Err(TmdbError::Unexpected(format!("HTTP {status}"))),
        }
    }
}

/// Percent-encodes a query value.
fn encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// `None` for a missing or empty text: TMDB sends `""` for unknown values.
fn text(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.trim().is_empty())
}

fn image(size: &str, path: Option<String>) -> Option<String> {
    text(path).map(|path| format!("{IMAGES}/{size}{path}"))
}

fn year_of(date: Option<&str>) -> Option<i64> {
    date?.get(..4)?.parse().ok()
}

fn cast(credits: Credits) -> Vec<CastMemberMetadata> {
    let mut cast = credits.cast;
    cast.sort_by_key(|member| member.order.unwrap_or(i64::MAX));
    cast.into_iter()
        .take(CAST_SIZE)
        .map(|member| CastMemberMetadata {
            name: member.name,
            character: text(member.character),
            profile_url: image(PROFILE_SIZE, member.profile_path),
        })
        .collect()
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    results: Vec<T>,
}

#[derive(Deserialize)]
struct MovieResult {
    id: i64,
    release_date: Option<String>,
}

#[derive(Deserialize)]
struct SeriesResult {
    id: i64,
}

#[derive(Deserialize)]
struct Genre {
    name: String,
}

#[derive(Deserialize, Default)]
struct Credits {
    #[serde(default)]
    cast: Vec<CastEntry>,
}

#[derive(Deserialize)]
struct CastEntry {
    name: String,
    character: Option<String>,
    profile_path: Option<String>,
    order: Option<i64>,
}

#[derive(Deserialize)]
struct MovieDetails {
    id: i64,
    title: String,
    original_title: Option<String>,
    overview: Option<String>,
    #[serde(default)]
    genres: Vec<Genre>,
    runtime: Option<i64>,
    release_date: Option<String>,
    vote_average: Option<f64>,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
    #[serde(default)]
    credits: Credits,
}

#[derive(Deserialize)]
struct SeriesDetails {
    id: i64,
    name: String,
    overview: Option<String>,
    #[serde(default)]
    genres: Vec<Genre>,
    first_air_date: Option<String>,
    vote_average: Option<f64>,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
    #[serde(default)]
    credits: Credits,
}

#[derive(Deserialize)]
struct SeasonDetails {
    name: Option<String>,
    overview: Option<String>,
    poster_path: Option<String>,
    #[serde(default)]
    episodes: Vec<EpisodeDetails>,
}

#[derive(Deserialize)]
struct EpisodeDetails {
    episode_number: i64,
    name: Option<String>,
    overview: Option<String>,
    runtime: Option<i64>,
    air_date: Option<String>,
    still_path: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{HttpResponse, NetworkError};

    /// Answers every search with the same three films.
    struct ThreeSintels;

    impl Http for ThreeSintels {
        fn get(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, NetworkError> {
            let body = if url.contains("year=1999") {
                r#"{"results": []}"#
            } else {
                r#"{"results": [
                    {"id": 1, "release_date": "2021-05-01"},
                    {"id": 2, "release_date": "2010-09-30"},
                    {"id": 3, "release_date": ""}
                ]}"#
            };
            Ok(HttpResponse {
                status: 200,
                body: body.as_bytes().to_vec(),
            })
        }
    }

    #[test]
    fn picks_the_result_released_in_the_year_of_the_file() {
        let tmdb = Tmdb::with_http(Arc::new(ThreeSintels), "token", "en-US");
        assert_eq!(tmdb.find_movie("Sintel", Some(2010)), Ok(Some(2)));
        assert_eq!(
            tmdb.find_movie("Sintel", Some(2011)),
            Ok(Some(2)),
            "one year off"
        );
        assert_eq!(
            tmdb.find_movie("Sintel", None),
            Ok(Some(1)),
            "the most relevant"
        );
        assert_eq!(
            tmdb.find_movie("Sintel", Some(1999)),
            Ok(Some(1)),
            "a wrong year searches again without it"
        );
    }

    #[test]
    fn encodes_query_values() {
        assert_eq!(encode("Pioneer One"), "Pioneer%20One");
        assert_eq!(encode("Amélie & co"), "Am%C3%A9lie%20%26%20co");
        assert_eq!(encode("fr-FR"), "fr-FR");
    }
}
