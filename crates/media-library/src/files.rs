//! Finds video files in a folder, by their extension.
//!
//! This is the minimal lookup the TV app needs until the scanner (#63) stores
//! the library: it reads the folders every time it is called, and keeps
//! nothing.

use crate::filename::VIDEO_EXTENSIONS;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Whether `path` names a video file, judging by its extension only.
pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            VIDEO_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Every video file in `root` and its subfolders, at most `max_depth` folders
/// down (0 reads `root` only), sorted by path.
///
/// Hidden files and folders (whose name starts with a dot) are skipped, and so
/// are symbolic links to folders, which could loop. Only an unreadable `root`
/// is an error: a subfolder that can't be read is skipped, as a scan of the
/// rest is more useful than none.
pub fn find_videos(root: &Path, max_depth: usize) -> io::Result<Vec<PathBuf>> {
    let mut videos = Vec::new();
    let mut folders = vec![(fs::read_dir(root)?, 0)];
    while let Some((entries, depth)) = folders.pop() {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if file_type.is_dir() {
                if depth < max_depth
                    && let Ok(entries) = fs::read_dir(&path)
                {
                    folders.push((entries, depth + 1));
                }
            } else if is_video(&path) && path.is_file() {
                // is_file follows a link to a file; a broken link fails it.
                videos.push(path);
            }
        }
    }
    videos.sort();
    Ok(videos)
}
