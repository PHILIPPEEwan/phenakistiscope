//! Reading the library: films, series, seasons, episodes, albums and tracks,
//! as the interface and the phone remote show them.
//!
//! Each title is the one fetched from TMDB when there is one, or else the one
//! recognized from the file name.

use crate::Result;
use crate::ids::{AlbumId, ArtistId, EpisodeId, FileId, MovieId, SeasonId, SeriesId, TrackId};
use crate::library::Library;
use rusqlite::{OptionalExtension, Row};
use std::path::PathBuf;

/// A film.
#[derive(Debug, Clone, PartialEq)]
pub struct Movie {
    pub id: MovieId,
    pub file: FileId,
    pub title: String,
    pub year: Option<i64>,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub runtime_minutes: Option<i64>,
    /// The average rating on TMDB, out of 10.
    pub rating: Option<f64>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub tmdb_id: Option<i64>,
    pub favorite: bool,
    /// The file wasn't found by the last scan of its source.
    pub missing: bool,
    /// When the file was found, in seconds since the Unix epoch.
    pub added_at: i64,
}

/// A series.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub id: SeriesId,
    pub name: String,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub first_aired: Option<String>,
    pub rating: Option<f64>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub tmdb_id: Option<i64>,
    pub favorite: bool,
    /// How many episodes the library holds.
    pub episode_count: i64,
}

/// A season of a series.
#[derive(Debug, Clone, PartialEq)]
pub struct Season {
    pub id: SeasonId,
    pub series: SeriesId,
    pub number: i64,
    /// The season's name on TMDB, if it has one.
    pub name: Option<String>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub episode_count: i64,
}

/// An episode of a series.
#[derive(Debug, Clone, PartialEq)]
pub struct Episode {
    pub id: EpisodeId,
    pub file: FileId,
    pub season: SeasonId,
    pub season_number: i64,
    pub number: i64,
    /// The episode's title on TMDB, if it was fetched.
    pub title: Option<String>,
    pub overview: Option<String>,
    pub runtime_minutes: Option<i64>,
    pub aired: Option<String>,
    pub still_url: Option<String>,
    pub favorite: bool,
    pub missing: bool,
}

/// Someone in the cast of a film or a series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastMember {
    pub name: String,
    pub character: Option<String>,
    pub profile_url: Option<String>,
}

/// An album.
#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    pub id: AlbumId,
    pub artist: ArtistId,
    pub artist_name: String,
    pub title: String,
    pub year: Option<i64>,
    pub cover_url: Option<String>,
    pub musicbrainz_id: Option<String>,
    pub favorite: bool,
    pub track_count: i64,
}

/// A music track.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: TrackId,
    pub file: FileId,
    pub album: AlbumId,
    pub disc_number: Option<i64>,
    pub number: Option<i64>,
    pub title: String,
    /// The track's own artist, or else the album's.
    pub artist_name: String,
    pub duration_seconds: Option<f64>,
    pub missing: bool,
}

impl Library {
    /// Every film, by title.
    pub fn movies(&self) -> Result<Vec<Movie>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT movie.id, file_id, coalesce(tmdb_title, title) AS shown_title,
                    coalesce(CAST(substr(release_date, 1, 4) AS INTEGER), year),
                    overview, runtime_minutes, rating, poster_url, backdrop_url, tmdb_id,
                    favorite, missing_since IS NOT NULL, file.added_at, genres
             FROM movie JOIN file ON file.id = movie.file_id
             ORDER BY shown_title COLLATE NOCASE, movie.id",
        )?;
        let movies = statement
            .query_map([], movie_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(movies)
    }

    /// Every series, by name.
    pub fn series(&self) -> Result<Vec<Series>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT series.id, coalesce(tmdb_name, name) AS shown_name, overview, first_aired,
                    rating, poster_url, backdrop_url, tmdb_id, favorite,
                    (SELECT count(*) FROM episode JOIN season ON season.id = episode.season_id
                     WHERE season.series_id = series.id),
                    genres
             FROM series
             ORDER BY shown_name COLLATE NOCASE, series.id",
        )?;
        let series = statement
            .query_map([], |row| {
                Ok(Series {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    overview: row.get(2)?,
                    genres: genres(row.get(10)?),
                    first_aired: row.get(3)?,
                    rating: row.get(4)?,
                    poster_url: row.get(5)?,
                    backdrop_url: row.get(6)?,
                    tmdb_id: row.get(7)?,
                    favorite: row.get(8)?,
                    episode_count: row.get(9)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(series)
    }

    /// The seasons of a series, in order.
    pub fn seasons(&self, series: SeriesId) -> Result<Vec<Season>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id, series_id, number, tmdb_name, overview, poster_url,
                    (SELECT count(*) FROM episode WHERE episode.season_id = season.id)
             FROM season WHERE series_id = ?1 ORDER BY number",
        )?;
        let seasons = statement
            .query_map([series], |row| {
                Ok(Season {
                    id: row.get(0)?,
                    series: row.get(1)?,
                    number: row.get(2)?,
                    name: row.get(3)?,
                    overview: row.get(4)?,
                    poster_url: row.get(5)?,
                    episode_count: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(seasons)
    }

    /// The episodes of a season, in order.
    pub fn episodes(&self, season: SeasonId) -> Result<Vec<Episode>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT episode.id, file_id, season_id, season.number, episode.number,
                    episode.tmdb_title, episode.overview, runtime_minutes, aired, still_url,
                    episode.favorite, missing_since IS NOT NULL
             FROM episode
             JOIN season ON season.id = episode.season_id
             JOIN file ON file.id = episode.file_id
             WHERE season_id = ?1
             ORDER BY episode.number, episode.id",
        )?;
        let episodes = statement
            .query_map([season], |row| {
                Ok(Episode {
                    id: row.get(0)?,
                    file: row.get(1)?,
                    season: row.get(2)?,
                    season_number: row.get(3)?,
                    number: row.get(4)?,
                    title: row.get(5)?,
                    overview: row.get(6)?,
                    runtime_minutes: row.get(7)?,
                    aired: row.get(8)?,
                    still_url: row.get(9)?,
                    favorite: row.get(10)?,
                    missing: row.get(11)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(episodes)
    }

    /// The cast of a film, in billing order.
    pub fn movie_cast(&self, movie: MovieId) -> Result<Vec<CastMember>> {
        self.cast("movie_id", movie.get())
    }

    /// The cast of a series, in billing order.
    pub fn series_cast(&self, series: SeriesId) -> Result<Vec<CastMember>> {
        self.cast("series_id", series.get())
    }

    fn cast(&self, owner_column: &str, owner: i64) -> Result<Vec<CastMember>> {
        let mut statement = self.conn.prepare_cached(&format!(
            "SELECT name, character, profile_url FROM cast_member
             WHERE {owner_column} = ?1 ORDER BY position"
        ))?;
        let cast = statement
            .query_map([owner], |row| {
                Ok(CastMember {
                    name: row.get(0)?,
                    character: row.get(1)?,
                    profile_url: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(cast)
    }

    /// Every album, by artist then by title.
    pub fn albums(&self) -> Result<Vec<Album>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT album.id, artist_id, artist.name, title, year, cover_url, album.musicbrainz_id,
                    favorite, (SELECT count(*) FROM track WHERE track.album_id = album.id)
             FROM album JOIN artist ON artist.id = album.artist_id
             ORDER BY artist.name COLLATE NOCASE, title COLLATE NOCASE, album.id",
        )?;
        let albums = statement
            .query_map([], |row| {
                Ok(Album {
                    id: row.get(0)?,
                    artist: row.get(1)?,
                    artist_name: row.get(2)?,
                    title: row.get(3)?,
                    year: row.get(4)?,
                    cover_url: row.get(5)?,
                    musicbrainz_id: row.get(6)?,
                    favorite: row.get(7)?,
                    track_count: row.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(albums)
    }

    /// The tracks of an album, in playing order.
    pub fn tracks(&self, album: AlbumId) -> Result<Vec<Track>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT track.id, file_id, album_id, disc_number, number, track.title,
                    coalesce(artist_name, artist.name), duration_seconds,
                    missing_since IS NOT NULL
             FROM track
             JOIN album ON album.id = track.album_id
             JOIN artist ON artist.id = album.artist_id
             JOIN file ON file.id = track.file_id
             WHERE album_id = ?1
             ORDER BY coalesce(disc_number, 1), track.number IS NULL, track.number, file.path",
        )?;
        let tracks = statement
            .query_map([album], |row| {
                Ok(Track {
                    id: row.get(0)?,
                    file: row.get(1)?,
                    album: row.get(2)?,
                    disc_number: row.get(3)?,
                    number: row.get(4)?,
                    title: row.get(5)?,
                    artist_name: row.get(6)?,
                    duration_seconds: row.get(7)?,
                    missing: row.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(tracks)
    }

    /// Where the player opens a file: its path on this machine.
    ///
    /// For a file on an SMB share, the share is mounted first if needed, which
    /// can take a few seconds. `None` if the file is no longer in the library,
    /// or if its share can't be reached.
    pub fn file_path(&self, file: FileId) -> Result<Option<PathBuf>> {
        let found: Option<(String, String, Option<String>, String)> = self
            .conn
            .query_row(
                "SELECT source.kind, source.location, source.username, file.path
                 FROM file JOIN source ON source.id = file.source_id WHERE file.id = ?1",
                [file],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((kind, location, username, path)) = found else {
            return Ok(None);
        };
        if kind == "local" {
            return Ok(Some(PathBuf::from(location).join(path)));
        }
        let Some(shares) = &self.shares else {
            return Ok(None);
        };
        match shares.mount_source(&location, username.as_deref()) {
            Ok(root) => Ok(Some(root.join(path))),
            Err(error) => {
                log::warn!("can't open {location}: {error:?}");
                Ok(None)
            }
        }
    }
}

fn movie_from_row(row: &Row<'_>) -> rusqlite::Result<Movie> {
    Ok(Movie {
        id: row.get(0)?,
        file: row.get(1)?,
        title: row.get(2)?,
        year: row.get(3)?,
        overview: row.get(4)?,
        genres: genres(row.get(13)?),
        runtime_minutes: row.get(5)?,
        rating: row.get(6)?,
        poster_url: row.get(7)?,
        backdrop_url: row.get(8)?,
        tmdb_id: row.get(9)?,
        favorite: row.get(10)?,
        missing: row.get(11)?,
        added_at: row.get(12)?,
    })
}

/// The genres, stored as a JSON array of strings.
fn genres(stored: Option<String>) -> Vec<String> {
    stored
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}
