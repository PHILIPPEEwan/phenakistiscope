//! Typed IDs, so that a film's ID can't be passed where a source's is expected.

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(i64);

        impl $name {
            /// Wraps an ID received from outside the library, such as from the
            /// phone remote.
            pub const fn new(raw: i64) -> Self {
                Self(raw)
            }

            /// The raw ID, to send outside the library.
            pub const fn get(self) -> i64 {
                self.0
            }
        }

        impl rusqlite::ToSql for $name {
            fn to_sql(&self, assign: rusqlite::types::Assign) -> rusqlite::Result<()> {
                self.0.to_sql(assign)
            }
        }

        impl rusqlite::types::FromSql for $name {
            fn column_result(
                value: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                i64::column_result(value).map(Self)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id_type!(
    /// A source: a local folder or a network share.
    SourceId
);

id_type!(
    /// A media file found on a source.
    FileId
);

id_type!(
    /// A film.
    MovieId
);

id_type!(
    /// A series.
    SeriesId
);

id_type!(
    /// A season of a series.
    SeasonId
);

id_type!(
    /// An episode of a series.
    EpisodeId
);

id_type!(
    /// An artist.
    ArtistId
);

id_type!(
    /// An album.
    AlbumId
);

id_type!(
    /// A music track.
    TrackId
);
