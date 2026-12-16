//! Recognises what a media file is from its file name alone.
//!
//! This first pass never reads the file or calls the network. When it gets a
//! file wrong, the user fixes it through manual correction.

use regex::{Captures, Regex};
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recognition {
    Movie {
        title: String,
        year: Option<u16>,
    },
    Episode {
        show: String,
        season: u32,
        episode: u32,
    },
    Unrecognized,
}

/// The extensions of the video files the library picks up, in lower case.
pub(crate) const VIDEO_EXTENSIONS: &[&str] = &[
    "avi", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ogv", "ts", "webm", "wmv",
];

static BRACKETED: LazyLock<Regex> = LazyLock::new(|| compile(r"\[[^\]]*\]"));
static SEASON_EPISODE: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)\bs(\d{1,2}) ?e(\d{1,3})"));
static SEASON_X_EPISODE: LazyLock<Regex> = LazyLock::new(|| compile(r"\b(\d{1,2})x(\d{2,3})\b"));
static YEAR: LazyLock<Regex> = LazyLock::new(|| compile(r"\b(?:19|20)\d{2}\b"));
static RELEASE_TAG: LazyLock<Regex> = LazyLock::new(|| {
    compile(
        r"(?i)\b(?:480p|576p|720p|1080p|2160p|4k|x264|x265|h264|h265|hevc|av1|bluray|brrip|bdrip|webrip|web-dl|dvdrip|hdtv|remux|proper|repack)\b",
    )
});

fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("file-name patterns are valid regular expressions")
}

/// Recognises a movie or a series episode from a file name such as
/// `Big.Buck.Bunny.2008.1080p.mkv` or `Show.Name.S01E02.mkv`.
pub fn recognize(file_name: &str) -> Recognition {
    let name = normalize(strip_extension(file_name));
    match episode_marker(&name) {
        Some(marker) => episode(&name, &marker),
        None => movie(&name),
    }
}

fn strip_extension(file_name: &str) -> &str {
    match file_name.rsplit_once('.') {
        Some((stem, extension))
            if VIDEO_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known)) =>
        {
            stem
        }
        _ => file_name,
    }
}

fn normalize(name: &str) -> String {
    BRACKETED
        .replace_all(name, " ")
        .replace(['.', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn episode_marker(name: &str) -> Option<Captures<'_>> {
    SEASON_EPISODE
        .captures(name)
        .or_else(|| SEASON_X_EPISODE.captures(name))
}

fn episode(name: &str, marker: &Captures<'_>) -> Recognition {
    let marker_start = marker.get(0).expect("group 0 is the whole match").start();
    let show = clean_title(&name[..marker_start]);
    match (marker[1].parse(), marker[2].parse()) {
        (Ok(season), Ok(episode)) if !show.is_empty() => Recognition::Episode {
            show,
            season,
            episode,
        },
        _ => Recognition::Unrecognized,
    }
}

fn movie(name: &str) -> Recognition {
    // A year at the very start is part of the title, as in "2001 A Space Odyssey".
    let year = YEAR
        .find_iter(name)
        .filter(|found| found.start() > 0)
        .last();
    let (title_part, year) = match year {
        Some(found) => (&name[..found.start()], found.as_str().parse().ok()),
        None => (name, None),
    };
    let title_part = match RELEASE_TAG.find(title_part) {
        Some(tag) => &title_part[..tag.start()],
        None => title_part,
    };
    let title = clean_title(title_part);
    if title.is_empty() {
        Recognition::Unrecognized
    } else {
        Recognition::Movie { title, year }
    }
}

fn clean_title(raw: &str) -> String {
    raw.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '(' | ')' | '[' | ']' | ','))
        .to_owned()
}
