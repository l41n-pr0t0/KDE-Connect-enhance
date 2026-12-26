//! The clipboard beyond KDE Connect's text packets (ADR-051): a history both sides keep, images,
//! and watching this computer's clipboard so that what is copied goes out by itself.
//!
//! - History: the last texts and images copied on either side, in `clips.json` (and `clips/` for
//!   the images) in the config folder, readable only by this user. What password managers mark
//!   as secret never gets in. Texts travel as ordinary clipboard packets; on connecting, both
//!   sides swap their histories and the newest change of each entry wins. A deleted entry stays
//!   as a tombstone, so the other side drops it too.
//! - Images: a PNG as a payload, named by its hash.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use klink_protocol::NetworkPacket;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::lan::IncomingPayload;
use crate::more::{Clip, Local, LocalMsg, Out, Plugin, Target, json};

pub const PACKET_TYPE_IMAGE: &str = "kdeconnect.klink.clipboard.image";
pub const PACKET_TYPE_HISTORY: &str = "kdeconnect.klink.clipboard.history";
pub const PACKET_TYPE_PREFS: &str = "kdeconnect.klink.clipboard.prefs";

const MAX_ITEMS: usize = 50;
const MAX_IMAGES: usize = 10;
const MAX_TOMBSTONES: usize = 200;
/// Longer texts are shared but not remembered.
const MAX_TEXT: usize = 16 * 1024;
const MAX_HTML: usize = 64 * 1024;
const MAX_IMAGE: u64 = 32 * 1024 * 1024;
/// A deletion also covers copies stamped this much later, as two devices' clocks differ a little.
const CLOCK_SLACK: i64 = 120_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SyncMode {
    #[default]
    Auto,
    Manual,
}

impl SyncMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SyncMode::Auto => "auto",
            SyncMode::Manual => "manual",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(SyncMode::Auto),
            "manual" => Some(SyncMode::Manual),
            _ => None,
        }
    }
}

/// Direction from *this* device's perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SyncDir {
    #[default]
    Both,
    /// Only this device -> peer.
    Send,
    /// Only peer -> this device.
    Receive,
}

impl SyncDir {
    pub fn as_str(self) -> &'static str {
        match self {
            SyncDir::Both => "both",
            SyncDir::Send => "send",
            SyncDir::Receive => "receive",
        }
    }
    pub fn flip(self) -> Self {
        match self {
            SyncDir::Both => SyncDir::Both,
            SyncDir::Send => SyncDir::Receive,
            SyncDir::Receive => SyncDir::Send,
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "both" => Some(SyncDir::Both),
            "send" => Some(SyncDir::Send),
            "receive" => Some(SyncDir::Receive),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ClipPrefs {
    #[serde(default)]
    pub mode: SyncMode,
    #[serde(default)]
    pub direction: SyncDir,
    #[serde(default)]
    pub at: i64,
}

impl ClipPrefs {
    pub fn can_auto_send(self) -> bool {
        self.mode == SyncMode::Auto && self.direction != SyncDir::Receive
    }
    pub fn can_receive(self) -> bool {
        self.direction != SyncDir::Send
    }
    pub fn can_auto_receive(self) -> bool {
        self.mode == SyncMode::Auto && self.can_receive()
    }
    pub fn line(self, device: &str) -> String {
        format!("clip-prefs {device} mode={} direction={}", self.mode.as_str(), self.direction.as_str())
    }
    fn packet(self) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_PREFS);
        np.set_string("mode", self.mode.as_str());
        np.set_string("direction", self.direction.as_str());
        np.set_long("at", self.at);
        np
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub key: String,
    /// When it was last copied or deleted (unix milliseconds).
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

#[derive(Default)]
struct Clips {
    dir: Option<PathBuf>,
    /// Newest first. No text and not gone: an image, in `clips/<key>.png`.
    items: Vec<Item>,
    /// Per-device sync mode and direction, persisted in `clips-prefs.json`.
    prefs: std::collections::BTreeMap<String, ClipPrefs>,
    /// What the clipboard holds now, as far as this client knows.
    current: String,
}

fn key_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn valid_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

impl Clips {
    fn open(dir: &Path) -> Clips {
        let items = std::fs::read(dir.join("clips.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let prefs = std::fs::read(dir.join("clips-prefs.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Clips { dir: Some(dir.to_path_buf()), items, prefs, current: String::new() }
    }

    fn save_prefs(&self) {
        if let Some(dir) = &self.dir
            && let Err(e) = write_private(&dir.join("clips-prefs.json"), &serde_json::to_vec(&self.prefs).unwrap_or_default())
        {
            eprintln!("clips-prefs.json: {e}");
        }
    }

    fn prefs_of(&self, device: &str) -> ClipPrefs {
        self.prefs.get(device).copied().unwrap_or_default()
    }

    fn image(&self, key: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join("clips").join(format!("{key}.png")))
    }

    /// Puts an entry in its place by time, drops what is over the limits, and saves.
    fn put(&mut self, item: Item) {
        self.items.retain(|i| i.key != item.key);
        self.items.push(item);
        self.items.sort_by_key(|i| std::cmp::Reverse(i.at));
        let (mut live, mut images, mut gone) = (0, 0, 0);
        let mut dropped = Vec::new();
        self.items.retain(|i| {
            let image = !i.gone && i.text.is_none();
            let n = if i.gone { &mut gone } else { &mut live };
            *n += 1;
            let mut keep = *n <= if i.gone { MAX_TOMBSTONES } else { MAX_ITEMS };
            if image {
                images += 1;
                keep &= images <= MAX_IMAGES;
            }
            if !keep || i.gone {
                dropped.push(i.key.clone());
            }
            keep
        });
        for path in dropped.iter().filter_map(|k| self.image(k)) {
            let _ = std::fs::remove_file(path);
        }
        if let Some(dir) = &self.dir
            && let Err(e) = write_private(&dir.join("clips.json"), &serde_json::to_vec(&self.items).unwrap_or_default())
        {
            eprintln!("clips.json: {e}");
        }
    }

    /// A text that is now on the clipboard, copied here or on another device.
    #[cfg(test)]
    fn note(&mut self, text: &str, now: i64) -> bool {
        self.note_html(text, None, now)
    }

    fn note_html(&mut self, text: &str, html: Option<&str>, now: i64) -> bool {
        self.current = key_of(text.as_bytes());
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return false;
        }
        let html = html
            .filter(|h| !h.is_empty() && h.len() <= MAX_HTML)
            .map(str::to_string)
            .or_else(|| self.items.iter().find(|i| i.key == self.current && !i.gone).and_then(|i| i.html.clone()));
        self.put(Item { key: self.current.clone(), at: now, text: Some(text.into()), html, gone: false });
        true
    }

    fn note_image(&mut self, key: &str, now: i64) {
        self.current = key.into();
        self.put(Item { key: key.into(), at: now, text: None, html: None, gone: false });
    }

    /// Deletes one entry, or all of them; returns the tombstones for the other devices.
    fn delete(&mut self, key: Option<&str>, now: i64) -> Vec<Item> {
        let gone: Vec<Item> = self
            .items
            .iter()
            .filter(|i| !i.gone && key.is_none_or(|k| k == i.key))
            .map(|i| Item { key: i.key.clone(), at: now.max(i.at + 1), text: None, html: None, gone: true })
            .collect();
        for g in &gone {
            self.put(g.clone());
        }
        gone
    }

    /// Takes another device's history in: the newest change of each entry wins.
    fn merge(&mut self, theirs: Vec<Item>, now: i64) -> bool {
        let mut changed = false;
        for mut t in theirs {
            t.at = t.at.min(now);
            let sound = match &t.text {
                Some(text) => !t.gone && text.len() <= MAX_TEXT && key_of(text.as_bytes()) == t.key,
                None => t.gone && valid_key(&t.key),
            };
            let mine = self.items.iter().find(|i| i.key == t.key);
            let newer = match mine {
                None => true,
                Some(m) if m.gone == t.gone => false,
                Some(m) if t.gone => t.at + CLOCK_SLACK >= m.at,
                Some(m) => t.at > m.at + CLOCK_SLACK,
            };
            if sound && newer {
                self.put(t);
                changed = true;
            }
        }
        changed
    }

    fn packet(items: &[Item]) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_HISTORY);
        np.set_json("items", serde_json::to_value(items).ok());
        np
    }

    /// What `clips` prints: the entries, newest first, images as a path.
    fn listing(&self) -> String {
        let list: Vec<_> = self
            .items
            .iter()
            .filter(|i| !i.gone)
            .map(|i| match &i.text {
                Some(t) => match &i.html {
                    Some(h) => serde_json::json!({ "key": i.key, "at": i.at, "text": t, "html": h }),
                    None => serde_json::json!({ "key": i.key, "at": i.at, "text": t }),
                },
                None => serde_json::json!({ "key": i.key, "at": i.at, "image": self.image(&i.key) }),
            })
            .collect();
        format!("clips {}", serde_json::Value::from(list))
    }
}

/// Writes a file only this user can read, through a temporary one.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(&tmp)?.write_all(bytes)?;
    std::fs::rename(tmp, path)
}

fn state() -> MutexGuard<'static, Clips> {
    static S: OnceLock<Mutex<Clips>> = OnceLock::new();
    S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the history from the config folder.
pub fn load(dir: &Path) {
    *state() = Clips::open(dir);
}

/// A text went onto the clipboard, from here or from another device.
pub fn note(text: &str) {
    note_html(text, None);
}

pub fn note_html(text: &str, html: Option<&str>) {
    if state().note_html(text, html, now()) {
        crate::core::emit("clips-changed".into());
    }
}

pub fn prefs(device: &str) -> ClipPrefs {
    state().prefs_of(device)
}

pub fn can_auto_send(device: &str) -> bool {
    prefs(device).can_auto_send()
}

pub fn can_receive(device: &str) -> bool {
    prefs(device).can_receive()
}

enum Msg {
    /// Copied on this computer.
    Text(String, Option<String>),
    Image(Vec<u8>),
    /// An image from a device, saved in the history's folder.
    Received(String, String, bool),
}

/// Saves an image in the history's folder: returns its key and file.
fn save_image(png: &[u8]) -> io::Result<(String, PathBuf)> {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") || png.len() as u64 > MAX_IMAGE {
        return Err(io::Error::other("not a PNG image of at most 32 MB"));
    }
    let key = key_of(png);
    let path = state().image(&key).ok_or(io::Error::other("no config folder"))?;
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    write_private(&path, png)?;
    Ok((key, path))
}

/// Keeps an image copied here: returns its key and file, or `None` when it is the current one.
fn keep_image(png: &[u8]) -> io::Result<Option<(String, PathBuf)>> {
    if state().current == key_of(png) {
        return Ok(None);
    }
    let (key, path) = save_image(png)?;
    state().note_image(&key, now());
    Ok(Some((key, path)))
}

/// `clip-send <device> <key | "text" | png file>`: puts one thing on that device's clipboard,
/// also when it was sent before, and leaves this one's as it is.
fn send_to(what: &str) -> Result<Out, String> {
    let text_out = |text: &str, html: Option<&str>| Out {
        send: vec![crate::plugins::clipboard_packet_with_html(text, html, true)],
        events: vec!["clips-changed".into()],
        ..Out::default()
    };
    let mut s = state();
    if what.starts_with('"') {
        let (text, html) = crate::clips::parse_clip_arg(what);
        let current = s.current.clone();
        s.note_html(&text, html.as_deref(), now());
        s.current = current;
        return Ok(text_out(&text, html.as_deref()));
    }
    if valid_key(what) {
        let item = s.items.iter().find(|i| i.key == what && !i.gone).ok_or("clip-send: no such entry")?;
        return match (&item.text, s.image(what)) {
            (Some(text), _) => Ok(text_out(text, item.html.as_deref())),
            (None, Some(path)) => Ok(Out { clip: None, ..image_out_manual(what, path, true) }),
            (None, None) => Err("no config folder".into()),
        };
    }
    drop(s);
    let (key, path) = std::fs::read(what).and_then(|png| save_image(&png)).map_err(|e| format!("clip-send: {e}"))?;
    state().put(Item { key: key.clone(), at: now(), text: None, html: None, gone: false });
    Ok(Out { clip: None, ..image_out_manual(&key, path, true) })
}

/// Parses `"<text>" [html="<html">]` (or raw unquoted text) into `(text, optional html)`.
pub fn parse_clip_arg(rest: &str) -> (String, Option<String>) {
    let trimmed = rest.trim_start();
    if !trimmed.starts_with('"') {
        return (rest.to_string(), None);
    }
    let mut de = serde_json::Deserializer::from_str(trimmed).into_iter::<String>();
    let Some(Ok(text)) = de.next() else {
        return (crate::control::text_arg(trimmed), None);
    };
    let tail = trimmed[de.byte_offset()..].trim_start();
    let html = tail
        .strip_prefix("html=")
        .map(crate::control::text_arg)
        .filter(|h| !h.is_empty());
    (text, html)
}

fn image_out(key: &str, path: PathBuf) -> Out {
    image_out_manual(key, path, false)
}

fn image_out_manual(key: &str, path: PathBuf, manual: bool) -> Out {
    let mut np = NetworkPacket::new(PACKET_TYPE_IMAGE);
    np.set_string("key", key);
    if manual {
        np.set_boolean("manual", true);
    }
    Out { files: vec![(np, path)], clip: Some(Clip::Image), events: vec!["clips-changed".into()], ..Out::default() }
}

async fn receive_image(payload: IncomingPayload, key: &str) -> io::Result<()> {
    use tokio::io::AsyncReadExt;
    let mut png = Vec::new();
    crate::share::copy_until_closed(&mut payload.take(MAX_IMAGE + 1), &mut png).await?;
    if key_of(&png) != key || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(io::Error::other("the image did not arrive whole"));
    }
    let path = state().image(key).ok_or(io::Error::other("no config folder"))?;
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    write_private(&path, &png)
}

#[derive(Default)]
struct ClipsPlugin {
    local: Option<Local>,
}

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(ClipsPlugin::default())]
}

impl Plugin for ClipsPlugin {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_HISTORY, PACKET_TYPE_IMAGE, PACKET_TYPE_PREFS]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_HISTORY, PACKET_TYPE_IMAGE, PACKET_TYPE_PREFS]
    }

    fn loaded(&mut self, device: &str) -> Vec<NetworkPacket> {
        let s = state();
        let pref = s.prefs_of(device);
        let mut out = Vec::new();
        if pref.at > 0 {
            out.push(pref.packet());
        }
        if pref.can_auto_send() {
            let items: Vec<Item> = s.items.iter().filter(|i| i.gone || i.text.is_some()).cloned().collect();
            if !items.is_empty() {
                out.push(Clips::packet(&items));
            }
        }
        drop(s);
        crate::core::emit(pref.line(device));
        out
    }

    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.r#type == PACKET_TYPE_PREFS {
            let Some(mode) = SyncMode::parse(&np.get_string("mode", "")) else { return Out::default() };
            let Some(dir) = SyncDir::parse(&np.get_string("direction", "")) else { return Out::default() };
            let at = np.get_long("at", 0).min(now());
            let mut s = state();
            let cur = s.prefs_of(device);
            if at < cur.at {
                return Out::default();
            }
            let updated = ClipPrefs { mode, direction: dir.flip(), at };
            s.prefs.insert(device.to_string(), updated);
            s.save_prefs();
            return Out::event(updated.line(device));
        }
        if np.r#type != PACKET_TYPE_HISTORY {
            return Out::default();
        }
        if !can_receive(device) {
            return Out::default();
        }
        let theirs = np
            .get_json_array("items")
            .and_then(|a| serde_json::from_value(serde_json::Value::from(a.to_vec())).ok())
            .unwrap_or_default();
        if state().merge(theirs, now()) { Out::event("clips-changed".into()) } else { Out::default() }
    }

    fn take_payload(&mut self, device: &str, np: &NetworkPacket, payload: IncomingPayload) -> Option<IncomingPayload> {
        let (key, size) = (np.get_string("key", ""), np.payload_size());
        let manual = np.get_boolean("manual", false);
        let Some(local) = self.local.clone() else { return Some(payload) };
        if np.r#type != PACKET_TYPE_IMAGE || !valid_key(&key) || size > MAX_IMAGE as i64 {
            return Some(payload);
        }
        if !can_receive(device) {
            return None;
        }
        let device = device.to_string();
        tokio::spawn(async move {
            match receive_image(payload, &key).await {
                Ok(()) => {
                    local.send(Msg::Received(device, key, manual));
                }
                Err(e) => crate::core::emit(format!("error clip-image {device}: {e}")),
            }
        });
        None
    }

    fn command(&mut self, word: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let rest = rest.trim();
        let local = |out| Some(Ok((Target::Local, out)));
        match word {
            "clips" => local(Out::event(state().listing())),
            "clip-prefs" => {
                let mut parts = rest.split_whitespace();
                let Some(device) = parts.next() else {
                    return Some(Err("usage: clip-prefs <device> [mode=auto|manual] [direction=both|send|receive]".into()));
                };
                let updates: Vec<&str> = parts.collect();
                let mut s = state();
                let mut pref = s.prefs_of(device);
                if updates.is_empty() {
                    return local(Out::event(pref.line(device)));
                }
                for u in updates {
                    if let Some(m) = u.strip_prefix("mode=") {
                        let Some(parsed) = SyncMode::parse(m) else {
                            return Some(Err(format!("bad mode: {m} (auto or manual)")));
                        };
                        pref.mode = parsed;
                    } else if let Some(d) = u.strip_prefix("direction=") {
                        let Some(parsed) = SyncDir::parse(d) else {
                            return Some(Err(format!("bad direction: {d} (both, send or receive)")));
                        };
                        pref.direction = parsed;
                    } else {
                        return Some(Err("usage: clip-prefs <device> [mode=auto|manual] [direction=both|send|receive]".into()));
                    }
                }
                pref.at = now().max(pref.at + 1);
                s.prefs.insert(device.to_string(), pref);
                s.save_prefs();
                let line = pref.line(device);
                local(Out { to: vec![(device.to_string(), pref.packet())], events: vec![line], ..Out::default() })
            }
            "clip-image" => match std::fs::read(rest).and_then(|png| keep_image(&png)) {
                Ok(Some((key, path))) => Some(Ok((Target::AllPaired, image_out(&key, path)))),
                Ok(None) => local(Out::default()),
                Err(e) => Some(Err(format!("clip-image: {e}"))),
            },
            "clip-send" => {
                let Some((device, what)) = rest.split_once(' ') else {
                    return Some(Err("usage: clip-send <device> <key | \"text\" [html=\"...\"] | png file>".into()));
                };
                Some(send_to(what.trim()).map(|out| (Target::Device(device.into()), out)))
            }
            "clip-use" => {
                let s = state();
                let Some(item) = s.items.iter().find(|i| i.key == rest && !i.gone).cloned() else {
                    return Some(Err("usage: clip-use <key of a clips entry>".into()));
                };
                let path = s.image(&item.key);
                drop(s);
                // The phone app sets Android's clipboard itself.
                let set = |r: Result<(), String>| if cfg!(target_os = "android") { Ok(()) } else { r };
                match (item.text, item.html, path) {
                    (Some(text), html, _) => match set(crate::session::set_clipboard(&text)) {
                        Ok(()) => local(Out { clip: Some(Clip::Text(text, html)), ..Out::default() }),
                        Err(e) => Some(Err(e)),
                    },
                    (None, _, Some(path)) => match set(crate::session::set_clipboard_image(&path)) {
                        Ok(()) => {
                            state().note_image(&item.key, now());
                            Some(Ok((Target::AllPaired, image_out(&item.key, path))))
                        }
                        Err(e) => Some(Err(e)),
                    },
                    (None, _, None) => Some(Err("no config folder".into())),
                }
            }
            "clip-delete" | "clip-clear" => {
                let gone = state().delete((word == "clip-delete").then_some(rest), now());
                if gone.is_empty() {
                    return local(Out::default());
                }
                let events = vec!["clips-changed".into()];
                Some(Ok((Target::AllPaired, Out { broadcast: vec![Clips::packet(&gone)], events, ..Out::default() })))
            }
            _ => None,
        }
    }

    fn usage(&self) -> &'static [&'static str] {
        &["clips", "clip-prefs <device> [mode=auto|manual] [direction=both|send|receive]", "clip-image <png file>", "clip-send <device> <key | \"text\" [html=\"...\"] | png file>", "clip-use <key>", "clip-delete <key>", "clip-clear"]
    }

    fn start(&mut self, local: Local) {
        #[cfg(not(target_os = "android"))]
        watch::start(local.clone());
        self.local = Some(local);
    }

    fn local(&mut self, msg: LocalMsg) -> Out {
        match msg.downcast::<Msg>().map(|m| *m) {
            Ok(Msg::Text(text, html)) => Out { clip: Some(Clip::Text(text, html)), ..Out::default() },
            Ok(Msg::Image(png)) => match keep_image(&png) {
                Ok(Some((key, path))) => image_out(&key, path),
                Ok(None) => Out::default(),
                Err(e) => Out::event(format!("error clip-image: {e}")),
            },
            Ok(Msg::Received(device, key, manual)) => {
                let pref = prefs(&device);
                if !pref.can_receive() {
                    return Out::default();
                }
                let mut s = state();
                s.note_image(&key, now());
                let Some(path) = s.image(&key) else { return Out::default() };
                drop(s);
                let apply = pref.can_auto_receive() || manual;
                let mut events = vec!["clips-changed".into()];
                if apply {
                    events.insert(0, format!("clip-image {device} {}", json(&path.to_string_lossy())));
                    if !cfg!(target_os = "android")
                        && let Err(e) = crate::session::set_clipboard_image(&path)
                    {
                        events.push(format!("error clip-image {device} {}", json(&e)));
                    }
                    Out { events, clip: Some(Clip::Image), ..Out::default() }
                } else {
                    Out { events, ..Out::default() }
                }
            }
            Err(_) => Out::default(),
        }
    }
}

/// Stops the clipboard watcher's helper program.
pub fn shutdown() {
    #[cfg(all(unix, not(target_os = "android")))]
    watch::stop();
}

/// Watching the Linux clipboard: `wl-paste --watch` on Wayland, XFixes on X11.
#[cfg(all(unix, not(target_os = "android")))]
mod watch {
    use std::io::BufRead;
    use std::process::{Child, Command, Stdio};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use super::{Local, MAX_IMAGE, Msg};

    static CHILD: Mutex<Option<Child>> = Mutex::new(None);

    pub fn stop() {
        if let Some(mut c) = CHILD.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    pub fn start(local: Local) {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        if !wayland && std::env::var_os("DISPLAY").is_none() {
            return;
        }
        let _ = std::thread::Builder::new().name("clipboard".into()).spawn(move || {
            loop {
                let started = Instant::now();
                let end = if wayland { wl_watch(&local) } else { x11_watch(&local) };
                // Gone at once: this desktop (GNOME, say) lets no program watch the clipboard.
                if started.elapsed() < Duration::from_secs(5) {
                    let why = end.err().unwrap_or_else(|| "this desktop does not allow it".into());
                    return crate::core::emit(format!("clipboard-not-watched {}", crate::more::json(&why)));
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        });
    }

    fn wl_watch(local: &Local) -> Result<(), String> {
        let mut child = Command::new("wl-paste")
            .args(["--watch", "echo"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("wl-paste: {e}"))?;
        let out = child.stdout.take().ok_or("wl-paste: no output")?;
        *CHILD.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
        let started = Instant::now();
        for _ in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            // What was there before is not a new copy.
            if started.elapsed() > Duration::from_millis(500) && !changed(local, true) {
                break;
            }
        }
        stop();
        Ok(())
    }

    fn x11_watch(local: &Local) -> Result<(), String> {
        use x11rb::connection::Connection;
        use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
        use x11rb::protocol::xproto::ConnectionExt as _;
        let e = |e: &dyn std::fmt::Display| format!("X11: {e}");
        let (c, screen) = x11rb::connect(None).map_err(|x| e(&x))?;
        let root = c.setup().roots[screen].root;
        c.xfixes_query_version(5, 0).map_err(|x| e(&x))?.reply().map_err(|x| e(&x))?;
        let clipboard = c.intern_atom(false, b"CLIPBOARD").map_err(|x| e(&x))?.reply().map_err(|x| e(&x))?.atom;
        c.xfixes_select_selection_input(root, clipboard, SelectionEventMask::SET_SELECTION_OWNER)
            .map_err(|x| e(&x))?
            .check()
            .map_err(|x| e(&x))?;
        loop {
            let event = c.wait_for_event().map_err(|x| e(&x))?;
            if matches!(event, x11rb::protocol::Event::XfixesSelectionNotify(_)) && !changed(local, false) {
                return Ok(());
            }
        }
    }

    fn run(program: &str, args: &[&str]) -> Vec<u8> {
        Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().map_or(vec![], |o| o.stdout)
    }

    /// Reads what was just copied and hands it on; false once the client is gone.
    fn changed(local: &Local, wayland: bool) -> bool {
        let types = if wayland {
            run("wl-paste", &["--list-types"])
        } else {
            run("xclip", &["-selection", "clipboard", "-o", "-t", "TARGETS"])
        };
        let read = |t: &str| {
            if wayland {
                run("wl-paste", &["-n", "-t", t])
            } else {
                run("xclip", &["-selection", "clipboard", "-o", "-t", t])
            }
        };
        let type_list = String::from_utf8_lossy(&types);
        let has_html = type_list.lines().map(str::trim).any(|t| t == "text/html");
        match super::kind(&type_list) {
            super::Kind::Text => match String::from_utf8(read(if wayland { "text" } else { "UTF8_STRING" })) {
                Ok(t) if !t.trim().is_empty() && t.len() <= 1024 * 1024 => {
                    let html = has_html
                        .then(|| String::from_utf8(read("text/html")).ok())
                        .flatten()
                        .filter(|h| !h.is_empty() && h.len() <= 1024 * 1024);
                    local.send(Msg::Text(t, html))
                }
                _ => true,
            },
            super::Kind::Image => match read("image/png") {
                png if png.is_empty() || png.len() as u64 > MAX_IMAGE => true,
                png => local.send(Msg::Image(png)),
            },
            super::Kind::Skip => true,
        }
    }
}

/// Watching the Windows clipboard.
#[cfg(windows)]
mod watch {
    use std::borrow::Cow;
    use std::sync::Mutex;
    use std::time::Duration;

    use arboard::{Clipboard, ImageData};
    use klink_win::clipboard;
    use tiny_skia::{ColorU8, IntSize, Pixmap};

    use super::{Local, MAX_IMAGE, Msg};

    /// Windows' count of clipboard changes when Knit last put something there. Held while it does,
    /// so the watcher never takes Knit's own copy for the user's.
    static OWN: Mutex<u32> = Mutex::new(0);

    /// Another program may hold the clipboard open for a moment.
    fn patiently<T>(mut f: impl FnMut() -> Result<T, arboard::Error>) -> Result<T, arboard::Error> {
        for _ in 0..10 {
            match f() {
                Err(arboard::Error::ClipboardOccupied) => std::thread::sleep(Duration::from_millis(30)),
                r => return r,
            }
        }
        f()
    }

    pub fn own_copy(set: impl FnOnce(&mut Clipboard) -> Result<(), arboard::Error>) -> Result<(), String> {
        let mut own = OWN.lock().unwrap_or_else(|e| e.into_inner());
        let done = patiently(Clipboard::new).and_then(|mut c| set(&mut c));
        *own = clipboard::sequence();
        done.map_err(|e| format!("clipboard: {e}"))
    }

    /// shortcut: polled, one cheap call each time; a clipboard listener needs a window of its own.
    pub fn start(local: Local) {
        let _ = std::thread::Builder::new().name("clipboard".into()).spawn(move || {
            // What was there before is not a new copy.
            let mut seen = clipboard::sequence();
            loop {
                std::thread::sleep(Duration::from_millis(300));
                let own = OWN.lock().unwrap_or_else(|e| e.into_inner());
                let now = clipboard::sequence();
                if now == seen {
                    continue;
                }
                seen = now;
                if now == *own || clipboard::is_secret() {
                    continue;
                }
                let msg = read();
                drop(own);
                if msg.is_some_and(|m| !local.send(m)) {
                    return;
                }
            }
        });
    }

    fn read() -> Option<Msg> {
        let mut c = patiently(Clipboard::new).ok()?;
        // Text first: a spreadsheet offers its cells as a picture too.
        if let Ok(t) = patiently(|| c.get_text()) {
            return (!t.trim().is_empty() && t.len() <= 1024 * 1024).then_some(Msg::Text(t, None));
        }
        let png = to_png(&patiently(|| c.get_image()).ok()?)?;
        (png.len() as u64 <= MAX_IMAGE).then_some(Msg::Image(png))
    }

    fn to_png(image: &ImageData) -> Option<Vec<u8>> {
        let size = IntSize::from_wh(image.width.try_into().ok()?, image.height.try_into().ok()?)?;
        let mut data = image.bytes.to_vec();
        for p in data.chunks_exact_mut(4) {
            let c = ColorU8::from_rgba(p[0], p[1], p[2], p[3]).premultiply();
            p.copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        Pixmap::from_vec(data, size)?.encode_png().ok()
    }

    pub fn from_png(png: &[u8]) -> Result<ImageData<'static>, String> {
        let pix = Pixmap::decode_png(png).map_err(|e| format!("clipboard: {e}"))?;
        let (width, height) = (pix.width() as usize, pix.height() as usize);
        let bytes: Vec<u8> = pix
            .pixels()
            .iter()
            .map(|p| p.demultiply())
            .flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()])
            .collect();
        Ok(ImageData { width, height, bytes: Cow::Owned(bytes) })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn pictures_survive_the_trip() {
            let bytes = vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0];
            let image = ImageData { width: 2, height: 2, bytes: Cow::Owned(bytes.clone()) };
            let back = from_png(&to_png(&image).unwrap()).unwrap();
            assert_eq!((back.width, back.height, back.bytes.into_owned()), (2, 2, bytes));
        }
    }
}
#[cfg(windows)]
pub(crate) use watch::{from_png, own_copy};

#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(any(windows, target_os = "android"), allow(dead_code))]
enum Kind {
    Text,
    Image,
    Skip,
}

/// What to share of a copy, from the formats it is offered in (one per line).
#[cfg_attr(any(windows, target_os = "android"), allow(dead_code))]
fn kind(types: &str) -> Kind {
    let has = |f: &dyn Fn(&str) -> bool| types.lines().map(str::trim).any(f);
    if has(&|t| t == "x-kde-passwordManagerHint") {
        Kind::Skip
    } else if has(&|t| t.starts_with("text/plain") || matches!(t, "UTF8_STRING" | "STRING" | "TEXT")) {
        // A spreadsheet offers its cells as a picture too: the text is what was meant.
        Kind::Text
    } else if has(&|t| t == "image/png") {
        Kind::Image
    } else {
        Kind::Skip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(c: &Clips) -> Vec<&str> {
        c.items.iter().filter(|i| !i.gone).filter_map(|i| i.text.as_deref()).collect()
    }

    #[test]
    fn history_merges_and_deletions_hold() {
        let (mut a, mut b) = (Clips::default(), Clips::default());
        a.note("one", 1_000);
        a.note("two", 2_000);
        a.note("one", 3_000);
        assert_eq!(texts(&a), ["one", "two"], "copied again: one entry, moved to the top");
        assert!(!a.note("  \n", 4_000) && !a.note(&"x".repeat(MAX_TEXT + 1), 4_000));

        b.note("three", 2_500);
        assert!(b.merge(a.items.clone(), 5_000));
        assert_eq!(texts(&b), ["one", "three", "two"]);
        assert!(!b.merge(a.items.clone(), 5_000), "nothing new");

        // Deleted on b while a was away; a's clock is a little ahead.
        a.note("two", 7_000);
        let two = key_of(b"two");
        b.delete(Some(&two), 6_000);
        assert!(!b.merge(a.items.clone(), 8_000), "a's copy does not bring it back");
        assert!(a.merge(b.items.clone(), 8_000));
        assert_eq!(texts(&a), ["one", "three"]);
        // Copied again: it is wanted again.
        a.note("two", 9_000);
        assert_eq!(texts(&a)[0], "two");
        assert_eq!(a.delete(None, 10_000).len(), 3);
        assert!(texts(&a).is_empty());
    }

    #[test]
    fn a_peer_cannot_slip_in_bad_entries() {
        let mut c = Clips::default();
        let item = |key: &str, text: Option<&str>, gone| Item { key: key.into(), at: i64::MAX, text: text.map(Into::into), html: None, gone };
        assert!(!c.merge(vec![item("../../etc/passwd", None, true), item(&key_of(b"a"), Some("b"), false), item(&key_of(b"a"), None, false)], 10));
        assert!(c.merge(vec![item(&key_of(b"a"), Some("a"), false)], 10));
        assert_eq!(c.items[0].at, 10, "a clock far ahead does not pin an entry to the top");
    }

    #[test]
    fn limits_and_files() {
        let dir = std::env::temp_dir().join(format!("klink-clips-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("clips")).unwrap();
        let mut c = Clips::open(&dir);
        for i in 0..MAX_IMAGES + 2 {
            let key = key_of(&[i as u8]);
            std::fs::write(c.image(&key).unwrap(), b"x").unwrap();
            c.note_image(&key, i as i64);
        }
        assert_eq!(std::fs::read_dir(dir.join("clips")).unwrap().count(), MAX_IMAGES);
        for i in 0..MAX_ITEMS + 5 {
            c.note(&format!("text {i}"), 1_000 + i as i64);
        }
        let again = Clips::open(&dir);
        assert_eq!(again.items, c.items);
        assert_eq!(again.items.len(), MAX_ITEMS);
        assert_eq!(std::fs::read_dir(dir.join("clips")).unwrap().count(), 0, "pushed out images are deleted");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join("clips.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_a_copy_is() {
        assert_eq!(kind("text/html\nimage/png\n"), Kind::Image);
        assert_eq!(kind("image/png\ntext/plain;charset=utf-8"), Kind::Text);
        assert_eq!(kind("TARGETS\nUTF8_STRING"), Kind::Text);
        assert_eq!(kind("text/plain\nx-kde-passwordManagerHint"), Kind::Skip);
        assert_eq!(kind("application/x-thing"), Kind::Skip);
    }

    #[test]
    fn html_is_preserved_on_plain_echo() {
        let mut c = Clips::default();
        assert!(c.note_html("bold", Some("<b>bold</b>"), 1_000));
        assert!(c.note_html("bold", None, 2_000));
        assert_eq!(c.items[0].html.as_deref(), Some("<b>bold</b>"));
    }

    #[test]
    fn prefs_flip_and_gate_sync() {
        let send = ClipPrefs { mode: SyncMode::Auto, direction: SyncDir::Send, at: 1 };
        assert!(send.can_auto_send() && !send.can_receive() && !send.can_auto_receive());
        let recv = ClipPrefs { direction: send.direction.flip(), ..send };
        assert_eq!(recv.direction, SyncDir::Receive);
        assert!(!recv.can_auto_send() && recv.can_receive() && recv.can_auto_receive());
        let manual = ClipPrefs { mode: SyncMode::Manual, direction: SyncDir::Both, at: 2 };
        assert!(!manual.can_auto_send() && manual.can_receive() && !manual.can_auto_receive());
        assert_eq!(parse_clip_arg(r#""hi \"there\"" html="<b>hi</b>""#), ("hi \"there\"".into(), Some("<b>hi</b>".into())));
        assert_eq!(parse_clip_arg("plain text"), ("plain text".into(), None));
    }
}
