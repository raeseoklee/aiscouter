//! Moving an installation: export, import and the one-time migration from one
//! volume per account to the team accounts volume. These functions work on
//! the database and the accounts directory directly, so they need neither a
//! running hub nor the Docker socket. Nothing here prints a credential.

use crate::bundle::{self, AccountEntry, Credential, Manifest};
use crate::workdir;
use crate::{db, ranges, registry, settings};
use crate::{fmt_ts, now_ts};
use aiscouter_core::volume::{self, Exchange, FileLock, Mode, EXPORTED_MARK, IMPORT_LOCK, MAX_CREDENTIAL, WORKERS_LOCK};
use aiscouter_core::{login_lock, valid_account_id};
use rusqlite::Connection;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

pub type Res<T> = Result<T, String>;

/// Logins in one bundle together (they are held in memory while importing).
const MAX_ALL_CREDENTIALS: u64 = 64 * 1024 * 1024;

fn ctx<E: std::fmt::Display>(what: &str) -> impl Fn(E) -> String + '_ {
    move |e| format!("{what}: {e}")
}

fn unix(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// A file (mode 0600) in a directory of its own below the work directory, both
/// removed when dropped. The lock file next to it tells other processes that
/// it is in use; after a crash that lock is free, and the next program to start
/// removes the directory ([`workdir::claim`]). (The file itself is not locked:
/// SQLite locks it, and on some systems the two kinds of locks collide.)
struct Temp {
    file: PathBuf,
    dir: PathBuf,
    _lock: FileLock,
}

impl Temp {
    fn new(data: &Path) -> Res<(Temp, File)> {
        use std::os::unix::fs::OpenOptionsExt;
        let fail = ctx("cannot create a work file");
        let dir = workdir::path(data).map_err(&fail)?;
        let dir = dir.join(format!("{}{}", workdir::TEMP, volume::random_hex().map_err(&fail)?));
        std::fs::create_dir(&dir).map_err(&fail)?;
        let lock = FileLock::try_take(&dir.join(workdir::LOCK), Mode::Exclusive).map_err(&fail)?.ok_or("cannot lock a work file")?;
        let t = Temp { file: dir.join("file"), dir, _lock: lock };
        let f = File::options().read(true).write(true).create_new(true).mode(0o600).open(&t.file).map_err(&fail)?;
        Ok((t, f))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A consistent copy of the database (SQLite's online backup), prepared for
/// another installation: not paused, and deletions in progress count as done
/// (their logins are not part of any export). Sessions, open invites and what
/// else belongs to this place and moment stay behind, and without `secrets` so
/// do password hashes, webhook addresses and the mail password.
fn snapshot(conn: &Connection, dir: &Path, secrets: bool) -> Res<Temp> {
    let (tmp, _) = Temp::new(dir)?;
    (|| -> rusqlite::Result<()> {
        let mut copy = Connection::open(&tmp.file)?;
        rusqlite::backup::Backup::new(conn, &mut copy)?.step(-1)?;
        copy.pragma_update(None, "journal_mode", "DELETE")?;
        registry::forget_local_state(&copy)?;
        copy.execute("UPDATE managed SET purged_at = deleted_at, delete_ready = 1 WHERE deleted_at IS NOT NULL AND purged_at IS NULL", [])?;
        for t in db::LOCAL_TABLES {
            copy.execute(&format!("DELETE FROM {t}"), [])?;
        }
        if !secrets {
            copy.execute_batch("UPDATE people SET password = NULL; UPDATE channels SET url = '';")?;
            settings::set_raw(&copy, settings::SMTP_PASSWORD, None)?;
        }
        // Rows deleted earlier must not linger in free pages.
        copy.execute_batch("VACUUM")?;
        Ok(())
    })()
    .map_err(ctx("cannot copy the database"))?;
    Ok(tmp)
}

type Secrets = HashMap<String, (Zeroizing<Vec<u8>>, SystemTime)>;

/// Write one bundle to `out`. `secrets` is `None` for an export without logins.
fn write_bundle<W: Write>(conn: &Connection, dir: &Path, secrets: Option<&Secrets>, settings: BTreeMap<String, String>, passphrase: Option<&str>, out: W) -> Res<(W, Manifest)> {
    let fail = ctx("cannot write the backup");
    let copy = snapshot(conn, dir, secrets.is_some())?;
    let rows = registry::all(conn).map_err(ctx("cannot read the accounts"))?;
    let mut file = File::open(&copy.file).map_err(&fail)?;
    let accounts: Vec<AccountEntry> = rows
        .into_iter()
        .filter(|m| m.deleted_at.is_none())
        .map(|m| AccountEntry {
            credential: secrets.and_then(|s| s.get(&m.account_id)).map(|(d, t)| Credential {
                blob: bundle::Blob { len: d.len() as u64, sha256: bundle::hex_sha256(d) },
                modified: unix(*t),
            }),
            account_id: m.account_id,
            provider: m.provider,
            label: m.label,
            enabled: m.enabled,
        })
        .collect();
    let manifest = Manifest {
        format: bundle::FORMAT,
        app_version: env!("CARGO_PKG_VERSION").into(),
        created_at: fmt_ts(now_ts()),
        credentials: secrets.is_some(),
        settings,
        accounts,
        database: bundle::measure(&mut file).map_err(&fail)?,
    };
    let mut w = bundle::Writer::new(out, passphrase).map_err(&fail)?;
    bundle::write_manifest(&mut w, &manifest).map_err(&fail)?;
    file.rewind().map_err(&fail)?;
    io::copy(&mut file, &mut w).map_err(&fail)?;
    for a in manifest.accounts.iter().filter(|a| a.credential.is_some()) {
        if let Some((d, _)) = secrets.and_then(|s| s.get(&a.account_id)) {
            w.write_all(d).map_err(&fail)?;
        }
    }
    Ok((w.finish().map_err(&fail)?, manifest))
}

/// History and account list without logins, as an already unlinked file
/// positioned at its start (the page's download).
pub fn history_file(conn: &Connection, dir: &Path, settings: BTreeMap<String, String>) -> Res<File> {
    let (_tmp, f) = Temp::new(dir)?;
    let (mut f, _) = write_bundle(conn, dir, None, settings, None, f)?;
    f.rewind().map_err(ctx("cannot read the work file"))?;
    Ok(f)
}

/// Export without logins. Nothing is paused.
pub fn export_history<W: Write>(conn: &Connection, dir: &Path, settings: BTreeMap<String, String>, out: W) -> Res<(W, Manifest)> {
    write_bundle(conn, dir, None, settings, None, out)
}

/// How long to wait for the workers to stop.
#[derive(Clone, Copy)]
pub struct Waits {
    pub workers: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        // A worker in the middle of a token refresh finishes it first (25 s).
        Waits { workers: Duration::from_secs(60) }
    }
}

fn refuse_active_logins(accounts: &Path) -> Res<()> {
    let busy = volume::active_logins(accounts);
    if busy.is_empty() {
        Ok(())
    } else {
        Err(format!("a login is in progress for {}; finish or cancel it, then try again", busy.join(", ")))
    }
}

/// Where an installation lives on disk.
pub struct Place<'a> {
    pub data: &'a Path,
    pub accounts: &'a Path,
    pub waits: Waits,
}

fn lock_workers(p: &Place) -> Res<FileLock> {
    FileLock::take(&p.accounts.join(WORKERS_LOCK), Mode::Exclusive, p.waits.workers)
        .map_err(ctx("cannot lock the accounts directory"))?
        .ok_or_else(|| {
            "the collector is still using the logins. It learns about a pause from the hub: start the hub, \
             or stop the worker (docker compose stop worker), then try again"
                .into()
        })
}

/// Finish or undo what a crashed import left behind, depending on whether its
/// database change was committed. Every command starts with this.
pub fn recover(conn: &Connection, p: &Place, say: &mut dyn FnMut(&str)) -> Res<()> {
    let list = || volume::pending_imports(p.accounts).map_err(ctx("cannot read the accounts directory"));
    let pause = || registry::import_pause(conn).map_err(ctx("database"));
    if list()?.is_empty() && pause()?.is_none() {
        return Ok(());
    }
    let _import = lock_import(p)?;
    let _lock = FileLock::take(&p.accounts.join(WORKERS_LOCK), Mode::Exclusive, p.waits.workers.min(Duration::from_secs(10)))
        .map_err(ctx("cannot lock the accounts directory"))?
        .ok_or("another import is running")?;
    // Again under the lock: the worker may have done it meanwhile.
    for id in list()? {
        let committed = registry::import_id(conn).map_err(ctx("database"))?.as_deref() == Some(id.as_str());
        volume::recover_import(p.accounts, &id, committed).map_err(ctx("cannot repair an interrupted import"))?;
        if !committed {
            end_import_pause(conn, p, &id);
        }
        say(if committed { "An earlier import had been interrupted; it is complete now." } else { "An earlier import had been interrupted; everything is as it was before it." });
    }
    // Interrupted between the pause and the first file.
    if let Some(id) = pause()? {
        end_import_pause(conn, p, &id);
    }
    Ok(())
}

fn lock_import(p: &Place) -> Res<FileLock> {
    FileLock::take(&p.accounts.join(IMPORT_LOCK), Mode::Exclusive, Duration::from_secs(3))
        .map_err(ctx("cannot lock the accounts directory"))?
        .ok_or_else(|| "another import is running".into())
}

fn end_import_pause(conn: &Connection, p: &Place, id: &str) {
    let _ = registry::import_undone(conn, id);
    if registry::exported_at(conn).is_ok_and(|e| e.is_none()) {
        let _ = std::fs::remove_file(p.accounts.join(EXPORTED_MARK));
    }
}

/// Pause collection and wait until no worker runs; undone by [`unpause`].
struct Paused {
    lock: FileLock,
    set_by_us: bool,
}

fn pause(conn: &Connection, p: &Place, import: Option<&str>) -> Res<Paused> {
    let dbe = ctx("database");
    let set_by_us = registry::exported_at(conn).map_err(&dbe)?.is_none();
    if set_by_us {
        match import {
            Some(id) => registry::pause_for_import(conn, id, now_ts()),
            None => registry::set_exported(conn, Some(now_ts())),
        }
        .map_err(&dbe)?;
    }
    let locked = lock_workers(p).and_then(|lock| {
        // Also honoured by a collector that starts while the hub is down.
        std::fs::write(p.accounts.join(EXPORTED_MARK), fmt_ts(now_ts())).map_err(ctx("cannot write to the accounts directory"))?;
        Ok(lock)
    });
    match locked {
        Ok(lock) => Ok(Paused { lock, set_by_us }),
        Err(e) => {
            if set_by_us {
                unpause(conn, p);
            }
            Err(e)
        }
    }
}

fn unpause(conn: &Connection, p: &Place) {
    let _ = std::fs::remove_file(p.accounts.join(EXPORTED_MARK));
    let _ = registry::set_exported(conn, None);
}

fn read_secrets(conn: &Connection, accounts: &Path, say: &mut dyn FnMut(&str)) -> Res<Secrets> {
    let mut secrets = Secrets::new();
    for m in registry::all(conn).map_err(ctx("database"))?.iter().filter(|m| m.deleted_at.is_none()) {
        let Some(name) = volume::credential_name(&m.provider) else { continue };
        let read = volume::account_dir(accounts, &m.account_id, false).and_then(|d| volume::read_regular(&d.join(name), MAX_CREDENTIAL));
        match read {
            Ok((d, t)) => {
                secrets.insert(m.account_id.clone(), (Zeroizing::new(d), t));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => say(&format!("  {}: no saved login", m.account_id)),
            Err(e) => return Err(format!("cannot read the saved login of {}: {e}", m.account_id)),
        }
    }
    Ok(secrets)
}

/// Full export. One login must have one owner, so collection is paused first
/// (and stays paused), and no credential is read before every worker stopped.
/// If the export fails, a pause it introduced is taken back.
pub fn export_full<W: Write>(
    conn: &Connection,
    p: &Place,
    settings: BTreeMap<String, String>,
    passphrase: &str,
    out: W,
    say: &mut dyn FnMut(&str),
) -> Res<(W, Manifest)> {
    refuse_active_logins(p.accounts)?;
    say("Pausing collection on this machine and waiting for its workers to stop ...");
    let paused = pause(conn, p, None)?;
    let done = refuse_active_logins(p.accounts)
        .and_then(|()| read_secrets(conn, p.accounts, say))
        .and_then(|secrets| write_bundle(conn, p.data, Some(&secrets), settings, Some(passphrase), out));
    if done.is_err() && paused.set_by_us {
        unpause(conn, p);
    }
    drop(paused.lock);
    done
}

// ---- import ----------------------------------------------------------------

/// A bundle that was read and checked completely; nothing is changed yet.
pub struct Staged {
    pub manifest: Manifest,
    db: Temp,
    secrets: Secrets,
}

/// Read and verify a whole bundle: authentication or checksum, hashes, the
/// database's integrity and structure, and that all parts fit together.
pub fn stage(data: &Path, reader: bundle::Reader<impl Read>) -> Res<Staged> {
    let mut reader = reader;
    let text = |e: io::Error| e.to_string();
    let manifest = reader.manifest().map_err(text)?;
    if manifest.credentials && !reader.encrypted() {
        // No version of aiscouter writes such a file.
        return Err("the backup contains logins but is not encrypted; it is refused".into());
    }
    let (tmp, mut f) = Temp::new(data)?;
    reader.blob(&manifest.database, &mut f).map_err(text)?;
    f.sync_all().map_err(text)?;
    drop(f);
    let mut secrets = Secrets::new();
    let mut total = 0;
    let mut seen = HashSet::new();
    for a in &manifest.accounts {
        if !valid_account_id(&a.account_id) || !registry::PROVIDERS.contains(&a.provider.as_str()) || !seen.insert(&a.account_id) {
            return Err("the backup contains an invalid account entry".into());
        }
        let Some(c) = &a.credential else { continue };
        total += c.blob.len;
        if !manifest.credentials || volume::credential_name(&a.provider).is_none() || c.blob.len == 0 || c.blob.len > MAX_CREDENTIAL || total > MAX_ALL_CREDENTIALS {
            return Err("the backup contains an invalid login entry".into());
        }
        let mut d = Zeroizing::new(Vec::with_capacity(c.blob.len as usize));
        reader.blob(&c.blob, &mut *d).map_err(text)?;
        secrets.insert(a.account_id.clone(), (d, UNIX_EPOCH + Duration::from_secs(c.modified.max(0) as u64)));
    }
    reader.end().map_err(text)?;
    check_database(&tmp.file, &manifest)?;
    Ok(Staged { manifest, db: tmp, secrets })
}

fn check_database(path: &Path, manifest: &Manifest) -> Res<()> {
    let unusable = |e: rusqlite::Error| format!("the history database in the backup is not usable: {e}");
    let conn = Connection::open(path).map_err(unusable)?;
    conn.pragma_update(None, "trusted_schema", "OFF").map_err(unusable)?;
    let ok: String = conn.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0)).map_err(unusable)?;
    let odd: i64 = conn
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type IN ('view', 'trigger') OR sql LIKE 'CREATE VIRTUAL%'", [], |r| r.get(0))
        .map_err(unusable)?;
    if ok != "ok" || odd > 0 {
        return Err("the history database in the backup is damaged".into());
    }
    // A backup from an older version gets the current tables and columns.
    db::init(&conn).map_err(unusable)?;
    let mut listed: Vec<(&str, &str)> = manifest.accounts.iter().map(|a| (a.account_id.as_str(), a.provider.as_str())).collect();
    listed.sort_unstable();
    let rows = registry::all(&conn).map_err(unusable)?;
    if rows.iter().any(|m| !valid_account_id(&m.account_id) || !registry::PROVIDERS.contains(&m.provider.as_str())) {
        return Err("the history database in the backup contains invalid accounts".into());
    }
    let mut stored: Vec<(&str, &str)> = rows.iter().filter(|m| m.deleted_at.is_none()).map(|m| (m.account_id.as_str(), m.provider.as_str())).collect();
    stored.sort_unstable();
    if listed != stored {
        return Err("the account list and the database in the backup do not match".into());
    }
    Ok(())
}

/// No accounts (deleted ones included), no history and no people.
pub fn is_empty(conn: &Connection) -> Res<bool> {
    conn.query_row("SELECT NOT EXISTS(SELECT 1 FROM people) AND NOT EXISTS(SELECT 1 FROM managed) AND NOT EXISTS(SELECT 1 FROM accounts) AND NOT EXISTS(SELECT 1 FROM samples)", [], |r| r.get(0))
        .map_err(ctx("database"))
}

/// Put a staged backup in place. Without `replace` only into an empty
/// installation. With it, accounts that are not in the backup lose their saved
/// login here, and so do accounts for which the backup brings its own.
/// All or nothing; afterwards collection is not paused.
pub fn import(conn: &mut Connection, p: &Place, staged: &Staged, replace: bool) -> Res<()> {
    import_steps(conn, p, staged, replace, &mut |_| {})
}

/// Secrets of this installation's database. A backup without logins does not
/// bring any, so what belongs to the same person or channel is kept.
struct Kept {
    people: Vec<(String, String, String)>,
    channels: Vec<(String, String)>,
    smtp: Option<(Option<settings::Smtp>, String)>,
}

impl Kept {
    fn read(conn: &Connection) -> rusqlite::Result<Kept> {
        let smtp = settings::raw(conn, settings::SMTP_PASSWORD)?;
        Ok(Kept {
            people: conn
                // Whoever is suspended here does not come back through a backup
                // from before that.
                .prepare("SELECT id, email, password FROM people WHERE password IS NOT NULL AND state = 'active'")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?,
            channels: conn.prepare("SELECT id, url FROM channels WHERE url <> ''")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?,
            smtp: match smtp {
                Some(p) => Some((settings::load(conn)?.smtp, p)),
                None => None,
            },
        })
    }

    fn put_back(&self, conn: &Connection) -> rusqlite::Result<()> {
        for (id, email, pw) in &self.people {
            conn.execute("UPDATE people SET password = ?3 WHERE id = ?1 AND email = ?2 AND password IS NULL", [id, email, pw])?;
        }
        for (id, url) in &self.channels {
            conn.execute("UPDATE channels SET url = ?2 WHERE id = ?1 AND url = ''", [id, url])?;
        }
        if let Some((smtp, pw)) = &self.smtp {
            // Only for the same mail server.
            if smtp.is_some() && settings::load(conn)?.smtp == *smtp && settings::raw(conn, settings::SMTP_PASSWORD)?.is_none() {
                settings::set_raw(conn, settings::SMTP_PASSWORD, Some(pw))?;
            }
        }
        Ok(())
    }
}

/// `step` is called after every change on disk, so that a test can end the
/// process at any of them.
///
/// The old logins are never deleted before the new state is certain: the
/// directories are exchanged under a journal ([`Exchange`]) inside the
/// database transaction, which also records the import's id. After a crash
/// [`recover`] or the worker compares that id and finishes or undoes it.
fn import_steps(conn: &mut Connection, p: &Place, staged: &Staged, replace: bool, step: &mut dyn FnMut(&str)) -> Res<()> {
    if !replace && !is_empty(conn)? {
        return Err("this installation already has accounts or history; use --replace to replace all of it".into());
    }
    refuse_active_logins(p.accounts)?;
    let id = volume::random_hex().map_err(ctx("random source"))?;
    let _import = lock_import(p)?;
    let paused = pause(conn, p, Some(&id))?;
    step("paused");
    let x = Exchange::create(p.accounts, &id).map_err(ctx("cannot write to the accounts directory"));
    let res = x.and_then(|x| {
        step("import directory");
        let res = put_in_place(conn, p.accounts, staged, replace, &id, &x, step);
        // An error from the commit itself does not tell whether it happened.
        let committed = res.is_ok() || registry::import_id(conn).map_err(ctx("database"))?.as_deref() == Some(id.as_str());
        if committed {
            step("committed");
            // If this fails the next start finishes it.
            let _ = x.finish(step);
            return Ok(());
        }
        x.undo(step).map_err(|e| {
            format!(
                "{}. The logins could not be put back yet ({e}); collection stays paused. Run any tools command again or restart the worker to repair this",
                res.as_ref().err().map_or("the import failed", |e| e.as_str())
            )
        })?;
        res
    });
    let repaired = volume::pending_imports(p.accounts).is_ok_and(|v| v.is_empty());
    match &res {
        Ok(()) => {
            let _ = std::fs::remove_file(p.accounts.join(EXPORTED_MARK));
        }
        Err(_) if paused.set_by_us && repaired => unpause(conn, p),
        Err(_) => {}
    }
    drop(paused.lock);
    res
}

fn put_in_place(conn: &mut Connection, accounts: &Path, staged: &Staged, replace: bool, id: &str, x: &Exchange, step: &mut dyn FnMut(&str)) -> Res<()> {
    let io_err = ctx("cannot write to the accounts directory");
    let dbe = ctx("database");
    // 1. Everything new is written next to its final place and flushed.
    let new = x.new_dir();
    for a in &staged.manifest.accounts {
        if let (Some((d, t)), Some(name)) = (staged.secrets.get(&a.account_id), volume::credential_name(&a.provider)) {
            let dir = volume::account_dir(&new, &a.account_id, true).map_err(&io_err)?;
            volume::install_file(&dir, name, d, Some(*t)).map_err(&io_err)?;
        }
    }
    step("prepared");
    // 2. The database change stays uncommitted until the directories moved.
    // The commit must be on disk before the old logins are deleted.
    conn.pragma_update(None, "synchronous", "FULL").map_err(&dbe)?;
    let here: HashMap<String, String> =
        registry::all(conn).map_err(&dbe)?.into_iter().filter(|m| m.deleted_at.is_none()).map(|m| (m.account_id, m.provider)).collect();
    conn.execute("ATTACH DATABASE ?1 AS src", [staged.db.file.to_string_lossy()]).map_err(&dbe)?;
    let res = (|| -> Res<()> {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(&dbe)?;
        if !replace && !is_empty(&tx)? {
            return Err("this installation is not empty any more".into());
        }
        let revision = registry::revision(&tx).map_err(&dbe)?;
        // A backup from before people existed says nothing about them: whoever is
        // here stays, and so do the settings.
        let with_people = staged.manifest.format >= 2;
        let kept = Kept::read(&tx).map_err(&dbe)?;
        let ranges = settings::raw(&tx, ranges::KEY).map_err(&dbe)?;
        let tables = if with_people { &db::TABLES[..] } else { &db::TABLES[..db::BEFORE_PEOPLE] };
        for (table, cols) in tables {
            tx.execute_batch(&format!("DELETE FROM main.{table}; INSERT INTO main.{table} ({cols}) SELECT {cols} FROM src.{table};")).map_err(&dbe)?;
        }
        if with_people {
            for t in db::LOCAL_TABLES {
                tx.execute(&format!("DELETE FROM main.{t}"), []).map_err(&dbe)?;
            }
            if !staged.manifest.credentials {
                kept.put_back(&tx).map_err(&dbe)?;
            }
        } else {
            tx.execute_batch(
                "DELETE FROM main.uses; DELETE FROM main.incidents; DELETE FROM main.usage_events;
                 DELETE FROM main.usage_state WHERE account_id NOT IN (SELECT account_id FROM main.managed WHERE deleted_at IS NULL);
                 DELETE FROM main.notice_items WHERE account_id NOT IN (SELECT account_id FROM main.managed WHERE deleted_at IS NULL);",
            )
            .map_err(&dbe)?;
        }
        // Who can reach this hub is a matter of the network it is in.
        settings::set_raw(&tx, ranges::KEY, ranges.as_deref()).map_err(&dbe)?;
        // A backup knows nothing of what was revoked since: no monitor link and
        // no session survives an import.
        tx.execute_batch("DELETE FROM main.monitors; DELETE FROM main.monitor_groups; DELETE FROM main.sessions; DELETE FROM main.devices;").map_err(&dbe)?;
        let imported: i64 = tx.query_row("SELECT COALESCE(MAX(CAST(value AS INTEGER)), 0) FROM src.meta WHERE key = 'revision'", [], |r| r.get(0)).map_err(&dbe)?;
        registry::set_revision(&tx, revision.max(imported)).map_err(&dbe)?;
        registry::import_done(&tx, id).map_err(&dbe)?;
        // 3. Old directories out, new ones in.
        let bundle: HashMap<&str, &AccountEntry> = staged.manifest.accounts.iter().map(|a| (a.account_id.as_str(), a)).collect();
        let mut outgoing = Vec::new();
        for e in std::fs::read_dir(accounts).map_err(&io_err)? {
            let e = e.map_err(&io_err)?;
            let Some(id) = e.file_name().to_str().filter(|n| valid_account_id(n)).map(str::to_string) else { continue };
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let incoming = bundle.get(id.as_str());
            if incoming.is_some_and(|a| a.credential.is_none() && here.get(&id) == Some(&a.provider)) {
                continue;
            }
            if !replace && holds_other_login(accounts, &id, incoming.copied()) {
                return Err(format!("the accounts directory already holds a login for {id} that this installation does not know; use --replace to replace it"));
            }
            outgoing.push(id);
        }
        let mut incoming: Vec<String> = staged.secrets.keys().cloned().collect();
        outgoing.sort();
        incoming.sort();
        x.swap(outgoing, incoming, step).map_err(ctx("cannot move an account directory"))?;
        step("swapped");
        tx.commit().map_err(&dbe)
    })();
    let _ = conn.execute("DETACH DATABASE src", []);
    res
}

/// A saved login that the bundle does not bring identically. (The same one is
/// there when an earlier import was interrupted just before its commit.)
fn holds_other_login(accounts: &Path, id: &str, incoming: Option<&AccountEntry>) -> bool {
    ["claude", "codex"].iter().any(|prov| {
        let file = accounts.join(id).join(volume::credential_name(prov).unwrap_or_default());
        match volume::read_regular(&file, MAX_CREDENTIAL) {
            Ok((d, _)) => incoming.and_then(|a| a.credential.as_ref()).is_none_or(|c| c.blob.sha256 != bundle::hex_sha256(&d)),
            Err(e) => e.kind() != io::ErrorKind::NotFound,
        }
    })
}

// ---- migration from one volume per account ---------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    Copied,
    /// The destination already has exactly this login.
    Same,
    /// Nobody has logged this account in yet.
    NoLogin,
    /// No volume for this account below the given directory.
    NoVolume,
    /// Refused: the destination is different and not older.
    Newer,
    Failed(String),
}

impl Moved {
    pub fn text(&self) -> String {
        match self {
            Moved::Copied => "copied and verified".into(),
            Moved::Same => "already there".into(),
            Moved::NoLogin => "no saved login to copy".into(),
            Moved::NoVolume => "no volume found".into(),
            Moved::Newer => "REFUSED: the destination has a newer login".into(),
            Moved::Failed(e) => format!("FAILED: {e}"),
        }
    }
    pub fn is_problem(&self) -> bool {
        matches!(self, Moved::Newer | Moved::Failed(_))
    }
}

/// The old per-account directory of `id` below `old`: a mounted volume named
/// after the account, or Docker's own volume directory.
fn old_dir(old: &Path, project: &str, id: &str) -> io::Result<Option<PathBuf>> {
    for rel in [id.to_string(), format!("agent-{id}"), format!("{project}_agent-{id}/_data"), format!("{project}_agent-{id}")] {
        let d = old.join(rel);
        match std::fs::symlink_metadata(&d) {
            Ok(m) if m.is_dir() => return Ok(Some(d)),
            Ok(_) => return Err(io::Error::other("not a plain directory")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

fn copy_login(src: &Path, dst: &Path, name: &str) -> io::Result<Moved> {
    let (data, modified) = match volume::read_regular(&src.join(name), MAX_CREDENTIAL) {
        Ok((d, t)) => (Zeroizing::new(d), t),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Moved::NoLogin),
        Err(e) => return Err(e),
    };
    match volume::read_regular(&dst.join(name), MAX_CREDENTIAL) {
        Ok((d, _)) if d == *data => return Ok(Moved::Same),
        // The copy keeps the source's time, so "not older" means that the
        // destination's login was refreshed or renewed since.
        Ok((_, t)) if t >= modified => return Ok(Moved::Newer),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    volume::install_file(dst, name, &data, Some(modified))?;
    let hash = bundle::hex_sha256(&data);
    let same = |d: &Path| volume::read_regular(&d.join(name), MAX_CREDENTIAL).map(|(d, _)| bundle::hex_sha256(&d) == hash);
    if !same(dst)? {
        return Err(io::Error::other("the copy does not match the source"));
    }
    if !same(src)? {
        return Err(io::Error::other("the source changed while it was copied; is the old agent still running?"));
    }
    Ok(Moved::Copied)
}

/// Copy every managed account's login from the old layout (one directory or
/// volume per account below `old`) into the accounts directory, or back with
/// `reverse`. The source is only read. Refuses to start while a login is in
/// progress on either side or a worker is running.
pub fn migrate(conn: &Connection, p: &Place, old: &Path, project: &str, reverse: bool) -> Res<Vec<(String, Moved)>> {
    let rows = registry::all(conn).map_err(ctx("database"))?;
    let todo: Vec<(String, &'static str)> =
        rows.into_iter().filter(|m| m.deleted_at.is_none()).filter_map(|m| Some((m.account_id, volume::credential_name(&m.provider)?))).collect();
    if todo.is_empty() {
        return Err("this installation has no Claude or Codex accounts; is the hub's database volume mounted?".into());
    }
    refuse_active_logins(p.accounts)?;
    let now = login_lock::now_unix();
    for (id, _) in &todo {
        if let Ok(Some(d)) = old_dir(old, project, id) {
            if login_lock::active(&d, now) {
                return Err(format!("a login is in progress for {id} in the old volume; stop the old containers first"));
            }
        }
    }
    let _lock = lock_workers(p)?;
    Ok(todo
        .into_iter()
        .map(|(id, name)| {
            let res = old_dir(old, project, &id).and_then(|o| match o {
                None => Ok(Moved::NoVolume),
                Some(o) if reverse => match volume::account_dir(p.accounts, &id, false) {
                    Ok(here) => copy_login(&here, &o, name),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Moved::NoLogin),
                    Err(e) => Err(e),
                },
                Some(o) => volume::account_dir(p.accounts, &id, true).and_then(|here| copy_login(&o, &here, name)),
            });
            (id, res.unwrap_or_else(|e| Moved::Failed(e.to_string())))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use std::os::unix::fs::PermissionsExt;

    const PW: &str = "a long passphrase";

    struct Site {
        root: PathBuf,
        conn: Connection,
    }

    impl Site {
        fn new(name: &str) -> Site {
            let root = std::env::temp_dir().join(format!("sw-hub-tr-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("accounts")).unwrap();
            let conn = db::open(&root.join("data")).unwrap();
            Site { root, conn }
        }
        fn accounts(&self) -> PathBuf {
            self.root.join("accounts")
        }
        fn data(&self) -> PathBuf {
            self.root.join("data")
        }
        fn add(&mut self, provider: &str, label: &str, login: Option<&str>) -> String {
            let id = registry::create(&mut self.conn, &[(provider.into(), label.into())], None, 1, 100, 0).unwrap()[0].account_id.clone();
            for t in 0..5 {
                self.conn.execute("INSERT INTO samples VALUES (?1, 'weekly', ?2, ?3, NULL)", params![id, t * 100, t as f64]).unwrap();
            }
            if let Some(l) = login {
                self.login(&id, provider, l);
            }
            id
        }
        fn login(&self, id: &str, provider: &str, text: &str) {
            let d = volume::account_dir(&self.accounts(), id, true).unwrap();
            volume::install_file(&d, volume::credential_name(provider).unwrap(), text.as_bytes(), None).unwrap();
        }
        fn read(&self, id: &str, file: &str) -> Option<String> {
            std::fs::read_to_string(self.accounts().join(id).join(file)).ok()
        }
        fn export(&self, say: &mut dyn FnMut(&str)) -> Res<Vec<u8>> {
            let (d, a) = (self.data(), self.accounts());
            let p = Place { data: &d, accounts: &a, waits: Waits { workers: Duration::from_millis(300) } };
            export_full(&self.conn, &p, BTreeMap::new(), PW, Vec::new(), say).map(|x| x.0)
        }
        fn import(&mut self, file: &[u8], pw: &str, replace: bool) -> Res<()> {
            let (d, a) = (self.data(), self.accounts());
            let p = Place { data: &d, accounts: &a, waits: Waits { workers: Duration::from_millis(300) } };
            let staged = open_bundle(&d, file, pw)?;
            import(&mut self.conn, &p, &staged, replace)
        }
        fn counts(&self) -> (i64, i64) {
            let n = |t: &str| self.conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).unwrap();
            (n("managed"), n("samples"))
        }
        /// Names in the data and accounts directories that should not stay.
        fn leftovers(&self) -> Vec<String> {
            [workdir::path(&self.data()).unwrap(), self.accounts()]
                .iter()
                .flat_map(|d| std::fs::read_dir(d).unwrap().flatten())
                .map(|e| e.file_name().into_string().unwrap())
                .filter(|n| n.starts_with("tmp-") || n.starts_with(".deleting-") || n.starts_with(".import-"))
                .collect()
        }
    }

    impl Drop for Site {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn open_bundle(data: &Path, mut file: &[u8], pw: &str) -> Res<Staged> {
        let h = bundle::read_header(&mut file).map_err(|e| e.to_string())?;
        stage(data, bundle::Reader::new(file, h, pw).map_err(|e| e.to_string())?)
    }

    fn full_site(name: &str) -> Site {
        let mut s = Site::new(name);
        s.add("claude", "Lab 1", Some("SECRET-ONE"));
        s.add("codex", "연구실", Some("SECRET-TWO"));
        s.add("claude", "Not yet", None);
        let gone = s.add("claude", "Gone", Some("SECRET-GONE"));
        registry::delete(&mut s.conn, &gone, true, 9).unwrap();
        s
    }

    #[test]
    fn full_round_trip_pauses_here_and_runs_there() {
        let a = full_site("rt-a");
        let mut said = String::new();
        let file = a.export(&mut |l| said += l).unwrap();
        assert!(registry::exported_at(&a.conn).unwrap().is_some() && a.accounts().join(EXPORTED_MARK).exists());
        assert!(!said.contains("SECRET") && said.contains("claude-not-yet: no saved login"));
        assert!(a.leftovers().is_empty());

        let mut b = Site::new("rt-b");
        b.import(&file, PW, false).unwrap();
        assert_eq!(b.counts(), a.counts());
        assert_eq!(b.read("claude-lab-1", ".credentials.json").as_deref(), Some("SECRET-ONE"));
        assert_eq!(b.read("codex-01", "auth.json").as_deref(), Some("SECRET-TWO"));
        assert!(!b.accounts().join("claude-gone").exists(), "a deleted account's login is not exported");
        let f = b.accounts().join("codex-01/auth.json");
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(f.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        let d = registry::desired(&b.conn, None, false, &|_| false).unwrap().unwrap();
        assert_eq!((d.paused, d.accounts.len(), d.delete.len()), (None, 3, 0), "collection starts by itself");
        assert!(!b.accounts().join(EXPORTED_MARK).exists());
        assert!(registry::find(&b.conn, "claude-gone").unwrap().unwrap().purged_at.is_some());
        assert!(b.leftovers().is_empty(), "{:?}", b.leftovers());
        // Exporting again while paused keeps the pause.
        a.export(&mut |_| {}).unwrap();
        assert!(registry::exported_at(&a.conn).unwrap().is_some());
    }

    #[test]
    fn a_running_worker_or_login_stops_the_export_and_the_pause_is_taken_back() {
        let a = full_site("busy");
        let worker = FileLock::try_take(&a.accounts().join(WORKERS_LOCK), Mode::Shared).unwrap().unwrap();
        assert!(a.export(&mut |_| {}).unwrap_err().contains("still using"));
        assert_eq!(registry::exported_at(&a.conn).unwrap(), None);
        assert!(!a.accounts().join(EXPORTED_MARK).exists());
        drop(worker);
        let lock = a.accounts().join("claude-lab-1").join(login_lock::FILE);
        std::fs::write(&lock, login_lock::contents(login_lock::now_unix(), "gateway")).unwrap();
        assert!(a.export(&mut |_| {}).unwrap_err().contains("claude-lab-1"));
        assert_eq!(registry::exported_at(&a.conn).unwrap(), None);
    }

    #[test]
    fn export_without_logins_has_no_secret_and_pauses_nothing() {
        let a = full_site("hist");
        let mut f = history_file(&a.conn, &a.data(), BTreeMap::new()).unwrap();
        let mut file = Vec::new();
        f.read_to_end(&mut file).unwrap();
        let has = |n: &[u8]| file.windows(n.len()).any(|w| w == n);
        assert!(!has(b"SECRET") && has("연구실".as_bytes()));
        assert_eq!(registry::exported_at(&a.conn).unwrap(), None);
        assert!(a.leftovers().is_empty());

        // Restoring it over the same installation keeps the logins that are there.
        let mut a = a;
        let extra = a.add("claude", "Later", Some("SECRET-LATER"));
        assert!(a.import(&file, "", false).unwrap_err().contains("--replace"));
        a.import(&file, "", true).unwrap();
        assert_eq!(a.read("claude-lab-1", ".credentials.json").as_deref(), Some("SECRET-ONE"));
        assert!(!a.accounts().join(&extra).exists(), "an account that is not in the backup is gone");
        assert!(registry::find(&a.conn, &extra).unwrap().is_none());
        let mut b = Site::new("hist-b");
        b.import(&file, "", false).unwrap();
        assert_eq!(b.counts().1, 20);
        assert!(b.read("claude-lab-1", ".credentials.json").is_none());
    }

    const HOOK: &str = "https://chat.googleapis.com/v1/spaces/AAA/messages?key=HOOKKEY&token=HOOKTOKEN";

    /// People with secrets, a group, a monitor link, settings and log entries.
    fn populate(s: &mut Site) -> String {
        use crate::{alerts, audit, people};
        let c = &s.conn;
        let a = people::setup(c, "ann@x.test", "Ann", "argon2id$HASHONE", 1).unwrap();
        let (_, t) = people::invite(c, &a, "bob@x.test", false, &[], 1).unwrap();
        let b = people::join(c, &t, "Bob", "argon2id$HASHTWO", 2).unwrap();
        let g = people::add_group(c, "Dev", 1).unwrap();
        people::group_person(c, &g, &b.id, true).unwrap();
        people::set_manager(c, &g, &b.id, true).unwrap();
        c.execute("UPDATE managed SET group_id = ?1 WHERE account_id = 'codex-01'", [&g]).unwrap();
        people::group_item(c, &g, "account", "claude-lab-1", true).unwrap();
        people::grant(c, &b.id, "account", "codex-01", true).unwrap();
        people::add_monitor(c, "Wall", None, 1).unwrap();
        people::start_session(c, &a.id, "", "", false, 1).unwrap();
        people::invite(c, &a, "open@x.test", false, &[], 1).unwrap();
        settings::set(c, "own_limit", &7).unwrap();
        ranges::save(c, &[ranges::Range { range: "203.0.113.0/24".into(), note: "Old office".into() }]).unwrap();
        let smtp = settings::Smtp { host: "mail.x.test".into(), port: 587, security: settings::Security::Starttls, allow_plain: false, user: Some("hub".into()), from: "hub@x.test".into(), from_name: String::new() };
        settings::set(c, "smtp", &smtp).unwrap();
        settings::set_raw(c, settings::SMTP_PASSWORD, Some("MAILSECRET")).unwrap();
        alerts::add_channel(c, "", "google_chat", "Ops", HOOK, false, 1).unwrap();
        audit::add(c, 5, &audit::Actor::default(), "perm", "x", &["y"]).unwrap();
        c.execute("UPDATE managed SET owner = ?1 WHERE account_id = 'claude-not-yet'", [&b.id]).unwrap();
        c.execute("INSERT INTO shares VALUES ('claude-not-yet', '*')", []).unwrap();
        b.id
    }

    fn one(c: &Connection, sql: &str) -> String {
        c.query_row(sql, [], |r| r.get::<_, Option<String>>(0)).unwrap().unwrap_or_default()
    }

    #[test]
    fn people_move_with_a_full_export_and_without_secrets_in_the_other() {
        use crate::people;
        let mut a = full_site("ppl-a");
        let bob = populate(&mut a);
        let full = a.export(&mut |_| {}).unwrap();
        let mut b = Site::new("ppl-b");
        b.import(&full, PW, false).unwrap();
        assert_eq!(one(&b.conn, "SELECT group_concat(password, ' ') FROM (SELECT password FROM people ORDER BY created_at)"), "argon2id$HASHONE argon2id$HASHTWO");
        assert_eq!(one(&b.conn, "SELECT url FROM channels"), HOOK);
        assert_eq!(one(&b.conn, "SELECT value FROM settings WHERE key = 'smtp_password'"), "MAILSECRET");
        assert_eq!(people::items_for(&b.conn, &bob, "account").unwrap().len(), 2);
        assert_eq!(registry::find(&b.conn, "claude-not-yet").unwrap().unwrap().owner.as_deref(), Some(bob.as_str()));
        assert!(crate::share::of(&b.conn, "claude-not-yet").unwrap().all, "and with whom it is shared");
        assert_eq!((settings::load(&b.conn).unwrap().own_limit, people::monitors(&b.conn).unwrap().len()), (7, 0), "monitor links are made anew");
        assert!(ranges::load(&b.conn).unwrap().is_empty(), "the old network's ranges would shut everybody out here");
        assert_eq!(one(&b.conn, "SELECT CAST((SELECT COUNT(*) FROM sessions) + (SELECT COUNT(*) FROM links) AS TEXT)"), "0", "sessions and open invites stay behind");
        assert_eq!(one(&b.conn, "SELECT action FROM audit"), "x");
        // Managers of groups and the groups team accounts belong to.
        assert_eq!(people::managed_by(&b.conn, &bob).unwrap().len(), 1);
        assert_eq!(one(&b.conn, "SELECT g.name FROM managed m JOIN people_groups g ON g.id = m.group_id WHERE m.account_id = 'codex-01'"), "Dev");

        // The other kind of backup: not one of the secrets, nowhere in the file.
        let mut file = Vec::new();
        history_file(&a.conn, &a.data(), BTreeMap::new()).unwrap().read_to_end(&mut file).unwrap();
        for s in ["argon2id", "HASHONE", "HOOKKEY", "HOOKTOKEN", "MAILSECRET", "open@x.test", "SECRET-ONE"] {
            assert!(!file.windows(s.len()).any(|w| w == s.as_bytes()), "{s}");
        }
        assert!(file.windows(10).any(|w| w == b"ann@x.test"), "but the people are in it");
        // Elsewhere nobody can sign in with it, so the setup opens again.
        let mut c = Site::new("ppl-c");
        c.import(&file, "", false).unwrap();
        assert!(people::setup_needed(&c.conn).unwrap() && people::all(&c.conn).unwrap().len() == 2);
        // Suspended since the backup: active in it, but without a password.
        a.conn.execute("UPDATE people SET state = 'suspended' WHERE email = 'bob@x.test'", []).unwrap();
        // Here the same people keep their passwords, also after a change of their names.
        a.conn.execute("UPDATE people SET name = 'changed'", []).unwrap();
        a.import(&file, "", true).unwrap();
        assert_eq!(one(&a.conn, "SELECT name || password FROM people WHERE email = 'ann@x.test'"), "Annargon2id$HASHONE");
        assert_eq!(one(&a.conn, "SELECT state || COALESCE(password, '-') FROM people WHERE email = 'bob@x.test'"), "active-");
        assert_eq!(one(&a.conn, "SELECT CAST((SELECT COUNT(*) FROM sessions) + (SELECT COUNT(*) FROM monitors) AS TEXT)"), "0", "nothing that was revoked comes back");
        assert_eq!((one(&a.conn, "SELECT url FROM channels"), one(&a.conn, "SELECT value FROM settings WHERE key = 'smtp_password'")), (HOOK.into(), "MAILSECRET".into()));
    }

    #[test]
    fn a_backup_from_before_people_is_restored_and_touches_nobody() {
        use crate::people;
        // Such a file: format 1, and a database with the four old tables only.
        let old = full_site("old-a");
        let tmp = snapshot(&old.conn, &old.data(), true).unwrap();
        {
            let c = Connection::open(&tmp.file).unwrap();
            for (t, _) in &db::TABLES[db::BEFORE_PEOPLE..] {
                c.execute_batch(&format!("DROP TABLE {t}")).unwrap();
            }
            for t in db::LOCAL_TABLES {
                c.execute_batch(&format!("DROP TABLE {t}")).unwrap();
            }
            c.execute_batch("DROP INDEX managed_live; DROP INDEX managed_kept; DROP INDEX managed_pending; ALTER TABLE managed DROP COLUMN owner; VACUUM").unwrap();
        }
        let mut f = File::open(&tmp.file).unwrap();
        let m = Manifest {
            format: 1,
            app_version: "0.1.0".into(),
            created_at: "x".into(),
            credentials: false,
            settings: BTreeMap::new(),
            accounts: registry::all(&old.conn).unwrap().into_iter().filter(|m| m.deleted_at.is_none()).map(|m| AccountEntry { account_id: m.account_id, provider: m.provider, label: m.label, enabled: m.enabled, credential: None }).collect(),
            database: bundle::measure(&mut f).unwrap(),
        };
        f.rewind().unwrap();
        let mut w = bundle::Writer::new(Vec::new(), None).unwrap();
        bundle::write_manifest(&mut w, &m).unwrap();
        io::copy(&mut f, &mut w).unwrap();
        let file = w.finish().unwrap();

        let mut fresh = Site::new("old-b");
        fresh.import(&file, "", false).unwrap();
        assert_eq!(fresh.counts(), old.counts());
        assert!(registry::all(&fresh.conn).unwrap().iter().all(|m| m.owner.is_none()), "everything is shared");
        let mut used = full_site("old-c");
        populate(&mut used);
        used.import(&file, "", true).unwrap();
        assert_eq!(people::all(&used.conn).unwrap().len(), 2);
        assert!(!people::setup_needed(&used.conn).unwrap(), "the admin can still sign in");
        assert!(people::monitors(&used.conn).unwrap().is_empty());
        assert_eq!(one(&used.conn, "SELECT CAST(COUNT(*) AS TEXT) FROM sessions"), "0");
        assert!(registry::find(&used.conn, "claude-not-yet").unwrap().unwrap().owner.is_none());
    }

    #[test]
    fn a_backup_from_before_group_managers_is_restored() {
        use crate::people;
        // Format 2: people, but no managers of groups, no groups of accounts.
        let mut old = full_site("fmt2-a");
        let bob = populate(&mut old);
        let tmp = snapshot(&old.conn, &old.data(), true).unwrap();
        {
            let c = Connection::open(&tmp.file).unwrap();
            c.execute_batch(
                "DROP TABLE group_managers; DROP TABLE channel_groups; DROP INDEX managed_group; ALTER TABLE managed DROP COLUMN group_id;
                 DROP INDEX audit_grp; ALTER TABLE audit DROP COLUMN grp; VACUUM",
            )
            .unwrap();
        }
        let mut f = File::open(&tmp.file).unwrap();
        let m = Manifest {
            format: 2,
            app_version: "0.2.0".into(),
            created_at: "x".into(),
            credentials: false,
            settings: BTreeMap::new(),
            accounts: registry::all(&old.conn).unwrap().into_iter().filter(|m| m.deleted_at.is_none()).map(|m| AccountEntry { account_id: m.account_id, provider: m.provider, label: m.label, enabled: m.enabled, credential: None }).collect(),
            database: bundle::measure(&mut f).unwrap(),
        };
        f.rewind().unwrap();
        let mut w = bundle::Writer::new(Vec::new(), None).unwrap();
        bundle::write_manifest(&mut w, &m).unwrap();
        io::copy(&mut f, &mut w).unwrap();
        let file = w.finish().unwrap();
        let mut fresh = Site::new("fmt2-b");
        fresh.import(&file, "", false).unwrap();
        assert_eq!(people::all(&fresh.conn).unwrap().len(), 2);
        assert!(registry::all(&fresh.conn).unwrap().iter().all(|m| m.group_id.is_none()), "every team account is the installation's");
        assert!(people::managed_by(&fresh.conn, &bob).unwrap().is_empty());
        assert_eq!(people::items_for(&fresh.conn, &bob, "account").unwrap().len(), 2, "access as before");
    }

    #[test]
    fn bad_bundles_change_nothing() {
        let a = full_site("bad-a");
        let file = a.export(&mut |_| {}).unwrap();
        let mut b = Site::new("bad-b");
        assert_eq!(b.import(&file, "some other passphrase", false).unwrap_err(), bundle::WRONG_PASSPHRASE);
        let mut t = file.clone();
        let n = t.len();
        t[n - 1] ^= 1;
        assert!(b.import(&t, PW, false).is_err(), "tampered");
        assert!(b.import(&file[..n - 10], PW, false).is_err(), "truncated");
        assert_eq!(b.counts(), (0, 0));
        assert_eq!(std::fs::read_dir(b.accounts()).unwrap().count(), 0);
        assert!(b.leftovers().is_empty());
        assert_eq!(registry::exported_at(&b.conn).unwrap(), None);
    }

    #[test]
    fn a_failed_import_rolls_everything_back() {
        let a = full_site("rb-a");
        let file = a.export(&mut |_| {}).unwrap();
        // An unknown login is in the way: refused, and it is still there.
        let mut b = Site::new("rb-b");
        b.login("codex-01", "codex", "SOMEONE-ELSE");
        b.login("claude-zzz", "claude", "UNRELATED");
        assert!(b.import(&file, PW, false).unwrap_err().contains("already holds a login"));
        assert_eq!(b.read("codex-01", "auth.json").as_deref(), Some("SOMEONE-ELSE"));
        assert_eq!(b.read("claude-zzz", ".credentials.json").as_deref(), Some("UNRELATED"));
        assert_eq!(b.counts(), (0, 0));
        assert!(!b.accounts().join("claude-lab-1").exists() && b.leftovers().is_empty());
        assert_eq!(registry::exported_at(&b.conn).unwrap(), None);
        // The same login (an import interrupted before its commit) is no obstacle.
        std::fs::remove_dir_all(b.accounts().join("claude-zzz")).unwrap();
        b.login("codex-01", "codex", "SECRET-TWO");
        b.import(&file, PW, false).unwrap();
        assert!(b.import(&file, PW, false).is_err(), "not empty any more");
        b.import(&file, PW, true).unwrap();
        assert_eq!(b.read("codex-01", "auth.json").as_deref(), Some("SECRET-TWO"));
    }

    #[test]
    fn logins_in_an_unencrypted_file_are_refused() {
        let a = full_site("plain");
        let p = Place { data: &a.data(), accounts: &a.accounts(), waits: Waits::default() };
        let secrets = read_secrets(&a.conn, p.accounts, &mut |_| {}).unwrap();
        let (file, _) = write_bundle(&a.conn, p.data, Some(&secrets), BTreeMap::new(), None, Vec::new()).unwrap();
        let mut b = Site::new("plain-b");
        assert!(b.import(&file, "", false).unwrap_err().contains("not encrypted"));
        assert_eq!(b.counts(), (0, 0));
    }

    /// Runs only as a child of the test below: imports and kills itself.
    #[test]
    fn import_that_is_killed() {
        let (Ok(root), Ok(at)) = (std::env::var("SW_KILL_ROOT"), std::env::var("SW_KILL_AT")) else { return };
        let (root, at) = (PathBuf::from(root), at.parse::<usize>().unwrap());
        let (data, accounts) = (root.join("data"), root.join("accounts"));
        let mut conn = db::open(&data).unwrap();
        let p = Place { data: &data, accounts: &accounts, waits: Waits::default() };
        let staged = open_bundle(&data, &std::fs::read(root.join("bundle")).unwrap(), PW).unwrap();
        let mut n = 0;
        import_steps(&mut conn, &p, &staged, true, &mut |_| {
            if n == at {
                // SAFETY: ends this process the hard way: no destructor runs.
                unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
                std::thread::sleep(Duration::from_secs(60));
            }
            n += 1;
        })
        .unwrap();
        std::fs::write(root.join("completed"), "").unwrap();
    }

    #[test]
    fn a_kill_at_any_step_of_an_import_loses_no_login() {
        let source = full_site("kill-src");
        let bundle = source.export(&mut |_| {}).unwrap();
        let (mut undone, mut done) = (0, 0);
        for at in 0.. {
            // Both ways of recovering: the tools at their next start, and the
            // worker, which only learns the import's id from the hub.
            let mut completed = false;
            for by_worker in [false, true] {
                let mut s = Site::new(&format!("kill-{at}-{by_worker}"));
                // claude-lab-1 is replaced, claude-mine goes, codex-01 comes.
                s.add("claude", "Lab 1", Some("OLD-ONE"));
                s.add("claude", "Mine", Some("OLD-MINE"));
                std::fs::write(s.root.join("bundle"), &bundle).unwrap();
                let st = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "transfer::tests::import_that_is_killed"])
                    .env("SW_KILL_ROOT", &s.root)
                    .env("SW_KILL_AT", at.to_string())
                    .stdout(std::process::Stdio::null())
                    .status()
                    .unwrap();
                completed = s.root.join("completed").exists();
                assert_eq!(st.success(), completed, "step {at}");
                s.conn = db::open(&s.data()).unwrap();
                let (data, accounts) = (s.data(), s.accounts());
                let p = Place { data: &data, accounts: &accounts, waits: Waits::default() };
                if by_worker {
                    let id = registry::import_id(&s.conn).unwrap();
                    for i in volume::pending_imports(&accounts).unwrap() {
                        let committed = id.as_ref() == Some(&i);
                        volume::recover_import(&accounts, &i, committed).unwrap();
                        if !committed {
                            registry::import_undone(&s.conn, &i).unwrap();
                        }
                    }
                    if let Some(i) = registry::import_pause(&s.conn).unwrap() {
                        registry::import_undone(&s.conn, &i).unwrap();
                    }
                } else {
                    recover(&s.conn, &p, &mut |_| {}).unwrap();
                }
                let logins = ["claude-lab-1", "claude-mine"].map(|i| s.read(i, ".credentials.json"));
                let codex = s.read("codex-01", "auth.json");
                let ids: Vec<String> = registry::all(&s.conn).unwrap().into_iter().filter(|m| m.deleted_at.is_none()).map(|m| m.account_id).collect();
                if ids.contains(&"claude-mine".to_string()) {
                    undone += 1;
                    assert_eq!((logins, codex), ([Some("OLD-ONE".into()), Some("OLD-MINE".into())], None), "before the commit, step {at}");
                } else {
                    done += 1;
                    assert_eq!((logins, codex), ([Some("SECRET-ONE".into()), None], Some("SECRET-TWO".into())), "after the commit, step {at}");
                }
                assert!(s.leftovers().iter().all(|n| n.starts_with(".deleting-") || n.starts_with("tmp-")), "{:?}", s.leftovers());
                assert_eq!(registry::exported_at(&s.conn).unwrap(), None, "not stuck in a pause, step {at}");
                s.import(&bundle, PW, true).unwrap();
                assert_eq!(s.read("codex-01", "auth.json").as_deref(), Some("SECRET-TWO"), "the same import works afterwards");
            }
            if completed {
                assert!(undone >= 10 && done >= 4, "{undone} undone, {done} done");
                return;
            }
        }
    }

    #[test]
    fn migration_copies_verifies_and_refuses() {
        let mut s = Site::new("mig");
        let ids: Vec<String> = ["a", "b", "c", "d"].iter().map(|l| s.add("claude", l, None)).collect();
        let x = s.add("codex", "x", None);
        let old = s.root.join("volumes");
        let vol = |id: &str| old.join(format!("subwatch_agent-{id}/_data"));
        for id in ids.iter().chain([&x]).filter(|i| *i != &ids[3]) {
            std::fs::create_dir_all(vol(id)).unwrap();
        }
        std::fs::write(vol(&ids[0]).join(".credentials.json"), "TOKEN-A").unwrap();
        std::fs::write(vol(&ids[1]).join(".credentials.json"), "TOKEN-B").unwrap();
        std::fs::write(vol(&x).join("auth.json"), "TOKEN-X").unwrap();
        let (data, accounts) = (s.data(), s.accounts());
        let place = Place { data: &data, accounts: &accounts, waits: Waits { workers: Duration::from_millis(50) } };
        let run = |rev: bool| migrate(&s.conn, &place, &old, "subwatch", rev);

        let lock = vol(&x).join(login_lock::FILE);
        std::fs::write(&lock, login_lock::contents(login_lock::now_unix(), "gateway")).unwrap();
        assert!(run(false).unwrap_err().contains("login is in progress"));
        assert_eq!(std::fs::read_dir(&accounts).unwrap().count(), 0, "nothing was copied");
        std::fs::remove_file(&lock).unwrap();
        {
            let _w = FileLock::try_take(&accounts.join(WORKERS_LOCK), Mode::Shared).unwrap().unwrap();
            assert!(run(false).is_err(), "a worker is running");
        }

        use Moved::*;
        let states = |r: Vec<(String, Moved)>| r.into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(states(run(false).unwrap()), vec![Copied, Copied, NoLogin, NoVolume, Copied]);
        let f = accounts.join(&x).join("auth.json");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "TOKEN-X");
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(vol(&x).join("auth.json").exists(), "the source stays");
        assert_eq!(states(run(false).unwrap()), vec![Same, Same, NoLogin, NoVolume, Same], "can be repeated");

        // The new collector refreshed a token: the old one must not win.
        std::fs::write(&f, "TOKEN-X2").unwrap();
        let r = run(false).unwrap();
        assert_eq!(r[4].1, Newer);
        assert!(r[4].1.is_problem() && !format!("{r:?}").contains("TOKEN"));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "TOKEN-X2");
        // Going back carries the refreshed one to the old volume.
        assert_eq!(states(run(true).unwrap()), vec![Same, Same, NoLogin, NoVolume, Copied]);
        assert_eq!(std::fs::read_to_string(vol(&x).join("auth.json")).unwrap(), "TOKEN-X2");

        // A symlink as the source is never read.
        std::os::unix::fs::symlink(&f, vol(&ids[2]).join(".credentials.json")).unwrap();
        assert!(matches!(run(false).unwrap()[2].1, Failed(_)));
    }
}
