//! aiscouter-tools: export, import and volume migration. Runs as a one-off
//! container from the worker image (compose service `tools`), so it behaves
//! the same on every system.

use aiscouter_core::env::var;
use aiscouter_hub::transfer::{self, Place, Waits};
use aiscouter_hub::{audit, bundle, change, db, fmt_ts, now_ts, people, ranges, settings, workdir};
use std::fs::File;
use std::io::{BufReader, BufWriter, IsTerminal, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const HELP: &str = "aiscouter-tools: move or back up an aiscouter installation

  export [--out FILE]         everything, logins included, encrypted with a passphrase.
                              Pauses collection on this machine first.
  export --no-credentials     history and account list only, not encrypted; pauses nothing
  import FILE [--replace]     into an empty installation; --replace replaces this one
  migrate-volumes [--from DIR] [--project NAME] [--expect N] [--reverse]
                              copy the logins from the old one-volume-per-account layout
                              (default DIR /old, NAME subwatch); --reverse copies them back.
                              Fails unless every account's login arrived, and with
                              --expect unless there are at least N of them
  reset-link EMAIL            a one-time link for a new password, for the case that no admin
                              can sign in any more
  reset-ranges                the page can be reached from every address again, for the case
                              that the allowed ranges shut everybody out

FILE is a name in the backup folder. The passphrase is asked for, or read from
AISCOUTER_BACKUP_PASSPHRASE or the file named by AISCOUTER_BACKUP_PASSPHRASE_FILE.
--yes answers the question that --replace asks.";

/// uid and gid that own everything in the volumes.
const SERVICE_ID: u32 = 65534;

fn fail(msg: &str) -> ! {
    eprintln!("aiscouter-tools: {msg}");
    std::process::exit(1);
}

type Res<T> = Result<T, String>;

/// The backup folder belongs to somebody on the host, the volumes belong to
/// uid 65534. Started as root, the tool opens the files in the backup folder
/// as root and does everything else as the volumes' owner.
fn as_service_user() -> Res<bool> {
    // SAFETY: plain calls; this program has a single thread.
    unsafe {
        if libc::geteuid() != 0 {
            return Ok(false);
        }
        if libc::setgroups(0, std::ptr::null()) != 0 || libc::setegid(SERVICE_ID as _) != 0 || libc::seteuid(SERVICE_ID as _) != 0 {
            return Err(format!("cannot switch to uid {SERVICE_ID}: {}", std::io::Error::last_os_error()));
        }
    }
    Ok(true)
}

fn back_to_root() {
    // SAFETY: plain calls; the saved uid is still 0.
    unsafe {
        libc::seteuid(0);
        libc::setegid(0);
    }
}

/// Runs `f` as the volumes' owner.
fn with_service_user<T>(f: impl FnOnce() -> Res<T>) -> Res<T> {
    let switched = as_service_user()?;
    let r = f();
    if switched {
        back_to_root();
    }
    r
}

/// Ask on the terminal without echo.
fn ask_hidden(prompt: &str) -> Res<Zeroizing<String>> {
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        return Err("no terminal to ask for the passphrase; set AISCOUTER_BACKUP_PASSPHRASE or AISCOUTER_BACKUP_PASSPHRASE_FILE".into());
    }
    eprint!("{prompt}: ");
    let fd = stdin.as_raw_fd();
    // SAFETY: termios is plain data filled in by tcgetattr on a valid terminal.
    let mut old: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut old) } != 0 {
        return Err("cannot switch off the terminal echo".into());
    }
    let mut quiet = old;
    quiet.c_lflag &= !libc::ECHO;
    unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &quiet) };
    let mut line = Zeroizing::new(String::new());
    let r = stdin.read_line(&mut line);
    unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &old) };
    eprintln!();
    r.map_err(|e| format!("cannot read the passphrase: {e}"))?;
    Ok(Zeroizing::new(line.trim_end_matches(['\n', '\r']).to_string()))
}

fn passphrase(new: bool) -> Res<Zeroizing<String>> {
    // Not through env::var of the core crate: a passphrase is not trimmed.
    let given = match (std::env::var("AISCOUTER_BACKUP_PASSPHRASE").ok().filter(|v| !v.is_empty()), var("AISCOUTER_BACKUP_PASSPHRASE_FILE")) {
        (Some(p), _) => Some(Zeroizing::new(p)),
        (None, Some(f)) => {
            let t = Zeroizing::new(std::fs::read_to_string(&f).map_err(|e| format!("cannot read the passphrase file: {e}"))?);
            Some(Zeroizing::new(t.trim_end_matches(['\n', '\r']).to_string()))
        }
        _ => None,
    };
    let asked = given.is_none();
    let p = match given {
        Some(p) => p,
        None => ask_hidden("Passphrase")?,
    };
    if new {
        if p.chars().count() < bundle::MIN_PASSPHRASE {
            return Err(format!("the passphrase must have at least {} characters", bundle::MIN_PASSPHRASE));
        }
        if asked && *ask_hidden("Repeat it")? != *p {
            return Err("the two passphrases are different".into());
        }
    }
    Ok(p)
}

struct Dirs {
    data: PathBuf,
    accounts: PathBuf,
    backup: PathBuf,
}

impl Dirs {
    fn from_env() -> Dirs {
        let d = |n: &str, default: &str| PathBuf::from(var(n).unwrap_or_else(|| default.into()));
        Dirs { data: d("AISCOUTER_DATA_DIR", "/data"), accounts: d("AISCOUTER_ACCOUNTS_DIR", "/accounts"), backup: d("AISCOUTER_BACKUP_DIR", "/backup") }
    }
    fn place(&self) -> Place<'_> {
        Place { data: &self.data, accounts: &self.accounts, waits: Waits::default() }
    }
    fn open(&self) -> Res<rusqlite::Connection> {
        workdir::claim(&self.data).map_err(|e| format!("cannot use the data directory {}: {e}", self.data.display()))?;
        let conn = db::open(&self.data).map_err(|e| format!("cannot open the database in {}: {e}", self.data.display()))?;
        conn.busy_timeout(std::time::Duration::from_secs(30)).map_err(|e| e.to_string())?;
        if !self.accounts.is_dir() {
            return Err(format!("{} is not a directory", self.accounts.display()));
        }
        transfer::recover(&conn, &self.place(), &mut |l| println!("{l}"))?;
        Ok(conn)
    }
}

/// Where a backup goes: written as `<name>.part`, renamed when complete.
struct OutFile {
    part: PathBuf,
    path: PathBuf,
    done: bool,
}

impl OutFile {
    fn create(path: PathBuf) -> Res<(OutFile, File)> {
        let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        if path.exists() {
            return Err(format!("{} exists already", path.display()));
        }
        let mut part = path.clone().into_os_string();
        part.push(".part");
        let part = PathBuf::from(part);
        let _ = std::fs::remove_file(&part);
        let f = File::options().write(true).create_new(true).mode(0o600).open(&part).map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
        // The file belongs to whoever owns the folder, not to root.
        if let Ok(m) = std::fs::metadata(dir) {
            let _ = std::os::unix::fs::fchown(&f, Some(m.uid()), Some(m.gid()));
        }
        Ok((OutFile { part, path, done: false }, f))
    }
    fn finish(mut self, f: File) -> Res<PathBuf> {
        f.sync_all().map_err(|e| format!("cannot write the backup: {e}"))?;
        std::fs::rename(&self.part, &self.path).map_err(|e| format!("cannot write the backup: {e}"))?;
        self.done = true;
        Ok(self.path.clone())
    }
}

impl Drop for OutFile {
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

/// Command line: flags, options with a value and one optional positional.
struct Args {
    flags: Vec<String>,
    opts: Vec<(String, String)>,
    file: Option<String>,
}

fn parse(args: &[String], flags: &[&str], opts: &[&str], positional: bool) -> Res<Args> {
    let mut a = Args { flags: vec![], opts: vec![], file: None };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        if flags.contains(&x.as_str()) {
            a.flags.push(x.clone());
        } else if opts.contains(&x.as_str()) {
            let v = it.next().ok_or_else(|| format!("{x} needs a value"))?;
            a.opts.push((x.clone(), v.clone()));
        } else if positional && a.file.is_none() && !x.starts_with('-') {
            a.file = Some(x.clone());
        } else {
            // Not echoed: somebody may have put a passphrase here.
            return Err("unknown argument (a passphrase is never given on the command line); see: aiscouter-tools help".into());
        }
    }
    Ok(a)
}

impl Args {
    fn has(&self, f: &str) -> bool {
        self.flags.iter().any(|x| x == f)
    }
    fn opt(&self, o: &str) -> Option<&str> {
        self.opts.iter().find(|x| x.0 == o).map(|x| x.1.as_str())
    }
}

fn export(args: &[String]) -> Res<()> {
    let a = parse(args, &["--no-credentials"], &["--out"], false)?;
    let dirs = Dirs::from_env();
    let full = !a.has("--no-credentials");
    let pass = if full { Some(passphrase(true)?) } else { None };
    let stamp: String = fmt_ts(now_ts()).chars().filter(|c| c.is_ascii_digit()).take(14).collect();
    let name = match a.opt("--out") {
        Some(o) => o.to_string(),
        None => format!("aiscouter-{}-{stamp}.aisb", if full { "full" } else { "history" }),
    };
    let (out, file) = OutFile::create(dirs.backup.join(name))?;
    let (file, manifest) = with_service_user(|| {
        let conn = dirs.open()?;
        let w = BufWriter::new(file);
        let (w, m) = match &pass {
            Some(p) => transfer::export_full(&conn, &dirs.place(), settings(), p, w, &mut |l| println!("{l}"))?,
            None => transfer::export_history(&conn, &dirs.data, settings(), w)?,
        };
        note(&conn, if full { "export_full" } else { "backup" });
        Ok((w.into_inner().map_err(|e| format!("cannot write the backup: {e}"))?, m))
    })?;
    let path = out.finish(file)?;
    let logins = manifest.accounts.iter().filter(|x| x.credential.is_some()).count();
    println!("Wrote {}: {} account(s), {logins} saved login(s), history.", path.display(), manifest.accounts.len());
    if full {
        println!("Collection on this machine stays paused, because a login must be used in one place only.");
        println!("Resume it from the page only if this backup will NOT be used on another machine.");
    }
    Ok(())
}

/// Into the audit log. The export and import themselves do not depend on it.
fn note(conn: &rusqlite::Connection, action: &str) {
    if audit::add(conn, now_ts(), &audit::Actor::default(), "system", action, &[]).is_err() {
        eprintln!("aiscouter-tools: could not write to the audit log");
    }
}

/// Whoever can run this has the database anyway.
fn reset_link(args: &[String]) -> Res<()> {
    let a = parse(args, &[], &[], true)?;
    let Some(email) = &a.file else { return Err("whose password? usage: reset-link EMAIL".into()) };
    let dirs = Dirs::from_env();
    let (token, name) = with_service_user(|| {
        let mut conn = dirs.open()?;
        change(&mut conn, |c| {
            let p = people::by_email(c, &people::clean_email(email)?)?.ok_or("unknown_person")?;
            let (t, _) = people::reset_link(c, ("", ""), &p, now_ts())?;
            audit::add(c, now_ts(), &audit::Actor::default(), "perm", "reset_link", &[&p.name])?;
            Ok((t, p.name))
        })
        .map_err(|e| if e.code() == "unknown_person" { "there is nobody with this address".to_string() } else { format!("cannot make the link ({})", e.code()) })
    })?;
    println!("Open this on your hub to set a new password for {name}. It works once and for 24 hours:");
    println!("/reset#{token}");
    Ok(())
}

/// The hub notices within a few seconds.
fn reset_ranges(args: &[String]) -> Res<()> {
    parse(args, &[], &[], false)?;
    let dirs = Dirs::from_env();
    let was = with_service_user(|| {
        let mut conn = dirs.open()?;
        change(&mut conn, |c| {
            let was = ranges::load(c)?;
            if !was.is_empty() {
                ranges::save(c, &[])?;
                audit::add(c, now_ts(), &audit::Actor::default(), "system", "ranges_reset", &[])?;
            }
            Ok(was)
        })
        .map_err(|e| format!("cannot change the setting ({})", e.code()))
    })?;
    if was.is_empty() {
        println!("No ranges were set: the page can be reached from every address.");
        return Ok(());
    }
    println!("The page can be reached from every address again. These ranges were set:");
    for r in was {
        println!("  {}{}", r.range, if r.note.is_empty() { String::new() } else { format!("  # {}", r.note) });
    }
    Ok(())
}

fn confirm_replace() -> Res<()> {
    if !std::io::stdin().is_terminal() {
        return Err("--replace needs a confirmation; add --yes".into());
    }
    eprint!("This replaces ALL accounts, logins and history of this installation. Type replace to go on: ");
    let mut l = String::new();
    std::io::stdin().read_line(&mut l).map_err(|e| e.to_string())?;
    if l.trim() == "replace" {
        Ok(())
    } else {
        Err("nothing was changed".into())
    }
}

fn import(args: &[String]) -> Res<()> {
    let a = parse(args, &["--replace", "--yes"], &[], true)?;
    let dirs = Dirs::from_env();
    let Some(name) = &a.file else { return Err("which file? usage: import FILE [--replace]".into()) };
    let path = dirs.backup.join(name);
    let mut file = BufReader::new(File::open(&path).map_err(|e| format!("cannot open {}: {e}", path.display()))?);
    let head = bundle::read_header(&mut file).map_err(|e| e.to_string())?;
    let pass = if head.encrypted { passphrase(false)? } else { Zeroizing::new(String::new()) };
    let (manifest, who) = with_service_user(|| {
        let mut conn = dirs.open()?;
        if !a.has("--replace") && !transfer::is_empty(&conn)? {
            return Err("this installation already has accounts or history; use --replace to replace all of it".into());
        }
        println!("Checking the backup ...");
        let reader = bundle::Reader::new(file, head, &pass).map_err(|e| e.to_string())?;
        let staged = transfer::stage(&dirs.data, reader)?;
        let m = &staged.manifest;
        println!("Backup from {} with {} account(s), {} saved login(s).", m.created_at, m.accounts.len(), m.accounts.iter().filter(|x| x.credential.is_some()).count());
        if a.has("--replace") && !a.has("--yes") {
            confirm_replace()?;
        }
        transfer::import(&mut conn, &dirs.place(), &staged, a.has("--replace"))?;
        note(&conn, "import");
        let who = people::all(&conn).map_err(|e| format!("database: {e}"))?;
        Ok((staged.manifest, who))
    })?;
    println!("Import complete. Collection starts by itself when the worker is running.");
    if manifest.credentials {
        println!("Do not resume collection on the old machine: a login must be used in one place only.");
    } else {
        println!("This backup has no logins and no passwords: accounts without a login have to be logged in from the page.");
        println!("If no admin can sign in, the page sets one up with AISCOUTER_LOGIN_PASSWORD; the others get reset links.");
    }
    if !who.is_empty() {
        let names = |admin: bool| who.iter().filter(|p| p.active && p.admin == admin).map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
        println!("CHECK WHO HAS ACCESS NOW. A backup brings back people, roles and grants as they were then, also what was taken away since:");
        println!("  admins: {}", if names(true).is_empty() { "none".into() } else { names(true) });
        println!("  users:  {}", if names(false).is_empty() { "none".into() } else { names(false) });
        println!("Everybody has to sign in again, and monitor links have to be made anew.");
    }
    let here = settings();
    let differ: Vec<_> = manifest.settings.iter().filter(|(k, v)| here.get(*k) != Some(v)).collect();
    if !differ.is_empty() {
        println!("Settings of the old installation that differ here (change .env if you want them):");
        for (k, v) in differ {
            println!("  {k}={v}");
        }
    }
    Ok(())
}

fn migrate(args: &[String]) -> Res<()> {
    let a = parse(args, &["--reverse"], &["--from", "--project", "--expect"], false)?;
    let expect = match a.opt("--expect").map(str::parse::<usize>) {
        None => 0,
        Some(Ok(n)) => n,
        Some(Err(_)) => return Err("--expect needs a number".into()),
    };
    let dirs = Dirs::from_env();
    let old = PathBuf::from(a.opt("--from").unwrap_or("/old"));
    if !old.is_dir() {
        return Err(format!("{} is not a directory; mount the old volumes there", old.display()));
    }
    let rows = with_service_user(|| {
        let conn = dirs.open()?;
        transfer::migrate(&conn, &dirs.place(), &old, a.opt("--project").unwrap_or("subwatch"), a.has("--reverse"))
    })?;
    let w = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
    for (id, r) in &rows {
        println!("{id:<w$}  {}", r.text());
    }
    let n = |f: fn(&transfer::Moved) -> bool| rows.iter().filter(|r| f(&r.1)).count();
    use transfer::Moved::*;
    println!(
        "{} account(s): {} copied, {} already there, {} without a saved login, {} without a volume, {} refused or failed. The source was not changed.",
        rows.len(),
        n(|m| *m == Copied),
        n(|m| *m == Same),
        n(|m| *m == NoLogin),
        n(|m| *m == NoVolume),
        n(|m| m.is_problem())
    );
    let names = |f: fn(&transfer::Moved) -> bool| rows.iter().filter(|r| f(&r.1)).map(|r| r.0.as_str()).collect::<Vec<_>>().join(", ");
    if rows.iter().all(|r| r.1 == NoVolume) {
        return Err(format!("no old volume was found below {}; is the right directory mounted, and is --project right?", old.display()));
    }
    let mut wrong = Vec::new();
    let arrived = n(|m| matches!(m, Copied | Same));
    if arrived < expect {
        wrong.push(format!("only {arrived} of the expected {expect} logins arrived"));
    }
    for (what, list) in [("refused or failed", names(|m| m.is_problem())), ("no volume found", names(|m| *m == NoVolume)), ("no saved login", names(|m| *m == NoLogin))] {
        if !list.is_empty() {
            wrong.push(format!("{what}: {list}"));
        }
    }
    if wrong.is_empty() {
        println!("All {arrived} logins arrived.");
        return Ok(());
    }
    Err(format!("not every login arrived. {}. Everything that could be copied was; after fixing the cause run the same command again. An account that was never logged in can stay as it is", wrong.join("; ")))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or(&[]);
    let r = match args.first().map(String::as_str) {
        Some("export") => export(rest),
        Some("import") => import(rest),
        Some("migrate-volumes") => migrate(rest),
        Some("reset-link") => reset_link(rest),
        Some("reset-ranges") => reset_ranges(rest),
        Some("version" | "--version") => {
            println!("aiscouter-tools {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        None | Some("help" | "--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some(_) => Err("unknown command; see: aiscouter-tools help".into()),
    };
    let _ = std::io::stdout().flush();
    if let Err(e) = r {
        fail(&e);
    }
}
