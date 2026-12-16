//! A media item the app can play, and the name it is shown under.

use media_library::filename::{Recognition, recognize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    /// What mpv opens: an absolute path, or a URL.
    location: String,
    title: String,
}

impl Media {
    /// A file, named after what its file name says it is. `None` for a path
    /// that is not valid UTF-8, which mpv can't be given.
    pub fn from_path(path: &Path) -> Option<Self> {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let location = path.to_str()?.to_owned();
        let file_name = path.file_name().and_then(|name| name.to_str());
        let title = file_name.map_or_else(|| location.clone(), title_from_file_name);
        Some(Self { location, title })
    }

    /// A file path or a URL, as given on the command line.
    pub fn from_location(location: &str) -> Self {
        if is_url(location) {
            Self {
                location: location.to_owned(),
                title: url_file_name(location)
                    .map_or_else(|| location.to_owned(), title_from_file_name),
            }
        } else {
            Self::from_path(Path::new(location)).unwrap_or_else(|| Self {
                location: location.to_owned(),
                title: location.to_owned(),
            })
        }
    }

    pub fn location(&self) -> &str {
        &self.location
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// The file, for media on a local disk.
    pub fn path(&self) -> Option<PathBuf> {
        (!is_url(&self.location)).then(|| PathBuf::from(&self.location))
    }
}

fn is_url(location: &str) -> bool {
    location
        .split_once("://")
        .is_some_and(|(scheme, _)| !scheme.is_empty() && scheme.chars().all(char::is_alphanumeric))
}

/// The last segment of a URL's path, without its query: `Film.webm` in
/// `https://host/films/Film.webm?key=1`. `None` when the path is empty.
fn url_file_name(url: &str) -> Option<&str> {
    let (_, after_scheme) = url.split_once("://")?;
    let (_, path) = after_scheme.split_once('/')?;
    let path = path.split(['?', '#']).next().unwrap_or_default();
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty())
}

/// "Sintel (2010)" for a film, "Pioneer One · S01E02" for an episode, or the
/// file name without its extension when it is not recognized.
pub fn title_from_file_name(file_name: &str) -> String {
    match recognize(file_name) {
        Recognition::Movie {
            title,
            year: Some(year),
        } => format!("{title} ({year})"),
        Recognition::Movie { title, year: None } => title,
        Recognition::Episode {
            show,
            season,
            episode,
        } => format!("{show} · S{season:02}E{episode:02}"),
        Recognition::Unrecognized => Path::new(file_name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(file_name)
            .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_films_and_episodes() {
        assert_eq!(
            title_from_file_name("Sintel.2010.720p.mkv"),
            "Sintel (2010)"
        );
        assert_eq!(title_from_file_name("Tears of Steel.mov"), "Tears of Steel");
        assert_eq!(
            title_from_file_name("Pioneer.One.S01E02.mkv"),
            "Pioneer One · S01E02"
        );
    }

    #[test]
    fn falls_back_to_the_file_name() {
        assert_eq!(title_from_file_name("[2019].mkv"), "[2019]");
    }

    #[test]
    fn makes_paths_absolute() {
        let media = Media::from_location("Film.mkv");
        assert!(Path::new(media.location()).is_absolute());
        assert_eq!(media.title(), "Film");
        assert!(media.path().is_some());
    }

    #[test]
    fn keeps_urls_as_they_are() {
        let media = Media::from_location("https://example.org/films/Sintel.2010.webm");
        assert_eq!(
            media.location(),
            "https://example.org/films/Sintel.2010.webm"
        );
        assert_eq!(media.title(), "Sintel (2010)");
        assert_eq!(media.path(), None);
    }

    #[test]
    fn names_a_url_without_a_path_after_itself() {
        let media = Media::from_location("https://example.org/");
        assert_eq!(media.title(), "https://example.org/");
        let media = Media::from_location("https://example.org/watch/Spring.mp4?t=1");
        assert_eq!(media.title(), "Spring");
    }
}
