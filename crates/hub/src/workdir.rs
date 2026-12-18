//! `<data dir>/.work`: the only place for temporary files. The containers have
//! a read-only root and no other writable directory, and SQLite needs room for
//! a copy of the whole database when it rebuilds one (`VACUUM`).

use aiscouter_core::volume::{FileLock, Mode};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const LOCK: &str = ".lock";
/// Name prefix of the directories of this project's own work files.
pub const TEMP: &str = "tmp-";

const SETTLED: std::time::Duration = std::time::Duration::from_secs(2);

/// The work directory (mode 0700), created if missing.
pub fn path(data: &Path) -> io::Result<PathBuf> {
    let dir = data.join(".work");
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    if !std::fs::symlink_metadata(&dir)?.is_dir() {
        return Err(io::Error::other("the work directory is not a plain directory"));
    }
    std::fs::set_permissions(&dir, PermissionsExt::from_mode(0o700))?;
    Ok(dir)
}

/// To be called first in `main`: makes SQLite put its temporary files into the
/// work directory (it reads the variable once, when the first database is
/// opened; it creates them with mode 0600), and removes what a crashed process
/// left there: own work files that nobody holds a lock on, and everything else
/// when no other process uses the directory.
pub fn claim(data: &Path) -> io::Result<()> {
    std::fs::create_dir_all(data)?;
    let dir = path(data)?.canonicalize()?;
    let lock = dir.join(LOCK);
    if let Some(_alone) = FileLock::try_take(&lock, Mode::Exclusive)? {
        for e in std::fs::read_dir(&dir)?.flatten().filter(|e| e.file_name() != LOCK) {
            // SQLite's are files, ours are directories.
            let _ = std::fs::remove_file(e.path()).or_else(|_| std::fs::remove_dir_all(e.path()));
        }
        // Where an earlier version kept them.
        for e in std::fs::read_dir(data)?.flatten() {
            if e.file_name().to_str().is_some_and(|n| n.starts_with(".aiscouter-tmp-")) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    for e in std::fs::read_dir(&dir)?.flatten() {
        let ours = e.file_name().to_str().is_some_and(|n| n.starts_with(TEMP));
        // Not one that was created this very moment and is about to be locked.
        let settled = e.metadata().and_then(|m| m.modified()).is_ok_and(|m| m.elapsed().is_ok_and(|a| a > SETTLED));
        if ours && settled && FileLock::try_take(&e.path().join(LOCK), Mode::Exclusive).is_ok_and(|l| l.is_some()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    // Held until the process ends.
    std::mem::forget(FileLock::take(&lock, Mode::Shared, std::time::Duration::from_secs(5))?);
    std::env::set_var("SQLITE_TMPDIR", &dir);
    Ok(())
}
