-- The library: sources, the media files found on them, what each file was
-- recognized as, the metadata fetched for it, and the user's own state.
--
-- Conventions:
-- - Every `*_at` column is a Unix time in seconds, UTC.
-- - Columns filled from a file name or its tags keep their plain name
--   (`title`, `year`). Columns filled from TMDB or MusicBrainz say so
--   (`tmdb_title`), so that deleting the fetched metadata never loses what was
--   recognized from the file.
-- - `genres` columns hold a JSON array of strings.

-- A folder or a network share that media files are read from.
CREATE TABLE source (
    id          INTEGER PRIMARY KEY,
    kind        TEXT    NOT NULL CHECK (kind IN ('local', 'smb')),
    name        TEXT    NOT NULL,
    -- An absolute folder path, or an smb://host/share/folder URL.
    location    TEXT    NOT NULL UNIQUE,
    -- The SMB user name. The password is in the system keyring, never here.
    username    TEXT,
    added_at    INTEGER NOT NULL,
    scanned_at  INTEGER,
    scan_status TEXT    CHECK (scan_status IN ('complete', 'incomplete', 'unreachable')),
    scan_error  TEXT
);

-- A media file found on a source.
CREATE TABLE file (
    id            INTEGER PRIMARY KEY,
    source_id     INTEGER NOT NULL REFERENCES source (id) ON DELETE CASCADE,
    -- The path inside the source, with `/` separators.
    path          TEXT    NOT NULL,
    kind          TEXT    NOT NULL CHECK (kind IN ('video', 'audio')),
    size          INTEGER NOT NULL,
    -- The modification time, in nanoseconds since the Unix epoch.
    modified_ns   INTEGER NOT NULL,
    added_at      INTEGER NOT NULL,
    -- Set when a complete scan of the source didn't find the file. The file is
    -- deleted if the next complete scan doesn't find it either.
    missing_since INTEGER,
    UNIQUE (source_id, path)
);

CREATE TABLE movie (
    id              INTEGER PRIMARY KEY,
    file_id         INTEGER NOT NULL UNIQUE REFERENCES file (id) ON DELETE CASCADE,
    title           TEXT    NOT NULL,
    year            INTEGER,
    favorite        INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    tmdb_id         INTEGER,
    tmdb_title      TEXT,
    original_title  TEXT,
    overview        TEXT,
    genres          TEXT,
    runtime_minutes INTEGER,
    release_date    TEXT,
    rating          REAL,
    poster_url      TEXT,
    backdrop_url    TEXT,
    fetched_at      INTEGER
);

CREATE TABLE series (
    id           INTEGER PRIMARY KEY,
    name         TEXT    NOT NULL,
    -- The name reduced to lower-case letters and digits, so that
    -- "Pioneer.One" and "pioneer one" are the same series.
    match_key    TEXT    NOT NULL UNIQUE,
    favorite     INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    tmdb_id      INTEGER,
    tmdb_name    TEXT,
    overview     TEXT,
    genres       TEXT,
    first_aired  TEXT,
    rating       REAL,
    poster_url   TEXT,
    backdrop_url TEXT,
    fetched_at   INTEGER
);

CREATE TABLE season (
    id         INTEGER PRIMARY KEY,
    series_id  INTEGER NOT NULL REFERENCES series (id) ON DELETE CASCADE,
    number     INTEGER NOT NULL,
    tmdb_name  TEXT,
    overview   TEXT,
    poster_url TEXT,
    fetched_at INTEGER,
    UNIQUE (series_id, number)
);

CREATE TABLE episode (
    id              INTEGER PRIMARY KEY,
    season_id       INTEGER NOT NULL REFERENCES season (id) ON DELETE CASCADE,
    file_id         INTEGER NOT NULL UNIQUE REFERENCES file (id) ON DELETE CASCADE,
    number          INTEGER NOT NULL,
    favorite        INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    tmdb_title      TEXT,
    overview        TEXT,
    runtime_minutes INTEGER,
    aired           TEXT,
    still_url       TEXT
);

-- The cast of a film or a series, in billing order.
CREATE TABLE cast_member (
    id          INTEGER PRIMARY KEY,
    movie_id    INTEGER REFERENCES movie (id) ON DELETE CASCADE,
    series_id   INTEGER REFERENCES series (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    name        TEXT    NOT NULL,
    character   TEXT,
    profile_url TEXT,
    CHECK ((movie_id IS NULL) <> (series_id IS NULL))
);

CREATE TABLE artist (
    id             INTEGER PRIMARY KEY,
    name           TEXT    NOT NULL,
    match_key      TEXT    NOT NULL UNIQUE,
    musicbrainz_id TEXT
);

CREATE TABLE album (
    id             INTEGER PRIMARY KEY,
    artist_id      INTEGER NOT NULL REFERENCES artist (id) ON DELETE CASCADE,
    title          TEXT    NOT NULL,
    match_key      TEXT    NOT NULL,
    year           INTEGER,
    favorite       INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    -- The MusicBrainz release this album was matched with.
    musicbrainz_id TEXT,
    cover_url      TEXT,
    fetched_at     INTEGER,
    UNIQUE (artist_id, match_key)
);

CREATE TABLE track (
    id               INTEGER PRIMARY KEY,
    album_id         INTEGER NOT NULL REFERENCES album (id) ON DELETE CASCADE,
    file_id          INTEGER NOT NULL UNIQUE REFERENCES file (id) ON DELETE CASCADE,
    disc_number      INTEGER,
    number           INTEGER,
    title            TEXT    NOT NULL,
    -- The track's own artist, when it differs from the album's.
    artist_name      TEXT,
    duration_seconds REAL
);

-- Where the user stopped in a file, and whether they watched it.
CREATE TABLE playback_state (
    file_id          INTEGER PRIMARY KEY REFERENCES file (id) ON DELETE CASCADE,
    position_seconds REAL    NOT NULL DEFAULT 0,
    duration_seconds REAL,
    watched          INTEGER NOT NULL DEFAULT 0 CHECK (watched IN (0, 1)),
    play_count       INTEGER NOT NULL DEFAULT 0,
    last_played_at   INTEGER
);

-- What the user said a file is, when recognition got it wrong. It wins over
-- the file name on every later scan.
CREATE TABLE correction (
    file_id      INTEGER PRIMARY KEY REFERENCES file (id) ON DELETE CASCADE,
    kind         TEXT    NOT NULL CHECK (kind IN ('movie', 'episode')),
    -- The film's title, or the series' name.
    title        TEXT    NOT NULL,
    year         INTEGER,
    season       INTEGER,
    episode      INTEGER,
    -- The TMDB result the user picked, if any.
    tmdb_id      INTEGER,
    corrected_at INTEGER NOT NULL,
    CHECK ((kind = 'episode') = (season IS NOT NULL AND episode IS NOT NULL))
);

CREATE INDEX file_by_source ON file (source_id);
CREATE INDEX season_by_series ON season (series_id);
CREATE INDEX episode_by_season ON episode (season_id);
CREATE INDEX cast_by_movie ON cast_member (movie_id);
CREATE INDEX cast_by_series ON cast_member (series_id);
CREATE INDEX album_by_artist ON album (artist_id);
CREATE INDEX track_by_album ON track (album_id);
