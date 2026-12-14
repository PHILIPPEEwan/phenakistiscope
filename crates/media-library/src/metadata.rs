//! Fetching metadata for the library from public APIs, and keeping it fresh.
//!
//! - An item is fetched once, when it is added, then refreshed after 30 days
//!   when the network is available (ADR-0004).
//! - TMDB's terms forbid keeping its data for more than 6 months: data that
//!   old, which couldn't be refreshed, is deleted. The item keeps what was
//!   recognized from its file, and the user's own state.
//! - Albums are fetched once, and again only when the user asks for it:
//!   MusicBrainz asks applications not to poll it for changes.
//! - Images are downloaded into the [`ImageCache`] once, and deleted when no
//!   item uses them any more.
//! - When an API doesn't answer, fetching from it stops, the library keeps
//!   what it has, and the next run tries again. Nothing waits for the network.

use crate::Result;
use crate::ids::{AlbumId, MovieId, SeriesId};
use crate::images::{ImageCache, ImageError};
use crate::library::{Library, unix_now};
use crate::music::{UNKNOWN_ALBUM, UNKNOWN_ARTIST};
use crate::musicbrainz::{MusicBrainz, MusicBrainzError};
use crate::tmdb::{CastMemberMetadata, MovieMetadata, SeriesMetadata, Tmdb, TmdbError};
use rusqlite::{Connection, params};
use std::collections::HashSet;
use std::path::PathBuf;
use std::thread::JoinHandle;

const DAY: i64 = 24 * 60 * 60;
/// Metadata older than this is refreshed when the network is available.
const REFRESH_AFTER: i64 = 30 * DAY;
/// TMDB data older than this is deleted: TMDB's terms allow 6 months.
const TMDB_KEEP_AT_MOST: i64 = 182 * DAY;

/// The metadata columns of a film, cleared when its TMDB data expires. The
/// TMDB ID stays: it may come from the user's correction, and is needed to
/// fetch the film again.
const MOVIE_TMDB_DATA: &str = "tmdb_title = NULL, original_title = NULL, overview = NULL, \
     genres = NULL, runtime_minutes = NULL, release_date = NULL, rating = NULL, \
     poster_url = NULL, backdrop_url = NULL, fetched_at = NULL";
const SERIES_TMDB_DATA: &str = "tmdb_name = NULL, overview = NULL, genres = NULL, \
     first_aired = NULL, rating = NULL, poster_url = NULL, backdrop_url = NULL, fetched_at = NULL";
const SEASON_TMDB_DATA: &str =
    "tmdb_name = NULL, overview = NULL, poster_url = NULL, fetched_at = NULL";
const EPISODE_TMDB_DATA: &str = "tmdb_title = NULL, overview = NULL, runtime_minutes = NULL, \
     aired = NULL, still_url = NULL";

/// Where metadata comes from. A missing source is skipped: without a TMDB
/// token, films and series keep the titles read from their files.
#[derive(Clone, Default)]
pub struct MetadataSources {
    pub tmdb: Option<Tmdb>,
    pub musicbrainz: Option<MusicBrainz>,
    /// Where images are downloaded. Without it, only their addresses are kept.
    pub images: Option<ImageCache>,
}

/// An item whose metadata can be fetched again on request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refetch {
    Movie(MovieId),
    Series(SeriesId),
    Album(AlbumId),
}

/// What a metadata run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataReport {
    /// Items whose metadata was fetched or refreshed.
    pub fetched: usize,
    /// Items the APIs don't know. They are tried again in 30 days, or when the
    /// user corrects them.
    pub not_found: usize,
    /// Items whose TMDB data expired and was deleted.
    pub expired: usize,
    /// Images downloaded into the cache.
    pub images_downloaded: usize,
    /// Images the servers don't have: the interface shows a placeholder.
    pub images_missing: usize,
    /// Cached images no item uses any more, deleted.
    pub images_removed: usize,
    /// Why fetching from a source stopped early, in words for the user.
    pub problems: Vec<String>,
}

/// Progress of a metadata run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetadataProgress {
    pub done: usize,
    pub total: usize,
}

/// A film or a series waiting for its metadata.
enum Pending {
    Movie {
        id: i64,
        title: String,
        year: Option<i64>,
        tmdb_id: Option<i64>,
    },
    Series {
        id: i64,
        name: String,
        tmdb_id: Option<i64>,
    },
    /// A season of a series that is already up to date: new episodes.
    Season {
        id: i64,
        number: i64,
        series_tmdb_id: i64,
    },
    Album {
        id: i64,
        title: String,
        artist: String,
    },
}

/// Why fetching from one source stopped.
enum Stop {
    Tmdb(TmdbError),
    MusicBrainz(MusicBrainzError),
}

impl Stop {
    fn describe(&self) -> String {
        match self {
            Self::Tmdb(error) => error.describe(),
            Self::MusicBrainz(error) => error.describe(),
        }
    }
}

impl Library {
    /// Fetches the metadata the library is missing, and refreshes what is
    /// older than 30 days. Slow: it calls the network for each item, so the
    /// interface runs it with [`spawn_fetch_metadata`].
    pub fn fetch_metadata(
        &mut self,
        sources: &MetadataSources,
        progress: &mut dyn FnMut(MetadataProgress),
    ) -> Result<MetadataReport> {
        self.fetch_metadata_at(sources, unix_now(), progress)
    }

    pub(crate) fn fetch_metadata_at(
        &mut self,
        sources: &MetadataSources,
        now: i64,
        progress: &mut dyn FnMut(MetadataProgress),
    ) -> Result<MetadataReport> {
        let mut report = MetadataReport::default();
        let tmdb_items = match &sources.tmdb {
            Some(_) => self.pending_tmdb(now)?,
            None => Vec::new(),
        };
        let album_items = match &sources.musicbrainz {
            Some(_) => self.pending_albums()?,
            None => Vec::new(),
        };
        let total = tmdb_items.len() + album_items.len();
        let mut done = 0;
        progress(MetadataProgress { done, total });
        for items in [tmdb_items, album_items] {
            let mut left = items.len();
            for item in items {
                match self.fetch_one(sources, now, item)? {
                    Ok(true) => report.fetched += 1,
                    Ok(false) => report.not_found += 1,
                    Err(stop) => {
                        // This source is down: skip its other items.
                        log::warn!("metadata: stopped: {}", stop.describe());
                        report.problems.push(stop.describe());
                        done += left;
                        progress(MetadataProgress { done, total });
                        break;
                    }
                }
                left -= 1;
                done += 1;
                progress(MetadataProgress { done, total });
            }
        }
        report.expired = self.delete_expired_tmdb_data(now)?;
        if let Some(cache) = &sources.images {
            self.download_images(cache, &mut report, done, progress)?;
            report.images_removed = self.clean_image_cache(cache)?;
        }
        log::info!("metadata: {report:?}");
        Ok(report)
    }

    /// Downloads the images not in the cache yet.
    fn download_images(
        &self,
        cache: &ImageCache,
        report: &mut MetadataReport,
        done: usize,
        progress: &mut dyn FnMut(MetadataProgress),
    ) -> Result<()> {
        let pending: Vec<String> = self
            .image_urls()?
            .into_iter()
            .filter(|url| cache.cached(url).is_none() && !cache.recently_missing(url))
            .collect();
        let total = done + pending.len();
        for (index, url) in pending.iter().enumerate() {
            match cache.download(url) {
                Ok(_) => report.images_downloaded += 1,
                Err(ImageError::NotFound) => report.images_missing += 1,
                Err(error) => {
                    log::warn!("images: stopped: {error:?}");
                    report.problems.push(error.describe());
                    break;
                }
            }
            progress(MetadataProgress {
                done: done + index + 1,
                total,
            });
        }
        Ok(())
    }

    /// The address of every image the library uses.
    fn image_urls(&self) -> Result<HashSet<String>> {
        let mut statement = self.conn.prepare(
            "SELECT poster_url FROM movie UNION SELECT backdrop_url FROM movie
             UNION SELECT poster_url FROM series UNION SELECT backdrop_url FROM series
             UNION SELECT poster_url FROM season UNION SELECT still_url FROM episode
             UNION SELECT cover_url FROM album UNION SELECT profile_url FROM cast_member",
        )?;
        let urls = statement
            .query_map([], |row| row.get::<_, Option<String>>(0))?
            .filter_map(|url| url.transpose())
            .collect::<rusqlite::Result<_>>()?;
        Ok(urls)
    }

    /// Deletes the cached images no item uses any more. Returns how many.
    pub fn clean_image_cache(&self, cache: &ImageCache) -> Result<usize> {
        let removed = cache.remove_unused(&self.image_urls()?)?;
        if removed > 0 {
            log::info!("removed {removed} unused images from the cache");
        }
        Ok(removed)
    }

    /// Fetches this item's metadata again at the next metadata run, as when
    /// the user asks for it.
    pub fn refetch(&self, item: Refetch) -> Result<()> {
        let (table, id) = match item {
            Refetch::Movie(id) => ("movie", id.get()),
            Refetch::Series(id) => ("series", id.get()),
            Refetch::Album(id) => ("album", id.get()),
        };
        self.conn.execute(
            &format!("UPDATE {table} SET fetched_at = NULL WHERE id = ?1"),
            [id],
        )?;
        if let Refetch::Series(id) = item {
            self.conn.execute(
                "UPDATE season SET fetched_at = NULL WHERE series_id = ?1",
                [id],
            )?;
        }
        Ok(())
    }

    /// Fetches one item. `Ok(Ok(false))` when the API doesn't know it.
    fn fetch_one(
        &mut self,
        sources: &MetadataSources,
        now: i64,
        item: Pending,
    ) -> Result<Result<bool, Stop>> {
        let tmdb = || sources.tmdb.as_ref().expect("TMDB items need TMDB");
        Ok(match item {
            Pending::Movie {
                id,
                title,
                year,
                tmdb_id,
            } => self
                .fetch_movie(tmdb(), now, id, &title, year, tmdb_id)?
                .map_err(Stop::Tmdb),
            Pending::Series { id, name, tmdb_id } => self
                .fetch_series(tmdb(), now, id, &name, tmdb_id)?
                .map_err(Stop::Tmdb),
            Pending::Season {
                id,
                number,
                series_tmdb_id,
            } => self
                .fetch_season(tmdb(), now, id, series_tmdb_id, number)?
                .map_err(Stop::Tmdb),
            Pending::Album { id, title, artist } => {
                let musicbrainz = sources
                    .musicbrainz
                    .as_ref()
                    .expect("album items need MusicBrainz");
                self.fetch_album(musicbrainz, now, id, &title, &artist)?
                    .map_err(Stop::MusicBrainz)
            }
        })
    }

    /// Every album never fetched, except those with no real name to search.
    fn pending_albums(&self) -> Result<Vec<Pending>> {
        let mut statement = self.conn.prepare(
            "SELECT album.id, album.title, artist.name FROM album
             JOIN artist ON artist.id = album.artist_id
             WHERE album.fetched_at IS NULL AND album.title <> ?1 AND artist.name <> ?2
             ORDER BY album.id",
        )?;
        let albums = statement
            .query_map([UNKNOWN_ALBUM, UNKNOWN_ARTIST], |row| {
                Ok(Pending::Album {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    artist: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(albums)
    }

    /// Fetches one album and the address of its cover.
    fn fetch_album(
        &mut self,
        musicbrainz: &MusicBrainz,
        now: i64,
        id: i64,
        title: &str,
        artist: &str,
    ) -> Result<Result<bool, MusicBrainzError>> {
        let found = match musicbrainz.find_album(artist, title) {
            Ok(found) => found,
            Err(error) => return Ok(Err(error)),
        };
        let transaction = self.conn.transaction()?;
        let fetched = match found {
            Some(metadata) => {
                transaction.execute(
                    "UPDATE album SET musicbrainz_id = ?2, cover_url = ?3,
                            year = coalesce(year, ?4), fetched_at = ?5
                     WHERE id = ?1",
                    params![
                        id,
                        metadata.release_id,
                        metadata.cover_url,
                        metadata.year,
                        now
                    ],
                )?;
                transaction.execute(
                    "UPDATE artist SET musicbrainz_id = coalesce(musicbrainz_id, ?2)
                     WHERE id = (SELECT artist_id FROM album WHERE id = ?1)",
                    params![id, metadata.artist_id],
                )?;
                true
            }
            None => {
                transaction.execute(
                    "UPDATE album SET fetched_at = ?2 WHERE id = ?1",
                    params![id, now],
                )?;
                false
            }
        };
        transaction.commit()?;
        Ok(Ok(fetched))
    }

    /// Every film, series and season to fetch from TMDB, films first.
    fn pending_tmdb(&self, now: i64) -> Result<Vec<Pending>> {
        let stale = now - REFRESH_AFTER;
        let mut pending = Vec::new();
        let mut movies = self.conn.prepare(
            "SELECT movie.id, title, year, tmdb_id FROM movie JOIN file ON file.id = movie.file_id
             WHERE missing_since IS NULL AND (fetched_at IS NULL OR fetched_at < ?1)
             ORDER BY movie.id",
        )?;
        for movie in movies.query_map([stale], |row| {
            Ok(Pending::Movie {
                id: row.get(0)?,
                title: row.get(1)?,
                year: row.get(2)?,
                tmdb_id: row.get(3)?,
            })
        })? {
            pending.push(movie?);
        }
        let mut series = self.conn.prepare(
            "SELECT id, name, tmdb_id FROM series
             WHERE fetched_at IS NULL OR fetched_at < ?1 ORDER BY id",
        )?;
        for one in series.query_map([stale], |row| {
            Ok(Pending::Series {
                id: row.get(0)?,
                name: row.get(1)?,
                tmdb_id: row.get(2)?,
            })
        })? {
            pending.push(one?);
        }
        let mut seasons = self.conn.prepare(
            "SELECT season.id, season.number, series.tmdb_id
             FROM season JOIN series ON series.id = season.series_id
             WHERE season.fetched_at IS NULL AND series.tmdb_id IS NOT NULL
               AND series.fetched_at >= ?1
             ORDER BY season.id",
        )?;
        for season in seasons.query_map([stale], |row| {
            Ok(Pending::Season {
                id: row.get(0)?,
                number: row.get(1)?,
                series_tmdb_id: row.get(2)?,
            })
        })? {
            pending.push(season?);
        }
        Ok(pending)
    }

    /// Fetches one film. `Ok(Ok(false))` when TMDB doesn't know it.
    fn fetch_movie(
        &mut self,
        tmdb: &Tmdb,
        now: i64,
        id: i64,
        title: &str,
        year: Option<i64>,
        tmdb_id: Option<i64>,
    ) -> Result<Result<bool, TmdbError>> {
        let found = match tmdb_id {
            Some(tmdb_id) => Some(tmdb_id),
            None => match tmdb.find_movie(title, year) {
                Ok(found) => found,
                Err(TmdbError::NotFound) => None,
                Err(error) => return Ok(Err(error)),
            },
        };
        let metadata = match found.map(|tmdb_id| tmdb.movie(tmdb_id)) {
            None | Some(Err(TmdbError::NotFound)) => None,
            Some(Ok(metadata)) => Some(metadata),
            Some(Err(error)) => return Ok(Err(error)),
        };
        let transaction = self.conn.transaction()?;
        let fetched = match metadata {
            Some(metadata) => {
                store_movie(&transaction, id, &metadata, now)?;
                true
            }
            None => {
                // Tried: not again before the next refresh.
                transaction.execute(
                    "UPDATE movie SET fetched_at = ?2 WHERE id = ?1",
                    params![id, now],
                )?;
                false
            }
        };
        transaction.commit()?;
        Ok(Ok(fetched))
    }

    /// Fetches one series, then each of its seasons in the library.
    fn fetch_series(
        &mut self,
        tmdb: &Tmdb,
        now: i64,
        id: i64,
        name: &str,
        tmdb_id: Option<i64>,
    ) -> Result<Result<bool, TmdbError>> {
        let found = match tmdb_id {
            Some(tmdb_id) => Some(tmdb_id),
            None => match tmdb.find_series(name) {
                Ok(found) => found,
                Err(TmdbError::NotFound) => None,
                Err(error) => return Ok(Err(error)),
            },
        };
        let metadata = match found.map(|tmdb_id| tmdb.series(tmdb_id)) {
            None | Some(Err(TmdbError::NotFound)) => None,
            Some(Ok(metadata)) => Some(metadata),
            Some(Err(error)) => return Ok(Err(error)),
        };
        let Some(metadata) = metadata else {
            self.conn.execute(
                "UPDATE series SET fetched_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
            return Ok(Ok(false));
        };
        let seasons: Vec<(i64, i64)> = self
            .conn
            .prepare("SELECT id, number FROM season WHERE series_id = ?1 ORDER BY number")?
            .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        // The series is stored last, so a run stopped halfway fetches it again.
        for (season, number) in seasons {
            if let Err(error) = self.fetch_season(tmdb, now, season, metadata.tmdb_id, number)? {
                return Ok(Err(error));
            }
        }
        let transaction = self.conn.transaction()?;
        store_series(&transaction, id, &metadata, now)?;
        transaction.commit()?;
        Ok(Ok(true))
    }

    /// Fetches one season and its episodes. `Ok(Ok(false))` when TMDB doesn't
    /// know the season.
    fn fetch_season(
        &mut self,
        tmdb: &Tmdb,
        now: i64,
        id: i64,
        series_tmdb_id: i64,
        number: i64,
    ) -> Result<Result<bool, TmdbError>> {
        let metadata = match tmdb.season(series_tmdb_id, number) {
            Ok(metadata) => metadata,
            Err(TmdbError::NotFound) => {
                self.conn.execute(
                    "UPDATE season SET fetched_at = ?2 WHERE id = ?1",
                    params![id, now],
                )?;
                return Ok(Ok(false));
            }
            Err(error) => return Ok(Err(error)),
        };
        let transaction = self.conn.transaction()?;
        transaction.execute(
            "UPDATE season SET tmdb_name = ?2, overview = ?3, poster_url = ?4, fetched_at = ?5
             WHERE id = ?1",
            params![
                id,
                metadata.name,
                metadata.overview,
                metadata.poster_url,
                now
            ],
        )?;
        for episode in &metadata.episodes {
            transaction.execute(
                "UPDATE episode SET tmdb_title = ?3, overview = ?4, runtime_minutes = ?5,
                        aired = ?6, still_url = ?7
                 WHERE season_id = ?1 AND number = ?2",
                params![
                    id,
                    episode.number,
                    episode.title,
                    episode.overview,
                    episode.runtime_minutes,
                    episode.aired,
                    episode.still_url
                ],
            )?;
        }
        transaction.commit()?;
        Ok(Ok(true))
    }

    /// Deletes the TMDB data older than TMDB's terms allow. Returns how many
    /// films, series and seasons lost theirs.
    fn delete_expired_tmdb_data(&mut self, now: i64) -> Result<usize> {
        let expired = now - TMDB_KEEP_AT_MOST;
        let transaction = self.conn.transaction()?;
        transaction.execute(
            "DELETE FROM cast_member WHERE movie_id IN (SELECT id FROM movie WHERE fetched_at < ?1)
                OR series_id IN (SELECT id FROM series WHERE fetched_at < ?1)",
            [expired],
        )?;
        transaction.execute(
            &format!(
                "UPDATE episode SET {EPISODE_TMDB_DATA}
                 WHERE season_id IN (SELECT id FROM season WHERE fetched_at < ?1)"
            ),
            [expired],
        )?;
        let mut count = 0;
        for (table, columns) in [
            ("movie", MOVIE_TMDB_DATA),
            ("series", SERIES_TMDB_DATA),
            ("season", SEASON_TMDB_DATA),
        ] {
            count += transaction.execute(
                &format!("UPDATE {table} SET {columns} WHERE fetched_at < ?1"),
                [expired],
            )?;
        }
        transaction.commit()?;
        if count > 0 {
            log::info!("deleted the TMDB data of {count} items, fetched more than 6 months ago");
        }
        Ok(count)
    }
}

/// Fetches metadata on a new thread, with its own connection to the library
/// at `database`, so the interface never waits for the network.
pub fn spawn_fetch_metadata(
    database: PathBuf,
    sources: MetadataSources,
    mut progress: impl FnMut(MetadataProgress) + Send + 'static,
) -> JoinHandle<Result<MetadataReport>> {
    std::thread::Builder::new()
        .name("fetch metadata".to_owned())
        .spawn(move || Library::open(&database)?.fetch_metadata(&sources, &mut progress))
        .expect("the system can start a thread")
}

fn genres_json(genres: &[String]) -> Option<String> {
    (!genres.is_empty()).then(|| serde_json::to_string(genres).expect("strings serialize"))
}

fn store_movie(conn: &Connection, id: i64, metadata: &MovieMetadata, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE movie SET tmdb_id = ?2, tmdb_title = ?3, original_title = ?4, overview = ?5,
                genres = ?6, runtime_minutes = ?7, release_date = ?8, rating = ?9,
                poster_url = ?10, backdrop_url = ?11, fetched_at = ?12
         WHERE id = ?1",
        params![
            id,
            metadata.tmdb_id,
            metadata.title,
            metadata.original_title,
            metadata.overview,
            genres_json(&metadata.genres),
            metadata.runtime_minutes,
            metadata.release_date,
            metadata.rating,
            metadata.poster_url,
            metadata.backdrop_url,
            now
        ],
    )?;
    conn.execute("DELETE FROM cast_member WHERE movie_id = ?1", [id])?;
    store_cast(conn, "movie_id", id, &metadata.cast)
}

fn store_series(conn: &Connection, id: i64, metadata: &SeriesMetadata, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE series SET tmdb_id = ?2, tmdb_name = ?3, overview = ?4, genres = ?5,
                first_aired = ?6, rating = ?7, poster_url = ?8, backdrop_url = ?9, fetched_at = ?10
         WHERE id = ?1",
        params![
            id,
            metadata.tmdb_id,
            metadata.name,
            metadata.overview,
            genres_json(&metadata.genres),
            metadata.first_aired,
            metadata.rating,
            metadata.poster_url,
            metadata.backdrop_url,
            now
        ],
    )?;
    conn.execute("DELETE FROM cast_member WHERE series_id = ?1", [id])?;
    store_cast(conn, "series_id", id, &metadata.cast)
}

fn store_cast(
    conn: &Connection,
    owner_column: &str,
    owner: i64,
    cast: &[CastMemberMetadata],
) -> Result<()> {
    let mut insert = conn.prepare(&format!(
        "INSERT INTO cast_member ({owner_column}, position, name, character, profile_url)
         VALUES (?1, ?2, ?3, ?4, ?5)"
    ))?;
    for (position, member) in cast.iter().enumerate() {
        insert.execute(params![
            owner,
            i64::try_from(position).unwrap_or(i64::MAX),
            member.name,
            member.character,
            member.profile_url
        ])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Http, HttpResponse, NetworkError};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Answers Sintel's search and details, or nothing when offline.
    #[derive(Default)]
    struct SintelOnly {
        offline: AtomicBool,
    }

    impl Http for SintelOnly {
        fn get(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, NetworkError> {
            if self.offline.load(Ordering::SeqCst) {
                return Err(NetworkError("offline".to_owned()));
            }
            let body = if url.contains("/search/movie") {
                include_str!("../tests/fixtures/tmdb/search-movie-sintel.json")
            } else {
                include_str!("../tests/fixtures/tmdb/movie-45745.json")
            };
            Ok(HttpResponse {
                status: 200,
                body: body.as_bytes().to_vec(),
            })
        }
    }

    fn library_with_sintel() -> Library {
        let library = Library::open_in_memory().unwrap();
        library
            .conn
            .execute_batch(
                "INSERT INTO source (id, kind, name, location, added_at) VALUES (1, 'local', 'Films', '/films', 0);
                 INSERT INTO file (id, source_id, path, kind, size, modified_ns, added_at)
                     VALUES (1, 1, 'Sintel (2010).mkv', 'video', 1, 0, 0);
                 INSERT INTO movie (file_id, title, year) VALUES (1, 'Sintel', 2010);",
            )
            .unwrap();
        library
    }

    fn fetched_at(library: &Library) -> Option<i64> {
        library
            .conn
            .query_row("SELECT fetched_at FROM movie", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn refreshes_after_30_days() {
        let http = Arc::new(SintelOnly::default());
        let sources = MetadataSources {
            tmdb: Some(Tmdb::with_http(http, "token", "en-US")),
            musicbrainz: None,
            images: None,
        };
        let mut library = library_with_sintel();
        let start = 1_000_000_000;
        library
            .fetch_metadata_at(&sources, start, &mut |_| {})
            .unwrap();
        assert_eq!(fetched_at(&library), Some(start));

        let soon = start + 29 * DAY;
        let report = library
            .fetch_metadata_at(&sources, soon, &mut |_| {})
            .unwrap();
        assert_eq!(report.fetched, 0);

        let later = start + 31 * DAY;
        let report = library
            .fetch_metadata_at(&sources, later, &mut |_| {})
            .unwrap();
        assert_eq!(report.fetched, 1);
        assert_eq!(fetched_at(&library), Some(later));
    }

    #[test]
    fn deletes_tmdb_data_kept_for_6_months_without_a_refresh() {
        let http = Arc::new(SintelOnly::default());
        let sources = MetadataSources {
            tmdb: Some(Tmdb::with_http(http.clone(), "token", "en-US")),
            musicbrainz: None,
            images: None,
        };
        let mut library = library_with_sintel();
        let start = 1_000_000_000;
        library
            .fetch_metadata_at(&sources, start, &mut |_| {})
            .unwrap();
        http.offline.store(true, Ordering::SeqCst);

        let five_months = start + 150 * DAY;
        let report = library
            .fetch_metadata_at(&sources, five_months, &mut |_| {})
            .unwrap();
        assert_eq!(report.expired, 0);
        assert!(
            library.movies().unwrap()[0].overview.is_some(),
            "still usable offline"
        );

        let seven_months = start + 210 * DAY;
        let report = library
            .fetch_metadata_at(&sources, seven_months, &mut |_| {})
            .unwrap();
        assert_eq!(report.expired, 1);
        let movie = &library.movies().unwrap()[0];
        assert_eq!(movie.title, "Sintel", "the title from the file name stays");
        assert_eq!(movie.year, Some(2010));
        assert_eq!(movie.overview, None);
        assert_eq!(movie.poster_url, None);
        assert_eq!(movie.tmdb_id, Some(45745), "kept, to fetch it again");
        assert!(library.movie_cast(movie.id).unwrap().is_empty());

        http.offline.store(false, Ordering::SeqCst);
        let back_online = seven_months + DAY;
        let report = library
            .fetch_metadata_at(&sources, back_online, &mut |_| {})
            .unwrap();
        assert_eq!(report.fetched, 1);
        assert!(library.movies().unwrap()[0].overview.is_some());
    }
}
