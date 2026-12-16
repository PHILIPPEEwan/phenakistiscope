//! Sources: the folders and network shares the library is built from.

use crate::ids::SourceId;
use crate::library::{Library, delete_orphans, unix_now};
use crate::shares::{Credentials, InvalidShare, ShareField, SmbAddress, describe_for_form};
use crate::{Error, Result};
use rusqlite::{OptionalExtension, Row, params};
use std::fmt;
use std::path::{Path, PathBuf};

/// Where a source's files are read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// A folder on this machine.
    Local,
    /// An SMB share, on a NAS or another computer.
    Smb,
}

impl SourceKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Smb => "smb",
        }
    }

    fn parse(kind: &str) -> rusqlite::Result<Self> {
        match kind {
            "local" => Ok(Self::Local),
            "smb" => Ok(Self::Smb),
            other => Err(unexpected_value("source.kind", other)),
        }
    }
}

/// How the last scan of a source ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanStatus {
    /// Every folder was read.
    Complete,
    /// The source was reachable, but some folders couldn't be read. Nothing
    /// was marked as missing.
    Incomplete,
    /// The source couldn't be reached at all. The library kept what it knew.
    Unreachable,
}

impl ScanStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Unreachable => "unreachable",
        }
    }

    fn parse(status: &str) -> rusqlite::Result<Self> {
        match status {
            "complete" => Ok(Self::Complete),
            "incomplete" => Ok(Self::Incomplete),
            "unreachable" => Ok(Self::Unreachable),
            other => Err(unexpected_value("source.scan_status", other)),
        }
    }
}

/// A folder or a network share that media files are read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: SourceId,
    pub kind: SourceKind,
    /// The name shown to the user: the folder's name, by default.
    pub name: String,
    /// An absolute folder path, or an `smb://host/share/folder` URL.
    pub location: String,
    /// The user name for an SMB share. The password is in the keyring.
    pub username: Option<String>,
    pub added_at: i64,
    pub scanned_at: Option<i64>,
    pub scan_status: Option<ScanStatus>,
    /// Why the last scan was incomplete or failed, in words for the user.
    pub scan_error: Option<String>,
}

impl Source {
    /// The folder of a local source.
    pub fn folder(&self) -> Option<&Path> {
        (self.kind == SourceKind::Local).then(|| Path::new(&self.location))
    }

    /// The address of an SMB source.
    pub fn address(&self) -> Option<SmbAddress> {
        (self.kind == SourceKind::Smb)
            .then(|| SmbAddress::parse(&self.location).ok())
            .flatten()
    }

    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            kind: SourceKind::parse(&row.get::<_, String>("kind")?)?,
            name: row.get("name")?,
            location: row.get("location")?,
            username: row.get("username")?,
            added_at: row.get("added_at")?,
            scanned_at: row.get("scanned_at")?,
            scan_status: row
                .get::<_, Option<String>>("scan_status")?
                .as_deref()
                .map(ScanStatus::parse)
                .transpose()?,
            scan_error: row.get("scan_error")?,
        })
    }
}

/// Why a folder can't be added as a source. Each message says what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvalidSource {
    /// The folder doesn't exist, or can't be read.
    FolderNotFound(PathBuf),
    /// The path is a file, not a folder.
    NotAFolder(PathBuf),
    /// The path isn't valid UTF-8, which the library can't store.
    UnsupportedName(PathBuf),
    /// The folder is already a source.
    AlreadyAdded { name: String },
    /// The folder is inside another source, or contains one.
    Overlaps { name: String, location: String },
}

impl fmt::Display for InvalidSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FolderNotFound(path) => write!(
                f,
                "The folder {} doesn't exist or can't be read. Check the path, or choose the folder with the folder picker.",
                path.display()
            ),
            Self::NotAFolder(path) => write!(
                f,
                "{} is a file. Choose the folder that contains your media instead.",
                path.display()
            ),
            Self::UnsupportedName(path) => write!(
                f,
                "The name of {} contains characters the library can't store. Rename the folder, then add it again.",
                path.display()
            ),
            Self::AlreadyAdded { name } => {
                write!(f, "This folder is already in the library, as \"{name}\".")
            }
            Self::Overlaps { name, location } => write!(
                f,
                "This folder overlaps the source \"{name}\" ({location}), so its media would be counted twice. Add only one of them."
            ),
        }
    }
}

impl std::error::Error for InvalidSource {}

const SOURCE_COLUMNS: &str =
    "id, kind, name, location, username, added_at, scanned_at, scan_status, scan_error";

impl Library {
    /// Adds a local folder as a source. Its media appear after its first scan.
    pub fn add_local_source(&self, folder: &Path) -> Result<Source> {
        let folder = std::fs::canonicalize(folder)
            .map_err(|_| InvalidSource::FolderNotFound(folder.to_owned()))?;
        if !folder.is_dir() {
            return Err(InvalidSource::NotAFolder(folder).into());
        }
        let location = folder
            .to_str()
            .ok_or_else(|| InvalidSource::UnsupportedName(folder.clone()))?;
        for existing in self.sources()? {
            let Some(existing_folder) = existing.folder() else {
                continue;
            };
            if existing_folder == folder {
                return Err(InvalidSource::AlreadyAdded {
                    name: existing.name,
                }
                .into());
            }
            if existing_folder.starts_with(&folder) || folder.starts_with(existing_folder) {
                return Err(InvalidSource::Overlaps {
                    name: existing.name,
                    location: existing.location,
                }
                .into());
            }
        }
        let name = folder.file_name().map_or_else(
            || location.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        self.conn.execute(
            "INSERT INTO source (kind, name, location, added_at) VALUES (?1, ?2, ?3, ?4)",
            params![SourceKind::Local.as_str(), name, location, unix_now()],
        )?;
        let id = SourceId::new(self.conn.last_insert_rowid());
        log::info!("added source {id}: {location}");
        Ok(self.source(id)?.expect("the source was just inserted"))
    }

    /// Adds a folder on an SMB share as a source, once it was mounted with
    /// these credentials. Leave `username` and `password` empty for a share
    /// open to guests. The password goes to the system keyring.
    ///
    /// A refusal is an [`Error::InvalidShare`], tied to the form's field.
    pub fn add_smb_source(
        &mut self,
        address: &str,
        username: &str,
        password: &str,
    ) -> Result<Source> {
        let shares = self.shares.clone().ok_or(Error::SharesUnavailable)?;
        let address = SmbAddress::parse(address)?;
        let username = username.trim();
        if username.is_empty() && !password.is_empty() {
            return Err(InvalidShare {
                field: ShareField::Username,
                message: "Enter the user name that goes with this password.".to_owned(),
            }
            .into());
        }
        for existing in self.sources()? {
            let Some(other) = existing.address() else {
                continue;
            };
            if other.uri().eq_ignore_ascii_case(&address.uri()) {
                return Err(InvalidShare {
                    field: ShareField::Address,
                    message: format!(
                        "This share is already in the library, as \"{}\".",
                        existing.name
                    ),
                }
                .into());
            }
            if other.overlaps(&address) {
                return Err(InvalidShare {
                    field: ShareField::Address,
                    message: format!(
                        "This folder overlaps the source \"{}\" ({}), so its media would be counted twice. Add only one of them.",
                        existing.name, existing.location
                    ),
                }
                .into());
            }
        }
        let credentials = (!username.is_empty()).then(|| Credentials {
            username: username.to_owned(),
            password: password.to_owned(),
        });
        shares
            .mounter
            .mount(&address, credentials.as_ref())
            .map_err(|error| describe_for_form(&error, &address, credentials.is_some()))?;
        let location = address.uri();
        if let Some(credentials) = &credentials {
            shares
                .passwords
                .save(&location, &credentials.username, &credentials.password)
                .map_err(Error::Keyring)?;
        }
        self.conn.execute(
            "INSERT INTO source (kind, name, location, username, added_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                SourceKind::Smb.as_str(),
                address.name(),
                location,
                credentials.as_ref().map(|credentials| &credentials.username),
                unix_now()
            ],
        )?;
        let id = SourceId::new(self.conn.last_insert_rowid());
        log::info!("added source {id}: {location}");
        Ok(self.source(id)?.expect("the source was just inserted"))
    }

    /// Changes the user name and password of an SMB source, once the share
    /// accepted them: when the password changed on the server, for example.
    pub fn set_share_credentials(
        &mut self,
        id: SourceId,
        username: &str,
        password: &str,
    ) -> Result<()> {
        let shares = self.shares.clone().ok_or(Error::SharesUnavailable)?;
        let source = self.source(id)?.ok_or(Error::UnknownSource(id))?;
        let address = source.address().ok_or(Error::UnknownSource(id))?;
        let credentials = Credentials {
            username: username.trim().to_owned(),
            password: password.to_owned(),
        };
        if credentials.username.is_empty() {
            return Err(InvalidShare {
                field: ShareField::Username,
                message: "Enter the user name of an account on the server.".to_owned(),
            }
            .into());
        }
        shares
            .mounter
            .mount(&address, Some(&credentials))
            .map_err(|error| describe_for_form(&error, &address, true))?;
        shares
            .passwords
            .save(
                &source.location,
                &credentials.username,
                &credentials.password,
            )
            .map_err(Error::Keyring)?;
        self.conn.execute(
            "UPDATE source SET username = ?2 WHERE id = ?1",
            params![id, credentials.username],
        )?;
        Ok(())
    }

    /// Every source, by name.
    pub fn sources(&self) -> Result<Vec<Source>> {
        let mut statement = self.conn.prepare_cached(&format!(
            "SELECT {SOURCE_COLUMNS} FROM source ORDER BY name, id"
        ))?;
        let sources = statement
            .query_map([], Source::from_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(sources)
    }

    /// The source with this ID, if it still exists.
    pub fn source(&self, id: SourceId) -> Result<Option<Source>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {SOURCE_COLUMNS} FROM source WHERE id = ?1"),
                [id],
                Source::from_row,
            )
            .optional()?)
    }

    /// How many media files the library holds for this source. The interface
    /// shows it when it asks the user to confirm a removal.
    pub fn source_file_count(&self, id: SourceId) -> Result<u64> {
        let count: i64 = self.conn.query_row(
            "SELECT count(*) FROM file WHERE source_id = ?1",
            [id],
            |row| row.get(0),
        )?;
        Ok(count.unsigned_abs())
    }

    /// Removes a source, and every media item, playback position and
    /// correction that came from it. The interface asks the user first.
    pub fn remove_source(&mut self, id: SourceId) -> Result<()> {
        if let (Some(source), Some(shares)) = (self.source(id)?, &self.shares)
            && source.kind == SourceKind::Smb
            && source.username.is_some()
            && let Err(error) = shares.passwords.delete(&source.location)
        {
            // The source goes anyway: the user asked for it.
            log::warn!(
                "the password of {} stays in the keyring: {error}",
                source.location
            );
        }
        let transaction = self.conn.transaction()?;
        let removed = transaction.execute("DELETE FROM source WHERE id = ?1", [id])?;
        delete_orphans(&transaction)?;
        transaction.commit()?;
        if removed > 0 {
            log::info!("removed source {id}");
        }
        Ok(())
    }
}

impl From<InvalidShare> for Error {
    fn from(problem: InvalidShare) -> Self {
        Self::InvalidShare(problem)
    }
}

impl From<InvalidSource> for Error {
    fn from(problem: InvalidSource) -> Self {
        Self::InvalidSource(problem)
    }
}

fn unexpected_value(column: &str, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        format!("unexpected value {value:?} in {column}").into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(library: &Library, table: &str) -> i64 {
        library
            .conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    #[test]
    fn removing_a_source_removes_its_media_and_what_only_they_used() {
        let folder = tempfile::tempdir().unwrap();
        let mut library = Library::open_in_memory().unwrap();
        let source = library.add_local_source(folder.path()).unwrap();
        library
            .conn
            .execute_batch(&format!(
                "INSERT INTO file (id, source_id, path, kind, size, modified_ns, added_at)
                     VALUES (1, {id}, 'Pioneer.One.S01E01.mkv', 'video', 1, 0, 0),
                            (2, {id}, 'The Slip/01.flac', 'audio', 1, 0, 0);
                 INSERT INTO series (id, name, match_key) VALUES (1, 'Pioneer One', 'pioneerone');
                 INSERT INTO season (id, series_id, number) VALUES (1, 1, 1);
                 INSERT INTO episode (season_id, file_id, number) VALUES (1, 1, 1);
                 INSERT INTO artist (id, name, match_key) VALUES (1, 'Nine Inch Nails', 'nineinchnails');
                 INSERT INTO album (id, artist_id, title, match_key) VALUES (1, 1, 'The Slip', 'theslip');
                 INSERT INTO track (album_id, file_id, title) VALUES (1, 2, '999,999');",
                id = source.id
            ))
            .unwrap();
        assert_eq!(library.source_file_count(source.id).unwrap(), 2);

        library.remove_source(source.id).unwrap();

        for table in [
            "source", "file", "episode", "season", "series", "track", "album", "artist",
        ] {
            assert_eq!(count(&library, table), 0, "rows left in {table}");
        }
    }
}
