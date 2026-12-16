//! The errors the library returns.

/// Everything that can go wrong in the library.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("library database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("{0}")]
    Io(#[from] std::io::Error),

    /// A source the user tried to add was refused. The message says why, and
    /// what to do: show it next to the field.
    #[error("{0}")]
    InvalidSource(crate::sources::InvalidSource),

    #[error("source {0} is no longer in the library")]
    UnknownSource(crate::SourceId),

    #[error(
        "the library was created by a newer version of Phenakistiscope \
         (schema version {found}, this version knows up to {supported})"
    )]
    NewerSchema { found: i64, supported: i64 },
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
