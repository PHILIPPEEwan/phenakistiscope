//! The image cache: posters, backdrops, album covers and photos, kept as files
//! so that the library still shows them without a network.
//!
//! Each image is named after the SHA-256 hash of its address, in a subfolder
//! named after the hash's first two characters: `3f/3fa9….jpg` (ADR-0004).
//! The database only stores the address: the file is found again from it.

use crate::http::{Http, NetworkHttp};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// An image the server doesn't have is not asked for again before this.
const RETRY_MISSING_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The largest image kept: anything bigger isn't a poster.
const MAX_IMAGE: usize = 15 * 1024 * 1024;

/// The folder of cached images.
#[derive(Clone)]
pub struct ImageCache {
    folder: PathBuf,
    http: Arc<dyn Http>,
}

/// Why an image couldn't be downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImageError {
    /// No network, or the server didn't answer: try again later.
    Unreachable(String),
    /// The server has no such image.
    NotFound,
    /// The image couldn't be saved.
    Disk(String),
}

impl ImageError {
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Unreachable(error) => format!(
                "Images couldn't be downloaded ({error}). They will be once the network is back."
            ),
            Self::NotFound => "The image doesn't exist.".to_owned(),
            Self::Disk(error) => {
                format!("Images couldn't be saved ({error}). Check the free disk space.")
            }
        }
    }
}

impl ImageCache {
    /// The cache in `folder`, usually `<cache dir>/phenakistiscope/images`.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self::with_http(folder, Arc::new(NetworkHttp::new()))
    }

    /// A cache that downloads through `http`, for tests.
    pub fn with_http(folder: impl Into<PathBuf>, http: Arc<dyn Http>) -> Self {
        Self {
            folder: folder.into(),
            http,
        }
    }

    /// The file of the image at `url`, if it was downloaded. `None` means the
    /// interface shows a placeholder, such as the title on a plain card.
    pub fn cached(&self, url: &str) -> Option<PathBuf> {
        let path = self.path_for(url);
        path.is_file().then_some(path)
    }

    /// Where the image at `url` is, or would be, stored.
    fn path_for(&self, url: &str) -> PathBuf {
        let hash: String = Sha256::digest(url.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let extension = url
            .rsplit('/')
            .next()
            .and_then(|name| name.rsplit_once('.'))
            .map(|(_, extension)| extension.to_ascii_lowercase())
            .filter(|extension| matches!(extension.as_str(), "jpg" | "jpeg" | "png" | "webp"))
            .unwrap_or_else(|| "img".to_owned());
        self.folder
            .join(&hash[..2])
            .join(format!("{hash}.{extension}"))
    }

    /// The marker left when the server had no image at `url`.
    fn missing_marker(&self, url: &str) -> PathBuf {
        self.path_for(url).with_extension("missing")
    }

    /// Whether the server recently said it has no image at `url`.
    pub(crate) fn recently_missing(&self, url: &str) -> bool {
        std::fs::metadata(self.missing_marker(url))
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|marked| SystemTime::now().duration_since(marked).ok())
            .is_some_and(|age| age < RETRY_MISSING_AFTER)
    }

    /// Downloads the image at `url` into the cache, unless it is there.
    pub(crate) fn download(&self, url: &str) -> Result<PathBuf, ImageError> {
        let path = self.path_for(url);
        if path.is_file() {
            return Ok(path);
        }
        let response = self
            .http
            .get(url, None)
            .map_err(|error| ImageError::Unreachable(error.0))?;
        match response.status {
            200 if !response.body.is_empty() && response.body.len() <= MAX_IMAGE => {}
            200 | 404 | 410 => {
                self.mark_missing(url)?;
                return Err(ImageError::NotFound);
            }
            status => return Err(ImageError::Unreachable(format!("HTTP {status}"))),
        }
        write_atomically(&path, &response.body)?;
        Ok(path)
    }

    fn mark_missing(&self, url: &str) -> Result<(), ImageError> {
        let marker = self.missing_marker(url);
        write_atomically(&marker, b"")
    }

    /// Deletes every cached image, and every marker of a missing image, whose
    /// address isn't in `used`. Returns how many files were deleted.
    pub(crate) fn remove_unused(&self, used: &HashSet<String>) -> std::io::Result<usize> {
        let keep: HashSet<PathBuf> = used
            .iter()
            .flat_map(|url| [self.path_for(url), self.missing_marker(url)])
            .collect();
        let mut removed = 0;
        let Ok(subfolders) = std::fs::read_dir(&self.folder) else {
            return Ok(0);
        };
        for subfolder in subfolders {
            let subfolder = subfolder?.path();
            if !subfolder.is_dir() {
                continue;
            }
            for file in std::fs::read_dir(&subfolder)? {
                let file = file?.path();
                if !keep.contains(&file) {
                    std::fs::remove_file(&file)?;
                    removed += 1;
                }
            }
            // Only succeeds once the subfolder is empty.
            let _ = std::fs::remove_dir(&subfolder);
        }
        Ok(removed)
    }
}

/// Writes `content` to a temporary file next to `path`, then renames it, so a
/// crash never leaves half an image behind.
fn write_atomically(path: &Path, content: &[u8]) -> Result<(), ImageError> {
    let disk = |error: std::io::Error| ImageError::Disk(error.to_string());
    let folder = path.parent().expect("cache paths have a folder");
    std::fs::create_dir_all(folder).map_err(disk)?;
    let mut temporary = tempfile_in(folder).map_err(disk)?;
    temporary.1.write_all(content).map_err(disk)?;
    temporary.1.sync_all().map_err(disk)?;
    std::fs::rename(&temporary.0, path).map_err(disk)
}

/// A new file in `folder`, with a name no other download uses.
fn tempfile_in(folder: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = folder.join(format!(".download-{}-{number}", std::process::id()));
        match std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_images_after_the_hash_of_their_address() {
        let cache = ImageCache::new("/cache/images");
        let path =
            cache.path_for("https://image.tmdb.org/t/p/w500/l98Zns4oQe1BSvbF4hJ8oL6VSf0.jpg");
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 64 + ".jpg".len());
        assert!(name.ends_with(".jpg"));
        assert_eq!(
            path.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
            &name[..2]
        );
        assert_eq!(
            cache.path_for("https://coverartarchive.org/release-group/5990b23f/front-500"),
            cache.path_for("https://coverartarchive.org/release-group/5990b23f/front-500"),
            "the same address always gives the same file"
        );
        assert!(
            cache
                .path_for("https://coverartarchive.org/release-group/5990b23f/front-500")
                .to_str()
                .unwrap()
                .ends_with(".img")
        );
    }
}
