//! Recognises what a media file is from its file name alone.
//!
//! This first pass never reads the file or calls the network. When a name can
//! be read in several ways, [`candidates`] returns each reading, the most
//! likely first. When it gets a file wrong, the user fixes it through manual
//! correction, and picks among these readings.

use regex::{Captures, Regex};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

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

static SEASON_WORDS: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?i)\bseason (\d{1,2}) episode (\d{1,3})\b"));
/// `Show - 103 - Title`: season 1, episode 3, glued together between dashes.
static GLUED_EPISODE: LazyLock<Regex> =
    LazyLock::new(|| compile(r"^(.+?) - (\d)(\d{2})(?: - .*)?$"));
static BRACKETED_YEAR: LazyLock<Regex> = LazyLock::new(|| compile(r"\[((?:19|20)\d{2})\]"));
/// A picture height left at the end of a title, as in `title-480-h264`.
static TRAILING_RESOLUTION: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?:^|[ -])(?:480|576|720|1080|1440|2160)[ -]*$"));
/// A zero-padded number before a title, as in `02 title`, often a position in
/// a collection rather than part of the title.
static ORDER_PREFIX: LazyLock<Regex> = LazyLock::new(|| compile(r"^0\d[ -]+(.+)$"));

/// The average length of a year, in seconds.
const SECONDS_PER_YEAR: u64 = 31_556_952;

fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("file-name patterns are valid regular expressions")
}

/// Recognises a movie or a series episode from a file name such as
/// `Big.Buck.Bunny.2008.1080p.mkv` or `Show.Name.S01E02.mkv`: the most likely
/// of its [`candidates`].
pub fn recognize(file_name: &str) -> Recognition {
    candidates(file_name)
        .into_iter()
        .next()
        .unwrap_or(Recognition::Unrecognized)
}

/// Every plausible reading of a file name, the most likely first. Empty when
/// the name gives no title at all.
///
/// `Pioneer One - 103 - Alone in the Night.mp4` is episode 3 of season 1, or a
/// film with that whole title. `02_gran_dillama.mp4` is a film called
/// `gran dillama`, or `02 gran dillama`.
pub fn candidates(file_name: &str) -> Vec<Recognition> {
    let name = normalize(strip_extension(file_name));
    if let Some(marker) = episode_marker(&name) {
        return episode(&name, &marker).into_iter().collect();
    }
    let mut found: Vec<Recognition> = glued_episode(&name).into_iter().collect();
    found.extend(movies(&name));
    found.dedup();
    found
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
    // A year in brackets is kept, every other bracketed part is dropped.
    let name = BRACKETED_YEAR.replace_all(name, " ($1) ");
    BRACKETED
        .replace_all(&name, " ")
        .replace(['.', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn episode_marker(name: &str) -> Option<Captures<'_>> {
    SEASON_EPISODE
        .captures(name)
        .or_else(|| SEASON_X_EPISODE.captures(name))
        .or_else(|| SEASON_WORDS.captures(name))
}

fn episode(name: &str, marker: &Captures<'_>) -> Option<Recognition> {
    let marker_start = marker.get(0).expect("group 0 is the whole match").start();
    let show = clean_title(&name[..marker_start]);
    match (marker[1].parse(), marker[2].parse()) {
        (Ok(season), Ok(episode)) if !show.is_empty() => Some(Recognition::Episode {
            show,
            season,
            episode,
        }),
        _ => None,
    }
}

fn glued_episode(name: &str) -> Option<Recognition> {
    let parts = GLUED_EPISODE.captures(name)?;
    let show = clean_title(&parts[1]);
    let season: u32 = parts[2].parse().ok()?;
    let episode: u32 = parts[3].parse().ok()?;
    (!show.is_empty() && season > 0 && episode > 0).then_some(Recognition::Episode {
        show,
        season,
        episode,
    })
}

/// The films a name can be: with and without a number in front.
fn movies(name: &str) -> Vec<Recognition> {
    // A year at the very start is part of the title, as in "2001 A Space Odyssey".
    // A year in the future is a resolution or a title, as in "Blade Runner 2049".
    let latest_year = latest_plausible_year();
    let year = YEAR
        .find_iter(name)
        .filter(|found| found.start() > 0)
        .filter(|found| {
            found
                .as_str()
                .parse::<u16>()
                .is_ok_and(|year| year <= latest_year)
        })
        .last();
    let (title_part, year) = match year {
        Some(found) => (&name[..found.start()], found.as_str().parse().ok()),
        None => (name, None),
    };
    let title_part = match RELEASE_TAG.find(title_part) {
        Some(tag) => &title_part[..tag.start()],
        None => title_part,
    };
    let title = clean_title(&TRAILING_RESOLUTION.replace(title_part, ""));
    if title.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    if let Some(parts) = ORDER_PREFIX.captures(&title) {
        found.push(Recognition::Movie {
            title: clean_title(&parts[1]),
            year,
        });
    }
    found.push(Recognition::Movie { title, year });
    found
}

/// Next year: films can be dated a little ahead.
fn latest_plausible_year() -> u16 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    u16::try_from(1970 + now / SECONDS_PER_YEAR + 1).unwrap_or(u16::MAX)
}

fn clean_title(raw: &str) -> String {
    raw.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '(' | ')' | '[' | ']' | ','))
        .to_owned()
}
