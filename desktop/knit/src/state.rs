//! What the window shows, rebuilt from the lines the klink service writes on its control
//! socket: replies to `devices` and `usb`, and the events it sends every client.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub paired: bool,
    pub reachable: bool,
    pub battery: Option<(u8, bool)>,
    /// The first SIM's network type and bars (0–4), from the phone's connectivity report.
    pub signal: Option<(String, u8)>,
    /// A laptop or desktop, not a phone or tablet.
    pub computer: bool,
    /// Another program on this same computer: not one to pair with.
    pub here: bool,
}

impl Device {
    /// Close by and ready to pair.
    pub fn nearby(&self) -> bool {
        !self.paired && self.reachable && !self.here
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feature {
    Presentation,
    Mirror,
    Camera,
    WifiMirror,
    Sound,
    Drawing,
    Monitor,
}

impl Feature {
    pub fn name(self) -> &'static str {
        match self {
            Feature::Presentation => "Presentation",
            Feature::Mirror => "Mirror",
            Feature::Camera => "Camera",
            Feature::WifiMirror => "Wi-Fi mirror",
            Feature::Sound => "Phone sound",
            Feature::Drawing => "Drawing tablet",
            Feature::Monitor => "Second monitor",
        }
    }
    fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == s)
    }
    pub const ALL: [Feature; 7] = [
        Feature::Presentation,
        Feature::Mirror,
        Feature::Camera,
        Feature::WifiMirror,
        Feature::Sound,
        Feature::Drawing,
        Feature::Monitor,
    ];

    /// What this computer can do; klink leaves the same out (its `more::all`, `present::plugins`).
    pub fn here() -> Vec<Feature> {
        Self::ALL.into_iter().filter(|f| cfg!(unix) || *f != Feature::Monitor).collect()
    }
}

/// A feature that ran, for the Recent list.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub feature: Feature,
    pub started: u64,
    pub secs: u64,
}

/// A folder kept the same here and on `devices` (`sync-folders`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub path: String,
    pub devices: Vec<String>,
    pub files: u64,
    pub pending: u64,
    pub error: Option<String>,
    pub mode: String,
}

/// A copied file entry (`clips`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipFile {
    pub name: String,
    pub size: u64,
}

/// Something copied before (`clips`): text (with optional HTML), an image (local or pending lazy offer), or copied files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub key: String,
    pub text: Option<String>,
    pub html: Option<String>,
    pub image: Option<String>,
    pub files: Vec<ClipFile>,
    pub size: Option<u64>,
    pub pending: bool,
}

/// Per-device clipboard sync preferences (`clip-prefs`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPrefs {
    pub mode: String,
    pub direction: String,
}

impl Default for ClipPrefs {
    fn default() -> Self {
        Self { mode: "auto".into(), direction: "both".into() }
    }
}

/// A photo or video on the phone (`photos`), its small picture as a file here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Photo {
    pub id: u64,
    pub at: u64,
    /// The day it was taken in, counted from 1970, by the phone's clock and time zone.
    pub day: i64,
    pub name: String,
    pub video: bool,
    pub file: Option<String>,
}

/// The photos of one device, newest first, as far as they were asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    pub list: Vec<Photo>,
    /// Only `camera` or `screenshots`; empty: all of them.
    pub only: String,
    /// The day it is on the phone.
    pub today: i64,
    /// There are older ones on the phone.
    pub more: bool,
    pub waiting: bool,
    pub error: Option<String>,
}

/// A command of this computer that paired phones can run (`command-list`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub key: String,
    pub name: String,
    pub command: String,
    /// The phone asks for its owner's fingerprint first.
    pub locked: bool,
}

/// Files on their way to a device.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sending {
    pub done: usize,
    pub all: usize,
}

/// The objects of a `<word> [{...}]` line.
fn objects(line: &str) -> Vec<serde_json::Value> {
    line.split_once(' ').and_then(|(_, j)| serde_json::from_str(j).ok()).unwrap_or_default()
}

fn text(v: &serde_json::Value, key: &str) -> Option<String> {
    v[key].as_str().map(str::to_string)
}

#[derive(Default)]
pub struct State {
    /// This computer's name, as other devices see it.
    pub me: String,
    /// Where received files go, and `default`, `chosen` or `missing`.
    pub downloads: Option<(String, String)>,
    /// A device that was paired just now, for the window to show.
    pub just_paired: Option<String>,
    /// The service has a new name, which it uses once it is started again.
    pub restart: bool,
    pub folders: Vec<Folder>,
    pub clips: Vec<Clip>,
    pub clip_prefs: HashMap<String, ClipPrefs>,
    pub clip_not_watched: Option<String>,
    pub devices: Vec<Device>,
    /// A USB (or adb over Wi-Fi) phone: serial → (the paired device it is, mirroring now).
    pub usb: HashMap<String, (Option<String>, bool)>,
    pub albums: HashMap<String, Album>,
    /// Devices that cannot show photos here: an older app, or turned off on the phone.
    pub no_photos: std::collections::HashSet<String>,
    /// Devices that may not open this computer's files.
    pub no_files: std::collections::HashSet<String>,
    /// Each device's wallpaper, as a file.
    pub wallpapers: HashMap<String, String>,
    /// The large picture asked for last: device, photo, and its file; `None`: it cannot be shown.
    pub viewed: Option<(String, u64, Option<String>)>,
    /// What runs now, by device, and since when (unix seconds).
    pub live: HashMap<(String, Feature), u64>,
    /// What the window last asked scrcpy for on a device, so a mirror reads as the camera.
    pub mirror_kind: HashMap<String, Feature>,
    pub laser: HashMap<String, bool>,
    pub pair_request: Option<(String, String)>,
    pub pair_request_name: String,
    /// A new incoming pairing request asked the window to come to the front.
    pub pair_focus: bool,
    /// Active QR pairing code: `(uri, expires_at_unix_ms)`.
    pub qr: Option<(String, i64)>,
    pub recent: Vec<Session>,
    pub notice: Option<String>,
    /// When it came up; the window takes it down after a while.
    pub notice_at: u64,
    /// The file the notice is about, to show in its folder.
    pub notice_file: Option<String>,
    pub sending: HashMap<String, Sending>,
    pub commands: Vec<Run>,
    /// A phone's + asked for the form that adds a command.
    pub add_command: bool,
    /// A folder to open: the phone's files, just mounted.
    pub open: Option<String>,
    /// This computer rings because a phone looks for it.
    pub ringing: bool,
    /// The device that made it ring.
    pub ringing_for: Option<String>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs()
}

/// Splits a line into words, keeping a JSON string (`name="Galaxy S24"`) in one word.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut escaped) = (false, false);
    for c in line.chars() {
        if quoted {
            cur.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
        } else if c == ' ' {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            quoted = c == '"';
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Decodes a JSON string the service wrote (only the escapes it writes for names).
fn unquote(s: &str) -> String {
    let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else { return s.to_string() };
    let mut out = String::new();
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push(' '),
            Some('u') => {
                let hex: String = it.by_ref().take(4).collect();
                out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
            }
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

fn field(ws: &[String], key: &str) -> Option<String> {
    ws.iter().find_map(|w| w.strip_prefix(key).and_then(|v| v.strip_prefix('=')).map(unquote))
}

impl State {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }
    fn device_mut(&mut self, id: &str) -> Option<&mut Device> {
        self.devices.iter_mut().find(|d| d.id == id)
    }
    /// The USB serial (or adb Wi-Fi address) of a paired device, wired ones first.
    pub fn serial_of(&self, id: &str) -> Option<&str> {
        let mut s: Vec<&str> =
            self.usb.iter().filter(|(_, (d, _))| d.as_deref() == Some(id)).map(|(s, _)| s.as_str()).collect();
        s.sort_by_key(|s| s.contains(':'));
        s.first().copied()
    }
    pub fn has_cable(&self, id: &str) -> bool {
        self.usb.iter().any(|(s, (d, _))| d.as_deref() == Some(id) && !s.contains(':'))
    }
    pub fn is_live(&self, id: &str, f: Feature) -> bool {
        self.live.contains_key(&(id.to_string(), f))
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.notice = Some(text.into());
        self.notice_file = None;
        self.notice_at = now();
    }

    fn name(&self, id: &str) -> String {
        self.device(id).map_or_else(|| "the phone".into(), |d| d.name.clone())
    }

    /// `n` files go to a device now.
    pub fn send_files(&mut self, id: &str, n: usize) {
        self.sending.entry(id.into()).or_default().all += n;
    }

    /// One of them arrived, or (`sent` false) will not go. True once none is left.
    fn file_done(&mut self, id: &str, sent: bool) -> bool {
        let Some(s) = self.sending.get_mut(id) else { return true };
        if sent { s.done += 1 } else { s.all = s.all.saturating_sub(1) }
        let left = s.done < s.all;
        if !left {
            self.sending.remove(id);
        }
        !left
    }

    fn end_pairing(&mut self, id: &str) {
        if self.pair_request.take_if(|(d, _)| d == id).is_some() {
            self.pair_request_name.clear();
            self.pair_focus = false;
        }
    }

    pub fn start(&mut self, id: &str, f: Feature) {
        self.live.entry((id.to_string(), f)).or_insert_with(now);
    }
    pub fn stop(&mut self, id: &str, f: Feature) {
        if let Some(started) = self.live.remove(&(id.to_string(), f)) {
            self.recent.insert(0, Session { feature: f, started, secs: now().saturating_sub(started) });
            self.recent.truncate(20);
        }
    }

    /// The device to show: the first paired one, reachable first.
    pub fn first_device(&self) -> Option<String> {
        let mut list: Vec<_> = self.devices.iter().filter(|d| d.paired).collect();
        list.sort_by_key(|d| !d.reachable);
        list.first().map(|d| d.id.clone())
    }

    /// One line about the phone, for the tray: "Galaxy S24 · Connected · USB · 80%".
    pub fn summary(&self) -> String {
        let Some(d) = self.first_device().and_then(|id| self.device(&id)) else {
            return "No paired device".into();
        };
        let mut parts = vec![d.name.clone(), if d.reachable { "Connected" } else { "Offline" }.to_string()];
        if self.has_cable(&d.id) {
            parts.push("USB".into());
        }
        if let Some((charge, _)) = d.battery {
            parts.push(format!("{charge}%"));
        }
        parts.join(" · ")
    }

    /// Starts or stops a feature on a device: the lines to send the service.
    pub fn toggle(&mut self, id: &str, f: Feature) -> Vec<String> {
        let live = self.is_live(id, f);
        let target = self.serial_of(id).unwrap_or(id).to_string();
        match (f, live) {
            (Feature::Presentation, false) => {
                self.start(id, f);
                vec![format!("present {id} start")]
            }
            (Feature::Presentation, true) => {
                self.stop(id, f);
                vec![format!("pointer-stop {id}"), format!("present {id} stop")]
            }
            (Feature::Drawing, _) => {
                self.stop(id, f);
                vec![format!("draw-end {id}")]
            }
            (Feature::Monitor, _) => {
                self.stop(id, f);
                vec!["monitor-stop".into()]
            }
            (_, true) => vec![format!("mirror-stop {target}")],
            (Feature::Mirror, false) => {
                self.mirror_kind.insert(id.into(), f);
                vec![format!("mirror {id}")]
            }
            (Feature::Camera, false) => {
                self.mirror_kind.insert(id.into(), f);
                vec![format!("camera {id}")]
            }
            (Feature::Sound, false) => {
                self.mirror_kind.insert(id.into(), f);
                vec![format!("mirror-audio {id}")]
            }
            (Feature::WifiMirror, false) => {
                self.mirror_kind.insert(id.into(), f);
                vec![format!("mirror-wifi {id}")]
            }
        }
    }

    fn mirror_feature(&self, serial: &str, device: &str) -> Feature {
        match self.mirror_kind.get(device) {
            Some(f @ (Feature::Camera | Feature::Sound)) => *f,
            _ if serial.contains(':') => Feature::WifiMirror,
            _ => Feature::Mirror,
        }
    }

    /// Takes one line in. Returns the commands to send in answer (a refresh after a change).
    pub fn apply(&mut self, line: &str) -> Vec<String> {
        let ws = words(line);
        let Some(head) = ws.first().map(String::as_str) else { return vec![] };
        let arg = ws.get(1).cloned().unwrap_or_default();
        match head {
            "device" if ws.len() >= 4 => {
                let d = Device {
                    id: arg.clone(),
                    name: field(&ws, "name").unwrap_or_default(),
                    paired: ws[2] == "Paired",
                    reachable: ws[3] == "reachable",
                    battery: field(&ws, "battery")
                        .and_then(|b| b.parse().ok())
                        .map(|b| (b, field(&ws, "charging").as_deref() == Some("true"))),
                    signal: self.device(&arg).and_then(|d| d.signal.clone()),
                    computer: field(&ws, "type").is_some_and(|t| t == "laptop" || t == "desktop"),
                    here: field(&ws, "here").is_some(),
                };
                // Here (again): what it can do, and its wallpaper.
                let ask = d.paired && self.device(&arg).is_none_or(|old| !old.paired || d.reachable && !old.reachable);
                match self.device_mut(&arg) {
                    Some(old) => *old = d,
                    None => self.devices.push(d),
                }
                if ask {
                    return vec![format!("features {arg}"), format!("wallpaper {arg}"), format!("clip-prefs {arg}")];
                }
            }
            "me" => self.me = field(&ws, "name").unwrap_or_default(),
            "renamed" => {
                self.me = unquote(&arg);
                self.say(format!("Other devices now see {}", self.me));
            }
            "restart" => self.restart = true,
            "connecting" => self.say(format!("Connecting to {arg}")),
            "battery" => {
                let charge = field(&ws, "charge").and_then(|c| c.parse().ok());
                let charging = field(&ws, "charging").as_deref() == Some("true");
                if let (Some(d), Some(c)) = (self.device_mut(&arg), charge) {
                    d.battery = Some((c, charging));
                }
            }
            "connectivity" => {
                // `connectivity <device> <sub>="LTE"/3 ...`: the first SIM is enough here.
                let first = ws.get(2).and_then(|w| w.split_once('=')).and_then(|(_, v)| v.rsplit_once('/'));
                if let (Some(d), Some((t, s))) = (self.device_mut(&arg), first) {
                    d.signal = Some((unquote(t), s.parse().unwrap_or(0)));
                }
            }
            "link" => {
                if let Some(d) = self.device_mut(&arg) {
                    d.reachable = true;
                }
                return vec!["devices".into()];
            }
            "connected" => return vec!["devices".into()],
            "disconnected" => {
                self.end_pairing(&arg);
                if let Some(d) = self.device_mut(&arg) {
                    d.reachable = false;
                }
                let gone: Vec<_> = self.live.keys().filter(|(d, _)| *d == arg).cloned().collect();
                for (d, f) in gone {
                    self.stop(&d, f);
                }
            }
            "paired" => {
                self.end_pairing(&arg);
                self.qr = None;
                self.just_paired = Some(arg);
                return vec!["devices".into()];
            }
            "pair-qr" => {
                let exp = field(&ws, "exp").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                self.qr = (!arg.is_empty()).then_some((arg, exp));
            }
            "unpaired" => {
                self.end_pairing(&arg);
                self.devices.retain(|d| d.id != arg);
                self.albums.remove(&arg);
                self.wallpapers.remove(&arg);
                return vec!["devices".into()]; // it may still be nearby
            }
            // The phone asks, or this computer asked: the same key to compare.
            "pair-request" | "pair-requested" => {
                let is_new = self.pair_request.as_ref().is_none_or(|(d, _)| d != &arg);
                self.pair_request = Some((arg, field(&ws, "key").unwrap_or_default()));
                self.pair_request_name = field(&ws, "name").unwrap_or_default();
                if head == "pair-request" && is_new {
                    self.pair_focus = true;
                }
            }
            "pair-failed" => {
                self.end_pairing(&arg);
                // Cancelled here: nothing to tell.
                if ws.get(2).is_some_and(|code| code != "canceled") {
                    self.say(ws.get(3).map(|m| unquote(m)).unwrap_or_default());
                }
            }
            // `<event> <device> <code> "<file>" "<detail>"`
            "send-failed" | "file-failed" if ws.len() >= 5 => {
                if head == "send-failed" {
                    self.file_done(&arg, false);
                }
                self.say(format!("{}: {}", unquote(&ws[3]), unquote(&ws[4])));
            }
            // `sent file <device> "<name>"`, `sent text|url <device>`
            "sent" if arg == "file" && ws.len() >= 4 => {
                let all = self.sending.get(&ws[2]).map_or(1, |s| s.all);
                if self.file_done(&ws[2], true) {
                    let what = if all > 1 { format!("{all} files") } else { unquote(&ws[3]) };
                    self.say(format!("Sent {what} to {}", self.name(&ws[2])));
                }
            }
            "sent" if matches!(arg.as_str(), "text" | "url") && ws.len() >= 3 => self.say(format!("Sent to {}", self.name(&ws[2]))),
            "queued" if ws.len() >= 4 => {
                self.sending.remove(&arg);
                self.say(format!("Goes out when {} is back", self.name(&arg)));
            }
            // `file-received <device> <bytes> "<path>"`
            "file-received" if ws.len() >= 4 => {
                let path = unquote(&ws[3]);
                let file = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
                self.say(format!("Got {file} from {}", self.name(&arg)));
                self.notice_file = Some(path);
            }
            "browse-mounted" if ws.len() >= 3 => self.open = Some(unquote(&ws[2])),
            "ok" if arg == "clip-send" => self.say(format!("Now on {}'s clipboard", self.name(ws.get(2).map_or("", |w| w)))),
            "ok" if arg.starts_with("command-") => return vec!["command-list".into()],
            "command-removed" | "commands-restored" | "commands-reordered" => return vec!["command-list".into()],
            "command-setup-requested" => self.add_command = true,
            "command-list" => {
                self.commands = objects(line)
                    .iter()
                    .map(|v| Run {
                        key: text(v, "key").unwrap_or_default(),
                        name: text(v, "name").unwrap_or_default(),
                        command: text(v, "command").unwrap_or_default(),
                        locked: v["biometric"] == true,
                    })
                    .collect();
            }
            "usb" if ws.len() >= 4 => {
                let device = field(&ws, "device").filter(|d| d != "-");
                let mirroring = ws[3] == "Mirroring";
                if let Some(d) = &device {
                    let f = self.mirror_feature(&arg, d);
                    if mirroring { self.start(d, f) } else { self.stop(d, f) }
                }
                self.usb.insert(arg, (device, mirroring));
            }
            "usb-connected" | "usb-unpaired" | "usb-linked" => return vec!["usb".into()],
            "usb-unplugged" => {
                if let Some((Some(d), _)) = self.usb.remove(&arg) {
                    let f = self.mirror_feature(&arg, &d);
                    self.stop(&d, f);
                }
            }
            "mirror-started" => {
                if let Some(d) = field(&ws, "device") {
                    let f = self.mirror_feature(&arg, &d);
                    self.start(&d, f);
                }
                return vec!["usb".into()];
            }
            "mirror-stopped" => {
                if let Some((Some(d), _)) = self.usb.get(&arg).cloned() {
                    let f = self.mirror_feature(&arg, &d);
                    self.stop(&d, f);
                    self.mirror_kind.remove(&d); // the next one may be started from the phone
                }
                return vec!["usb".into()];
            }
            // `downloads "<folder>" default|chosen|missing`
            "downloads" if ws.len() >= 3 => self.downloads = Some((unquote(&ws[1]), ws[2].to_string())),
            "sync-folders" => {
                self.folders = objects(line)
                    .iter()
                    .map(|v| Folder {
                        id: text(v, "id").unwrap_or_default(),
                        name: text(v, "name").unwrap_or_default(),
                        path: text(v, "path").unwrap_or_default(),
                        devices: v["devices"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(str::to_string)).collect(),
                        files: v["files"].as_u64().unwrap_or(0),
                        pending: v["pending"].as_u64().unwrap_or(0),
                        error: text(v, "error"),
                        mode: text(v, "mode").unwrap_or_default(),
                    })
                    .collect();
            }
            "clips" => {
                self.clips = objects(line)
                    .iter()
                    .map(|v| Clip {
                        key: text(v, "key").unwrap_or_default(),
                        text: text(v, "text"),
                        html: text(v, "html"),
                        image: text(v, "image"),
                        files: v["files"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|f| ClipFile {
                                name: text(f, "name").unwrap_or_default(),
                                size: f["size"].as_u64().unwrap_or(0),
                            })
                            .collect(),
                        size: v["size"].as_u64(),
                        pending: v["pending"] == true,
                    })
                    .collect();
            }
            "clip-prefs" => {
                let mode = field(&ws, "mode").unwrap_or_else(|| "auto".into());
                let direction = field(&ws, "direction").unwrap_or_else(|| "both".into());
                self.clip_prefs.insert(arg, ClipPrefs { mode, direction });
            }
            "clipboard-not-watched" => {
                self.clip_not_watched = Some(unquote(&line.split_once(' ').map_or("", |x| x.1)));
            }
            "photos" => {
                let v: serde_json::Value = line.splitn(3, ' ').nth(2).and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
                let items = v["items"].as_array().into_iter().flatten().map(|p| Photo {
                    id: p["id"].as_u64().unwrap_or(0),
                    at: p["at"].as_u64().unwrap_or(0),
                    day: p["day"].as_i64().unwrap_or(0),
                    name: text(p, "name").unwrap_or_default(),
                    video: p["video"] == true,
                    file: text(p, "file"),
                });
                let album = self.albums.entry(arg).or_default();
                if text(&v, "only").unwrap_or_default() != album.only {
                    return Vec::new(); // asked for before another kind was picked
                }
                album.today = v["today"].as_i64().unwrap_or(album.today);
                (album.waiting, album.error) = (false, text(&v, "error"));
                if album.error.is_none() {
                    album.page(v["first"] == true, v["more"] == true, items.collect());
                } else {
                    album.list.clear();
                }
            }
            "photos-failed" => {
                let album = self.albums.entry(arg).or_default();
                (album.waiting, album.error) = (false, Some("failed".into()));
            }
            "photos-changed" => {
                return self.albums.get(&arg).map(|a| format!("photos {arg} {}", a.only).trim_end().to_string()).into_iter().collect();
            }
            "photo" if ws.len() >= 4 => {
                self.viewed = Some((arg, ws[2].parse().unwrap_or(0), Some(unquote(&ws[3])).filter(|f| f != "-")));
            }
            "wallpaper" if ws.len() >= 3 => {
                if ws[2] == "-" { self.wallpapers.remove(&arg) } else { self.wallpapers.insert(arg, unquote(&ws[2])) };
            }
            "features" => {
                let has = |key, feature| field(&ws, key).is_some_and(|l| l.contains(feature));
                if has("off", "\"computer-files\"") { self.no_files.insert(arg.clone()) } else { self.no_files.remove(&arg) };
                let photos = "\"photos\"";
                if has("off", photos) || has("missing", photos) { self.no_photos.insert(arg) } else { self.no_photos.remove(&arg) };
            }
            "find-my-phone" | "ringing-for" => self.ringing_for = Some(arg),
            "ringing" => self.ringing = arg == "yes",
            "clips-changed" => return vec!["clips".into()],
            "monitor-started" => self.start(&arg, Feature::Monitor),
            "monitor-ended" => self.stop(&arg, Feature::Monitor),
            "pointer-shown" => {
                self.laser.insert(arg.clone(), true);
                self.start(&arg, Feature::Presentation);
            }
            "pointer-hidden" => {
                self.laser.insert(arg, false);
            }
            "draw-started" => self.start(&arg, Feature::Drawing),
            "draw-ended" => self.stop(&arg, Feature::Drawing),
            "mirror-failed" | "mirror-wifi-failed" | "monitor-failed" | "input-failed" | "browse-failed" | "phone-set-failed" | "error" => {
                let msg = if head == "error" { ws[1..].join(" ") } else { ws.get(2).map(|m| unquote(m)).unwrap_or_default() };
                self.say(msg);
            }
            _ => {}
        }
        vec![]
    }

    pub fn recent_to_text(&self) -> String {
        self.recent.iter().map(|s| format!("{}\t{}\t{}\n", s.feature.name(), s.started, s.secs)).collect()
    }
    pub fn recent_from_text(text: &str) -> Vec<Session> {
        text.lines()
            .filter_map(|l| {
                let mut it = l.split('\t');
                Some(Session {
                    feature: Feature::from_name(it.next()?)?,
                    started: it.next()?.parse().ok()?,
                    secs: it.next()?.parse().ok()?,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_usb_and_sessions() {
        let mut s = State::default();
        s.apply(r#"device ba1c Paired reachable v8 name="Galaxy \"S24\" Ultra" battery=80 charging=true"#);
        s.apply(r#"device 77aa NotPaired reachable v8 name="Pixel 8""#);
        assert_eq!(s.devices.len(), 2);
        let d = s.device("ba1c").unwrap();
        assert_eq!((d.name.as_str(), d.paired, d.reachable, d.battery), ("Galaxy \"S24\" Ultra", true, true, Some((80, true))));
        assert!(s.device("77aa").unwrap().nearby() && !s.device("77aa").unwrap().computer);
        // KDE Connect on this computer is reachable, and nothing to pair with.
        s.apply(r#"device 0c0c NotPaired reachable v8 name="My PC" type=desktop here=true"#);
        assert!(!s.device("0c0c").unwrap().nearby() && s.device("0c0c").unwrap().computer);
        s.devices.pop();
        s.apply(r#"me 11 name="My PC""#);
        assert_eq!(s.me, "My PC");
        s.apply(r#"renamed "Desk""#);
        s.apply("restart klink to use the new name");
        assert!(s.me == "Desk" && s.restart);

        s.apply(r#"connectivity ba1c 6="LTE"/3"#);
        s.apply("battery ba1c charge=79 charging=false threshold=0");
        let d = s.device("ba1c").unwrap();
        assert_eq!((d.signal.clone(), d.battery), (Some(("LTE".into(), 3)), Some((79, false))));

        s.apply(r#"usb RZCX device Idle device=ba1c model="SM S928B""#);
        assert!(s.has_cable("ba1c"));
        assert_eq!(s.serial_of("ba1c"), Some("RZCX"));

        s.mirror_kind.insert("ba1c".into(), Feature::Camera);
        assert_eq!(s.apply(r#"mirror-started RZCX device=ba1c name="SM S928B""#), ["usb"]);
        assert!(s.is_live("ba1c", Feature::Camera));
        s.apply("mirror-stopped RZCX closed");
        s.apply(r#"usb RZCX device Idle device=ba1c model="SM S928B""#);
        assert!(!s.is_live("ba1c", Feature::Camera));
        assert_eq!(s.recent[0].feature, Feature::Camera);

        s.apply(r#"usb 10.0.0.2:5555 device Mirroring device=ba1c model="SM S928B""#);
        assert!(s.is_live("ba1c", Feature::WifiMirror));
        assert_eq!(s.serial_of("ba1c"), Some("RZCX"));

        s.apply("pointer-shown ba1c overlay=layer-shell");
        assert!(s.is_live("ba1c", Feature::Presentation) && s.laser["ba1c"]);
        s.apply("disconnected ba1c");
        assert!(s.live.is_empty() && !s.device("ba1c").unwrap().reachable);

        s.apply("pair-requested 77aa key=482913");
        assert_eq!(s.pair_request, Some(("77aa".into(), "482913".into())));
        assert_eq!(s.apply("paired 77aa"), ["devices"]);
        assert_eq!(s.just_paired.as_deref(), Some("77aa"));
        assert_eq!(s.pair_request, None);
        // The phone asks: the same dialog, gone when the phone leaves (but not when another does).
        s.apply(r#"pair-request 77aa key=482913 name="Pixel 8""#);
        s.apply("disconnected ba1c");
        assert_eq!(s.pair_request, Some(("77aa".into(), "482913".into())));
        assert_eq!(s.pair_request_name, "Pixel 8");
        assert!(s.pair_focus);
        s.apply("disconnected 77aa");
        assert_eq!(s.pair_request, None);
        // A phone that comes back, or a new one: ask for the list again.
        assert_eq!(s.apply(r#"connected ba1c v8 10.0.0.2:1716 name="Galaxy" via=lan"#), ["devices"]);
        // Unpaired: it may still be nearby, so the list is asked for again.
        assert_eq!(s.apply("unpaired 77aa"), ["devices"]);
        s.apply(r#"mirror-failed RZCX "scrcpy not found""#);
        assert_eq!(s.notice.as_deref(), Some("scrcpy not found"));
        s.apply(r#"send-failed ba1c connection-lost "a b.jpg" "link closed""#);
        assert_eq!(s.notice.as_deref(), Some("a b.jpg: link closed"));
        s.apply(r#"pair-failed 77aa timed-out "Timed out""#);
        assert_eq!(s.notice.as_deref(), Some("Timed out"));
        s.notice = None;
        s.apply(r#"pair-failed 77aa canceled "Canceled by user""#);
        assert_eq!(s.notice, None);

        assert_eq!(s.first_device().as_deref(), Some("ba1c"));
        s.apply(r#"usb RZCX device Idle device=ba1c model="SM S928B""#);
        assert_eq!(s.toggle("ba1c", Feature::Camera), ["camera ba1c"]);
        s.apply(r#"usb RZCX device Mirroring device=ba1c model="SM S928B""#);
        assert!(s.is_live("ba1c", Feature::Camera));
        assert_eq!(s.toggle("ba1c", Feature::Camera), ["mirror-stop RZCX"]);

        // The camera over Wi-Fi is the camera too.
        s.apply("mirror-stopped RZCX closed");
        s.apply("usb-unplugged RZCX");
        s.toggle("ba1c", Feature::Camera);
        s.apply(r#"mirror-started 10.0.0.2:5555 device=ba1c name="S24""#);
        assert!(s.is_live("ba1c", Feature::Camera));

        s.apply(r#"sync-folders [{"id":"f1","name":"My \"notes\"","path":"/x y","devices":["ba1c"],"files":3,"pending":2,"error":null,"mode":"backup"}]"#);
        let f = &s.folders[0];
        assert_eq!((f.name.as_str(), f.path.as_str(), f.files, f.pending, f.mode.as_str()), ("My \"notes\"", "/x y", 3, 2, "backup"));
        assert_eq!((f.error.clone(), f.devices.clone()), (None, vec!["ba1c".to_string()]));
        s.apply(r#"clip-prefs ba1c mode=manual direction=send"#);
        assert_eq!(s.clip_prefs["ba1c"], ClipPrefs { mode: "manual".into(), direction: "send".into() });
        assert_eq!(s.apply("clips-changed"), ["clips"]);
        s.apply(r#"clips [{"key":"k1","at":2,"text":"a\nb","html":"<b>a</b>"},{"key":"k2","at":1,"image":"/c/k2.png"}]"#);
        assert_eq!((s.clips[0].text.as_deref(), s.clips[0].html.as_deref(), s.clips[1].text.as_deref()), (Some("a\nb"), Some("<b>a</b>"), None));
        assert_eq!(s.clips[1].image.as_deref(), Some("/c/k2.png"));

        // Files going out: the count, the ones that fail, and the word at the end.
        s.send_files("ba1c", 3);
        s.apply(r#"sent file ba1c "a.jpg""#);
        assert_eq!(s.sending["ba1c"], Sending { done: 1, all: 3 });
        s.apply(r#"send-failed ba1c unreadable "b.jpg" "gone""#);
        s.apply(r#"sent file ba1c "c d.jpg""#);
        assert!(s.sending.is_empty());
        assert_eq!(s.notice.as_deref(), Some("Sent 2 files to Galaxy \"S24\" Ultra"));
        s.apply(r#"file-received ba1c 12 "C:\\Users\\n\\Downloads\\x y.pdf""#);
        assert_eq!(s.notice.as_deref(), Some("Got x y.pdf from Galaxy \"S24\" Ultra"));
        assert_eq!(s.notice_file.as_deref(), Some(r"C:\Users\n\Downloads\x y.pdf"));
        s.send_files("ba1c", 1);
        s.apply(r#"queued ba1c 1 file "/x/y.jpg""#);
        assert!(s.sending.is_empty() && s.notice_file.is_none());
        s.apply(r#"browse-mounted ba1c "K:\\""#);
        s.apply(r#"downloads "C:\\My files" missing"#);
        assert_eq!(s.downloads, Some(("C:\\My files".into(), "missing".into())));
        assert_eq!(s.open.as_deref(), Some("K:\\"));

        assert_eq!(s.apply("ok command-add (1 paired device(s))"), ["command-list"]);
        s.apply(r#"command-list [{"key":"lock","name":"Lock","command":"x lock","biometric":true},{"key":"p","name":"Ping","command":"p"}]"#);
        assert_eq!((s.commands.len(), s.commands[0].locked, s.commands[1].locked), (2, true, false));

        s.apply("monitor-started ba1c");
        assert_eq!(s.toggle("ba1c", Feature::Monitor), ["monitor-stop"]);
        assert!(!s.is_live("ba1c", Feature::Monitor));

        s.apply(r#"device ba1c Paired unreachable v8 name="S24""#);
        assert_eq!(s.apply(r#"device ba1c Paired reachable v8 name="S24""#), ["features ba1c", "wallpaper ba1c", "clip-prefs ba1c"]);
        assert!(s.apply(r#"device ba1c Paired reachable v8 name="S24""#).is_empty());
        s.apply(r#"features ba1c off=[] missing=["sound","photos"]"#);
        assert!(s.no_photos.contains("ba1c"));
        s.apply(r#"features ba1c off=[] missing=["sound"]"#);
        assert!(s.no_photos.is_empty());
        s.apply(r#"wallpaper ba1c "C:\\a b\\w.jpg""#);
        assert_eq!(s.wallpapers["ba1c"], r"C:\a b\w.jpg");
        s.apply("wallpaper ba1c -");
        assert!(s.wallpapers.is_empty());
        assert!(s.apply("photos-changed ba1c").is_empty(), "nothing shows them");
        s.apply(r#"photos ba1c {"first":true,"more":true,"items":[{"id":7,"at":9,"name":"a \"b\" c.jpg","video":false,"file":"/x y/7.jpg"}]}"#);
        let a = &s.albums["ba1c"];
        assert_eq!((a.list[0].name.as_str(), a.list[0].file.as_deref(), a.more), ("a \"b\" c.jpg", Some("/x y/7.jpg"), true));
        assert_eq!(s.apply("photos-changed ba1c"), ["photos ba1c"]);
        s.albums.get_mut("ba1c").unwrap().only = "camera".into();
        assert_eq!(s.apply("photos-changed ba1c"), ["photos ba1c camera"]);
        s.apply(r#"photos ba1c {"first":true,"more":false,"items":[]}"#);
        assert_eq!(s.albums["ba1c"].list.len(), 1, "an answer for another kind");
        s.albums.get_mut("ba1c").unwrap().only.clear();
        s.apply(r#"features ba1c off=["computer-files"] missing=[]"#);
        assert!(s.no_files.contains("ba1c") && s.no_photos.is_empty());
        s.apply(r#"photo ba1c 7 "/x y/7-view.jpg""#);
        assert_eq!(s.viewed, Some(("ba1c".into(), 7, Some("/x y/7-view.jpg".into()))));
        s.apply("photo ba1c 7 -");
        assert_eq!(s.viewed, Some(("ba1c".into(), 7, None)));
        s.apply(r#"photos ba1c {"first":true,"more":false,"error":"no-access","items":[]}"#);
        assert!(s.albums["ba1c"].error.is_some() && s.albums["ba1c"].list.is_empty());

        let text = s.recent_to_text();
        assert_eq!(State::recent_from_text(&text), s.recent);
    }
}
