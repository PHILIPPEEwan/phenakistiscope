//! Where resume points are kept between runs of the app.
//!
//! The app only sees the [`PositionStore`] trait. The library database (#61,
//! [ADR-0004]) will implement it next to the rest of the user's state; until
//! then, [`FileStore`] keeps the points in a small text file of their own, and
//! [`MemoryStore`] keeps them for one run, for tests and as a fallback.
//!
//! Media items are named by their location: an absolute path or a URL.
//!
//! [ADR-0004]: https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/blob/main/docs/adr/0004-sqlite-library-and-file-cache.md

use crate::resume::{Decision, ResumePoint};
use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// A store of resume points, one per media item.
pub trait PositionStore {
    fn resume_point(&self, media: &str) -> Option<ResumePoint>;

    fn save(&mut self, media: &str, point: ResumePoint) -> Result<(), StoreError>;

    fn forget(&mut self, media: &str) -> Result<(), StoreError>;

    /// Saves or forgets, as `decision` says.
    fn apply(&mut self, media: &str, decision: Decision) -> Result<(), StoreError> {
        match decision {
            Decision::Save(point) => self.save(media, point),
            Decision::Forget => self.forget(media),
        }
    }
}

/// A store could not keep a change. What is in memory is still up to date.
#[derive(Debug)]
pub struct StoreError(Box<dyn Error + Send + Sync>);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot store the resume point: {}", self.0)
    }
}

impl Error for StoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.0)
    }
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        Self(Box::new(error))
    }
}

/// Keeps resume points for as long as it exists.
#[derive(Debug, Default)]
pub struct MemoryStore {
    points: HashMap<String, ResumePoint>,
}

impl PositionStore for MemoryStore {
    fn resume_point(&self, media: &str) -> Option<ResumePoint> {
        self.points.get(media).copied()
    }

    fn save(&mut self, media: &str, point: ResumePoint) -> Result<(), StoreError> {
        self.points.insert(media.to_owned(), point);
        Ok(())
    }

    fn forget(&mut self, media: &str) -> Result<(), StoreError> {
        self.points.remove(media);
        Ok(())
    }
}

/// The first line of the file: a format that changes gets a new version, so
/// an older app never misreads, or overwrites, a newer file.
const HEADER: &str = "# phenakistiscope resume points v1";

/// The most points kept: the oldest are dropped past it.
pub const MAX_POINTS: usize = 1000;

/// Keeps resume points in a text file, rewritten on every change.
///
/// Each line holds a position, a duration (`-` when unknown) and a media
/// location, separated by tabs, from the least to the most recently saved.
/// Tabs, line breaks and backslashes in locations are escaped.
#[derive(Debug)]
pub struct FileStore {
    path: PathBuf,
    /// Each point with the order it was saved in, to drop the oldest first.
    points: HashMap<String, (ResumePoint, u64)>,
    next_order: u64,
    max_points: usize,
    skipped_lines: usize,
}

impl FileStore {
    /// Reads the points in `path`. A missing file is an empty store; its
    /// folder is created on the first save.
    ///
    /// Fails if the file can't be read, or was written by a newer version of
    /// the app. Lines that can't be read are skipped and counted, see
    /// [`FileStore::skipped_lines`].
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let mut store = Self {
            path,
            points: HashMap::new(),
            next_order: 0,
            max_points: MAX_POINTS,
            skipped_lines: 0,
        };
        let text = match fs::read_to_string(&store.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(store),
            Err(error) => return Err(error),
        };
        let mut lines = text.lines();
        match lines.next() {
            None => return Ok(store),
            Some(HEADER) => {}
            Some(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "{} is not a resume point file this version can read",
                        store.path.display()
                    ),
                ));
            }
        }
        for line in lines.filter(|line| !line.is_empty()) {
            match parse_line(line) {
                Some((media, point)) => {
                    store.points.insert(media, (point, store.next_order));
                    store.next_order += 1;
                }
                None => store.skipped_lines += 1,
            }
        }
        Ok(store)
    }

    /// Keeps at most `max_points` points, dropping the oldest past it.
    pub fn with_max_points(mut self, max_points: usize) -> Self {
        self.max_points = max_points;
        self
    }

    /// How many lines of the file could not be read when it was opened. They
    /// are dropped at the next save.
    pub fn skipped_lines(&self) -> usize {
        self.skipped_lines
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes every point to a new file, then puts it in place of the old one
    /// in a single step, so that a crash never leaves a half-written file.
    fn write(&self) -> io::Result<()> {
        let mut points: Vec<_> = self.points.iter().collect();
        points.sort_by_key(|(_, (_, order))| *order);
        let mut text = String::with_capacity(64 * (points.len() + 1));
        text.push_str(HEADER);
        text.push('\n');
        for (media, (point, _)) in points {
            text.push_str(&format_line(media, point));
            text.push('\n');
        }

        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut temporary = self.path.clone().into_os_string();
        temporary.push(".new");
        let temporary = PathBuf::from(temporary);
        let mut file = fs::File::create(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, &self.path)
    }
}

impl PositionStore for FileStore {
    fn resume_point(&self, media: &str) -> Option<ResumePoint> {
        self.points.get(media).map(|(point, _)| *point)
    }

    fn save(&mut self, media: &str, point: ResumePoint) -> Result<(), StoreError> {
        self.points
            .insert(media.to_owned(), (point, self.next_order));
        self.next_order += 1;
        while self.points.len() > self.max_points {
            let oldest = self
                .points
                .iter()
                .min_by_key(|(_, (_, order))| *order)
                .map(|(media, _)| media.clone());
            if let Some(oldest) = oldest {
                self.points.remove(&oldest);
            }
        }
        Ok(self.write()?)
    }

    fn forget(&mut self, media: &str) -> Result<(), StoreError> {
        if self.points.remove(media).is_some() {
            self.write()?;
        }
        Ok(())
    }
}

fn format_line(media: &str, point: &ResumePoint) -> String {
    let duration = point
        .duration
        .map_or_else(|| "-".to_owned(), |duration| duration.to_string());
    format!("{}\t{duration}\t{}", point.position, escape(media))
}

fn parse_line(line: &str) -> Option<(String, ResumePoint)> {
    let mut fields = line.splitn(3, '\t');
    let position = parse_seconds(fields.next()?)?;
    let duration = match fields.next()? {
        "-" => None,
        duration => Some(parse_seconds(duration)?),
    };
    let media = unescape(fields.next()?)?;
    (!media.is_empty()).then_some((media, ResumePoint { position, duration }))
}

fn parse_seconds(text: &str) -> Option<f64> {
    text.parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// `None` for a backslash that starts no known escape.
fn unescape(text: &str) -> Option<String> {
    let mut unescaped = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            unescaped.push(character);
            continue;
        }
        unescaped.push(match characters.next()? {
            '\\' => '\\',
            't' => '\t',
            'n' => '\n',
            'r' => '\r',
            _ => return None,
        });
    }
    Some(unescaped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_what_would_break_a_line() {
        let location = "/videos/odd\tname\\with\nbreaks\r.mkv";
        assert_eq!(unescape(&escape(location)).as_deref(), Some(location));
        assert!(!escape(location).contains(['\t', '\n', '\r']));
    }

    #[test]
    fn rejects_unknown_escapes() {
        assert_eq!(unescape("a\\qb"), None);
        assert_eq!(unescape("trailing\\"), None);
    }

    #[test]
    fn reads_back_what_it_writes() {
        let point = ResumePoint {
            position: 754.25,
            duration: Some(5400.5),
        };
        let line = format_line("/videos/Film.mkv", &point);
        assert_eq!(
            parse_line(&line),
            Some(("/videos/Film.mkv".to_owned(), point))
        );
    }

    #[test]
    fn rejects_broken_lines() {
        for line in [
            "",
            "12",
            "12\t-",
            "abc\t-\t/film.mkv",
            "-5\t-\t/film.mkv",
            "NaN\t-\t/film.mkv",
            "12\tinf\t/film.mkv",
            "12\t-\t",
        ] {
            assert_eq!(parse_line(line), None, "{line:?}");
        }
    }
}
