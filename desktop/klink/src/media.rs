//! Media control and system volume, ported by reading (ADR-020).
//!
//! - `MprisPlugin`: this computer controls the other device's media players (`mpris`).
//! - `MprisReceiverPlugin`: the other device controls this computer's media players, read from
//!   the D-Bus session bus by [crate::mprisbus] (`media-players`).
//! - `SystemVolumePlugin`: this computer sets the other device's output volumes (`volume`).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use klink_protocol::NetworkPacket;
use klink_protocol::packet::{Map, Value};
use sha2::Digest;
use tokio::sync::mpsc;

use crate::more::{Local, LocalMsg, Out, Plugin, Target, json, word};
use crate::mprisbus::{Control, Event, Snapshot};
#[cfg(not(windows))]
use crate::mprisbus as players;
#[cfg(windows)]
use crate::winmedia as players;
use crate::videourls;

pub const PACKET_TYPE_MPRIS: &str = "kdeconnect.mpris";
pub const PACKET_TYPE_MPRIS_REQUEST: &str = "kdeconnect.mpris.request";
pub const PACKET_TYPE_SYSTEMVOLUME: &str = "kdeconnect.systemvolume";
pub const PACKET_TYPE_SYSTEMVOLUME_REQUEST: &str = "kdeconnect.systemvolume.request";

/// `AlbumArtCache.ALLOWED_SCHEMES`.
const ALLOWED_SCHEMES: &[&str] = &["http", "https", "file", "kdeconnect", "data"];
/// `AlbumArtCache.DEVICE_FETCH_SCHEMES`: art the other device has to send.
const DEVICE_FETCH_SCHEMES: &[&str] = &["file", "kdeconnect"];
/// `mpris_time_default`: the seek buttons' step, in microseconds.
pub const SEEK_STEP_MICROS: i64 = 10_000_000;

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![
        Box::new(Mpris::default()),
        Box::new(MprisReceiver::default()),
        Box::new(SystemVolume::default()),
        Box::new(LocalSinks),
    ]
}

fn scheme(url: &str) -> Option<String> {
    let (s, _) = url.split_once(':')?;
    let ok = !s.is_empty()
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    ok.then(|| s.to_ascii_lowercase())
}

// ---------------------------------------------------------------------------------------------
// MprisPlugin

/// `MprisPlugin.MprisPlayer`.
#[derive(Debug, Clone)]
pub struct MprisPlayer {
    pub player_name: String,
    is_playing: bool,
    pub play_start_time: Instant,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_art_url: String,
    pub url: String,
    pub loop_status: String,
    pub is_loop_status_allowed: bool,
    pub shuffle: bool,
    pub is_shuffle_allowed: bool,
    pub volume: i32,
    pub length: i64,
    pub last_position: i64,
    pub last_position_time: Instant,
    pub is_play_allowed: bool,
    pub is_pause_allowed: bool,
    pub is_stop_allowed: bool,
    pub is_go_next_allowed: bool,
    pub is_go_previous_allowed: bool,
    pub seek_allowed: bool,
    pub playback_rate: f64,
}

impl MprisPlayer {
    fn new(name: &str) -> Self {
        let now = Instant::now();
        MprisPlayer {
            player_name: name.into(),
            is_playing: false,
            play_start_time: now,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            album_art_url: String::new(),
            url: String::new(),
            loop_status: String::new(),
            is_loop_status_allowed: false,
            shuffle: false,
            is_shuffle_allowed: false,
            volume: 50,
            length: -1,
            last_position: 0,
            last_position_time: now,
            is_play_allowed: true,
            is_pause_allowed: true,
            is_stop_allowed: true,
            is_go_next_allowed: true,
            is_go_previous_allowed: true,
            seek_allowed: true,
            playback_rate: 1.0,
        }
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing
    }

    fn set_playing(&mut self, value: bool) {
        if value && !self.is_playing {
            self.play_start_time = Instant::now();
        }
        self.is_playing = value;
    }

    pub fn is_seek_allowed(&self) -> bool {
        self.seek_allowed && self.length >= 0 && self.position() >= 0
    }

    pub fn is_set_volume_allowed(&self) -> bool {
        self.volume > -1
    }

    pub fn http_url(&self) -> Option<&str> {
        (self.url.starts_with("http://") || self.url.starts_with("https://")).then_some(self.url.as_str())
    }

    pub fn position(&self) -> i64 {
        if self.is_playing {
            let elapsed = self.last_position_time.elapsed().as_millis() as f64;
            self.last_position + (elapsed * self.playback_rate) as i64
        } else {
            self.last_position
        }
    }
}

/// One device's players, as `MprisPlugin` keeps them.
#[derive(Debug, Default)]
pub struct MprisState {
    pub players: HashMap<String, MprisPlayer>,
    pub fallback_player: Option<String>,
    pub support_album_art_payload: bool,
}

/// What `onPacketReceived` noticed.
#[derive(Debug, Default, PartialEq)]
pub struct MprisChanges {
    pub status_updated: Option<String>,
    pub list_updated: bool,
    /// Players that stopped (or went away) while playing: candidates for "continue watching".
    pub stopped: Vec<String>,
    /// Players to ask for their status (`requestPlayerStatus`).
    pub request_status: Vec<String>,
    /// Album art with this url arrived as a payload.
    pub art_payload: Option<String>,
}

fn is_invalid_player_url(url: &str) -> bool {
    // Not a valid video URL. Can happen when an on-hover preview is playing.
    url == "https://www.youtube.com/" || url == "https://www.youtube.com/tv#/"
}

impl MprisState {
    /// `onPacketReceived`, without the side effects.
    pub fn packet_received(&mut self, np: &NetworkPacket) -> MprisChanges {
        let mut changes = MprisChanges::default();
        if np.get_boolean("transferringAlbumArt", false) {
            changes.art_payload = Some(np.get_string("albumArtUrl", ""));
            return changes;
        }

        if np.has("player")
            && let Some(p) = self.players.get_mut(&np.get_string("player", ""))
        {
            let was_playing = p.is_playing;
            p.title = np.get_string("title", &p.title);
            p.artist = np.get_string("artist", &p.artist);
            p.album = np.get_string("album", &p.album);
            p.url = np.get_string("url", &p.url);
            if is_invalid_player_url(&p.url) {
                p.url.clear();
            }
            if np.has("loopStatus") {
                p.loop_status = np.get_string("loopStatus", &p.loop_status);
                p.is_loop_status_allowed = true;
            }
            if np.has("shuffle") {
                p.shuffle = np.get_boolean("shuffle", p.shuffle);
                p.is_shuffle_allowed = true;
            }
            p.volume = np.get_int("volume", p.volume);
            p.length = np.get_long("length", p.length);
            if np.has("pos") {
                p.last_position = np.get_long("pos", p.last_position);
                p.last_position_time = Instant::now();
            }
            if np.has("rate") {
                p.playback_rate = np.get_double("rate", p.playback_rate);
            }
            let playing = np.get_boolean("isPlaying", p.is_playing);
            p.set_playing(playing);
            p.is_play_allowed = np.get_boolean("canPlay", p.is_play_allowed);
            p.is_pause_allowed = np.get_boolean("canPause", p.is_pause_allowed);
            p.is_stop_allowed = np.get_boolean("canStop", p.is_stop_allowed);
            p.is_go_next_allowed = np.get_boolean("canGoNext", p.is_go_next_allowed);
            p.is_go_previous_allowed = np.get_boolean("canGoPrevious", p.is_go_previous_allowed);
            p.seek_allowed = np.get_boolean("canSeek", p.seek_allowed);
            let new_art = np.get_string("albumArtUrl", &p.album_art_url);
            p.album_art_url = if scheme(&new_art).is_some_and(|s| ALLOWED_SCHEMES.contains(&s.as_str())) {
                new_art
            } else {
                String::new()
            };
            changes.status_updated = Some(p.player_name.clone());
            if np.has("isPlaying") && !p.is_playing && was_playing {
                changes.stopped.push(p.player_name.clone());
            }
        }

        self.support_album_art_payload =
            np.get_boolean("supportAlbumArtPayload", self.support_album_art_payload);

        if let Some(new_list) = np.get_string_list("playerList") {
            self.fallback_player = np.get_string_or_null("fallbackPlayer");
            for name in &new_list {
                if !self.players.contains_key(name) {
                    changes.list_updated = true;
                    self.players.insert(name.clone(), MprisPlayer::new(name));
                    changes.request_status.push(name.clone());
                }
            }
            let gone: Vec<String> = self.players.keys().filter(|k| !new_list.contains(k)).cloned().collect();
            for name in gone {
                changes.list_updated = true;
                if let Some(p) = self.players.remove(&name)
                    && p.is_playing
                {
                    changes.stopped.push(name);
                }
            }
        }
        changes
    }

    /// `playerList`: sorted by name, the fallback player last.
    pub fn player_list(&self) -> Vec<String> {
        let mut list: Vec<String> = self.players.keys().cloned().collect();
        list.sort_by(|a, b| {
            let fa = Some(a) == self.fallback_player.as_ref();
            let fb = Some(b) == self.fallback_player.as_ref();
            fa.cmp(&fb).then_with(|| a.cmp(b))
        });
        list
    }

    /// `playingPlayer`: a playing player, not the fallback one if another plays.
    pub fn playing_player(&self) -> Option<&MprisPlayer> {
        let mut playing: Vec<&MprisPlayer> = self.players.values().filter(|p| p.is_playing).collect();
        playing
            .sort_by_key(|p| (Some(&p.player_name) == self.fallback_player.as_ref(), p.player_name.clone()));
        playing.into_iter().next()
    }

    /// The player a command without a player name means: the playing one, else the first.
    pub fn default_player(&self) -> Option<&MprisPlayer> {
        self.playing_player().or_else(|| self.player_list().first().and_then(|n| self.players.get(n)))
    }
}

/// `sendCommand`'s value: a String, Boolean or Int.
enum Arg<'a> {
    S(&'a str),
    B(bool),
    I(i32),
}

/// `sendCommand`.
fn mpris_request(player: &str, method: &str, value: Arg<'_>) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_MPRIS_REQUEST);
    np.set_string("player", player);
    match value {
        Arg::S(s) => np.set_string(method, s),
        Arg::B(b) => np.set_boolean(method, b),
        Arg::I(i) => np.set_int(method, i),
    }
    np
}

/// The packet a control command sends, with `MprisPlayer`'s checks; `Err` when the player
/// does not allow it (the original then sends nothing).
pub fn control_packet(p: &mut MprisPlayer, verb: &str, arg: &str) -> Result<NetworkPacket, String> {
    let name = p.player_name.clone();
    let action = |a: &str| mpris_request(&name, "action", Arg::S(a));
    let refuse = |what: &str| Err(format!("{name} does not allow {what}"));
    match verb {
        "play-pause" if p.is_pause_allowed || p.is_play_allowed => Ok(action("PlayPause")),
        "play" if p.is_play_allowed => Ok(action("Play")),
        "pause" if p.is_pause_allowed => Ok(action("Pause")),
        "stop" => Ok(action("Stop")),
        "previous" if p.is_go_previous_allowed => Ok(action("Previous")),
        "next" if p.is_go_next_allowed => Ok(action("Next")),
        "play-pause" | "play" | "pause" | "previous" | "next" => refuse(verb),
        "loop" => match arg {
            "None" | "Track" | "Playlist" => Ok(mpris_request(&name, "setLoopStatus", Arg::S(arg))),
            _ => Err("loop takes None, Track or Playlist".into()),
        },
        "shuffle" => match arg {
            "on" | "off" => Ok(mpris_request(&name, "setShuffle", Arg::B(arg == "on"))),
            _ => Err("shuffle takes on or off".into()),
        },
        "volume" => {
            let v: i32 = arg.parse().map_err(|_| "volume takes 0 to 100")?;
            if !p.is_set_volume_allowed() {
                return refuse("setting the volume");
            }
            Ok(mpris_request(&name, "setVolume", Arg::I(v)))
        }
        "position" => {
            let ms: i32 = arg.parse().map_err(|_| "position takes milliseconds")?;
            if !p.is_seek_allowed() {
                return refuse("seeking");
            }
            p.last_position = i64::from(ms);
            p.last_position_time = Instant::now();
            Ok(mpris_request(&name, "SetPosition", Arg::I(ms)))
        }
        "seek" => {
            let micros = match arg {
                "" | "+" => SEEK_STEP_MICROS,
                "-" => -SEEK_STEP_MICROS,
                ms => ms.parse::<i64>().map_err(|_| "seek takes +, - or milliseconds")?.saturating_mul(1000),
            };
            let micros = i32::try_from(micros).map_err(|_| "seek offset too large")?;
            if !p.is_seek_allowed() {
                return refuse("seeking");
            }
            Ok(mpris_request(&name, "Seek", Arg::I(micros)))
        }
        "art" => Ok(mpris_request(&name, "albumArtUrl", Arg::S(&p.album_art_url))),
        _ => Err(format!("unknown mpris command {verb}")),
    }
}

/// `requestPlayerList`.
pub fn request_player_list() -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_MPRIS_REQUEST);
    np.set_boolean("requestPlayerList", true);
    np
}

/// `requestPlayerStatus`.
pub fn request_player_status(player: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_MPRIS_REQUEST);
    np.set_string("player", player);
    np.set_boolean("requestNowPlaying", true);
    np.set_boolean("requestVolume", true);
    np
}

fn status_line(device: &str, p: &MprisPlayer) -> String {
    format!(
        "mpris {device} {} playing={} title={} artist={} album={} pos={} length={} volume={} loop={} shuffle={} can-loop={} can-shuffle={} art={}",
        json(&p.player_name),
        p.is_playing,
        json(&p.title),
        json(&p.artist),
        json(&p.album),
        p.position(),
        p.length,
        p.volume,
        json(&p.loop_status),
        p.shuffle,
        p.is_loop_status_allowed,
        p.is_shuffle_allowed,
        json(&p.album_art_url),
    )
}

fn list_line(device: &str, list: &[String]) -> String {
    format!("mpris-players {device} {}", serde_json::to_string(list).unwrap_or_default())
}

fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("klink/albumart")
}

fn art_path(url: &str) -> PathBuf {
    let hash = sha2::Sha256::digest(url.as_bytes());
    cache_dir().join(hash.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

struct ContinueCheck {
    device: String,
    player: String,
}

#[derive(Default)]
struct Mpris {
    devices: HashMap<String, MprisState>,
    local: Option<Local>,
}

impl Mpris {
    /// `showContinueWatchingNotification`: after half a second, if it is still stopped.
    fn stopped(&self, device: &str, player: &MprisPlayer) {
        if player.play_start_time.elapsed() < Duration::from_secs(5) {
            return; // Playback was too short.
        }
        if let Some(local) = self.local.clone() {
            let check = ContinueCheck { device: device.into(), player: player.player_name.clone() };
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                local.send(check);
            });
        }
    }
}

impl Plugin for Mpris {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MPRIS]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MPRIS_REQUEST]
    }
    fn start(&mut self, local: Local) {
        self.local = Some(local);
    }
    fn loaded(&mut self, device: &str) -> Vec<NetworkPacket> {
        self.devices.entry(device.to_string()).or_default();
        // Always request the player list so the data is up to date.
        vec![request_player_list()]
    }
    fn unloaded(&mut self, device: &str) {
        self.devices.remove(device);
    }
    fn payload_to(&mut self, _device: &str, np: &NetworkPacket) -> Option<(PathBuf, String)> {
        // `payloadToDiskCache`.
        if !np.get_boolean("transferringAlbumArt", false) {
            return None;
        }
        let url = np.get_string("albumArtUrl", "");
        if !scheme(&url).is_some_and(|s| DEVICE_FETCH_SCHEMES.contains(&s.as_str())) {
            return None;
        }
        let path = art_path(&url);
        if path.exists() {
            return None;
        }
        let event = format!(
            "mpris-art {} {} {}",
            json(&np.get_string("player", "")),
            json(&url),
            json(&path.to_string_lossy())
        );
        Some((path, event))
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let state = self.devices.entry(device.to_string()).or_default();
        let changes = state.packet_received(np);
        let mut out = Out::default();
        for name in &changes.request_status {
            out.send.push(request_player_status(name));
        }
        if changes.list_updated {
            out.events.push(list_line(device, &state.player_list()));
        }
        if let Some(name) = &changes.status_updated
            && let Some(p) = state.players.get(name)
        {
            out.events.push(status_line(device, p));
        }
        let stopped: Vec<MprisPlayer> =
            changes.stopped.iter().filter_map(|n| state.players.get(n).cloned()).collect();
        for p in &stopped {
            self.stopped(device, p);
        }
        out
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        let Ok(check) = msg.downcast::<ContinueCheck>() else { return Out::default() };
        let Some(p) = self.devices.get(&check.device).and_then(|s| s.players.get(&check.player)) else {
            return Out::default();
        };
        if p.is_playing {
            return Out::default(); // Pause was too short: probably the gap between songs.
        }
        let Some(url) = p.http_url() else { return Out::default() };
        let url = videourls::convert_to_and_from_youtube_tv_links(url, false);
        let Some(url) = videourls::format_uri_with_seek(&url, p.position()) else { return Out::default() };
        Out::event(format!(
            "mpris-continue-watching {} {} title={} {}",
            check.device,
            json(&p.player_name),
            json(&p.title),
            json(&url)
        ))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "mpris" {
            return None;
        }
        let (device, rest) = word(rest);
        let (verb, rest) = word(rest);
        if device.is_empty() || verb.is_empty() {
            return Some(Err(format!("usage: {}", self.usage()[0])));
        }
        let Some((id, state)) =
            self.devices.iter_mut().find(|(id, _)| id.as_str() == device || id.starts_with(device))
        else {
            return Some(Err(format!("no media players known for {device}; is it paired and reachable?")));
        };
        let id = id.clone();
        let target = Target::Device(id.clone());
        let out = match verb {
            "refresh" => Out::send(request_player_list()),
            "players" => Out::event(list_line(&id, &state.player_list())),
            _ => {
                let takes_arg = matches!(verb, "loop" | "shuffle" | "volume" | "position" | "seek");
                let (arg, player) = if takes_arg { word(rest) } else { ("", rest) };
                let player = player.trim();
                let p = if player.is_empty() {
                    let name = state.default_player().map(|p| p.player_name.clone());
                    name.and_then(|n| state.players.get_mut(&n))
                } else {
                    state.players.get_mut(player)
                };
                let Some(p) = p else {
                    return Some(Err(format!("no player {}", json(player))));
                };
                match verb {
                    "status" => Out::event(status_line(&id, p)),
                    "art" => {
                        // `askTransferAlbumArt`.
                        if p.album_art_url.is_empty() {
                            return Some(Err(format!("{} has no album art", p.player_name)));
                        }
                        let path = art_path(&p.album_art_url);
                        if path.exists() {
                            Out::event(format!(
                                "mpris-art {} {} {}",
                                json(&p.player_name),
                                json(&p.album_art_url),
                                json(&path.to_string_lossy())
                            ))
                        } else if !scheme(&p.album_art_url)
                            .is_some_and(|s| DEVICE_FETCH_SCHEMES.contains(&s.as_str()))
                        {
                            Out::event(format!(
                                "mpris-art-url {} {}",
                                json(&p.player_name),
                                json(&p.album_art_url)
                            ))
                        } else if !state.support_album_art_payload {
                            return Some(Err(format!("{id} cannot send album art")));
                        } else {
                            match control_packet(p, verb, arg) {
                                Ok(np) => Out::send(np),
                                Err(e) => return Some(Err(e)),
                            }
                        }
                    }
                    _ => match control_packet(p, verb, arg) {
                        Ok(np) => Out::send(np),
                        Err(e) => return Some(Err(e)),
                    },
                }
            }
        };
        Some(Ok((target, out)))
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "mpris <device> players|refresh",
            "mpris <device> status|play|pause|play-pause|stop|next|previous|art [player]",
            "mpris <device> seek <+|-|ms>|position <ms>|volume <0-100>|loop <None|Track|Playlist>|shuffle <on|off> [player]",
        ]
    }
}

// ---------------------------------------------------------------------------------------------
// MprisReceiverPlugin

#[derive(Default)]
struct MprisReceiver {
    control: Option<mpsc::UnboundedSender<Control>>,
    /// Player names, in the order the bus watcher reports them.
    names: Vec<String>,
    players: BTreeMap<String, Snapshot>,
}

/// `sendPlayerList`.
pub fn player_list_packet(names: &[String]) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_MPRIS);
    np.set_string_list("playerList", names);
    np.set_boolean("supportAlbumArtPayload", true);
    np
}

/// `sendMetadata`.
pub fn metadata_packet(s: &Snapshot) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_MPRIS);
    np.set_string("player", &s.name);
    np.set_string("title", &s.title);
    np.set_string("artist", &s.artist);
    np.set_string("nowPlaying", &s.title); // GSConnect 50 (Ubuntu 22.04) needs this
    np.set_string("album", &s.album);
    np.set_boolean("isPlaying", s.is_playing);
    np.set_long("pos", s.pos);
    np.set_long("length", s.length);
    np.set_boolean("canPlay", s.can_play);
    np.set_boolean("canPause", s.can_pause);
    np.set_boolean("canGoPrevious", s.can_go_previous);
    np.set_boolean("canGoNext", s.can_go_next);
    np.set_boolean("canFastForward", s.can_seek);
    np.set_boolean("canRewind", s.can_seek);
    np.set_boolean("canSeek", s.can_seek);
    // Android sends a Float, which kotlinx writes like a double.
    np.set_double("rate", s.rate);
    np.set_int("volume", s.volume);
    np.set_string("albumArtUrl", &s.art_url);
    np
}

/// A local file behind a `file://` art url.
fn file_url_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    #[cfg(unix)]
    return Some(PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(out)));
    // file:///C:/art.png
    #[cfg(not(unix))]
    String::from_utf8(out).ok().map(|s| match s.strip_prefix('/') {
        Some(drive) if drive.as_bytes().get(1) == Some(&b':') => PathBuf::from(drive),
        _ => PathBuf::from(s),
    })
}

/// What the receiver does with a request; split out to be testable without a bus.
#[derive(Debug, PartialEq)]
pub enum ReceiverAction {
    SendList,
    SendArt(NetworkPacket, PathBuf),
    Control(Vec<Control>),
    Nothing,
}

/// `MprisReceiverPlugin.onPacketReceived`.
pub fn receiver_request(
    np: &NetworkPacket,
    device: &str,
    players: &BTreeMap<String, Snapshot>,
) -> ReceiverAction {
    if np.get_boolean("requestPlayerList", false) {
        return ReceiverAction::SendList;
    }
    let Some(name) = np.get_string_or_null("player") else { return ReceiverAction::Nothing };
    let Some(player) = players.get(&name) else { return ReceiverAction::Nothing };

    let art_url = np.get_string("albumArtUrl", "");
    if !art_url.is_empty() {
        // `sendAlbumArt`: only the current art, and only art this computer has as a file.
        if art_url != player.art_url {
            return ReceiverAction::Nothing;
        }
        let Some(path) = file_url_path(&art_url) else { return ReceiverAction::Nothing };
        let mut reply = NetworkPacket::new(PACKET_TYPE_MPRIS);
        reply.set_string("player", &name);
        reply.set_boolean("transferringAlbumArt", true);
        reply.set_string("albumArtUrl", &art_url);
        return ReceiverAction::SendArt(reply, path);
    }
    if np.get_boolean("requestNowPlaying", false) {
        return ReceiverAction::Control(vec![Control::Refresh(name, Some(device.to_string()))]);
    }
    let mut controls = Vec::new();
    if np.has("SetPosition") {
        controls.push(Control::SetPosition(name.clone(), np.get_long("SetPosition", 0)));
    }
    if np.has("Seek") {
        // Android ignores this; the desktop's media controls send it, and MPRIS can do it.
        controls.push(Control::Seek(name.clone(), np.get_long("Seek", 0)));
    }
    if np.has("setVolume") {
        // Setting the volume reports the player again, as Android's `sendMetadata` here.
        controls.push(Control::SetVolume(name.clone(), np.get_int("setVolume", 100)));
    }
    if np.has("action") {
        let action = np.get_string("action", "");
        if matches!(
            action.as_str(),
            "Play" | "Pause" | "PlayPause" | "Next" | "Previous" | "FastForward" | "Rewind" | "Stop"
        ) {
            controls.push(Control::Action(name, action));
        }
    }
    ReceiverAction::Control(controls)
}

impl Plugin for MprisReceiver {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MPRIS_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MPRIS]
    }
    fn start(&mut self, local: Local) {
        self.control = Some(players::spawn(move |event| {
            local.send(event);
        }));
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        vec![player_list_packet(&self.names)]
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        let Ok(event) = msg.downcast::<Event>() else { return Out::default() };
        match *event {
            Event::Players(names) => {
                self.players.retain(|n, _| names.contains(n));
                self.names = names;
                let mut out = Out::event(format!(
                    "media-players {}",
                    serde_json::to_string(&self.names).unwrap_or_default()
                ));
                out.broadcast.push(player_list_packet(&self.names));
                out
            }
            Event::Changed(snapshot, to) => {
                let np = metadata_packet(&snapshot);
                self.players.insert(snapshot.name.clone(), snapshot);
                let mut out = Out::default();
                match to {
                    Some(device) => out.to.push((device, np)),
                    None => out.broadcast.push(np),
                }
                out
            }
            Event::Unavailable(e) => Out::event(format!("media-unavailable {}", json(&e))),
        }
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        match receiver_request(np, device, &self.players) {
            ReceiverAction::SendList => Out::send(player_list_packet(&self.names)),
            ReceiverAction::SendArt(reply, path) => Out { files: vec![(reply, path)], ..Out::default() },
            ReceiverAction::Control(controls) => {
                if let Some(tx) = &self.control {
                    for c in controls {
                        let _ = tx.send(c);
                    }
                }
                Out::default()
            }
            ReceiverAction::Nothing => Out::default(),
        }
    }
    fn command(&mut self, w: &str, _rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "media-players" {
            return None;
        }
        let mut out = Out::default();
        for s in self.players.values() {
            out.events.push(format!(
                "media-player {} playing={} title={} artist={} pos={} length={} volume={}",
                json(&s.name),
                s.is_playing,
                json(&s.title),
                json(&s.artist),
                s.pos,
                s.length,
                s.volume
            ));
        }
        Some(Ok((Target::Local, out)))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["media-players"]
    }
}

// ---------------------------------------------------------------------------------------------
// SystemVolumePlugin

/// `Sink`.
#[derive(Debug, Clone, PartialEq)]
pub struct Sink {
    pub name: String,
    pub volume: i32,
    pub mute: bool,
    pub description: String,
    pub max_volume: i32,
    pub enabled: bool,
}

impl Sink {
    /// `Sink(JsonElement)`: kotlinx `SinkInfo`, where every field but `enabled` is required
    /// and numbers may be written as integers or decimals.
    pub fn from_json(v: &Value) -> Option<Sink> {
        let Value::Object(o) = v else { return None };
        let text = |k: &str| o.get(k)?.as_str();
        let num = |k: &str| o.get(k)?.as_f64().filter(|f| f.is_finite());
        let boolean = |k: &str| o.get(k)?.as_bool();
        Some(Sink {
            name: text("name")?.to_string(),
            volume: num("volume")?.round() as i32,
            mute: boolean("muted")?,
            description: text("description")?.to_string(),
            max_volume: num("maxVolume")?.round() as i32,
            enabled: if o.contains_key("enabled") { boolean("enabled")? } else { false },
        })
    }
}

/// `SystemVolumePlugin`'s state for one device.
#[derive(Debug, Default)]
pub struct SinkList {
    /// In the order the device sent them (`LinkedHashMap`).
    pub sinks: Vec<Sink>,
}

impl SinkList {
    /// `onPacketReceived`; true when something changed.
    pub fn packet_received(&mut self, np: &NetworkPacket) -> Option<Vec<String>> {
        if np.has("sinkList") {
            let mut sinks: Vec<Sink> = Vec::new();
            for obj in np.get_json_array("sinkList").unwrap_or(&[]) {
                // An invalid sink is skipped; a duplicate name keeps its first place.
                if let Some(sink) = Sink::from_json(obj) {
                    match sinks.iter_mut().find(|s| s.name == sink.name) {
                        Some(s) => *s = sink,
                        None => sinks.push(sink),
                    }
                }
            }
            self.sinks = sinks;
            return Some(self.sinks.iter().map(|s| s.name.clone()).collect());
        }
        let name = np.get_string("name", "");
        let sink = self.sinks.iter_mut().find(|s| s.name == name)?;
        if np.has("volume") {
            sink.volume = np.get_int("volume", sink.volume);
        }
        if np.has("muted") {
            sink.mute = np.get_boolean("muted", sink.mute);
        }
        if np.has("enabled") {
            sink.enabled = np.get_boolean("enabled", sink.enabled);
        }
        Some(vec![name])
    }

    /// `getDefaultSink`.
    pub fn default_sink(&self) -> Option<&Sink> {
        self.sinks.iter().find(|s| s.enabled)
    }
}

fn volume_request(name: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SYSTEMVOLUME_REQUEST);
    np.set_string("name", name);
    np
}

/// `sendVolume`.
pub fn send_volume(name: &str, volume: i32) -> NetworkPacket {
    let mut np = volume_request(name);
    np.set_int("volume", volume);
    np
}

/// `sendMute`.
pub fn send_mute(name: &str, mute: bool) -> NetworkPacket {
    let mut np = volume_request(name);
    np.set_boolean("muted", mute);
    np
}

/// `sendEnable`.
pub fn send_enable(name: &str) -> NetworkPacket {
    let mut np = volume_request(name);
    np.set_boolean("enabled", true);
    np
}

/// `requestSinkList`.
pub fn request_sink_list() -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SYSTEMVOLUME_REQUEST);
    np.set_boolean("requestSinks", true);
    np
}

fn sink_line(device: &str, s: &Sink) -> String {
    format!(
        "volume-sink {device} {} volume={} max={} muted={} default={} description={}",
        json(&s.name),
        s.volume,
        s.max_volume,
        s.mute,
        s.enabled,
        json(&s.description)
    )
}

#[derive(Default)]
struct SystemVolume {
    devices: HashMap<String, SinkList>,
}

impl Plugin for SystemVolume {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SYSTEMVOLUME]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SYSTEMVOLUME_REQUEST]
    }
    fn loaded(&mut self, device: &str) -> Vec<NetworkPacket> {
        self.devices.entry(device.to_string()).or_default();
        // Android asks when its volume screen opens; a command-line client asks at once.
        vec![request_sink_list()]
    }
    fn unloaded(&mut self, device: &str) {
        self.devices.remove(device);
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let list = self.devices.entry(device.to_string()).or_default();
        let whole = np.has("sinkList");
        let Some(changed) = list.packet_received(np) else { return Out::default() };
        let mut out = Out::default();
        if whole {
            out.events.push(format!(
                "volume-sinks {device} {}",
                serde_json::to_string(&changed).unwrap_or_default()
            ));
        }
        for name in changed {
            if let Some(s) = list.sinks.iter().find(|s| s.name == name) {
                out.events.push(sink_line(device, s));
            }
        }
        out
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "volume" {
            return None;
        }
        let (device, rest) = word(rest);
        let (verb, rest) = word(rest);
        if device.is_empty() || verb.is_empty() {
            return Some(Err(format!("usage: {}", self.usage()[0])));
        }
        let Some((id, list)) =
            self.devices.iter().find(|(id, _)| id.as_str() == device || id.starts_with(device))
        else {
            return Some(Err(format!("no volume control known for {device}; is it paired and reachable?")));
        };
        let target = Target::Device(id.clone());
        let pick = |name: &str| -> Result<String, String> {
            let name = name.trim();
            if name.is_empty() {
                list.default_sink().map(|s| s.name.clone()).ok_or_else(|| "no default sink".to_string())
            } else if let Some(s) = list.sinks.iter().find(|s| s.name == name || s.description == name) {
                Ok(s.name.clone())
            } else {
                Err(format!("no sink {}", json(name)))
            }
        };
        let out = match verb {
            "refresh" => Ok(Out::send(request_sink_list())),
            "list" => {
                Ok(Out { events: list.sinks.iter().map(|s| sink_line(id, s)).collect(), ..Out::default() })
            }
            "set" => {
                let (v, sink) = word(rest);
                match v.parse::<i32>() {
                    Ok(v) => pick(sink).map(|n| Out::send(send_volume(&n, v))),
                    Err(_) => Err("volume set <value> [sink]".into()),
                }
            }
            "mute" => pick(rest).map(|n| Out::send(send_mute(&n, true))),
            "unmute" => pick(rest).map(|n| Out::send(send_mute(&n, false))),
            "default" if !rest.trim().is_empty() => pick(rest).map(|n| Out::send(send_enable(&n))),
            _ => Err(format!("usage: {}", self.usage()[0])),
        };
        Some(out.map(|o| (target, o)))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["volume <device> list|refresh|set <value> [sink]|mute [sink]|unmute [sink]|default <sink>"]
    }
}

/// The desktop's `SystemVolumePlugin`: the other device sets this computer's PulseAudio/PipeWire
/// sinks, through `pactl`.
struct LocalSinks;

/// `sendSinkList` from Windows' outputs.
#[cfg(windows)]
fn output_list(outputs: &[klink_win::sound::Output]) -> NetworkPacket {
    let list = outputs
        .iter()
        .map(|o| {
            let mut m = Map::new();
            m.insert("name".into(), Value::from(o.id.as_str()));
            m.insert("muted".into(), Value::Bool(o.muted));
            m.insert("description".into(), Value::from(o.name.as_str()));
            m.insert("volume".into(), Value::from((o.volume * 65536.0).round() as i64));
            m.insert("maxVolume".into(), Value::from(65536));
            m.insert("enabled".into(), Value::Bool(o.default));
            Value::Object(m)
        })
        .collect();
    let mut np = NetworkPacket::new(PACKET_TYPE_SYSTEMVOLUME);
    np.set_json("sinkList", Some(Value::Array(list)));
    np
}

#[cfg(not(windows))]
fn pactl(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("pactl").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(any(not(windows), test))]
/// `sendSinkList` from `pactl -f json list sinks` and the default sink's name.
fn local_sink_list(sinks_json: &str, default: &str) -> NetworkPacket {
    let sinks: Vec<serde_json::Value> = serde_json::from_str(sinks_json).unwrap_or_default();
    let list = sinks
        .iter()
        .filter_map(|s| {
            let name = s["name"].as_str()?;
            // PulseAudio has one volume per channel; the desktop reports the loudest.
            let volume = s["volume"]
                .as_object()
                .map_or(0, |ch| ch.values().filter_map(|c| c["value"].as_i64()).max().unwrap_or(0));
            let mut o = Map::new();
            o.insert("name".into(), Value::from(name));
            o.insert("muted".into(), Value::Bool(s["mute"].as_bool().unwrap_or(false)));
            o.insert("description".into(), Value::from(s["description"].as_str().unwrap_or(name)));
            o.insert("volume".into(), Value::from(volume));
            o.insert("maxVolume".into(), Value::from(65536));
            o.insert("enabled".into(), Value::Bool(name == default));
            Some(Value::Object(o))
        })
        .collect();
    let mut np = NetworkPacket::new(PACKET_TYPE_SYSTEMVOLUME);
    np.set_json("sinkList", Some(Value::Array(list)));
    np
}

impl Plugin for LocalSinks {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SYSTEMVOLUME_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SYSTEMVOLUME]
    }
    #[cfg(windows)]
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let id = np.get_string("name", "");
        // shortcut: the default output stays as it is, as Windows has no public call to change it.
        let set = || {
            if np.has("volume") {
                klink_win::sound::set_volume(&id, np.get_int("volume", 0) as f32 / 65536.0)?;
            }
            if np.has("muted") {
                klink_win::sound::set_muted(&id, np.get_boolean("muted", false))?;
            }
            Ok::<_, String>(())
        };
        let done = if np.has("requestSinks") || id.is_empty() { Ok(()) } else { set() };
        match done.and_then(|()| klink_win::sound::outputs()) {
            Ok(outputs) => Out::send(output_list(&outputs)),
            Err(e) => Out::event(format!("volume-error {device} {e}")),
        }
    }
    #[cfg(not(windows))]
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let name = np.get_string("name", "");
        if !np.has("requestSinks") {
            if name.is_empty() {
                return Out::default();
            }
            if np.has("volume") {
                pactl(&["set-sink-volume", &name, &np.get_int("volume", 0).max(0).to_string()]);
            }
            if np.has("muted") {
                pactl(&["set-sink-mute", &name, if np.get_boolean("muted", false) { "1" } else { "0" }]);
            }
            if np.get_boolean("enabled", false) {
                pactl(&["set-default-sink", &name]);
            }
        }
        // shortcut: changes made on this computer reach the other device only when it asks again
        // (its volume screen does on open); subscribe to `pactl subscribe` if live updates matter.
        let Some(sinks) = pactl(&["-f", "json", "list", "sinks"]) else {
            return Out::event(format!("volume-error {device} pactl is not available"));
        };
        let default = pactl(&["get-default-sink"]).unwrap_or_default();
        let mut out = Out::send(local_sink_list(&sinks, default.trim()));
        if !name.is_empty() {
            out.events.push(format!("volume-local {device} {}", json(&name)));
        }
        out
    }
    fn command(&mut self, _: &str, _: &str) -> Option<Result<(Target, Out), String>> {
        None
    }
    fn usage(&self) -> &'static [&'static str] {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(s: &str) -> NetworkPacket {
        NetworkPacket::unserialize(s).unwrap()
    }

    fn body(np: &NetworkPacket) -> String {
        let s = np.serialize().unwrap();
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        format!("{} {}", v["type"].as_str().unwrap(), v["body"])
    }

    #[test]
    fn player_list_adds_and_removes_players() {
        let mut st = MprisState::default();
        let c = st.packet_received(&packet(
            r#"{"id":1,"type":"kdeconnect.mpris","body":{"playerList":["VLC","Spotify"],"supportAlbumArtPayload":true,"fallbackPlayer":"VLC"}}"#,
        ));
        assert!(c.list_updated);
        assert_eq!(c.request_status, vec!["VLC", "Spotify"]);
        assert!(st.support_album_art_payload);
        assert_eq!(st.player_list(), vec!["Spotify", "VLC"], "the fallback player goes last");
        let c = st.packet_received(&packet(
            r#"{"id":1,"type":"kdeconnect.mpris","body":{"playerList":["VLC","Spotify"]}}"#,
        ));
        assert!(!c.list_updated);
        assert!(st.support_album_art_payload, "remembered");
        assert_eq!(st.fallback_player, None);
        let c = st
            .packet_received(&packet(r#"{"id":1,"type":"kdeconnect.mpris","body":{"playerList":["VLC"]}}"#));
        assert!(c.list_updated);
        assert_eq!(st.player_list(), vec!["VLC"]);
        assert_eq!(
            body(&request_player_status("VLC")),
            r#"kdeconnect.mpris.request {"player":"VLC","requestNowPlaying":true,"requestVolume":true}"#
        );
    }

    #[test]
    fn status_updates_a_known_player_only() {
        let mut st = MprisState::default();
        let c = st.packet_received(&packet(
            r#"{"id":1,"type":"kdeconnect.mpris","body":{"player":"VLC","title":"x"}}"#,
        ));
        assert_eq!(c.status_updated, None);
        st.packet_received(&packet(r#"{"id":1,"type":"kdeconnect.mpris","body":{"playerList":["VLC"]}}"#));
        let c = st.packet_received(&packet(
            r#"{"id":1,"type":"kdeconnect.mpris","body":{"player":"VLC","title":"Song","artist":"A","isPlaying":true,"pos":1000,"length":5000,"volume":70,"canSeek":false,"loopStatus":"Track","url":"https://www.youtube.com/","albumArtUrl":"ftp://x/y.png"}}"#,
        ));
        assert_eq!(c.status_updated.as_deref(), Some("VLC"));
        let p = &st.players["VLC"];
        assert_eq!((p.title.as_str(), p.artist.as_str(), p.volume, p.length), ("Song", "A", 70, 5000));
        assert!(p.is_playing() && p.is_loop_status_allowed && !p.is_shuffle_allowed);
        assert_eq!(p.url, "", "YouTube's hover preview url is dropped");
        assert_eq!(p.album_art_url, "", "a scheme outside ALLOWED_SCHEMES is dropped");
        assert!(p.position() >= 1000);
        assert!(!p.is_seek_allowed());
        // Pausing reports a stop; a packet without isPlaying does not.
        let c = st.packet_received(&packet(
            r#"{"id":1,"type":"kdeconnect.mpris","body":{"player":"VLC","isPlaying":false}}"#,
        ));
        assert_eq!(c.stopped, vec!["VLC"]);
        let c = st.packet_received(&packet(r#"{"id":1,"type":"kdeconnect.mpris","body":{"player":"VLC"}}"#));
        assert!(c.stopped.is_empty());
        assert_eq!(st.players["VLC"].position(), 1000, "paused: no extrapolation");
    }

    #[test]
    fn control_packets_follow_the_allowed_flags() {
        let mut p = MprisPlayer::new("VLC");
        assert_eq!(
            body(&control_packet(&mut p, "play-pause", "").unwrap()),
            r#"kdeconnect.mpris.request {"player":"VLC","action":"PlayPause"}"#
        );
        assert_eq!(
            body(&control_packet(&mut p, "next", "").unwrap()),
            r#"kdeconnect.mpris.request {"player":"VLC","action":"Next"}"#
        );
        assert_eq!(
            body(&control_packet(&mut p, "volume", "40").unwrap()),
            r#"kdeconnect.mpris.request {"player":"VLC","setVolume":40}"#
        );
        assert_eq!(
            body(&control_packet(&mut p, "shuffle", "on").unwrap()),
            r#"kdeconnect.mpris.request {"player":"VLC","setShuffle":true}"#
        );
        assert_eq!(
            body(&control_packet(&mut p, "loop", "Playlist").unwrap()),
            r#"kdeconnect.mpris.request {"player":"VLC","setLoopStatus":"Playlist"}"#
        );
        assert!(control_packet(&mut p, "position", "1000").is_err(), "length -1: not seekable yet");
        p.length = 9000;
        assert_eq!(
            body(&control_packet(&mut p, "position", "1000").unwrap()),
            r#"kdeconnect.mpris.request {"player":"VLC","SetPosition":1000}"#
        );
        assert_eq!(p.position(), 1000);
        assert_eq!(
            body(&control_packet(&mut p, "seek", "-").unwrap()),
            r#"kdeconnect.mpris.request {"player":"VLC","Seek":-10000000}"#
        );
        assert_eq!(
            body(&control_packet(&mut p, "seek", "2500").unwrap()),
            r#"kdeconnect.mpris.request {"player":"VLC","Seek":2500000}"#
        );
        p.is_go_next_allowed = false;
        assert!(control_packet(&mut p, "next", "").is_err());
        p.is_play_allowed = false;
        p.is_pause_allowed = false;
        assert!(control_packet(&mut p, "play-pause", "").is_err());
        assert!(control_packet(&mut p, "stop", "").is_ok(), "stop has no check");
        p.volume = -1;
        assert!(control_packet(&mut p, "volume", "10").is_err());
    }

    #[test]
    fn playing_player_prefers_non_fallback() {
        let mut st = MprisState::default();
        st.packet_received(&packet(
            r#"{"id":1,"type":"kdeconnect.mpris","body":{"playerList":["a","b"],"fallbackPlayer":"a"}}"#,
        ));
        for n in ["a", "b"] {
            st.packet_received(&packet(&format!(
                r#"{{"id":1,"type":"kdeconnect.mpris","body":{{"player":"{n}","isPlaying":true}}}}"#
            )));
        }
        assert_eq!(st.playing_player().unwrap().player_name, "b");
        assert_eq!(st.default_player().unwrap().player_name, "b");
    }

    #[test]
    fn receiver_answers_requests() {
        let mut players = BTreeMap::new();
        players.insert(
            "VLC".to_string(),
            Snapshot { name: "VLC".into(), art_url: "file:///tmp/a%20b.png".into(), ..Snapshot::default() },
        );
        let r = |s: &str| receiver_request(&packet(s), "dev", &players);
        assert_eq!(
            r(r#"{"id":1,"type":"kdeconnect.mpris.request","body":{"requestPlayerList":true}}"#),
            ReceiverAction::SendList
        );
        assert_eq!(
            r(r#"{"id":1,"type":"kdeconnect.mpris.request","body":{"player":"nope","action":"Play"}}"#),
            ReceiverAction::Nothing
        );
        assert_eq!(
            r(
                r#"{"id":1,"type":"kdeconnect.mpris.request","body":{"player":"VLC","requestNowPlaying":true,"requestVolume":true}}"#
            ),
            ReceiverAction::Control(vec![Control::Refresh("VLC".into(), Some("dev".into()))])
        );
        assert_eq!(
            r(
                r#"{"id":1,"type":"kdeconnect.mpris.request","body":{"player":"VLC","SetPosition":5000,"Seek":-1000,"setVolume":30,"action":"Next"}}"#
            ),
            ReceiverAction::Control(vec![
                Control::SetPosition("VLC".into(), 5000),
                Control::Seek("VLC".into(), -1000),
                Control::SetVolume("VLC".into(), 30),
                Control::Action("VLC".into(), "Next".into()),
            ])
        );
        assert_eq!(
            r(r#"{"id":1,"type":"kdeconnect.mpris.request","body":{"player":"VLC","action":"Explode"}}"#),
            ReceiverAction::Control(vec![])
        );
        assert_eq!(
            r(
                r#"{"id":1,"type":"kdeconnect.mpris.request","body":{"player":"VLC","albumArtUrl":"file:///other.png"}}"#
            ),
            ReceiverAction::Nothing
        );
        match r(
            r#"{"id":1,"type":"kdeconnect.mpris.request","body":{"player":"VLC","albumArtUrl":"file:///tmp/a%20b.png"}}"#,
        ) {
            ReceiverAction::SendArt(np, path) => {
                assert_eq!(path, PathBuf::from("/tmp/a b.png"));
                assert_eq!(
                    body(&np),
                    r#"kdeconnect.mpris {"player":"VLC","transferringAlbumArt":true,"albumArtUrl":"file:///tmp/a%20b.png"}"#
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn receiver_packets() {
        assert_eq!(
            body(&player_list_packet(&["VLC".into()])),
            r#"kdeconnect.mpris {"playerList":["VLC"],"supportAlbumArtPayload":true}"#
        );
        let s =
            Snapshot { name: "VLC".into(), title: "T".into(), rate: 1.0, volume: 50, ..Snapshot::default() };
        assert_eq!(
            body(&metadata_packet(&s)),
            r#"kdeconnect.mpris {"player":"VLC","title":"T","artist":"","nowPlaying":"T","album":"","isPlaying":false,"pos":0,"length":0,"canPlay":false,"canPause":false,"canGoPrevious":false,"canGoNext":false,"canFastForward":false,"canRewind":false,"canSeek":false,"rate":1.0,"volume":50,"albumArtUrl":""}"#
        );
    }

    /// `SystemVolumePluginTest.kt`.
    #[test]
    fn system_volume() {
        assert_eq!(
            body(&send_volume("Sink 1", 85)),
            r#"kdeconnect.systemvolume.request {"name":"Sink 1","volume":85}"#
        );
        assert_eq!(
            body(&send_mute("Sink 1", true)),
            r#"kdeconnect.systemvolume.request {"name":"Sink 1","muted":true}"#
        );
        assert_eq!(
            body(&send_enable("Sink 1")),
            r#"kdeconnect.systemvolume.request {"name":"Sink 1","enabled":true}"#
        );
        assert_eq!(body(&request_sink_list()), r#"kdeconnect.systemvolume.request {"requestSinks":true}"#);

        let mut l = SinkList::default();
        let changed = l.packet_received(&packet(
            r#"{"id":1,"type":"kdeconnect.systemvolume","body":{"sinkList":[
                {"name":"Sink 1","description":"Speakers","muted":false,"volume":49.6,"maxVolume":65536,"enabled":true},
                {"name":"Sink 2","description":"HDMI","muted":true,"volume":10,"maxVolume":65536.0},
                {"name":"Bad","volume":"loud"}]}}"#,
        ));
        assert_eq!(changed, Some(vec!["Sink 1".to_string(), "Sink 2".to_string()]));
        assert_eq!(l.sinks[0].volume, 50);
        assert!(!l.sinks[1].enabled, "enabled defaults to false");
        assert_eq!(l.default_sink().unwrap().name, "Sink 1");
        l.packet_received(&packet(r#"{"id":1,"type":"kdeconnect.systemvolume","body":{"name":"Sink 2","volume":20,"muted":false,"enabled":true}}"#));
        assert_eq!((l.sinks[1].volume, l.sinks[1].mute, l.sinks[1].enabled), (20, false, true));
        assert_eq!(
            l.packet_received(&packet(
                r#"{"id":1,"type":"kdeconnect.systemvolume","body":{"name":"Nope","volume":1}}"#
            )),
            None
        );
    }

    #[test]
    fn urls() {
        assert_eq!(scheme("kdeconnect://artUri?x=1").as_deref(), Some("kdeconnect"));
        assert_eq!(scheme("no scheme"), None);
        assert_eq!(file_url_path("file:///a/%E2%9C%93.png"), Some(PathBuf::from("/a/✓.png")));
        assert_eq!(file_url_path("https://x/y"), None);
    }

    #[test]
    fn local_sinks_follow_the_desktop_format() {
        let pactl = r#"[{"name":"a","description":"Speakers","mute":false,
            "volume":{"front-left":{"value":30000},"front-right":{"value":45875}}},
            {"name":"b","mute":true,"volume":{}}]"#;
        let np = local_sink_list(pactl, "a");
        let mut list = SinkList::default();
        assert!(list.packet_received(&np).is_some());
        assert_eq!(list.sinks.len(), 2);
        let a = &list.sinks[0];
        assert_eq!(
            (a.name.as_str(), a.volume, a.max_volume, a.mute, a.enabled),
            ("a", 45875, 65536, false, true)
        );
        assert_eq!(a.description, "Speakers");
        assert!(list.sinks[1].mute && !list.sinks[1].enabled && list.sinks[1].description == "b");
    }
}
