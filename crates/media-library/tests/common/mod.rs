//! Helpers shared by the integration tests.

// Each test file is its own crate, and uses only some of these helpers.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process;

/// A folder for one test, emptied when created and deleted when dropped.
///
/// Its name holds the process ID and the test's name, so tests running in
/// parallel, or two runs of the suite at once, never share a folder.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(test_name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("media-library-{}-{test_name}", process::id()));
        // A folder left by an earlier run that crashed.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("the temporary folder can be created");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Creates an empty file at `relative`, with its folders.
    pub fn touch(&self, relative: &str) -> PathBuf {
        let path = self.path.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the folders can be created");
        }
        fs::write(&path, b"").expect("the file can be created");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
