//! The media library: sources, scanning, recognition and metadata.
//!
//! Everything is stored in one SQLite database, behind the [`Library`] type.
//! The rest of the app never writes SQL: it calls the methods of [`Library`].

mod error;
pub mod filename;
pub mod http;
mod ids;
mod images;
mod library;
mod media;
mod metadata;
mod music;
mod musicbrainz;
mod scan;
mod shares;
mod sources;
mod tmdb;

pub use error::{Error, Result};
pub use ids::{
    AlbumId, ArtistId, EpisodeId, FileId, MovieId, SeasonId, SeriesId, SourceId, TrackId,
};
pub use images::ImageCache;
pub use library::Library;
pub use media::{Album, CastMember, Episode, Movie, Season, Series, Track};
pub use metadata::{
    MetadataProgress, MetadataReport, MetadataSources, Refetch, spawn_fetch_metadata,
};
pub use musicbrainz::MusicBrainz;
pub use scan::{ScanProgress, ScanReport, spawn_scan};
pub use shares::{
    Credentials, GvfsMounter, InvalidShare, MountError, PasswordStore, ShareField, ShareMounter,
    Shares, SmbAddress, SystemKeyring,
};
pub use sources::{InvalidSource, ScanStatus, Source, SourceKind};
pub use tmdb::{TMDB_NOTICE, Tmdb};
