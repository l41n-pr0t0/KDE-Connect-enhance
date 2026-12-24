//! Folder sync (ADR-052): a folder kept the same on this device and on paired ones, both ways.
//!
//! Each side keeps an index of its copy (`sync/<folder>.json` in the config folder): every
//! file's hash, size and time, and a version vector counting each device's changes. On
//! connecting, and after every change, the sides send each other their entries; whoever is
//! behind asks for the file (`get`) and gets it as a payload (`file`).
//!
//! What keeps files safe:
//! - Nothing is overwritten or deleted by the other side without a copy going to
//!   `.knit-sync/trash/<day>/` in the folder, kept for 30 days.
//! - Changed on both sides since they last met: the newer one stays, the other becomes
//!   `name (conflict <day> <device>).ext`. A change wins over a deletion.
//! - A folder without its marker (`.knit-sync/id`: an unmounted card, a lost permission), or
//!   one that cannot be read whole, is left alone, never taken for one whose files were deleted.
//! - A file is put in place only when its hash is right and the one there is still as indexed.
//!
//! One thread owns all of it and takes messages in turn, so there is nothing to race with.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use klink_protocol::NetworkPacket;
use klink_protocol::packet::Value;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::failure::Failure;
use crate::lan::IncomingPayload;
use crate::more::{Local, LocalMsg, Out, PairedDevice, Plugin, Target, word};

pub const PACKET_TYPE_SYNC: &str = "kdeconnect.klink.sync";

/// Knit's own folder inside a synced one: the marker, files on their way in, and the trash.
const OWN: &str = ".knit-sync";
/// shortcut: folders are looked through on a timer, not watched; use inotify if 5 s feels slow or a scan costs too much.
const SCAN_EVERY: Duration = Duration::from_secs(if cfg!(target_os = "android") { 60 } else { 5 });
/// Everything is told again this often, which mends whatever got lost on the way.
const RETELL_EVERY: Duration = Duration::from_secs(30 * 60);
/// A file changed this recently may still be being written.
const SETTLE_MS: i64 = 2_000;
const TRASH_DAYS: i64 = 30;
/// Files asked for at once, per device; each takes a payload port.
const WINDOW: usize = 4;
const STUCK: Duration = Duration::from_secs(10 * 60);
const TRIES: u8 = 3;
const CHUNK: usize = 500;

/// How often each device changed a file.
type Version = BTreeMap<String, u64>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// SHA-256 in hex; empty when gone.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    hash: String,
    #[serde(default)]
    size: u64,
    /// Unix milliseconds.
    mtime: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    gone: bool,
    ver: Version,
}

type Index = BTreeMap<String, Entry>;

/// `None` when each has a change the other lacks.
fn compare(a: &Version, b: &Version) -> Option<Ordering> {
    let at = |v: &Version, k: &String| v.get(k).copied().unwrap_or(0);
    let more = a.keys().any(|k| at(a, k) > at(b, k));
    let less = b.keys().any(|k| at(b, k) > at(a, k));
    match (more, less) {
        (false, false) => Some(Ordering::Equal),
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (true, true) => None,
    }
}

fn joined(a: &Version, b: &Version) -> Version {
    let mut v = a.clone();
    for (k, n) in b {
        let e = v.entry(k.clone()).or_default();
        *e = (*e).max(*n);
    }
    v
}

#[derive(Debug, PartialEq, Eq)]
enum Todo {
    Nothing,
    /// The same content: only the versions are joined.
    Join,
    /// Theirs replaces ours (or deletes it).
    Take,
    /// Theirs replaces ours, which is kept beside it.
    TakeAndKeepOurs,
}

/// What to do about the other side's entry for a file. Both sides decide alike, so that of two
/// changed files the same one stays everywhere.
fn decide(ours: Option<&Entry>, theirs: &Entry) -> Todo {
    let Some(ours) = ours else { return Todo::Take };
    let order = compare(&ours.ver, &theirs.ver);
    if matches!(order, Some(Ordering::Equal | Ordering::Greater)) {
        return Todo::Nothing;
    }
    if ours.gone == theirs.gone && ours.hash == theirs.hash {
        return Todo::Join;
    }
    match order {
        Some(_) => Todo::Take,
        None if theirs.gone => Todo::Nothing,
        None if ours.gone => Todo::Take,
        None if (theirs.mtime, &theirs.hash) > (ours.mtime, &ours.hash) => Todo::TakeAndKeepOurs,
        None => Todo::Nothing,
    }
}

/// The other side's path as one inside the folder; `None` for one that would leave it, that
/// touches Knit's own folder, or that this system would read differently.
fn safe_path(path: &str) -> Option<PathBuf> {
    let p = Path::new(path);
    let plain = !path.is_empty()
        && !path.contains('\0')
        && !(cfg!(windows) && path.contains(['\\', ':']))
        && p.components().all(|c| matches!(c, Component::Normal(_)))
        && path.split('/').all(|s| !matches!(s, "" | "." | ".."));
    let own = path.split('/').next().is_some_and(|s| s.eq_ignore_ascii_case(OWN));
    (plain && !own).then(|| p.to_path_buf())
}

/// Every file and folder name of the live entries, by its lower-case form: Android's shared
/// storage and Windows take `A.txt` and `a.txt` for one file.
fn spellings(index: &Index) -> HashMap<String, String> {
    let mut all = HashMap::new();
    for path in index.iter().filter(|(_, e)| !e.gone).map(|(p, _)| p) {
        for end in path.match_indices('/').map(|(i, _)| i).chain([path.len()]) {
            all.entry(path[..end].to_lowercase()).or_insert_with(|| path[..end].to_string());
        }
    }
    all
}

/// Whether a path differs only in its capitals from one that is there.
fn clashes(all: &HashMap<String, String>, path: &str) -> bool {
    path.match_indices('/')
        .map(|(i, _)| i)
        .chain([path.len()])
        .any(|end| all.get(&path[..end].to_lowercase()).is_some_and(|s| *s != path[..end]))
}

fn now_ms() -> i64 {
    millis(SystemTime::now())
}

fn millis(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn today() -> String {
    time::OffsetDateTime::now_utc().date().to_string()
}

fn hash_file(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut std::fs::File::open(path)?, &mut hasher)?;
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Size and time of a plain file; `None` when there is nothing, an error for anything else.
fn stat(path: &Path) -> io::Result<Option<(u64, i64)>> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(Some((m.len(), millis(m.modified()?)))),
        Ok(_) => Err(io::Error::other("not a plain file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The first of `name.ext`, `name (1).ext`, ... that is free.
fn free_name(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    std::iter::once(path.to_path_buf())
        .chain((1..).map(|i| path.with_file_name(format!("{stem} ({i}){ext}"))))
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .unwrap_or_else(|| path.to_path_buf())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Folder {
    id: String,
    name: String,
    path: PathBuf,
    devices: BTreeSet<String>,
    #[serde(default)]
    mode: Mode,
}

/// What this device does with a folder; each side has its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    Both,
    /// Changes here go out; nothing comes in.
    Send,
    /// New and changed files come in; nothing goes out and deletions elsewhere delete nothing here.
    Backup,
}

/// `sync.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    folders: Vec<Folder>,
    /// Folders given up here while the other device was away: (folder, device).
    #[serde(default)]
    left: BTreeSet<(String, String)>,
}

struct Wanted {
    from: String,
    entry: Entry,
    asked: Option<Instant>,
    tries: u8,
}

/// A folder and what is known about it.
struct Live {
    f: Folder,
    index: Index,
    wanted: BTreeMap<String, Wanted>,
    /// Files changed too recently to take yet: look again soon.
    unsettled: bool,
    dirty: bool,
    /// A code of failure.rs, for the user.
    error: Option<&'static str>,
    /// Devices that could not make the folder, asked again now and then.
    refused: BTreeSet<String>,
}

impl Live {
    fn new(f: Folder, index: Index) -> Live {
        Live {
            f,
            index,
            wanted: BTreeMap::new(),
            unsettled: false,
            dirty: false,
            error: None,
            refused: BTreeSet::new(),
        }
    }

    fn own(&self) -> PathBuf {
        self.f.path.join(OWN)
    }

    /// Whether the folder is really there: its marker names it.
    fn check(&self) -> Result<(), Failure> {
        match std::fs::read_to_string(self.own().join("id")) {
            Ok(id) if id.trim() == self.f.id => Ok(()),
            Ok(_) => Err(Failure::fixed("unreadable", "another folder is in its place")),
            Err(e) => Err(Failure::new("unreadable", e)),
        }
    }

    /// [decide], but a backup takes every change: one of its own is kept beside it.
    fn todo(&self, path: &str, theirs: &Entry) -> Todo {
        let ours = self.index.get(path);
        match decide(ours, theirs) {
            Todo::Nothing
                if self.f.mode == Mode::Backup
                    && !theirs.gone
                    && ours.is_some_and(|o| compare(&o.ver, &theirs.ver).is_none()) =>
            {
                Todo::TakeAndKeepOurs
            }
            todo => todo,
        }
    }

    fn set_mode(&mut self, mode: Mode, me: &str) {
        if self.f.mode == Mode::Backup && mode != Mode::Backup {
            // What was deleted elsewhere meanwhile comes back there, and what was deleted here comes
            // back here: ending a backup deletes nothing.
            self.index.retain(|_, e| !e.gone);
            for path in self.index.keys().cloned().collect::<Vec<_>>() {
                let ver = self.bump(me, self.index.get(&path));
                if let Some(e) = self.index.get_mut(&path) {
                    e.ver = ver;
                }
            }
            self.dirty = true;
        }
        self.f.mode = mode;
        self.wanted.clear();
    }

    fn bump(&self, me: &str, old: Option<&Entry>) -> Version {
        let mut ver = old.map(|e| e.ver.clone()).unwrap_or_default();
        let n = ver.entry(me.to_string()).or_default();
        // The time, so that an index that was lost and made again does not count as an old one.
        *n = (*n + 1).max(u64::try_from(now_ms()).unwrap_or(0));
        ver
    }

    /// Brings the index up to date with the folder: the paths that changed.
    fn scan(&mut self, me: &str) -> Result<Vec<String>, Failure> {
        self.check()?;
        let mut found = Vec::new();
        walk(&self.f.path, "", &mut found).map_err(|e| Failure::new("unreadable", e))?;
        self.unsettled = false;
        let (now, mut changed, mut seen) = (now_ms(), Vec::new(), HashSet::new());
        for (path, size, mtime) in found {
            seen.insert(path.clone());
            let old = self.index.get(&path).filter(|e| !e.gone);
            if old.is_some_and(|e| e.size == size && e.mtime == mtime) {
                continue;
            }
            if (0..SETTLE_MS).contains(&(now - mtime)) {
                self.unsettled = true;
                continue;
            }
            let full = self.f.path.join(&path);
            let hash = match hash_file(&full) {
                Ok(h) if stat(&full).is_ok_and(|s| s == Some((size, mtime))) => h,
                // Being written, or gone again.
                Ok(_) => {
                    self.unsettled = true;
                    continue;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    self.unsettled = true;
                    continue;
                }
                // Not readable by this user: not shared, and not taken for deleted.
                Err(e) => {
                    self.error = Some(Failure::new("unreadable", e).code);
                    continue;
                }
            };
            self.dirty = true;
            if let Some(e) = self.index.get_mut(&path)
                && !e.gone
                && e.hash == hash
            {
                (e.size, e.mtime) = (size, mtime);
                continue;
            }
            let ver = self.bump(me, self.index.get(&path));
            self.index.insert(path.clone(), Entry { hash, size, mtime, gone: false, ver });
            changed.push(path);
        }
        let gone: Vec<String> =
            self.index.iter().filter(|(p, e)| !e.gone && !seen.contains(*p)).map(|(p, _)| p.clone()).collect();
        // The folder can go away while it is read: look at its marker again before believing it.
        if !gone.is_empty() {
            self.check()?;
        }
        for path in gone {
            let ver = self.bump(me, self.index.get(&path));
            self.index.insert(path.clone(), Entry { hash: String::new(), size: 0, mtime: now, gone: true, ver });
            self.dirty = true;
            changed.push(path);
        }
        Ok(changed)
    }

    /// Whether the file is still what the index says, so it may be replaced or deleted.
    fn as_indexed(&self, path: &str) -> io::Result<bool> {
        let old = self.index.get(path).filter(|e| !e.gone).map(|e| (e.size, e.mtime));
        let there = stat(&self.f.path.join(path))?;
        Ok(there == old || there.is_none())
    }

    fn to_trash(&self, path: &str) -> io::Result<()> {
        let full = self.f.path.join(path);
        if stat(&full)?.is_none() {
            return Ok(());
        }
        let to = self.own().join("trash").join(today()).join(path);
        std::fs::create_dir_all(to.parent().unwrap_or(&to))?;
        std::fs::rename(full, free_name(&to))
    }

    /// Makes the folder a file goes in. No part of the way may be a link: that could lead out.
    fn make_parent(&self, path: &Path) -> io::Result<()> {
        let mut dir = self.f.path.clone();
        for part in path.parent().into_iter().flat_map(Path::components) {
            dir.push(part);
            match std::fs::symlink_metadata(&dir) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => return Err(io::Error::other(format!("{} is not a folder", dir.display()))),
                Err(e) if e.kind() == io::ErrorKind::NotFound => std::fs::create_dir(&dir)?,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Puts a file that arrived (its hash checked) in place. False when the one there changed
    /// meanwhile: the next scan takes that in first.
    fn install(&mut self, path: &str, tmp: &Path, theirs: &Entry, me: &str) -> io::Result<bool> {
        let rel = safe_path(path).ok_or(io::Error::other("bad path"))?;
        let ours = self.index.get(path).cloned();
        let todo = self.todo(path, theirs);
        if matches!(todo, Todo::Nothing | Todo::Join) {
            return Ok(true);
        }
        self.make_parent(&rel)?;
        if !self.as_indexed(path)? {
            return Ok(false);
        }
        let full = self.f.path.join(&rel);
        let time = UNIX_EPOCH + Duration::from_millis(u64::try_from(theirs.mtime).unwrap_or(0));
        // Some file systems refuse times; the file matters more.
        let _ = std::fs::File::options().write(true).open(tmp).and_then(|f| f.set_modified(time));
        if todo == Todo::TakeAndKeepOurs && stat(&full)?.is_some() {
            let stem = full.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let ext = full.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            let who: String = me.chars().take(4).collect();
            let copy = full.with_file_name(format!("{stem} (conflict {} {who}){ext}", today()));
            std::fs::rename(&full, free_name(&copy))?;
            self.unsettled = true;
        } else {
            self.to_trash(path)?;
        }
        std::fs::rename(tmp, &full)?;
        let (size, mtime) = stat(&full)?.ok_or(io::Error::other("the file is gone again"))?;
        let ver = ours.map_or_else(|| theirs.ver.clone(), |o| joined(&o.ver, &theirs.ver));
        self.index.insert(path.into(), Entry { hash: theirs.hash.clone(), size, mtime, gone: false, ver });
        self.dirty = true;
        Ok(true)
    }

    /// Deletes a file the other side deleted (into the trash). False when it changed meanwhile.
    fn remove(&mut self, path: &str, theirs: &Entry) -> io::Result<bool> {
        let rel = safe_path(path).ok_or(io::Error::other("bad path"))?;
        // Not through a link, which a scan never follows either.
        let through_link = rel
            .ancestors()
            .skip(1)
            .filter(|a| !a.as_os_str().is_empty())
            .any(|a| std::fs::symlink_metadata(self.f.path.join(a)).is_ok_and(|m| !m.is_dir()));
        if !through_link {
            if !self.as_indexed(path)? {
                return Ok(false);
            }
            self.to_trash(path)?;
            // The folders it leaves empty go too; one that is not empty stays.
            for dir in rel.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()) {
                if std::fs::remove_dir(self.f.path.join(dir)).is_err() {
                    break;
                }
            }
        }
        let ver = self.index.get(path).map_or_else(|| theirs.ver.clone(), |o| joined(&o.ver, &theirs.ver));
        self.index.insert(path.into(), Entry { ver, ..theirs.clone() });
        self.dirty = true;
        Ok(true)
    }

    /// Takes Knit's own things out of the folder; the user's files and the trash stay.
    fn leave_disk(&self) {
        if self.check().is_ok() {
            let _ = std::fs::remove_file(self.own().join("id"));
            let _ = std::fs::remove_dir_all(self.own().join("in"));
            // Only when there is no trash in it.
            let _ = std::fs::remove_dir(self.own());
        }
    }

    fn empty_trash(&self) {
        let oldest = (time::OffsetDateTime::now_utc() - time::Duration::days(TRASH_DAYS)).date().to_string();
        let Ok(days) = std::fs::read_dir(self.own().join("trash")) else { return };
        for day in days.flatten() {
            let name = day.file_name().to_string_lossy().into_owned();
            if name.len() == oldest.len() && name < oldest {
                let _ = std::fs::remove_dir_all(day.path());
            }
        }
    }
}

/// Every plain file under `dir` with its size and time. Links are left out; anything that
/// cannot be read fails the whole walk, so nothing is taken for deleted.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, u64, i64)>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        // shortcut: a name that is not UTF-8 is left out silently; tell the user if anyone hits it.
        let Ok(name) = entry.file_name().into_string() else { continue };
        if prefix.is_empty() && name.eq_ignore_ascii_case(OWN) {
            continue;
        }
        let meta = match std::fs::symlink_metadata(entry.path()) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let path = format!("{prefix}{name}");
        if meta.is_dir() {
            walk(&entry.path(), &format!("{path}/"), out)?;
        } else if meta.is_file() {
            out.push((path, meta.len(), millis(meta.modified()?)));
        }
    }
    Ok(())
}

fn plain_folder(path: &Path) -> Result<PathBuf, String> {
    let path = usual(path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?);
    if path.is_dir() { Ok(path) } else { Err(format!("{} is not a folder", path.display())) }
}

/// Windows gives full paths as `\\?\D:\Notes`: shown to nobody, and not taken by every program.
fn usual(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(p) if p.starts_with(r"UNC\") => PathBuf::from(format!(r"\\{}", &p[4..])),
        Some(p) if p.as_bytes().get(1) == Some(&b':') => PathBuf::from(p),
        _ => path,
    }
}

enum Msg {
    Up(String),
    Down(String),
    Paired(Vec<String>),
    Packet(String, NetworkPacket),
    /// A file arrived in the folder's `in/`, with its hash; or why it did not.
    Got { device: String, folder: String, path: String, file: Result<(PathBuf, String), String> },
    Add { device: String, path: PathBuf },
    Remove(String),
    /// Keep the folder at another place on this device.
    Place { id: String, path: PathBuf },
    SetMode { id: String, mode: Mode },
    Scan,
}

/// What the plugin's side needs without waiting for the thread.
#[derive(Default)]
struct Shared {
    /// Folder id → its path and devices.
    folders: HashMap<String, (PathBuf, BTreeSet<String>)>,
    listing: String,
}

struct Worker {
    dir: PathBuf,
    root: PathBuf,
    me: String,
    out: Local,
    shared: Arc<Mutex<Shared>>,
    folders: Vec<Live>,
    left: BTreeSet<(String, String)>,
    online: BTreeSet<String>,
    /// Commands that failed, for whoever sent them.
    events: Vec<String>,
    published: Instant,
}

fn packet(op: &str, folder: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SYNC);
    np.set_string("op", op);
    np.set_string("folder", folder);
    np
}

impl Worker {
    fn new(dir: &Path, root: &Path, me: &str, out: Local, shared: Arc<Mutex<Shared>>) -> Worker {
        let read = |p: PathBuf| std::fs::read(p).ok();
        let saved: Saved =
            read(dir.join("sync.json")).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let folders = saved
            .folders
            .into_iter()
            .map(|f| {
                let index = read(dir.join("sync").join(format!("{}.json", f.id)))
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default();
                let live = Live::new(f, index);
                // Left over from the last run.
                let _ = std::fs::remove_dir_all(live.own().join("in"));
                live
            })
            .collect();
        Worker {
            dir: dir.into(),
            root: root.into(),
            me: me.into(),
            out,
            shared,
            folders,
            left: saved.left,
            online: BTreeSet::new(),
            events: Vec::new(),
            published: Instant::now(),
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        let (mut scanned, mut told, mut saved, mut emptied) = (Instant::now(), Instant::now(), Instant::now(), None);
        let mut offered = Instant::now();
        self.publish();
        loop {
            let soon = self.folders.iter().any(|l| l.unsettled);
            let every = if soon { SCAN_EVERY.min(Duration::from_secs(3)) } else { SCAN_EVERY };
            let mut scan = false;
            match rx.recv_timeout(every.saturating_sub(scanned.elapsed()).min(Duration::from_secs(5))) {
                Ok(Msg::Scan) => scan = true,
                Ok(msg) => self.handle(msg),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return self.save_indexes(),
            }
            if scan || scanned.elapsed() >= every {
                if emptied.is_none_or(|t: Instant| t.elapsed() > Duration::from_secs(24 * 3600)) {
                    self.folders.iter().for_each(Live::empty_trash);
                    emptied = Some(Instant::now());
                }
                self.scan_all();
                scanned = Instant::now();
            }
            if told.elapsed() >= RETELL_EVERY {
                told = Instant::now();
                for device in self.online.clone() {
                    self.tell_all(&device);
                }
            }
            // The user may have given the phone access to its files since.
            if offered.elapsed() >= Duration::from_secs(30) {
                offered = Instant::now();
                for device in self.folders.iter().flat_map(|l| l.refused.clone()).collect::<BTreeSet<_>>() {
                    self.tell_all(&device);
                }
            }
            self.pump();
            if saved.elapsed() > Duration::from_secs(5) || self.folders.iter().all(|l| l.wanted.is_empty()) {
                self.save_indexes();
                saved = Instant::now();
            }
            self.publish();
        }
    }

    // ---- saying things ----------------------------------------------------------------------

    fn send(&self, device: &str, np: NetworkPacket) {
        self.out.send(Out { to: vec![(device.into(), np)], ..Out::default() });
    }

    /// Sends a folder's entries (all, or these) to one device.
    fn tell(&self, l: &Live, device: &str, paths: Option<&[String]>) {
        let entries: Vec<(&String, &Entry)> = match paths {
            _ if l.f.mode == Mode::Backup => vec![],
            None => l.index.iter().collect(),
            Some(paths) => paths.iter().filter_map(|p| l.index.get_key_value(p)).collect(),
        };
        // The whole index goes out even when empty: it says that the folder is there.
        let nothing = (entries.is_empty() && paths.is_none()).then_some(&entries[..]);
        for chunk in entries.chunks(CHUNK).chain(nothing) {
            let mut np = packet("index", &l.f.id);
            let map: BTreeMap<_, _> = chunk.iter().copied().collect();
            np.set_json("entries", serde_json::to_value(map).ok());
            self.send(device, np);
        }
    }

    /// Entries that changed, to every device of the folder that is here.
    fn spread(&self, i: usize, paths: &[String]) {
        let l = &self.folders[i];
        if !paths.is_empty() {
            for d in l.f.devices.intersection(&self.online) {
                self.tell(l, d, Some(paths));
            }
        }
    }

    /// The offer and the whole index of every folder shared with a device.
    fn tell_all(&self, device: &str) {
        for l in self.folders.iter().filter(|l| l.f.devices.contains(device)) {
            let mut np = packet("offer", &l.f.id);
            np.set_string("name", &l.f.name);
            self.send(device, np);
            self.tell(l, device, None);
        }
        for (folder, _) in self.left.iter().filter(|(_, d)| d == device) {
            self.send(device, packet("leave", folder));
        }
    }

    fn publish(&mut self) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).folders =
            self.folders.iter().map(|l| (l.f.id.clone(), (l.f.path.clone(), l.f.devices.clone()))).collect();
        // While many files arrive, twice a second is enough.
        let busy = self.folders.iter().any(|l| !l.wanted.is_empty());
        if busy && self.events.is_empty() && self.published.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.published = Instant::now();
        let list: Vec<Value> = self
            .folders
            .iter()
            .map(|l| {
                serde_json::json!({
                    "id": l.f.id, "name": l.f.name, "path": l.f.path, "devices": l.f.devices, "mode": l.f.mode,
                    "files": l.index.values().filter(|e| !e.gone).count(),
                    "pending": l.wanted.len(),
                    "error": l.error.or((!l.refused.is_empty()).then_some("cannot-save")),
                })
            })
            .collect();
        let listing = format!("sync-folders {}", Value::from(list));
        let mut events = std::mem::take(&mut self.events);
        {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if s.listing != listing {
                s.listing = listing.clone();
                events.push(listing);
            }
        }
        if !events.is_empty() {
            self.out.send(Out { events, ..Out::default() });
        }
    }

    // ---- keeping things ---------------------------------------------------------------------

    fn save_config(&mut self) {
        let saved =
            Saved { folders: self.folders.iter().map(|l| l.f.clone()).collect(), left: self.left.clone() };
        let bytes = serde_json::to_vec_pretty(&saved).unwrap_or_default();
        if let Err(e) = crate::clips::write_private(&self.dir.join("sync.json"), &bytes) {
            self.events.push(format!("error sync.json: {e}"));
        }
    }

    fn save_indexes(&mut self) {
        let dir = self.dir.join("sync");
        for l in self.folders.iter_mut().filter(|l| l.dirty) {
            let bytes = serde_json::to_vec(&l.index).unwrap_or_default();
            let _ = std::fs::create_dir_all(&dir);
            match crate::clips::write_private(&dir.join(format!("{}.json", l.f.id)), &bytes) {
                Ok(()) => l.dirty = false,
                Err(e) => l.error = Some(Failure::saving(&e, "cannot-save").code),
            }
        }
    }

    /// Starts keeping `path` as folder `id`: makes it and its marker.
    fn open(&mut self, id: String, name: String, path: PathBuf, device: String) -> io::Result<usize> {
        std::fs::create_dir_all(path.join(OWN))?;
        std::fs::write(path.join(OWN).join("id"), &id)?;
        self.folders.push(Live::new(Folder { id, name, path, devices: [device].into(), mode: Mode::Both }, Index::new()));
        self.save_config();
        Ok(self.folders.len() - 1)
    }

    /// Stops keeping a folder; its files stay.
    fn close(&mut self, i: usize) {
        let l = self.folders.remove(i);
        l.leave_disk();
        let _ = std::fs::remove_file(self.dir.join("sync").join(format!("{}.json", l.f.id)));
        self.save_config();
    }

    fn add(&mut self, device: String, path: PathBuf) -> Result<(), String> {
        let path = plain_folder(&path)?;
        let i = match self.folders.iter().position(|l| l.f.path == path) {
            Some(i) => {
                self.folders[i].f.devices.insert(device.clone());
                self.save_config();
                i
            }
            None => {
                self.fits(&path, None)?;
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let id = uuid::Uuid::new_v4().simple().to_string();
                self.open(id, name, path, device.clone()).map_err(|e| e.to_string())?
            }
        };
        self.left.remove(&(self.folders[i].f.id.clone(), device.clone()));
        self.scan_one(i);
        if self.online.contains(&device) {
            self.tell_all(&device);
        }
        Ok(())
    }

    /// Refuses the home folder and anything inside or around a folder synced already.
    fn fits(&self, path: &Path, except: Option<usize>) -> Result<(), String> {
        let home = std::env::home_dir().unwrap_or_default();
        let too_big = path.parent().is_none() || home.starts_with(path) || self.root.starts_with(path);
        let taken = self.folders.iter().enumerate().filter(|(i, _)| Some(*i) != except);
        if too_big || taken.map(|(_, l)| &l.f.path).any(|p| p.starts_with(path) || path.starts_with(p)) {
            return Err(format!("{} cannot be synced: pick a folder of its own", path.display()));
        }
        Ok(())
    }

    /// Keeps folder `i` at another place from now on. What is there already is merged with what
    /// the others have; the files at the old place stay where they are.
    fn place(&mut self, i: usize, path: &Path) -> Result<(), String> {
        let path = plain_folder(path)?;
        if self.folders[i].f.path == path {
            return Ok(());
        }
        self.fits(&path, Some(i))?;
        let id = self.folders[i].f.id.clone();
        std::fs::create_dir_all(path.join(OWN))
            .and_then(|()| std::fs::write(path.join(OWN).join("id"), &id))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let mut f = self.folders[i].f.clone();
        self.folders[i].leave_disk();
        // The one Knit made for an offer, when nothing came into it.
        let _ = std::fs::remove_dir(&f.path);
        f.path = path;
        let mut l = Live::new(f, Index::new());
        l.dirty = true;
        // Counted as someone else's changes: a different file under the same name is then a
        // conflict, which keeps both, and never older or newer than what the others have.
        let mark = format!("{}#{}", self.me, now_ms());
        l.error = l.scan(&mark).err().map(|e| e.code);
        self.folders[i] = l;
        self.save_config();
        self.meet(i);
        Ok(())
    }

    /// Tells the others about folder `i` and asks what they have.
    fn meet(&self, i: usize) {
        let l = &self.folders[i];
        for d in l.f.devices.intersection(&self.online) {
            self.tell(l, d, None);
            self.send(d, packet("tell", &l.f.id));
        }
    }

    // ---- looking ----------------------------------------------------------------------------

    fn scan_one(&mut self, i: usize) {
        self.folders[i].error = None;
        match self.folders[i].scan(&self.me) {
            Ok(changed) => self.spread(i, &changed),
            Err(e) => self.folders[i].error = Some(e.code),
        }
    }

    fn scan_all(&mut self) {
        for i in 0..self.folders.len() {
            // Nobody to tell: whoever comes gets a fresh scan first.
            if !self.folders[i].f.devices.is_disjoint(&self.online) {
                self.scan_one(i);
            }
        }
    }

    /// Asks for the files that are wanted, a few at a time.
    fn pump(&mut self) {
        let mut busy: HashMap<String, usize> = HashMap::new();
        for w in self.folders.iter().flat_map(|l| l.wanted.values()).filter(|w| w.asked.is_some()) {
            *busy.entry(w.from.clone()).or_default() += 1;
        }
        let (mut asks, mut empty) = (Vec::new(), Vec::new());
        for l in &mut self.folders {
            if l.wanted.is_empty() || l.check().is_err() {
                continue;
            }
            for (path, w) in &mut l.wanted {
                let n = busy.entry(w.from.clone()).or_default();
                if w.asked.is_some_and(|t| t.elapsed() > STUCK) {
                    w.asked = None;
                    *n = n.saturating_sub(1);
                }
                if w.asked.is_some() || *n >= WINDOW || !self.online.contains(&w.from) {
                    continue;
                }
                w.asked = Some(Instant::now());
                if w.entry.size == 0 {
                    // An empty file has no payload to wait for.
                    empty.push((w.from.clone(), l.f.id.clone(), path.clone(), l.f.path.join(OWN).join("in")));
                    continue;
                }
                *n += 1;
                let mut np = packet("get", &l.f.id);
                np.set_string("path", path);
                np.set_string("hash", &w.entry.hash);
                asks.push((w.from.clone(), np));
            }
        }
        for (device, np) in asks {
            self.send(&device, np);
        }
        for (device, folder, path, dir) in empty {
            let tmp = dir.join("empty");
            let made = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&tmp, "")).and_then(|()| hash_file(&tmp));
            self.got(&device, &folder, &path, made.map(|hash| (tmp, hash)).map_err(|e| e.to_string()));
        }
    }

    // ---- hearing things ---------------------------------------------------------------------

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Up(device) => {
                self.online.insert(device.clone());
                for i in 0..self.folders.len() {
                    if self.folders[i].f.devices.contains(&device) {
                        self.scan_one(i);
                    }
                }
                self.tell_all(&device);
            }
            Msg::Down(device) => {
                self.online.remove(&device);
                for l in &mut self.folders {
                    l.wanted.retain(|_, w| w.from != device);
                    l.refused.remove(&device);
                }
            }
            Msg::Paired(ids) => {
                for i in (0..self.folders.len()).rev() {
                    let before = self.folders[i].f.devices.len();
                    self.folders[i].f.devices.retain(|d| ids.contains(d));
                    if self.folders[i].f.devices.is_empty() {
                        self.close(i);
                    } else if self.folders[i].f.devices.len() != before {
                        self.save_config();
                    }
                }
                self.left.retain(|(_, d)| ids.contains(d));
            }
            Msg::Add { device, path } => {
                if let Err(e) = self.add(device, path) {
                    self.events.push(format!("error sync-add: {e}"));
                }
            }
            Msg::Remove(id) => match self.folders.iter().position(|l| l.f.id == id) {
                Some(i) => {
                    for d in self.folders[i].f.devices.clone() {
                        self.send(&d, packet("leave", &id));
                        self.left.insert((id.clone(), d));
                    }
                    self.close(i);
                }
                None => self.events.push(format!("error sync-remove: no folder {id}")),
            },
            Msg::Place { id, path } => {
                let i = self.folders.iter().position(|l| l.f.id == id);
                if let Err(e) = i.ok_or(format!("no folder {id}")).and_then(|i| self.place(i, &path)) {
                    self.events.push(format!("error sync-place: {e}"));
                }
            }
            Msg::SetMode { id, mode } => match self.folders.iter().position(|l| l.f.id == id) {
                Some(i) => {
                    // What changed up to now still counts under the old mode.
                    self.scan_one(i);
                    self.folders[i].set_mode(mode, &self.me);
                    self.save_config();
                    self.meet(i);
                }
                None => self.events.push(format!("error sync-mode: no folder {id}")),
            },
            Msg::Packet(device, np) => self.packet(&device, &np),
            Msg::Got { device, folder, path, file } => self.got(&device, &folder, &path, file),
            Msg::Scan => {}
        }
    }

    fn packet(&mut self, device: &str, np: &NetworkPacket) {
        let id = np.get_string("folder", "");
        let op = np.get_string("op", "");
        let i = self.folders.iter().position(|l| l.f.id == id);
        if op == "offer" {
            return self.offered(device, id, i, &np.get_string("name", ""));
        }
        // Only the devices a folder is shared with get to do anything with it.
        let Some(i) = i.filter(|i| self.folders[*i].f.devices.contains(device)) else {
            if op == "left" {
                self.left.remove(&(id, device.to_string()));
                self.save_config();
            }
            return;
        };
        let path = np.get_string("path", "");
        match op.as_str() {
            "leave" => {
                self.folders[i].f.devices.remove(device);
                if self.folders[i].f.devices.is_empty() { self.close(i) } else { self.save_config() }
                self.send(device, packet("left", &id));
            }
            "tell" => self.tell(&self.folders[i], device, None),
            "refuse" => {
                self.folders[i].refused.insert(device.into());
            }
            "index" => {
                self.folders[i].refused.remove(device);
                let entries = np
                    .get_json_object("entries")
                    .and_then(|m| serde_json::from_value::<Index>(Value::Object(m.clone())).ok())
                    .unwrap_or_default();
                self.heard(device, i, entries);
            }
            "get" => {
                let l = &self.folders[i];
                let hash = np.get_string("hash", "");
                let same = l.index.get(&path).is_some_and(|e| !e.gone && e.hash == hash)
                    && l.check().is_ok()
                    && l.as_indexed(&path).unwrap_or(false)
                    && l.f.path.join(&path).is_file();
                let mut np = packet(if same { "file" } else { "none" }, &id);
                np.set_string("path", &path);
                if same {
                    let file = l.f.path.join(&path);
                    self.out.send(Out {
                        files: vec![(np, file)],
                        device: Some(device.into()),
                        ..Out::default()
                    });
                } else {
                    self.send(device, np);
                }
            }
            // It changed over there since: the new entry is on its way.
            "none" => {
                self.folders[i].wanted.remove(&path);
            }
            _ => {}
        }
    }

    fn offered(&mut self, device: &str, id: String, i: Option<usize>, name: &str) {
        if self.left.contains(&(id.clone(), device.to_string())) {
            return self.send(device, packet("leave", &id));
        }
        let known = match i {
            Some(i) if self.folders[i].f.devices.contains(device) => return,
            Some(_) => None, // Shared with another device: this one was never given it here.
            None if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) => None,
            None => {
                let name = klink_protocol::share::find_valid_non_existing_file_name(&[], name.trim_start_matches('.'));
                let path = free_name(&self.root.join(if name.is_empty() { "Folder" } else { &name }));
                let i = self.open(id.clone(), name, path, device.to_string()).ok();
                // Says that the folder is there now.
                i.inspect(|i| self.tell(&self.folders[*i], device, None))
            }
        };
        if known.is_none() {
            self.send(device, packet("refuse", &id));
        }
    }

    /// Another device's entries: what to take over, and what to ask for.
    fn heard(&mut self, device: &str, i: usize, entries: Index) {
        let l = &mut self.folders[i];
        if let Err(e) = l.check() {
            l.error = Some(e.code);
            return;
        }
        if l.f.mode == Mode::Send {
            return;
        }
        let all = if cfg!(any(target_os = "android", windows)) { spellings(&l.index) } else { HashMap::new() };
        let (mut changed, mut rescan) = (Vec::new(), false);
        for (path, theirs) in entries {
            let sound = theirs.gone || (theirs.hash.len() == 64 && theirs.hash.bytes().all(|b| b.is_ascii_hexdigit()));
            if safe_path(&path).is_none() || !sound {
                continue;
            }
            if theirs.gone && l.f.mode == Mode::Backup {
                l.wanted.remove(&path);
                continue;
            }
            match l.todo(&path, &theirs) {
                Todo::Nothing => {}
                Todo::Join => {
                    if let Some(e) = l.index.get_mut(&path) {
                        e.ver = joined(&e.ver, &theirs.ver);
                        l.dirty = true;
                    }
                    l.wanted.remove(&path);
                }
                _ if theirs.gone => {
                    l.wanted.remove(&path);
                    if let std::collections::btree_map::Entry::Vacant(e) = l.index.entry(path.clone()) {
                        e.insert(theirs);
                        l.dirty = true;
                        continue;
                    }
                    match l.remove(&path, &theirs) {
                        Ok(true) => changed.push(path),
                        Ok(false) => rescan = true,
                        Err(e) => l.error = Some(Failure::saving(&e, "cannot-save").code),
                    }
                }
                _ if clashes(&all, &path) => l.error = Some("cannot-save"),
                _ => {
                    let old = l.wanted.get(&path);
                    if old.is_none_or(|w| compare(&w.entry.ver, &theirs.ver) != Some(Ordering::Greater) && w.entry != theirs) {
                        l.wanted.insert(path, Wanted { from: device.into(), entry: theirs, asked: None, tries: 0 });
                    }
                }
            }
        }
        self.spread(i, &changed);
        if rescan {
            self.scan_one(i);
        }
    }

    fn got(&mut self, device: &str, folder: &str, path: &str, file: Result<(PathBuf, String), String>) {
        let me = self.me.clone();
        let l = self.folders.iter().position(|l| l.f.id == folder);
        let Some(i) = l.filter(|i| self.folders[*i].wanted.get(path).is_some_and(|w| w.from == device)) else {
            if let Ok((tmp, _)) = file {
                let _ = std::fs::remove_file(tmp);
            }
            return;
        };
        let l = &mut self.folders[i];
        let theirs = l.wanted[path].entry.clone();
        let mut rescan = false;
        let result = match &file {
            Err(e) => Err(Failure::new("connection-lost", e)),
            Ok((_, hash)) if *hash != theirs.hash => Err(Failure::fixed("incomplete", "wrong hash")),
            Ok((tmp, _)) => match l.check().map(|()| l.install(path, tmp, &theirs, &me)) {
                Err(e) => Err(e),
                Ok(Err(e)) => Err(Failure::saving(&e, "cannot-save")),
                Ok(Ok(done)) => {
                    rescan = !done;
                    Ok(())
                }
            },
        };
        if let Ok((tmp, _)) = &file {
            let _ = std::fs::remove_file(tmp); // there only when it was not put in place
        }
        match result {
            Ok(()) => {
                l.wanted.remove(path);
                self.spread(i, &[path.to_string()]);
            }
            Err(e) => {
                let w = l.wanted.get_mut(path).filter(|w| w.tries + 1 < TRIES);
                match w {
                    Some(w) => (w.asked, w.tries) = (None, w.tries + 1),
                    // Asked for again when the device tells its files the next time.
                    None => {
                        l.wanted.remove(path);
                        l.error = Some(e.code);
                        self.events.push(e.file_event("sync-failed", device, path));
                    }
                }
            }
        }
        if rescan {
            // Ours changed in the meantime: take that in, then hear theirs again.
            self.scan_one(i);
            self.heard(device, i, Index::from([(path.to_string(), theirs)]));
        }
    }
}

/// Where folders offered by other devices are made.
static ROOT: OnceLock<PathBuf> = OnceLock::new();
static ME: OnceLock<(PathBuf, String)> = OnceLock::new();

/// Set once at start: the config folder, this device's id and where offered folders go.
pub fn configure(dir: &Path, me: &str, root: &Path) {
    let _ = ME.set((dir.into(), me.into()));
    let _ = ROOT.set(root.into());
}

#[derive(Default)]
struct SyncPlugin {
    tx: Option<Sender<Msg>>,
    shared: Arc<Mutex<Shared>>,
    paired: Option<Vec<String>>,
    /// The payload of the packet that comes next is being read.
    taken: bool,
}

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(SyncPlugin::default())]
}

impl SyncPlugin {
    fn tell(&self, msg: Msg) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(msg);
        }
    }
}

async fn receive(mut payload: IncomingPayload, dir: PathBuf, size: i64) -> io::Result<(PathBuf, String)> {
    tokio::fs::create_dir_all(&dir).await?;
    let tmp = dir.join(uuid::Uuid::new_v4().simple().to_string());
    let result = async {
        let mut out = tokio::fs::File::create(&tmp).await?;
        let n = crate::share::copy_until_closed(&mut payload, &mut out).await?;
        // On disk before it takes another file's place.
        out.sync_all().await?;
        if i64::try_from(n).is_ok_and(|n| n == size) { Ok(()) } else { Err(io::Error::other(format!("{n} of {size} bytes"))) }
    }
    .await;
    let hashed = match result {
        Ok(()) => {
            let tmp = tmp.clone();
            tokio::task::spawn_blocking(move || hash_file(&tmp)).await.map_err(io::Error::other).flatten()
        }
        Err(e) => Err(e),
    };
    if hashed.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    Ok((tmp, hashed?))
}

impl Plugin for SyncPlugin {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SYNC]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SYNC]
    }

    fn start(&mut self, local: Local) {
        let (Some((dir, me)), Some(root)) = (ME.get(), ROOT.get()) else { return };
        let (tx, rx) = channel();
        let worker = Worker::new(dir, root, me, local, self.shared.clone());
        if std::thread::Builder::new().name("sync".into()).spawn(move || worker.run(rx)).is_ok() {
            self.tx = Some(tx);
        }
        if let Some(ids) = self.paired.clone() {
            self.tell(Msg::Paired(ids));
        }
    }

    fn devices(&mut self, paired: &[PairedDevice]) {
        let ids: Vec<String> = paired.iter().map(|d| d.id.clone()).collect();
        if self.paired.as_ref() != Some(&ids) {
            self.tell(Msg::Paired(ids.clone()));
            self.paired = Some(ids);
        }
    }

    fn loaded(&mut self, device: &str) -> Vec<NetworkPacket> {
        self.tell(Msg::Up(device.into()));
        vec![]
    }

    fn unloaded(&mut self, device: &str) {
        self.tell(Msg::Down(device.into()));
    }

    fn take_payload(&mut self, device: &str, np: &NetworkPacket, payload: IncomingPayload) -> Option<IncomingPayload> {
        let (folder, path) = (np.get_string("folder", ""), np.get_string("path", ""));
        let dir = {
            let s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            s.folders.get(&folder).filter(|(_, devices)| devices.contains(device)).map(|(p, _)| p.join(OWN).join("in"))
        };
        let (Some(dir), Some(tx)) = (dir, self.tx.clone()) else { return Some(payload) };
        self.taken = true;
        let (device, size) = (device.to_string(), np.payload_size());
        tokio::spawn(async move {
            let file = receive(payload, dir, size).await.map_err(|e| e.to_string());
            let _ = tx.send(Msg::Got { device, folder, path, file });
        });
        None
    }

    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.get_string("op", "") != "file" {
            self.tell(Msg::Packet(device.into(), np.clone()));
        } else if !std::mem::take(&mut self.taken) {
            // Its connection failed: said at once, so that it is asked for again.
            let (folder, path) = (np.get_string("folder", ""), np.get_string("path", ""));
            self.tell(Msg::Got { device: device.into(), folder, path, file: Err("no file came".into()) });
        }
        Out::default()
    }

    fn local(&mut self, msg: LocalMsg) -> Out {
        msg.downcast::<Out>().map(|o| *o).unwrap_or_default()
    }

    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let ok = Some(Ok((Target::Local, Out::default())));
        match w {
            "sync-folders" => {
                let s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
                Some(Ok((Target::Local, Out::event(s.listing.clone()))))
            }
            "sync-now" => {
                self.tell(Msg::Scan);
                ok
            }
            "sync-add" => {
                let (device, path) = word(rest);
                let ids = self.paired.iter().flatten().filter(|d| !device.is_empty() && d.starts_with(device));
                match ids.collect::<Vec<_>>()[..] {
                    [id] if !path.is_empty() => {
                        self.tell(Msg::Add { device: id.clone(), path: crate::control::text_arg(path).into() });
                        ok
                    }
                    [_] | [] => Some(Err("usage: sync-add <paired device> <folder>".into())),
                    _ => Some(Err(format!("ambiguous device {device}"))),
                }
            }
            "sync-place" => {
                let (id, path) = word(rest);
                if path.is_empty() {
                    return Some(Err("usage: sync-place <folder id> <folder>".into()));
                }
                self.tell(Msg::Place { id: id.into(), path: crate::control::text_arg(path).into() });
                ok
            }
            "sync-mode" => {
                let (id, mode) = word(rest);
                let mode = match mode.trim() {
                    "both" => Mode::Both,
                    "send" => Mode::Send,
                    "backup" => Mode::Backup,
                    _ => return Some(Err("usage: sync-mode <folder id> both|send|backup".into())),
                };
                self.tell(Msg::SetMode { id: id.into(), mode });
                ok
            }
            "sync-remove" => {
                self.tell(Msg::Remove(rest.trim().into()));
                ok
            }
            _ => None,
        }
    }

    fn usage(&self) -> &'static [&'static str] {
        &["sync-folders", "sync-add <device> <folder>", "sync-place <folder id> <folder>   (keep it there on this device)",
            "sync-mode <folder id> both|send|backup", "sync-remove <folder id>", "sync-now"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(hash: &str, mtime: i64, ver: &[(&str, u64)]) -> Entry {
        let ver = ver.iter().map(|(k, n)| (k.to_string(), *n)).collect();
        Entry { hash: hash.into(), size: 1, mtime, gone: hash.is_empty(), ver }
    }

    #[test]
    fn both_sides_decide_alike() {
        let base = entry("a", 1, &[("x", 1)]);
        let newer = entry("b", 2, &[("x", 1), ("y", 1)]);
        assert_eq!(decide(None, &base), Todo::Take);
        assert_eq!(decide(Some(&base), &base), Todo::Nothing);
        assert_eq!(decide(Some(&base), &newer), Todo::Take);
        assert_eq!(decide(Some(&newer), &base), Todo::Nothing);

        // Changed on both sides: exactly one side takes the other's, and keeps its own.
        let (a, b) = (entry("a", 5, &[("x", 2)]), entry("b", 9, &[("x", 1), ("y", 1)]));
        assert_eq!((decide(Some(&a), &b), decide(Some(&b), &a)), (Todo::TakeAndKeepOurs, Todo::Nothing));
        // Changed to the same thing, or deleted on both sides.
        let same = entry("a", 9, &[("y", 1)]);
        assert_eq!((decide(Some(&a), &same), decide(Some(&same), &a)), (Todo::Join, Todo::Join));
        let (g1, g2) = (entry("", 5, &[("x", 2)]), entry("", 9, &[("y", 1)]));
        assert_eq!(decide(Some(&g1), &g2), Todo::Join);
        // Changed here, deleted there: the change stays and comes back there.
        assert_eq!((decide(Some(&a), &g2), decide(Some(&g2), &a)), (Todo::Nothing, Todo::Take));
        // Deleted there, untouched here.
        assert_eq!(decide(Some(&base), &entry("", 9, &[("x", 1), ("y", 1)])), Todo::Take);
    }

    #[test]
    fn paths_stay_inside() {
        for bad in ["", "/etc/passwd", "../a", "a/../../b", "a//b", "./a", "a/.", ".knit-sync/id", ".Knit-Sync/x", "a\0"] {
            assert_eq!(safe_path(bad), None, "{bad:?}");
        }
        assert_eq!(safe_path("a b/.hidden/c.txt"), Some("a b/.hidden/c.txt".into()));

        let index = Index::from([("Dir/a.txt".into(), entry("a", 1, &[])), ("gone.txt".into(), entry("", 1, &[]))]);
        let all = spellings(&index);
        assert!(clashes(&all, "Dir/A.txt") && clashes(&all, "dir/b.txt"));
        assert!(!clashes(&all, "Dir/b.txt") && !clashes(&all, "Dir/a.txt") && !clashes(&all, "Gone.txt"));
    }

    struct Side(Live, String);

    impl Side {
        fn new(name: &str) -> Side {
            let path = std::env::temp_dir().join(format!("klink-sync-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join(OWN)).unwrap();
            std::fs::write(path.join(OWN).join("id"), "f").unwrap();
            let f = Folder { id: "f".into(), name: "f".into(), path, devices: BTreeSet::new(), mode: Mode::Both };
            Side(Live::new(f, Index::new()), name.into())
        }
        /// Writes a file with a time old enough to count as finished.
        fn write(&self, path: &str, text: &str, age_secs: u64) {
            let full = self.0.f.path.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(&full, text).unwrap();
            let f = std::fs::File::options().write(true).open(full).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(age_secs)).unwrap();
        }
        fn read(&self, path: &str) -> Option<String> {
            std::fs::read_to_string(self.0.f.path.join(path)).ok()
        }
        fn files(&self) -> Vec<String> {
            let mut out = Vec::new();
            walk(&self.0.f.path, "", &mut out).unwrap();
            let mut names: Vec<_> = out.into_iter().map(|f| f.0).collect();
            names.sort();
            names
        }
        /// Takes everything from `other` the way the worker does, without the network.
        fn pull(&mut self, other: &Side) {
            for (path, theirs) in other.0.index.clone() {
                if self.0.f.mode == Mode::Backup && theirs.gone {
                    continue;
                }
                match self.0.todo(&path, &theirs) {
                    Todo::Nothing => {}
                    Todo::Join => {
                        let e = self.0.index.get_mut(&path).unwrap();
                        e.ver = joined(&e.ver, &theirs.ver);
                    }
                    _ if theirs.gone => assert!(self.0.remove(&path, &theirs).unwrap()),
                    _ => {
                        let tmp = self.0.own().join("tmp");
                        std::fs::copy(other.0.f.path.join(&path), &tmp).unwrap();
                        assert!(self.0.install(&path, &tmp, &theirs, &self.1).unwrap());
                    }
                }
            }
        }
        fn scan(&mut self) -> Vec<String> {
            let mut c = self.0.scan(&self.1).unwrap();
            c.sort();
            c
        }
    }

    fn sync(a: &mut Side, b: &mut Side) {
        for _ in 0..2 {
            a.scan();
            b.scan();
            b.pull(a);
            a.pull(b);
        }
        assert_eq!(a.files(), b.files());
        for f in a.files() {
            assert_eq!(a.read(&f), b.read(&f), "{f}");
        }
        assert!(a.scan().is_empty() && b.scan().is_empty(), "settled: nothing more to send");
    }

    #[test]
    fn changes_deletions_and_conflicts_lose_nothing() {
        let (mut a, mut b) = (Side::new("aaaa"), Side::new("bbbb"));
        a.write("one.txt", "one", 100);
        a.write("sub/two.txt", "two", 100);
        b.write("three.txt", "three", 100);
        sync(&mut a, &mut b);
        assert_eq!(a.files(), ["one.txt", "sub/two.txt", "three.txt"]);

        // A change, and a deletion that takes its folder along.
        a.write("one.txt", "one, changed", 50);
        std::fs::remove_dir_all(a.0.f.path.join("sub")).unwrap();
        sync(&mut a, &mut b);
        assert_eq!(b.read("one.txt").unwrap(), "one, changed");
        assert!(!b.0.f.path.join("sub").exists());
        let trash = b.0.own().join("trash").join(today());
        assert_eq!(std::fs::read_to_string(trash.join("sub/two.txt")).unwrap(), "two");
        assert_eq!(std::fs::read_to_string(trash.join("one.txt")).unwrap(), "one");

        // Changed on both sides: the newer stays, the older is kept beside it, on both.
        a.write("one.txt", "from a", 40);
        b.write("one.txt", "from b", 30);
        sync(&mut a, &mut b);
        assert_eq!(a.read("one.txt").unwrap(), "from b");
        assert_eq!(b.read(&format!("one (conflict {} aaaa).txt", today())).unwrap(), "from a");

        // Deleted on one side, changed on the other: the change comes back.
        std::fs::remove_file(a.0.f.path.join("three.txt")).unwrap();
        b.write("three.txt", "three, changed", 20);
        sync(&mut a, &mut b);
        assert_eq!(a.read("three.txt").unwrap(), "three, changed");

        // One side's index is lost: nothing old comes back over something new.
        a.write("one.txt", "newest", 10);
        // Changes are counted by the clock: not in the same millisecond as the last one.
        std::thread::sleep(Duration::from_millis(5));
        a.0.index.clear();
        sync(&mut a, &mut b);
        assert_eq!(b.read("one.txt").unwrap(), "newest");
        for s in [a, b] {
            std::fs::remove_dir_all(&s.0.f.path).unwrap();
        }
    }

    #[test]
    fn a_backup_keeps_everything() {
        let (mut a, mut b) = (Side::new("phone"), Side::new("backup"));
        a.write("one.jpg", "one", 100);
        a.write("two.jpg", "two", 100);
        b.0.set_mode(Mode::Backup, "backup");
        a.scan();
        b.pull(&a);
        // Deleted on the phone: stays. Edited in both: both are kept, though the backup's is newer.
        std::fs::remove_file(a.0.f.path.join("one.jpg")).unwrap();
        a.write("two.jpg", "two, phone", 50);
        b.write("two.jpg", "two, here", 20);
        a.scan();
        b.scan();
        b.pull(&a);
        assert_eq!((b.read("one.jpg").unwrap(), b.read("two.jpg").unwrap()), ("one".into(), "two, phone".into()));
        assert_eq!(b.files().len(), 3);
        // Deleted from the backup, then both ways again: nothing is deleted anywhere.
        std::fs::remove_file(b.0.f.path.join("two.jpg")).unwrap();
        b.scan();
        b.0.set_mode(Mode::Both, "backup");
        sync(&mut a, &mut b);
        assert_eq!(a.read("one.jpg").unwrap(), "one");
        assert_eq!(b.read("two.jpg").unwrap(), "two, phone");
        for s in [a, b] {
            std::fs::remove_dir_all(&s.0.f.path).unwrap();
        }
    }

    #[test]
    fn windows_paths_are_the_usual_ones() {
        for (long, short) in
            [(r"\\?\D:\My notes", r"D:\My notes"), (r"\\?\UNC\nas\share", r"\\nas\share"), ("/home/a", "/home/a")]
        {
            assert_eq!(usual(long.into()), PathBuf::from(short));
        }
    }

    #[test]
    fn a_folder_that_went_away_is_not_a_deletion() {
        let mut a = Side::new("away");
        a.write("one.txt", "one", 100);
        assert_eq!(a.scan(), ["one.txt"]);
        let elsewhere = a.0.f.path.with_extension("unmounted");
        std::fs::rename(&a.0.f.path, &elsewhere).unwrap();
        assert_eq!(a.0.scan("away").unwrap_err().code, "unreadable");
        // An empty mount point in its place.
        std::fs::create_dir(&a.0.f.path).unwrap();
        assert!(a.0.scan("away").is_err());
        assert!(!a.0.index["one.txt"].gone);
        std::fs::remove_dir(&a.0.f.path).unwrap();
        std::fs::rename(&elsewhere, &a.0.f.path).unwrap();
        assert!(a.scan().is_empty());

        // Written a moment ago: not yet. And a file changed since the scan is not replaced.
        a.write("two.txt", "tw", 0);
        assert!(a.scan().is_empty() && a.0.unsettled);
        a.write("one.txt", "one, edited", 5);
        let tmp = a.0.own().join("tmp");
        std::fs::write(&tmp, "theirs").unwrap();
        let theirs = entry("b", now_ms(), &[("away", u64::MAX), ("p", 1)]);
        assert!(!a.0.install("one.txt", &tmp, &theirs, "away").unwrap());
        assert!(!a.0.remove("one.txt", &entry("", 1, &[("away", u64::MAX)])).unwrap());
        assert_eq!(a.read("one.txt").unwrap(), "one, edited");
        // Not through a link that leads out of the folder.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(std::env::temp_dir(), a.0.f.path.join("out")).unwrap();
            assert!(a.0.install("out/evil", &tmp, &theirs, "away").is_err());
        }
        std::fs::remove_dir_all(&a.0.f.path).unwrap();
    }
}
