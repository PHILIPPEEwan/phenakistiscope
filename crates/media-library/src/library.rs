//! The library database: opening it, and keeping its schema up to date.
//!
//! See ADR-0004 for why the library is a SQLite database, and
//! `docs/technical/data-model.md` for every table and field.

use crate::shares::Shares;
use crate::{Error, Result};
use rusqlite::Connection;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The schema migrations, applied in order. The database's `user_version` is
/// the number of migrations already applied.
///
/// Never change a migration once it is merged: databases already created with
/// it would no longer match. Add a new one instead.
const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_library.sql")];

/// How long a connection waits for another one to finish writing.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// The media library, stored in one SQLite database.
///
/// Each thread opens its own `Library` on the same file: the database runs in
/// WAL mode, so readers never wait for the scanner, and the scanner never
/// waits for readers.
pub struct Library {
    pub(crate) conn: Connection,
    /// How SMB shares are reached. Without it, they are unreachable.
    pub(crate) shares: Option<Shares>,
}

impl Library {
    /// Opens the library at `path`, creating the file and its folder if
    /// needed, and brings its schema up to date.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        // Safe with WAL: a power cut can lose the last transactions, never
        // corrupt the database.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::set_up(conn)
    }

    /// Opens an empty library that only lives in memory, for tests.
    pub fn open_in_memory() -> Result<Self> {
        Self::set_up(Connection::open_in_memory()?)
    }

    fn set_up(conn: Connection) -> Result<Self> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let mut library = Self { conn, shares: None };
        library.migrate()?;
        Ok(library)
    }

    fn migrate(&mut self) -> Result<()> {
        let applied = self.schema_version()?;
        let known = MIGRATIONS.len() as i64;
        if applied > known {
            return Err(Error::NewerSchema {
                found: applied,
                supported: known,
            });
        }
        for (version, sql) in (1..).zip(MIGRATIONS).skip(applied as usize) {
            let transaction = self.conn.transaction()?;
            transaction.execute_batch(sql)?;
            transaction.pragma_update(None, "user_version", version)?;
            transaction.commit()?;
            log::info!("library schema migrated to version {version}");
        }
        Ok(())
    }

    /// Lets the library reach SMB shares: [`Shares::system`] in the app.
    pub fn use_shares(&mut self, shares: Shares) {
        self.shares = Some(shares);
    }

    /// The number of schema migrations applied to the database.
    pub fn schema_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))?)
    }
}

/// The current time, in seconds since the Unix epoch.
pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// Reduces a name to its lower-case letters and digits, so that
/// `Pioneer.One` and `pioneer one` are recognized as the same series.
pub(crate) fn match_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Deletes the series, seasons, albums and artists left without any media,
/// after files or sources were deleted.
pub(crate) fn delete_orphans(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM season WHERE id NOT IN (SELECT season_id FROM episode);
         DELETE FROM series WHERE id NOT IN (SELECT series_id FROM season);
         DELETE FROM album WHERE id NOT IN (SELECT album_id FROM track);
         DELETE FROM artist WHERE id NOT IN (SELECT artist_id FROM album);",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(library: &Library) -> Vec<String> {
        let mut statement = library
            .conn
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
            .unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn a_new_library_has_every_table() {
        let library = Library::open_in_memory().unwrap();
        assert_eq!(library.schema_version().unwrap(), MIGRATIONS.len() as i64);
        assert_eq!(
            tables(&library),
            [
                "album",
                "artist",
                "cast_member",
                "correction",
                "episode",
                "file",
                "movie",
                "playback_state",
                "season",
                "series",
                "source",
                "track",
            ]
        );
    }

    #[test]
    fn a_library_file_uses_wal_and_keeps_its_data() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("data/phenakistiscope/library.sqlite3");
        {
            let library = Library::open(&path).unwrap();
            let mode: String = library
                .conn
                .pragma_query_value(None, "journal_mode", |row| row.get(0))
                .unwrap();
            assert_eq!(mode, "wal");
            library
                .conn
                .execute(
                    "INSERT INTO source (kind, name, location, added_at) VALUES ('local', 'Films', '/films', 0)",
                    [],
                )
                .unwrap();
        }
        let reopened = Library::open(&path).unwrap();
        assert_eq!(reopened.schema_version().unwrap(), MIGRATIONS.len() as i64);
        let sources: i64 = reopened
            .conn
            .query_row("SELECT count(*) FROM source", [], |row| row.get(0))
            .unwrap();
        assert_eq!(sources, 1);
    }

    #[test]
    fn refuses_a_library_from_a_newer_version() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        drop(connection);
        assert!(matches!(
            Library::open(&path),
            Err(Error::NewerSchema { found: 99, .. })
        ));
    }

    #[test]
    fn deleting_a_source_deletes_its_files_and_media() {
        let library = Library::open_in_memory().unwrap();
        library
            .conn
            .execute_batch(
                "INSERT INTO source (id, kind, name, location, added_at) VALUES (1, 'local', 'Films', '/films', 0);
                 INSERT INTO file (id, source_id, path, kind, size, modified_ns, added_at)
                     VALUES (1, 1, 'Sintel.mkv', 'video', 1, 0, 0);
                 INSERT INTO movie (file_id, title) VALUES (1, 'Sintel');
                 INSERT INTO playback_state (file_id, position_seconds) VALUES (1, 42);
                 DELETE FROM source WHERE id = 1;",
            )
            .unwrap();
        for table in ["file", "movie", "playback_state"] {
            let rows: i64 = library
                .conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(rows, 0, "rows left in {table}");
        }
    }

    #[test]
    fn rejects_values_the_schema_forbids() {
        let library = Library::open_in_memory().unwrap();
        let bad_kind = library.conn.execute(
            "INSERT INTO source (kind, name, location, added_at) VALUES ('ftp', 'x', 'ftp://x', 0)",
            [],
        );
        assert!(bad_kind.is_err());
        let orphan_file = library.conn.execute(
            "INSERT INTO file (source_id, path, kind, size, modified_ns, added_at) VALUES (42, 'a.mkv', 'video', 1, 0, 0)",
            [],
        );
        assert!(orphan_file.is_err(), "foreign keys must be enforced");
    }
}
