//! Recognizing music: the artist, album and title of an audio file, read from
//! its tags, or from its folder and file names when it has none.
//!
//! The folders are expected as `<artist>/<album>/<track>`, the layout most
//! music libraries and ripping tools use.

use lofty::prelude::*;
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

/// The extensions of the audio files the library picks up, in lower case.
pub(crate) const AUDIO_EXTENSIONS: &[&str] = &[
    "aac", "aif", "aiff", "ape", "flac", "m4a", "mp3", "oga", "ogg", "opus", "wav", "wv",
];

/// The name used when neither the tags nor the folders give an artist.
pub(crate) const UNKNOWN_ARTIST: &str = "Unknown artist";
/// The name used when neither the tags nor the folders give an album.
pub(crate) const UNKNOWN_ALBUM: &str = "Unknown album";

/// `07 - Title`, `07. Title`, `07_Title` or `1-Title`.
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d{1,3})(?:\s*[-._]\s*|\s+)(.+)$").expect("valid regular expression")
});
/// `Artist - 07 - Title`.
static ARTIST_NUMBER_TITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(.+?)\s+-\s+(\d{1,3})\s+-\s+(.+)$").expect("valid regular expression")
});

/// What a music file is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TrackInfo {
    /// The album's artist: the album is grouped under this name.
    pub album_artist: String,
    pub album: String,
    pub title: String,
    /// The track's own artist, when it differs from the album's, as on a
    /// compilation.
    pub track_artist: Option<String>,
    pub number: Option<u32>,
    pub disc_number: Option<u32>,
    pub year: Option<i64>,
    pub duration_seconds: Option<f64>,
}

/// What the tags say. Each field is `None` when the tag is absent or empty.
#[derive(Debug, Default)]
struct Tags {
    artist: Option<String>,
    album_artist: Option<String>,
    album: Option<String>,
    title: Option<String>,
    number: Option<u32>,
    disc_number: Option<u32>,
    year: Option<i64>,
    duration_seconds: Option<f64>,
}

/// Reads what the file at `full_path` is. `relative` is its path inside its
/// source, with `/` separators: its folders are used when tags are missing.
pub(crate) fn read_track(full_path: &Path, relative: &str) -> TrackInfo {
    let tags = read_tags(full_path);
    let from_path = from_path(relative);
    let artist = tags.artist.clone();
    let album_artist = tags
        .album_artist
        .or(tags.artist)
        .unwrap_or(from_path.album_artist);
    let track_artist = artist.filter(|artist| artist != &album_artist);
    TrackInfo {
        album: tags.album.unwrap_or(from_path.album),
        title: tags.title.unwrap_or(from_path.title),
        number: tags.number.or(from_path.number),
        disc_number: tags.disc_number,
        year: tags.year,
        duration_seconds: tags.duration_seconds,
        album_artist,
        track_artist,
    }
}

fn read_tags(path: &Path) -> Tags {
    // The format is guessed from the content, not only from the extension, so
    // a FLAC file named `.mp3` is still read.
    let read = lofty::probe::Probe::open(path)
        .map_err(|error| error.to_string())
        .and_then(|probe| probe.guess_file_type().map_err(|error| error.to_string()))
        .and_then(|probe| probe.read().map_err(|error| error.to_string()));
    let file = match read {
        Ok(file) => file,
        Err(error) => {
            log::debug!("no tags read from {}: {error}", path.display());
            return Tags::default();
        }
    };
    let duration = file.properties().duration().as_secs_f64();
    let mut tags = Tags {
        duration_seconds: (duration > 0.0).then_some(duration),
        ..Tags::default()
    };
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return tags;
    };
    tags.artist = non_empty(tag.artist().as_deref());
    tags.album_artist = non_empty(tag.get_string(ItemKey::AlbumArtist));
    tags.album = non_empty(tag.album().as_deref());
    tags.title = non_empty(tag.title().as_deref());
    tags.number = tag.track().filter(|number| *number > 0);
    tags.disc_number = tag.disk().filter(|number| *number > 0);
    tags.year = tag.date().map(|date| i64::from(date.year));
    tags
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// What the folder and file names say.
fn from_path(relative: &str) -> TrackInfo {
    let mut folders: Vec<&str> = relative.split('/').collect();
    let file_name = folders.pop().unwrap_or(relative);
    let album = folders.pop();
    let artist = folders.pop();
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(file_name)
        .replace('_', " ");
    let stem = stem.trim();

    let (artist_in_name, number, title) = if let Some(parts) = ARTIST_NUMBER_TITLE.captures(stem) {
        (
            Some(parts[1].to_owned()),
            parts[2].parse().ok(),
            parts[3].to_owned(),
        )
    } else if let Some(parts) = NUMBERED.captures(stem) {
        (None, parts[1].parse().ok(), parts[2].to_owned())
    } else {
        (None, None, stem.to_owned())
    };
    TrackInfo {
        album_artist: artist
            .map(str::to_owned)
            .or(artist_in_name)
            .unwrap_or_else(|| UNKNOWN_ARTIST.to_owned()),
        album: album.map_or_else(|| UNKNOWN_ALBUM.to_owned(), str::to_owned),
        title,
        track_artist: None,
        number,
        disc_number: None,
        year: None,
        duration_seconds: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path_says(relative: &str) -> (String, String, Option<u32>, String) {
        let info = from_path(relative);
        (info.album_artist, info.album, info.number, info.title)
    }

    #[test]
    fn reads_the_artist_and_album_from_the_folders() {
        assert_eq!(
            path_says("Music/Joram Letwory/Tears of Steel/01 40 years later.mp3"),
            (
                "Joram Letwory".to_owned(),
                "Tears of Steel".to_owned(),
                Some(1),
                "40 years later".to_owned()
            )
        );
    }

    #[test]
    fn reads_the_track_number_in_its_usual_forms() {
        for (name, number, title) in [
            ("1-TheWires.mp3", 1, "TheWires"),
            ("07. Ambience.flac", 7, "Ambience"),
            ("02_1000000.flac", 2, "1000000"),
            ("10 - Demon Seed.ogg", 10, "Demon Seed"),
        ] {
            let info = from_path(&format!("Artist/Album/{name}"));
            assert_eq!(
                (info.number, info.title.as_str()),
                (Some(number), title),
                "{name}"
            );
        }
    }

    #[test]
    fn reads_the_artist_from_the_file_name() {
        assert_eq!(
            path_says("Nine_Inch_Nails_-_01_-_999999.mp3"),
            (
                "Nine Inch Nails".to_owned(),
                UNKNOWN_ALBUM.to_owned(),
                Some(1),
                "999999".to_owned()
            )
        );
    }

    #[test]
    fn falls_back_to_unknown_names() {
        assert_eq!(
            path_says("Ambience.mp3"),
            (
                UNKNOWN_ARTIST.to_owned(),
                UNKNOWN_ALBUM.to_owned(),
                None,
                "Ambience".to_owned()
            )
        );
        assert_eq!(path_says("Live/track.mp3").0, UNKNOWN_ARTIST);
        assert_eq!(path_says("Live/track.mp3").1, "Live");
    }
}
