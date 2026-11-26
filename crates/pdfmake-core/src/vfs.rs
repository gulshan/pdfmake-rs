use std::collections::HashMap;

/// In-memory virtual file system storing font binaries, images, and other assets.
#[derive(Debug, Clone, Default)]
pub struct VirtualFileSystem {
    files: HashMap<String, Vec<u8>>,
}

impl VirtualFileSystem {
    /// Creates an empty virtual file system.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a file in the VFS.
    pub fn insert(&mut self, name: impl Into<String>, bytes: Vec<u8>) {
        self.files.insert(name.into(), bytes);
    }

    /// Returns the raw bytes for a file if present.
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.files.get(name).map(|v| v.as_slice())
    }

    /// Returns `true` if a file with `name` exists in the VFS.
    pub fn contains(&self, name: &str) -> bool {
        self.files.contains_key(name)
    }

    /// Removes a file from the VFS, returning its bytes if it existed.
    pub fn remove(&mut self, name: &str) -> Option<Vec<u8>> {
        self.files.remove(name)
    }

    /// Removes all files from the VFS.
    pub fn clear(&mut self) {
        self.files.clear();
    }

    /// Returns the number of files stored in the VFS.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Returns `true` if the VFS has no files.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Iterates over all file names in the VFS.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(|s| s.as_str())
    }
}
