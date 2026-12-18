//! The team accounts volume: one directory per account (`<base>/<id>`, mode
//! 0700) holding only that account's credential. The collector, the login
//! gateway and the backup/migration tool all go through these helpers, so the
//! path checks exist once.

use crate::{login_lock, valid_account_id};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Every running worker holds a shared lock on this file for its whole life.
/// The export tool takes it exclusively: that proves no worker is using (or
/// refreshing) a credential, whatever the state of the hub.
pub const WORKERS_LOCK: &str = ".workers.lock";
/// Held exclusively by an import tool from before it pauses collection until it
/// is done. Free although an import left traces = that import was interrupted.
pub const IMPORT_LOCK: &str = ".import.lock";
/// Held exclusively by the one collector that serves this volume.
pub const COLLECTOR_LOCK: &str = ".collector.lock";
/// Present while the logins in this volume have been exported to another
/// machine: no worker may start until the owner resumes collection here.
pub const EXPORTED_MARK: &str = ".exported";
/// Largest credential file that is copied.
pub const MAX_CREDENTIAL: u64 = 1024 * 1024;

/// Credential file the vendor CLI writes for `provider`.
pub fn credential_name(provider: &str) -> Option<&'static str> {
    match provider {
        "claude" => Some(".credentials.json"),
        "codex" => Some("auth.json"),
        _ => None,
    }
}

fn other(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

/// Random hex name part from the OS (no time-based fallback).
pub fn random_hex() -> io::Result<String> {
    let mut b = [0u8; 12];
    File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// `<base>/<id>`, checked to be a real directory (not a symlink) and a direct
/// child of `base`. With `create` a missing one is made (mode 0700).
/// `ErrorKind::NotFound` means it does not exist.
pub fn account_dir(base: &Path, id: &str, create: bool) -> io::Result<PathBuf> {
    if !valid_account_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid account id"));
    }
    let dir = base.join(id);
    let meta = match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && create => {
            match fs::DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => {}
                // The collector and the gateway may both try.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            fs::symlink_metadata(&dir)?
        }
        r => r?,
    };
    if !meta.is_dir() {
        return Err(other("the account directory is not a plain directory"));
    }
    let (cb, cd) = (fs::canonicalize(base)?, fs::canonicalize(&dir)?);
    if cd.parent() != Some(cb.as_path()) || cd.file_name().and_then(|n| n.to_str()) != Some(id) {
        return Err(other("the account directory is not a direct child of the accounts directory"));
    }
    Ok(cd)
}

/// Prefix of a directory on its way out (never a valid account id).
const DELETING: &str = ".deleting-";

/// Remove an account's directory. It is renamed first (to
/// `.deleting-<id>.<random>`), so the credential is gone for everybody at once;
/// symlinks are never followed, and an entry that is not a plain direct child
/// directory is refused. `Ok` means nothing is left, also not of an earlier
/// attempt that failed after the rename.
pub fn remove_account_dir(base: &Path, id: &str) -> io::Result<()> {
    match account_dir(base, id, false) {
        Ok(dir) => fs::rename(dir, base.join(format!("{DELETING}{id}.{}", random_hex()?)))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let prefix = format!("{DELETING}{id}.");
    for e in fs::read_dir(base)? {
        let e = e?;
        // The rest is one random part: ids may contain dots themselves.
        let ours = e.file_name().to_str().and_then(|n| n.strip_prefix(&prefix)).is_some_and(|r| !r.contains('.'));
        if ours && e.file_type()?.is_dir() {
            fs::remove_dir_all(e.path())?;
        }
    }
    File::open(base)?.sync_all()
}

/// Finish removals that were interrupted (crash between rename and delete).
pub fn sweep_deleting(base: &Path) {
    for e in fs::read_dir(base).into_iter().flatten().flatten() {
        let ours = e.file_name().to_str().is_some_and(|n| n.starts_with(DELETING));
        if ours && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

// ---- exchanging account directories (import) --------------------------------

/// Directory of an import in progress: `.import-<id>/{new,old,undone,journal}`.
/// Nobody may use the logins while one exists: see [`pending_imports`].
const IMPORT: &str = ".import-";

/// What an import is about to move, written and flushed before the first move.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Journal {
    /// Accounts whose directory here moves to `old`.
    outgoing: Vec<String>,
    /// Accounts whose directory moves in from `new`.
    incoming: Vec<String>,
}

/// An exchange of account directories that survives a crash at any point. The
/// caller commits its database between [`swap`](Exchange::swap) and
/// [`finish`](Exchange::finish); whoever finds the directory later asks the
/// database whether that commit happened and calls [`recover_import`].
#[derive(Debug)]
pub struct Exchange {
    base: PathBuf,
    dir: PathBuf,
}

fn sync_dir(d: &Path) -> io::Result<()> {
    File::open(d)?.sync_all()
}

impl Exchange {
    pub fn create(base: &Path, id: &str) -> io::Result<Exchange> {
        let dir = base.join(format!("{IMPORT}{id}"));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        for d in ["new", "old", "undone"] {
            fs::DirBuilder::new().mode(0o700).create(dir.join(d))?;
        }
        Ok(Exchange { base: base.into(), dir })
    }

    /// Where the new account directories are prepared.
    pub fn new_dir(&self) -> PathBuf {
        self.dir.join("new")
    }

    /// Move `outgoing` out and `incoming` (prepared in [`new_dir`](Self::new_dir))
    /// in. Everything is on disk when this returns. `step` is called after
    /// every single change (for tests).
    pub fn swap(&self, outgoing: Vec<String>, incoming: Vec<String>, step: &mut dyn FnMut(&str)) -> io::Result<()> {
        if !outgoing.iter().chain(&incoming).all(|id| valid_account_id(id)) {
            return Err(other("invalid account id"));
        }
        let j = Journal { outgoing, incoming };
        sync_dir(&self.new_dir())?;
        install_file(&self.dir, "journal", &serde_json::to_vec(&j).map_err(io::Error::other)?, None)?;
        sync_dir(&self.base)?;
        step("journal");
        for id in &j.outgoing {
            fs::rename(self.base.join(id), self.dir.join("old").join(id))?;
            step("moved out");
        }
        for id in &j.incoming {
            fs::rename(self.new_dir().join(id), self.base.join(id))?;
            step("moved in");
        }
        for d in [self.dir.join("old"), self.new_dir(), self.base.clone()] {
            sync_dir(&d)?;
        }
        Ok(())
    }

    /// Put everything back as it was. Can be repeated after a crash or error.
    pub fn undo(self, step: &mut dyn FnMut(&str)) -> io::Result<()> {
        let j: Journal = match read_regular(&self.dir.join("journal"), 1 << 20) {
            Ok((b, _)) => serde_json::from_slice(&b).map_err(|_| other("the import journal is damaged"))?,
            // Not even the journal was written: nothing was moved.
            Err(e) if e.kind() == io::ErrorKind::NotFound => Journal::default(),
            Err(e) => return Err(e),
        };
        if !j.outgoing.iter().chain(&j.incoming).all(|id| valid_account_id(id)) {
            return Err(other("the import journal is damaged"));
        }
        let there = |p: &Path| fs::symlink_metadata(p).is_ok();
        let aside = |id: &String| -> io::Result<()> {
            fs::rename(self.base.join(id), self.dir.join("undone").join(format!("{id}.{}", random_hex()?)))
        };
        for id in &j.outgoing {
            let old = self.dir.join("old").join(id);
            if there(&old) {
                // What is there now came from the import (or is an empty
                // directory made since).
                if there(&self.base.join(id)) {
                    aside(id)?;
                    step("new one set aside");
                }
                fs::rename(old, self.base.join(id))?;
                step("old one restored");
            }
        }
        for id in j.incoming.iter().filter(|id| !j.outgoing.contains(id)) {
            if !there(&self.new_dir().join(id)) && there(&self.base.join(id)) {
                aside(id)?;
                step("new one removed");
            }
        }
        sync_dir(&self.dir.join("old"))?;
        sync_dir(&self.base)?;
        self.finish(step)
    }

    /// The exchange is decided (committed, or undone): remove the rest. The
    /// directory disappears from [`pending_imports`] in one step.
    pub fn finish(self, step: &mut dyn FnMut(&str)) -> io::Result<()> {
        let gone = self.base.join(format!("{DELETING}import.{}", random_hex()?));
        fs::rename(&self.dir, &gone)?;
        sync_dir(&self.base)?;
        step("finished");
        // A failure here leaves only rubbish that the next start sweeps.
        let _ = fs::remove_dir_all(&gone);
        Ok(())
    }
}

/// Ids of imports that have not been finished or undone. While there is one
/// (and the workers' lock is free) it was interrupted, and the account
/// directories may be half exchanged.
pub fn pending_imports(base: &Path) -> io::Result<Vec<String>> {
    let mut v = Vec::new();
    for e in fs::read_dir(base)? {
        let e = e?;
        if let Some(id) = e.file_name().to_str().and_then(|n| n.strip_prefix(IMPORT)) {
            if e.file_type()?.is_dir() {
                v.push(id.to_string());
            }
        }
    }
    v.sort();
    Ok(v)
}

/// Complete (`committed`) or undo an interrupted import. The caller holds the
/// workers' lock exclusively and learned `committed` after taking it.
pub fn recover_import(base: &Path, id: &str, committed: bool) -> io::Result<()> {
    let x = Exchange { base: base.into(), dir: base.join(format!("{IMPORT}{id}")) };
    if committed {
        x.finish(&mut |_| {})
    } else {
        x.undo(&mut |_| {})
    }
}

/// Read a regular file (never through a symlink) of 1..=`max` bytes.
pub fn read_regular(path: &Path, max: u64) -> io::Result<(Vec<u8>, SystemTime)> {
    // O_NONBLOCK: opening a planted FIFO must not hang.
    let f = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a regular file of the expected size"));
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    f.take(max + 1).read_to_end(&mut data)?;
    if data.is_empty() || data.len() as u64 > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the file changed while it was read"));
    }
    Ok((data, meta.modified()?))
}

/// Put `data` at `<dir>/<name>` without following any path there: temp file
/// (O_EXCL, O_NOFOLLOW, 0600), fsync, rename over the final name, fsync of the
/// directory. A symlink planted at the final name is replaced, not followed.
pub fn install_file(dir: &Path, name: &str, data: &[u8], modified: Option<SystemTime>) -> io::Result<()> {
    let tmp = dir.join(format!(".{name}.aiscouter-{}.tmp", random_hex()?));
    let res = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&tmp)?;
        f.write_all(data)?;
        if let Some(m) = modified {
            f.set_modified(m)?;
        }
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, dir.join(name))?;
        File::open(dir)?.sync_all()
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// Ids of accounts in `base` with a login in progress.
pub fn active_logins(base: &Path) -> Vec<String> {
    let now = login_lock::now_unix();
    let mut v: Vec<String> = fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|id| account_dir(base, id, false).is_ok_and(|d| login_lock::active(&d, now)))
        .collect();
    v.sort();
    v
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Shared,
    Exclusive,
}

/// An advisory `flock` held until dropped (or until the process ends, however
/// it ends). Works between containers that mount the same volume on one host.
#[derive(Debug)]
pub struct FileLock {
    _file: File,
}

impl FileLock {
    /// Try once. `Ok(None)` = somebody else holds it.
    pub fn try_take(path: &Path, mode: Mode) -> io::Result<Option<FileLock>> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        let op = if mode == Mode::Shared { libc::LOCK_SH } else { libc::LOCK_EX };
        // SAFETY: plain flock on a descriptor we own.
        if unsafe { libc::flock(file.as_raw_fd(), op | libc::LOCK_NB) } == 0 {
            return Ok(Some(FileLock { _file: file }));
        }
        let e = io::Error::last_os_error();
        if e.kind() == io::ErrorKind::WouldBlock {
            Ok(None)
        } else {
            Err(e)
        }
    }

    /// Keep trying for `wait`.
    pub fn take(path: &Path, mode: Mode, wait: Duration) -> io::Result<Option<FileLock>> {
        let end = Instant::now() + wait;
        loop {
            if let Some(l) = Self::try_take(path, mode)? {
                return Ok(Some(l));
            }
            if Instant::now() >= end {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sw-core-vol-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn account_dir_is_created_private_and_checked() {
        let d = tmpdir("dir");
        assert_eq!(account_dir(&d, "claude-01", false).unwrap_err().kind(), io::ErrorKind::NotFound);
        let p = account_dir(&d, "claude-01", true).unwrap();
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(account_dir(&d, "claude-01", true).is_ok(), "existing is fine");
        for bad in ["", ".", "..", "../x", "a/b", ".hidden", "/etc"] {
            assert_eq!(account_dir(&d, bad, true).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        }
        symlink("/etc", d.join("linked")).unwrap();
        assert!(account_dir(&d, "linked", true).is_err());
        symlink(d.join("nowhere"), d.join("dangling")).unwrap();
        assert!(account_dir(&d, "dangling", true).is_err());
        fs::write(d.join("file"), "x").unwrap();
        assert!(account_dir(&d, "file", true).is_err());
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn removal_stays_inside_and_never_follows_links() {
        let d = tmpdir("rm");
        let outside = d.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep"), "x").unwrap();
        let base = d.join("accounts");
        fs::create_dir_all(&base).unwrap();
        let a = account_dir(&base, "a", true).unwrap();
        fs::write(a.join("auth.json"), "{}").unwrap();
        symlink(&outside, a.join("link")).unwrap();
        account_dir(&base, "b", true).unwrap();
        remove_account_dir(&base, "a").unwrap();
        assert!(!base.join("a").exists());
        assert!(base.join("b").exists(), "other accounts are untouched");
        assert!(outside.join("keep").exists(), "link target survives");
        remove_account_dir(&base, "a").unwrap(); // already gone: fine
        // The account directory itself is a symlink: refused, target intact.
        symlink(&outside, base.join("evil")).unwrap();
        assert!(remove_account_dir(&base, "evil").is_err());
        assert!(outside.join("keep").exists());
        for bad in ["..", ".", "", "../outside", "b/../../outside"] {
            assert!(remove_account_dir(&base, bad).is_err(), "{bad:?}");
        }
        assert!(outside.join("keep").exists() && base.join("b").exists());
        // A removal that failed after the rename is not done: it is repeated.
        let c = account_dir(&base, "c.d", true).unwrap();
        fs::create_dir(c.join("sub")).unwrap();
        fs::write(c.join("sub/auth.json"), "{}").unwrap();
        fs::set_permissions(c.join("sub"), fs::Permissions::from_mode(0o500)).unwrap();
        let other = base.join(".deleting-c.0123");
        fs::create_dir(&other).unwrap();
        assert!(remove_account_dir(&base, "c.d").is_err());
        assert!(!base.join("c.d").exists());
        assert!(remove_account_dir(&base, "c.d").is_err(), "still there under its other name");
        let left = fs::read_dir(&base).unwrap().flatten().find(|e| e.file_name().to_str().unwrap().starts_with(".deleting-c.d.")).unwrap().path();
        fs::set_permissions(left.join("sub"), fs::Permissions::from_mode(0o700)).unwrap();
        remove_account_dir(&base, "c.d").unwrap();
        assert!(!left.exists());
        assert!(other.exists(), "the leftovers of account c are not c.d's");
        remove_account_dir(&base, "c").unwrap();
        assert!(!other.exists());
        // An interrupted removal is finished; nothing else is.
        fs::create_dir_all(base.join(".deleting-abc/sub")).unwrap();
        symlink(&outside, base.join(".deleting-link")).unwrap();
        sweep_deleting(&base);
        assert!(!base.join(".deleting-abc").exists());
        assert!(outside.join("keep").exists());
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn files_are_installed_atomically_with_mode_and_time() {
        let d = tmpdir("inst");
        let victim = d.join("victim");
        fs::write(&victim, "original").unwrap();
        let a = account_dir(&d, "a", true).unwrap();
        symlink(&victim, a.join("auth.json")).unwrap();
        assert!(read_regular(&a.join("auth.json"), 100).is_err(), "never read through a symlink");
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        install_file(&a, "auth.json", b"{}", Some(t)).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "original", "planted link replaced, not followed");
        assert_eq!(fs::symlink_metadata(a.join("auth.json")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(read_regular(&a.join("auth.json"), 100).unwrap(), (b"{}".to_vec(), t));
        assert!(read_regular(&a.join("auth.json"), 1).is_err(), "too large");
        assert_eq!(fs::read_dir(&a).unwrap().count(), 1, "no temp file left");
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn shared_and_exclusive_locks() {
        let d = tmpdir("lock");
        let p = d.join(WORKERS_LOCK);
        let a = FileLock::try_take(&p, Mode::Shared).unwrap().unwrap();
        let b = FileLock::try_take(&p, Mode::Shared).unwrap().unwrap();
        assert!(FileLock::try_take(&p, Mode::Exclusive).unwrap().is_none(), "workers are running");
        drop(a);
        assert!(FileLock::take(&p, Mode::Exclusive, Duration::from_millis(10)).unwrap().is_none());
        drop(b);
        let x = FileLock::try_take(&p, Mode::Exclusive).unwrap().unwrap();
        assert!(FileLock::try_take(&p, Mode::Shared).unwrap().is_none(), "no worker can start");
        drop(x);
        assert!(FileLock::try_take(&p, Mode::Shared).unwrap().is_some());
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn an_exchange_can_be_undone_or_finished_from_every_point() {
        let content = |base: &Path| -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(base)
                .unwrap()
                .flatten()
                .filter(|e| valid_account_id(e.file_name().to_str().unwrap()))
                .map(|e| format!("{}={}", e.file_name().to_str().unwrap(), fs::read_to_string(e.path().join("f")).unwrap_or_default()))
                .collect();
            v.sort();
            v
        };
        // a is replaced, b goes, c comes, d is not touched.
        for stop in 0..6 {
            for committed in [false, true] {
                let d = tmpdir(&format!("xch{stop}{committed}"));
                for id in ["a", "b", "d"] {
                    fs::write(account_dir(&d, id, true).unwrap().join("f"), "old").unwrap();
                }
                let before = content(&d);
                let x = Exchange::create(&d, "t1").unwrap();
                for id in ["a", "c"] {
                    fs::write(account_dir(&x.new_dir(), id, true).unwrap().join("f"), "new").unwrap();
                }
                // "Crash": unwind out of the exchange after `stop` steps. Nothing in it cleans up by itself.
                let mut n = 0;
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    x.swap(vec!["a".into(), "b".into()], vec!["a".into(), "c".into()], &mut |_| {
                        if n == stop {
                            std::panic::resume_unwind(Box::new(()));
                        }
                        n += 1;
                    })
                }));
                assert_eq!(r.is_ok(), stop == 5);
                assert_eq!(pending_imports(&d).unwrap(), ["t1"]);
                if committed && stop < 5 {
                    continue; // the commit comes only after a complete swap
                }
                // A worker that had no idea made an empty directory.
                if stop == 2 {
                    account_dir(&d, "a", true).unwrap();
                }
                recover_import(&d, "t1", committed).unwrap();
                assert_eq!(content(&d), if committed { vec!["a=new", "c=new", "d=old"] } else { before.iter().map(String::as_str).collect() }, "stopped at {stop}");
                assert!(pending_imports(&d).unwrap().is_empty());
                assert_eq!(fs::read_dir(&d).unwrap().count(), 3, "nothing left over");
                fs::remove_dir_all(&d).ok();
            }
        }
    }

    #[test]
    fn an_undo_that_is_interrupted_can_be_repeated() {
        for stop in 0..5 {
            let d = tmpdir(&format!("undo{stop}"));
            for id in ["a", "b"] {
                fs::write(account_dir(&d, id, true).unwrap().join("f"), "old").unwrap();
            }
            let x = Exchange::create(&d, "t").unwrap();
            for id in ["a", "c"] {
                fs::write(account_dir(&x.new_dir(), id, true).unwrap().join("f"), "new").unwrap();
            }
            x.swap(vec!["a".into(), "b".into()], vec!["a".into(), "c".into()], &mut |_| {}).unwrap();
            let mut n = 0;
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                x.undo(&mut |_| {
                    if n == stop {
                        std::panic::resume_unwind(Box::new(()));
                    }
                    n += 1;
                })
            }));
            for id in pending_imports(&d).unwrap() {
                recover_import(&d, &id, false).unwrap();
            }
            for (id, want) in [("a", Some("old")), ("b", Some("old")), ("c", None)] {
                assert_eq!(fs::read_to_string(d.join(id).join("f")).ok().as_deref(), want, "{id} after stopping at {stop}");
            }
            fs::remove_dir_all(&d).ok();
        }
    }

    #[test]
    fn active_logins_are_listed() {
        let d = tmpdir("logins");
        for id in ["a", "b"] {
            account_dir(&d, id, true).unwrap();
        }
        fs::write(d.join("a").join(login_lock::FILE), login_lock::contents(login_lock::now_unix(), "gateway")).unwrap();
        fs::write(d.join("b").join(login_lock::FILE), login_lock::contents(1000, "gateway")).unwrap();
        assert_eq!(active_logins(&d), vec!["a"]);
        fs::remove_dir_all(&d).ok();
    }
}
