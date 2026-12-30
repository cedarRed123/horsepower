//! Small helpers for reading and writing kernel sysfs files.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub fn read(path: impl AsRef<Path>) -> Result<String, String> {
    fs::read_to_string(path.as_ref())
        .map(|text| text.trim().to_owned())
        .map_err(|err| format!("{}: {err}", path.as_ref().display()))
}

pub fn read_ok(path: impl AsRef<Path>) -> Option<String> {
    read(path).ok().filter(|text| !text.is_empty())
}

pub fn write(path: impl AsRef<Path>, value: &str) -> Result<(), String> {
    match fs::write(path.as_ref(), value) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
            super::elevate::write(path.as_ref(), value)
        }
        Err(err) => Err(format!("{}: {err}", path.as_ref().display())),
    }
}

pub fn exists(path: impl AsRef<Path>) -> bool {
    path.as_ref().exists()
}

pub fn list_dirs(path: impl AsRef<Path>) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs
}

pub fn permission_denied(error: &str) -> bool {
    error.contains("Permission denied")
}
