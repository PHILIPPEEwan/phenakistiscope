//! Scanning a source: finding its media files, recognizing them, and keeping
//! the library in step with what changed since the last scan.
//!
//! The first scan processes every file. Later scans compare each file's size
//! and modification time with what the library holds, and only process the
//! files that were added, changed or removed. A file that a complete scan
//! doesn't find is first marked as missing, and only deleted if the next
//! complete scan doesn't find it either, so that a disk or a share that is
//! briefly gone doesn't wipe the user's state.

use crate::filename::{self, Recognition};
use crate::ids::{FileId, SourceId};
use crate::library::{Library, delete_orphans, match_key, unix_now};
use crate::music::{self, TrackInfo};
use crate::shares::{Shares, describe_for_scan};
use crate::sources::{ScanStatus, SourceKind};
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::UNIX_EPOCH;
use walkdir::{DirEntry, WalkDir};

/// How many files are written to the database in one transaction.
const BATCH_SIZE: usize = 200;

/// The metadata columns of a film, cleared when the file is recognized as
/// another film.
const MOVIE_METADATA: &str = "tmdb_id = NULL, tmdb_title = NULL, original_title = NULL, \
     overview = NULL, genres = NULL, runtime_minutes = NULL, release_date = NULL, \
     rating = NULL, poster_url = NULL, backdrop_url = NULL, fetched_at = NULL";

/// The metadata columns of an episode.
const EPISODE_METADATA: &str = "tmdb_title = NULL, overview = NULL, runtime_minutes = NULL, \
     aired = NULL, still_url = NULL";

/// What a scan did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub source: SourceId,
    pub status: ScanStatus,
    /// The media files found on the source.
    pub found: usize,
    /// Files seen for the first time.
    pub added: usize,
    /// Known files whose size or modification time changed. They were
    /// recognized again.
    pub changed: usize,
    /// Known files this scan didn't find. They stay in the library until the
    /// next complete scan.
    pub marked_missing: usize,
    /// Files that two complete scans in a row didn't find. They were deleted.
    pub removed: usize,
    /// What went wrong, in words for the user: folders that couldn't be read,
    /// files that were skipped.
    pub problems: Vec<String>,
}

/// Progress of a scan, reported while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanProgress {
    pub source: SourceId,
    /// The media files found on the source.
    pub found: usize,
    /// How many of them were checked against the library so far.
    pub processed: usize,
}

/// The kind of a media file, from its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Video,
    Audio,
}

impl FileKind {
    fn of(file_name: &OsStr) -> Option<Self> {
        let extension = Path::new(file_name).extension()?.to_str()?;
        let is = |known: &[&str]| {
            known
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        };
        if is(filename::VIDEO_EXTENSIONS) {
            Some(Self::Video)
        } else if is(music::AUDIO_EXTENSIONS) {
            Some(Self::Audio)
        } else {
            None
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }
}

/// A media file found on the source.
struct FoundFile {
    /// The path inside the source, with `/` separators.
    path: String,
    kind: FileKind,
    size: i64,
    modified_ns: i64,
}

/// What the library knew about a file before the scan.
struct KnownFile {
    id: FileId,
    size: i64,
    modified_ns: i64,
    missing_since: Option<i64>,
}

#[derive(Default)]
struct Listing {
    files: Vec<FoundFile>,
    /// Some folders couldn't be read, so absent files may still exist.
    incomplete: bool,
    problems: Vec<String>,
}

/// What a video file is: what its name says, or what the user said.
enum Identity {
    Movie {
        title: String,
        year: Option<i64>,
        tmdb_id: Option<i64>,
    },
    Episode {
        show: String,
        season: i64,
        episode: i64,
        tmdb_id: Option<i64>,
    },
}

impl Library {
    /// Scans a source, then records how the scan ended on the source.
    ///
    /// `progress` is called after each batch of files. The scan runs on the
    /// calling thread: the interface uses [`spawn_scan`] instead.
    pub fn scan_source(
        &mut self,
        id: SourceId,
        progress: &mut dyn FnMut(ScanProgress),
    ) -> Result<ScanReport> {
        let source = self.source(id)?.ok_or(Error::UnknownSource(id))?;
        match source.kind {
            SourceKind::Local => self.scan_folder(id, Path::new(&source.location), progress),
            SourceKind::Smb => {
                let Some(shares) = self.shares.clone() else {
                    return self.unreachable(id, "Network shares are not available.".to_owned());
                };
                match shares.mount_source(&source.location, source.username.as_deref()) {
                    Ok(root) => self.scan_folder(id, &root, progress),
                    Err(error) => self.unreachable(id, describe_for_scan(&error, &source.location)),
                }
            }
        }
    }

    /// Scans the files under `root`, which holds the files of source `id`.
    fn scan_folder(
        &mut self,
        id: SourceId,
        root: &Path,
        progress: &mut dyn FnMut(ScanProgress),
    ) -> Result<ScanReport> {
        let listing = match list_media_files(root) {
            Ok(listing) => listing,
            Err(problem) => return self.unreachable(id, problem),
        };
        let known = self.known_files(id)?;
        let now = unix_now();
        let found = listing.files.len();
        let mut report = ScanReport {
            source: id,
            status: if listing.incomplete {
                ScanStatus::Incomplete
            } else {
                ScanStatus::Complete
            },
            found,
            added: 0,
            changed: 0,
            marked_missing: 0,
            removed: 0,
            problems: listing.problems,
        };
        progress(ScanProgress {
            source: id,
            found,
            processed: 0,
        });

        let mut processed = 0;
        for batch in listing.files.chunks(BATCH_SIZE) {
            let transaction = self.conn.transaction()?;
            for file in batch {
                match known.get(&file.path) {
                    None => {
                        add_file(&transaction, id, root, file, now)?;
                        report.added += 1;
                    }
                    Some(before)
                        if before.size == file.size && before.modified_ns == file.modified_ns =>
                    {
                        if before.missing_since.is_some() {
                            transaction.execute(
                                "UPDATE file SET missing_since = NULL WHERE id = ?1",
                                [before.id],
                            )?;
                        }
                    }
                    Some(before) => {
                        change_file(&transaction, before.id, root, file)?;
                        report.changed += 1;
                    }
                }
            }
            transaction.commit()?;
            processed += batch.len();
            progress(ScanProgress {
                source: id,
                found,
                processed,
            });
        }

        let transaction = self.conn.transaction()?;
        if report.status == ScanStatus::Complete {
            let seen: HashSet<&str> = listing
                .files
                .iter()
                .map(|file| file.path.as_str())
                .collect();
            for (path, before) in &known {
                if seen.contains(path.as_str()) {
                    continue;
                }
                if before.missing_since.is_some() {
                    transaction.execute("DELETE FROM file WHERE id = ?1", [before.id])?;
                    report.removed += 1;
                } else {
                    transaction.execute(
                        "UPDATE file SET missing_since = ?2 WHERE id = ?1",
                        params![before.id, now],
                    )?;
                    report.marked_missing += 1;
                }
            }
        }
        delete_orphans(&transaction)?;
        record_scan(
            &transaction,
            id,
            report.status,
            (!report.problems.is_empty()).then(|| report.problems.join("\n")),
            now,
        )?;
        transaction.commit()?;
        log::info!(
            "scanned source {id}: {found} files, {} added, {} changed, {} missing, {} removed, {:?}",
            report.added,
            report.changed,
            report.marked_missing,
            report.removed,
            report.status,
        );
        Ok(report)
    }

    /// Records that the source couldn't be reached, and changes nothing else.
    fn unreachable(&mut self, id: SourceId, problem: String) -> Result<ScanReport> {
        log::warn!("source {id} is unreachable: {problem}");
        record_scan(
            &self.conn,
            id,
            ScanStatus::Unreachable,
            Some(problem.clone()),
            unix_now(),
        )?;
        Ok(ScanReport {
            source: id,
            status: ScanStatus::Unreachable,
            found: 0,
            added: 0,
            changed: 0,
            marked_missing: 0,
            removed: 0,
            problems: vec![problem],
        })
    }

    fn known_files(&self, id: SourceId) -> Result<HashMap<String, KnownFile>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT path, id, size, modified_ns, missing_since FROM file WHERE source_id = ?1",
        )?;
        let known = statement
            .query_map([id], |row| {
                Ok((
                    row.get(0)?,
                    KnownFile {
                        id: row.get(1)?,
                        size: row.get(2)?,
                        modified_ns: row.get(3)?,
                        missing_since: row.get(4)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(known)
    }
}

/// Scans a source on a new thread, with its own connection to the library at
/// `database`, so the interface never waits for it. `shares` reaches the
/// source if it is an SMB share.
///
/// `progress` is called on the scanning thread: the interface forwards it to
/// its own thread, through a channel.
pub fn spawn_scan(
    database: PathBuf,
    source: SourceId,
    shares: Option<Shares>,
    mut progress: impl FnMut(ScanProgress) + Send + 'static,
) -> JoinHandle<Result<ScanReport>> {
    std::thread::Builder::new()
        .name(format!("scan source {source}"))
        .spawn(move || {
            let mut library = Library::open(&database)?;
            if let Some(shares) = shares {
                library.use_shares(shares);
            }
            library.scan_source(source, &mut progress)
        })
        .expect("the system can start a thread")
}

fn record_scan(
    conn: &Connection,
    id: SourceId,
    status: ScanStatus,
    problems: Option<String>,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE source SET scanned_at = ?2, scan_status = ?3, scan_error = ?4 WHERE id = ?1",
        params![id, now, status.as_str(), problems],
    )?;
    Ok(())
}

/// Lists the media files under `root`. Fails, with a message for the user,
/// only if `root` itself can't be read: the source is then unreachable.
fn list_media_files(root: &Path) -> std::result::Result<Listing, String> {
    if let Err(error) = std::fs::read_dir(root) {
        return Err(match error.kind() {
            std::io::ErrorKind::NotFound => format!(
                "The folder {} no longer exists. If it is on a disk that was unplugged, plug it in again.",
                root.display()
            ),
            _ => format!(
                "The folder {} can't be read ({error}). Check that it is still shared with this computer.",
                root.display()
            ),
        });
    }
    let mut listing = Listing::default();
    let walker = WalkDir::new(root)
        .follow_links(true)
        .min_depth(1)
        // The same order on every scan, so the same files always win.
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| !is_hidden(entry) && !is_sample(entry));
    for entry in walker {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                listing.incomplete = true;
                let place = error.path().unwrap_or(root).display();
                listing.problems.push(match error.loop_ancestor() {
                    Some(_) => {
                        format!("Skipped {place}: this link leads back into a folder above it.")
                    }
                    None => format!("Couldn't read {place}: {error}."),
                });
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(kind) = FileKind::of(entry.file_name()) else {
            continue;
        };
        let relative = entry
            .path()
            .strip_prefix(root)
            .expect("the walk stays under its root");
        let Some(path) = relative.to_str() else {
            listing.problems.push(format!(
                "Skipped {}: its name contains characters the library can't store.",
                relative.display()
            ));
            continue;
        };
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                listing.incomplete = true;
                listing.problems.push(format!(
                    "Couldn't read {}: {error}.",
                    entry.path().display()
                ));
                continue;
            }
        };
        listing.files.push(FoundFile {
            path: path.replace(std::path::MAIN_SEPARATOR, "/"),
            kind,
            size: i64::try_from(metadata.len()).unwrap_or(i64::MAX),
            modified_ns: metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |since| {
                    i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)
                }),
        });
    }
    Ok(listing)
}

/// Hidden files and folders, like `.thumbnails`, are never media.
fn is_hidden(entry: &DirEntry) -> bool {
    entry
        .file_name()
        .to_str()
        .is_some_and(|name| name.starts_with('.'))
}

/// Releases often ship a short sample next to the film: `Sample/` folders and
/// `*sample.mkv` files are skipped, so they don't show up as extra films.
fn is_sample(entry: &DirEntry) -> bool {
    let Some(name) = entry.file_name().to_str() else {
        return false;
    };
    if entry.file_type().is_dir() {
        return name.eq_ignore_ascii_case("sample");
    }
    Path::new(name)
        .file_stem()
        .and_then(OsStr::to_str)
        .is_some_and(|stem| stem.to_ascii_lowercase().ends_with("sample"))
}

fn add_file(
    conn: &Connection,
    source: SourceId,
    root: &Path,
    file: &FoundFile,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO file (source_id, path, kind, size, modified_ns, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            source,
            file.path,
            file.kind.as_str(),
            file.size,
            file.modified_ns,
            now
        ],
    )?;
    let id = FileId::new(conn.last_insert_rowid());
    store_media(conn, id, root, file)
}

fn change_file(conn: &Connection, id: FileId, root: &Path, file: &FoundFile) -> Result<()> {
    conn.execute(
        "UPDATE file SET size = ?2, modified_ns = ?3, missing_since = NULL WHERE id = ?1",
        params![id, file.size, file.modified_ns],
    )?;
    store_media(conn, id, root, file)
}

/// Recognizes a file, and stores what it is.
fn store_media(conn: &Connection, id: FileId, root: &Path, file: &FoundFile) -> Result<()> {
    match file.kind {
        FileKind::Video => {
            let identity = match correction(conn, id)? {
                Some(corrected) => corrected,
                None => recognize_video(&file.path),
            };
            store_video(conn, id, identity)
        }
        FileKind::Audio => {
            let track = music::read_track(&root.join(&file.path), &file.path);
            store_track(conn, id, &track)
        }
    }
}

/// What the user said this file is, if they corrected it.
fn correction(conn: &Connection, id: FileId) -> Result<Option<Identity>> {
    Ok(conn
        .query_row(
            "SELECT kind, title, year, season, episode, tmdb_id FROM correction WHERE file_id = ?1",
            [id],
            |row| {
                let kind: String = row.get(0)?;
                Ok(if kind == "episode" {
                    Identity::Episode {
                        show: row.get(1)?,
                        season: row.get(3)?,
                        episode: row.get(4)?,
                        tmdb_id: row.get(5)?,
                    }
                } else {
                    Identity::Movie {
                        title: row.get(1)?,
                        year: row.get(2)?,
                        tmdb_id: row.get(5)?,
                    }
                })
            },
        )
        .optional()?)
}

fn recognize_video(path: &str) -> Identity {
    let file_name = path.rsplit('/').next().unwrap_or(path);
    match filename::recognize(file_name) {
        Recognition::Movie { title, year } => Identity::Movie {
            title,
            year: year.map(i64::from),
            tmdb_id: None,
        },
        Recognition::Episode {
            show,
            season,
            episode,
        } => Identity::Episode {
            show,
            season: i64::from(season),
            episode: i64::from(episode),
            tmdb_id: None,
        },
        // Shown under its file name, so the user can find and correct it.
        Recognition::Unrecognized => Identity::Movie {
            title: Path::new(file_name)
                .file_stem()
                .and_then(OsStr::to_str)
                .unwrap_or(file_name)
                .to_owned(),
            year: None,
            tmdb_id: None,
        },
    }
}

fn store_video(conn: &Connection, file: FileId, identity: Identity) -> Result<()> {
    match identity {
        Identity::Movie {
            title,
            year,
            tmdb_id,
        } => {
            conn.execute("DELETE FROM episode WHERE file_id = ?1", [file])?;
            let before: Option<(i64, String, Option<i64>, Option<i64>)> = conn
                .query_row(
                    "SELECT id, title, year, tmdb_id FROM movie WHERE file_id = ?1",
                    [file],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?;
            match before {
                None => {
                    conn.execute(
                        "INSERT INTO movie (file_id, title, year, tmdb_id) VALUES (?1, ?2, ?3, ?4)",
                        params![file, title, year, tmdb_id],
                    )?;
                }
                Some((_, old_title, old_year, old_tmdb_id))
                    if old_title == title
                        && old_year == year
                        && (tmdb_id.is_none() || tmdb_id == old_tmdb_id) => {}
                Some((movie, ..)) => {
                    // Another film: what was fetched for the old one is wrong now.
                    conn.execute("DELETE FROM cast_member WHERE movie_id = ?1", [movie])?;
                    conn.execute(
                        &format!(
                            "UPDATE movie SET title = ?2, year = ?3, {MOVIE_METADATA}, tmdb_id = ?4 WHERE id = ?1"
                        ),
                        params![movie, title, year, tmdb_id],
                    )?;
                }
            }
        }
        Identity::Episode {
            show,
            season,
            episode,
            tmdb_id,
        } => {
            conn.execute("DELETE FROM movie WHERE file_id = ?1", [file])?;
            let series = series_for(conn, &show, tmdb_id)?;
            conn.execute(
                "INSERT INTO season (series_id, number) VALUES (?1, ?2)
                 ON CONFLICT (series_id, number) DO NOTHING",
                params![series, season],
            )?;
            let season_id: i64 = conn.query_row(
                "SELECT id FROM season WHERE series_id = ?1 AND number = ?2",
                params![series, season],
                |row| row.get(0),
            )?;
            let before: Option<(i64, i64, i64)> = conn
                .query_row(
                    "SELECT id, season_id, number FROM episode WHERE file_id = ?1",
                    [file],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            match before {
                None => {
                    conn.execute(
                        "INSERT INTO episode (season_id, file_id, number) VALUES (?1, ?2, ?3)",
                        params![season_id, file, episode],
                    )?;
                    // Fetch the season again, for the new episode's title.
                    conn.execute(
                        "UPDATE season SET fetched_at = NULL WHERE id = ?1",
                        [season_id],
                    )?;
                }
                Some((_, old_season, old_number))
                    if old_season == season_id && old_number == episode => {}
                Some((id, ..)) => {
                    conn.execute(
                        &format!(
                            "UPDATE episode SET season_id = ?2, number = ?3, {EPISODE_METADATA} WHERE id = ?1"
                        ),
                        params![id, season_id, episode],
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn store_track(conn: &Connection, file: FileId, track: &TrackInfo) -> Result<()> {
    let artist = named_row(conn, "artist", &track.album_artist)?;
    let album_key = match_key(&track.album);
    conn.execute(
        "INSERT INTO album (artist_id, title, match_key, year) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (artist_id, match_key) DO UPDATE SET year = coalesce(album.year, excluded.year)",
        params![artist, track.album, album_key, track.year],
    )?;
    let album: i64 = conn.query_row(
        "SELECT id FROM album WHERE artist_id = ?1 AND match_key = ?2",
        params![artist, album_key],
        |row| row.get(0),
    )?;
    conn.execute(
        "INSERT INTO track (album_id, file_id, disc_number, number, title, artist_name, duration_seconds)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (file_id) DO UPDATE SET
             album_id = excluded.album_id, disc_number = excluded.disc_number,
             number = excluded.number, title = excluded.title,
             artist_name = excluded.artist_name, duration_seconds = excluded.duration_seconds",
        params![
            album,
            file,
            track.disc_number,
            track.number,
            track.title,
            track.track_artist,
            track.duration_seconds
        ],
    )?;
    Ok(())
}

/// The row of `table` named `name`, matched on its `match_key`, created if
/// needed. "Pioneer One" reads better than "pioneer one": a name with
/// capitals replaces one without.
fn named_row(conn: &Connection, table: &str, name: &str) -> Result<i64> {
    let key = match_key(name);
    conn.execute(
        &format!(
            "INSERT INTO {table} (name, match_key) VALUES (?1, ?2) ON CONFLICT (match_key) DO NOTHING"
        ),
        params![name, key],
    )?;
    let (id, known_name): (i64, String) = conn.query_row(
        &format!("SELECT id, name FROM {table} WHERE match_key = ?1"),
        [&key],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if known_name.chars().all(|c| !c.is_uppercase()) && name.chars().any(char::is_uppercase) {
        conn.execute(
            &format!("UPDATE {table} SET name = ?2 WHERE id = ?1"),
            params![id, name],
        )?;
    }
    Ok(id)
}

/// The series called `show`, created if needed.
fn series_for(conn: &Connection, show: &str, tmdb_id: Option<i64>) -> Result<i64> {
    let id = named_row(conn, "series", show)?;
    if let Some(tmdb_id) = tmdb_id {
        conn.execute(
            "UPDATE series SET tmdb_id = ?2 WHERE id = ?1 AND tmdb_id IS NULL",
            params![id, tmdb_id],
        )?;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_correction_survives_a_change_to_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("elephantsdream-480-h264-st-aac.mov");
        std::fs::write(&file, b"first").unwrap();
        let mut library = Library::open_in_memory().unwrap();
        let source = library.add_local_source(folder.path()).unwrap().id;
        library.scan_source(source, &mut |_| {}).unwrap();
        library
            .conn
            .execute(
                "INSERT INTO correction (file_id, kind, title, year, tmdb_id, corrected_at)
                 SELECT id, 'movie', 'Elephants Dream', 2006, 9761, 0 FROM file",
                [],
            )
            .unwrap();

        std::fs::write(&file, b"a longer, re-encoded file").unwrap();
        let report = library.scan_source(source, &mut |_| {}).unwrap();

        assert_eq!(report.changed, 1);
        let movie: (String, Option<i64>, Option<i64>) = library
            .conn
            .query_row("SELECT title, year, tmdb_id FROM movie", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .unwrap();
        assert_eq!(
            movie,
            ("Elephants Dream".to_owned(), Some(2006), Some(9761))
        );
    }

    #[test]
    fn recognizing_another_film_clears_the_old_metadata() {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::open_in_memory().unwrap();
        let source = library.add_local_source(folder.path()).unwrap().id;
        let file = FoundFile {
            path: "Sintel.2010.mkv".to_owned(),
            kind: FileKind::Video,
            size: 1,
            modified_ns: 1,
        };
        add_file(&library.conn, source, folder.path(), &file, 0).unwrap();
        library
            .conn
            .execute_batch(
                "UPDATE movie SET tmdb_id = 45745, overview = 'A girl and a dragon', fetched_at = 1;
                 INSERT INTO cast_member (movie_id, position, name) SELECT id, 0, 'Halina Reijn' FROM movie;",
            )
            .unwrap();

        let renamed = FoundFile {
            path: "Sintel.2010.mkv".to_owned(),
            kind: FileKind::Video,
            size: 2,
            modified_ns: 2,
        };
        let id = FileId::new(1);
        change_file(&library.conn, id, folder.path(), &renamed).unwrap();
        let unchanged: (Option<i64>, Option<String>) = library
            .conn
            .query_row("SELECT tmdb_id, overview FROM movie", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(unchanged.0, Some(45745), "same film: metadata kept");

        store_video(
            &library.conn,
            id,
            Identity::Movie {
                title: "Tears of Steel".to_owned(),
                year: None,
                tmdb_id: None,
            },
        )
        .unwrap();
        let cleared: (Option<i64>, Option<String>, i64) = library
            .conn
            .query_row(
                "SELECT tmdb_id, overview, (SELECT count(*) FROM cast_member) FROM movie",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(cleared, (None, None, 0));
    }
}
