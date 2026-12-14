//! The media library: sources, scanning, recognition and metadata.
//!
//! Everything is stored in one SQLite database, behind the [`Library`] type.
//! The rest of the app never writes SQL: it calls the methods of [`Library`].

mod error;
pub mod filename;
mod ids;
mod library;
mod sources;

pub use error::{Error, Result};
pub use ids::SourceId;
pub use library::Library;
pub use sources::{InvalidSource, ScanStatus, Source, SourceKind};
