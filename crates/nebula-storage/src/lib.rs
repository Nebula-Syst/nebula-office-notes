//! Files under one root folder, addressed by relative paths such as
//! `pages/p1.json`. Paths come from the web side of an app, so anything that
//! could leave the root is refused, and a write either lands whole or not at all.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

const TEMP_PREFIX: &str = ".tmp-";

pub struct Storage {
    root: PathBuf,
    writes: AtomicU64,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
}

impl Storage {
    /// Opens the store, creating the root folder when it is missing.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        Ok(Self { root, writes: AtomicU64::new(0) })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The file's bytes, or `None` when there is no such file.
    pub fn read(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
        missing_as_none(fs::read(self.resolve(path)?))
    }

    pub fn exists(&self, path: &str) -> io::Result<bool> {
        self.resolve(path)?.try_exists()
    }

    /// Replaces the file in one step: a crash or a full disk leaves the old one.
    pub fn write(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        let target = self.resolve(path)?;
        let dir = target.parent().unwrap_or(&self.root);
        fs::create_dir_all(dir)?;
        let n = self.writes.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!("{TEMP_PREFIX}{}-{n}", std::process::id()));
        let result = (|| {
            let mut file = File::create(&temp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &target)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    /// Removes a file, or a folder with everything in it. Missing is fine.
    pub fn remove(&self, path: &str) -> io::Result<()> {
        let target = self.resolve(path)?;
        let result = match fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&target),
            Ok(_) => fs::remove_file(&target),
            Err(err) => Err(err),
        };
        missing_as_none(result).map(|_| ())
    }

    /// The entries of a folder, by name. A missing folder is empty.
    pub fn list(&self, dir: &str) -> io::Result<Vec<Entry>> {
        let Some(items) = missing_as_none(fs::read_dir(self.resolve(dir)?))? else {
            return Ok(Vec::new());
        };
        let mut entries = Vec::new();
        for item in items {
            let item = item?;
            // Names that aren't Unicode were not written here.
            let Ok(name) = item.file_name().into_string() else { continue };
            if name.starts_with(TEMP_PREFIX) {
                continue;
            }
            entries.push(Entry { name, is_dir: item.file_type()?.is_dir() });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// Only letters, digits, `-`, `_` and inner dots make a path segment. That
    /// leaves out `..`, drive letters, `\`, alternate streams and hidden files.
    fn resolve(&self, path: &str) -> io::Result<PathBuf> {
        let mut full = self.root.clone();
        for segment in path.split('/') {
            let allowed = segment.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
            if segment.is_empty() || !allowed || segment.starts_with('.') || segment.ends_with('.') || is_device_name(segment) {
                return Err(io::Error::new(ErrorKind::InvalidInput, format!("invalid storage path: {path:?}")));
            }
            full.push(segment);
        }
        Ok(full)
    }
}

/// Windows opens a device, not a file, for these names, with or without an extension.
fn is_device_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or_default().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit())
}

fn missing_as_none<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::open(dir.path().join("data")).unwrap();
        (dir, storage)
    }

    #[test]
    fn reads_back_what_was_written_and_replaces_it() {
        let (_dir, s) = store();
        s.write("pages/p1.json", b"one").unwrap();
        s.write("pages/p1.json", b"two").unwrap();
        assert_eq!(s.read("pages/p1.json").unwrap().as_deref(), Some(&b"two"[..]));
        assert!(s.exists("pages/p1.json").unwrap());
    }

    #[test]
    fn missing_files_and_folders_are_not_errors() {
        let (_dir, s) = store();
        assert_eq!(s.read("pages/none.json").unwrap(), None);
        assert!(!s.exists("pages/none.json").unwrap());
        assert!(s.list("pages").unwrap().is_empty());
        s.remove("pages/none.json").unwrap();
    }

    #[test]
    fn lists_only_the_folder_asked_for_without_temporary_files() {
        let (_dir, s) = store();
        s.write("notebooks/b.json", b"{}").unwrap();
        s.write("notebooks/a.json", b"{}").unwrap();
        s.write("pages/p.json", b"{}").unwrap();
        fs::write(s.root().join("notebooks/.tmp-9-9"), b"cut short").unwrap();
        let names: Vec<_> = s.list("notebooks").unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["a.json", "b.json"]);
    }

    #[test]
    fn removes_files_and_whole_folders() {
        let (_dir, s) = store();
        s.write("assets/a.png", b"x").unwrap();
        s.write("assets/b.png", b"x").unwrap();
        s.remove("assets/a.png").unwrap();
        assert_eq!(s.list("assets").unwrap().len(), 1);
        s.remove("assets").unwrap();
        assert!(s.list("assets").unwrap().is_empty());
    }

    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let (_dir, s) = store();
        // A folder in the way makes the final rename fail.
        s.write("pages/p1/inner.json", b"kept").unwrap();
        assert!(s.write("pages/p1", b"x").is_err());
        assert_eq!(s.read("pages/p1/inner.json").unwrap().as_deref(), Some(&b"kept"[..]));
        assert_eq!(fs::read_dir(s.root().join("pages")).unwrap().count(), 1);
    }

    #[test]
    fn refuses_paths_that_could_leave_the_root() {
        let (_dir, s) = store();
        for path in ["", ".", "..", "../x", "a/../../x", "/etc/passwd", "C:/x", "C:x", "a\\..\\x", "a//b", "a/", ".hidden", "file:stream", "x.", "NUL", "con.json", "COM1.txt", "a b"] {
            assert!(s.write(path, b"x").is_err(), "{path:?} was accepted");
            assert!(s.read(path).is_err(), "{path:?} was accepted");
            assert!(s.remove(path).is_err(), "{path:?} was accepted");
        }
    }
}
