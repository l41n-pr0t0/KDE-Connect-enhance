//! Sync play (issue #4, ADR-039): the same song or video on this computer and a Rust-connect
//! phone at once. mpv plays here and is the clock: its play, pause and position (read over its
//! JSON IPC socket) go to the phone with this computer's time, and the phone follows (clock
//! offset by round-trip, drift by small speed nudges, seeks when far off). Play, pause and seek on
//! the phone come here as requests and are applied to mpv, so both sides take them.
//! Links: mpv plays them through yt-dlp; the phone gets yt-dlp's direct media address (the link
//! itself if yt-dlp cannot resolve it). Local files go to the phone as a payload over the paired
//! TLS connection, which it plays while it arrives; no HTTP port is opened.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use api_rs::port::NetworkPacket;
use serde_json::Value;

use crate::more::{Local, LocalMsg, Out, PairedDevice, Plugin, Target};
use crate::sound::resolve;

/// To the phone: `url` (or a file payload) and `title` to open; then `playing`, `pos` (ms) at
/// `at` (this computer's Unix ms); `t0`/`t1` answer a clock request; `ended` closes it.
pub const SYNC: &str = "kdeconnect.rustconnect.syncplay";
/// From the phone: `action` open (`url`), ready, play, pause, seek (`pos` ms), stop (the phone
/// leaves; this computer keeps playing), clock (`t0`).
pub const SYNC_REQUEST: &str = "kdeconnect.rustconnect.syncplay.request";

/// How often mpv's position is sent while nothing happens: the phone corrects drift against it.
const HEARTBEAT: Duration = Duration::from_secs(2);

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(SyncPlay::default())]
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

/// What a line from mpv's IPC socket means here.
#[derive(Debug, PartialEq)]
pub enum MpvLine {
    /// Something changed (pause, a seek, the file started): ask for the position.
    AskPosition,
    Position(f64),
    Ended,
}

/// Request id of `get_property time-pos`, to tell its reply from the others.
const POS_REQUEST: i64 = 7;

pub fn mpv_line(line: &str, paused: &mut bool) -> Option<MpvLine> {
    let v: Value = serde_json::from_str(line).ok()?;
    match v.get("event").and_then(Value::as_str) {
        Some("property-change") if v["name"] == "pause" => {
            *paused = v["data"].as_bool().unwrap_or(*paused);
            Some(MpvLine::AskPosition)
        }
        Some("playback-restart") => Some(MpvLine::AskPosition),
        Some("end-file" | "shutdown") => Some(MpvLine::Ended),
        Some(_) => None,
        None if v["request_id"] == POS_REQUEST => v["data"].as_f64().map(MpvLine::Position),
        None => None,
    }
}

fn mpv_command(args: Value) -> String {
    format!("{}\n", serde_json::json!({ "command": args }))
}

/// Messages from the session's threads, tagged with its number so a closed session's are dropped.
enum Msg {
    State(u64, bool, i64, i64),
    Resolved(u64, String),
    Ended(u64),
}

struct Session {
    id: u64,
    device: String,
    mpv: Child,
    socket: PathBuf,
    /// For commands to mpv; `None` until mpv has opened its socket.
    writer: Option<UnixStream>,
    /// Commands from before mpv opened its socket (a small file reaches the phone first, whose
    /// "ready" would otherwise be lost and leave both paused); sent once mpv answers.
    pending: Vec<Value>,
}

impl Session {
    fn send(&mut self, args: Value) {
        if self.writer.is_none() {
            self.writer = UnixStream::connect(&self.socket).ok();
        }
        let sent = self.writer.as_mut().is_some_and(|w| w.write_all(mpv_command(args.clone()).as_bytes()).is_ok());
        if !sent {
            self.writer = None;
            self.pending.push(args);
        }
    }

    fn flush(&mut self) {
        for args in std::mem::take(&mut self.pending) {
            self.send(args);
        }
    }
}

#[derive(Default)]
pub struct SyncPlay {
    session: Option<Session>,
    sessions: u64,
    paired: Vec<PairedDevice>,
    local: Option<Local>,
}

fn packet() -> NetworkPacket {
    NetworkPacket::new(SYNC)
}

fn ended_packet() -> NetworkPacket {
    let mut np = packet();
    np.set_boolean("ended", true);
    np
}

/// `yt-dlp -g`: one address with sound and picture (or sound only) that a plain player opens.
/// Over IPv4: sites like YouTube tie the address to the asker's IP, and on one Wi-Fi the phone
/// shares this computer's public IPv4 but not its IPv6 address.
fn direct_url(url: &str) -> Option<String> {
    let out = Command::new("yt-dlp")
        .args(["-g", "-f", "b/ba", "--force-ipv4", "--no-playlist", "--no-warnings", url])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    out.status.success().then(|| s.lines().next().map(str::to_string)).flatten()
}

/// Reads mpv's socket until it closes: changes and heartbeats become positions for the phone.
fn watch(local: Local, id: u64, socket: PathBuf) {
    let stream = (0..100).find_map(|_| {
        std::thread::sleep(Duration::from_millis(100));
        UnixStream::connect(&socket).ok()
    });
    let Some(stream) = stream else {
        local.send(Msg::Ended(id));
        return;
    };
    let ask = mpv_command(serde_json::json!(["get_property", "time-pos"]))
        .replace("}\n", &format!(",\"request_id\":{POS_REQUEST}}}\n"));
    if let Ok(mut w) = stream.try_clone() {
        let _ = w.write_all(mpv_command(serde_json::json!(["observe_property", 1, "pause"])).as_bytes());
        let ask = ask.clone();
        std::thread::spawn(move || {
            while w.write_all(ask.as_bytes()).is_ok() {
                std::thread::sleep(HEARTBEAT);
            }
        });
    }
    let mut asker = stream.try_clone().ok();
    let mut paused = true;
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        match mpv_line(&line, &mut paused) {
            Some(MpvLine::AskPosition) => {
                if let Some(w) = &mut asker {
                    let _ = w.write_all(ask.as_bytes());
                }
            }
            Some(MpvLine::Position(s)) => {
                local.send(Msg::State(id, !paused, (s * 1000.0) as i64, now_ms()));
            }
            Some(MpvLine::Ended) => break,
            None => {}
        }
    }
    local.send(Msg::Ended(id));
}

impl SyncPlay {
    fn stop(&mut self) -> Option<String> {
        let mut s = self.session.take()?;
        let _ = s.mpv.kill();
        let _ = s.mpv.wait();
        let _ = std::fs::remove_file(&s.socket);
        Some(s.device)
    }

    /// Opens [src] (a link or a file here) in mpv, paused until the phone is ready, and sends it there.
    fn start(&mut self, device: &str, src: &str) -> Result<Out, String> {
        let local = self.local.clone().ok_or("not started")?;
        let file = if src.contains("://") && !src.starts_with("file://") {
            None
        } else {
            let p = Path::new(src.strip_prefix("file://").unwrap_or(src));
            let p = p.canonicalize().map_err(|e| format!("{src}: {e}"))?;
            if !p.is_file() {
                return Err(format!("{src} is not a file"));
            }
            Some(p)
        };
        self.stop();
        self.sessions += 1;
        let id = self.sessions;
        let socket = std::env::var_os("XDG_RUNTIME_DIR")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(format!("rustconnect-syncplay-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let target = file.as_ref().map_or(src.to_string(), |p| p.display().to_string());
        let mpv = Command::new("mpv")
            .arg(format!("--input-ipc-server={}", socket.display()))
            .args(["--force-window=yes", "--pause", "--keep-open=no", "--idle=no", "--"])
            .arg(&target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("mpv: {e} (install mpv)"))?;
        self.session = Some(Session { id, device: device.to_string(), mpv, socket: socket.clone(), writer: None, pending: Vec::new() });
        let watcher = local.clone();
        std::thread::spawn(move || watch(watcher, id, socket));

        let title = file
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or(src.to_string(), |n| n.to_string_lossy().into_owned());
        let mut np = packet();
        np.set_string("title", &title);
        Ok(match file {
            Some(path) => Out { files: vec![(np, path)], ..Out::default() },
            None => {
                let url = src.to_string();
                std::thread::spawn(move || {
                    let direct = direct_url(&url).unwrap_or(url);
                    local.send(Msg::Resolved(id, direct));
                });
                Out::default()
            }
        })
    }

    fn mpv(&mut self, device: &str, args: Value) {
        if let Some(s) = self.session.as_mut().filter(|s| s.device == device) {
            s.send(args);
        }
    }
}

impl Drop for SyncPlay {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Plugin for SyncPlay {
    fn incoming(&self) -> &'static [&'static str] {
        &[SYNC_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[SYNC]
    }
    fn start(&mut self, local: Local) {
        self.local = Some(local);
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        self.paired = paired.to_vec();
    }
    fn unloaded(&mut self, device: &str) {
        // The computer keeps playing: only the phone left.
        if let Some(s) = &mut self.session
            && s.device == device
        {
            s.device.clear();
        }
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        match np.get_string("action", "").as_str() {
            "clock" => {
                let mut r = packet();
                r.set_long("t0", np.get_long("t0", 0));
                r.set_long("t1", now_ms());
                return Out::send(r);
            }
            "open" => {
                return self
                    .start(device, &np.get_string("url", ""))
                    .unwrap_or_else(|e| Out::send({
                        let mut r = ended_packet();
                        r.set_string("error", &e);
                        r
                    }));
            }
            "ready" | "play" => self.mpv(device, serde_json::json!(["set_property", "pause", false])),
            "pause" => self.mpv(device, serde_json::json!(["set_property", "pause", true])),
            "seek" => {
                let secs = np.get_long("pos", 0) as f64 / 1000.0;
                self.mpv(device, serde_json::json!(["seek", secs, "absolute+exact"]));
            }
            // The phone leaves; the computer keeps playing.
            "stop" => self.unloaded(device),
            _ => {}
        }
        Out::default()
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        let Ok(msg) = msg.downcast::<Msg>() else { return Out::default() };
        let Some((current, device)) = self.session.as_ref().map(|s| (s.id, s.device.clone())) else {
            return Out::default();
        };
        let (id, np) = match *msg {
            Msg::State(id, playing, pos, at) => {
                // mpv answers: its socket is up.
                if let Some(s) = self.session.as_mut().filter(|s| s.id == id) {
                    s.flush();
                }
                let mut np = packet();
                np.set_boolean("playing", playing);
                np.set_long("pos", pos);
                np.set_long("at", at);
                (id, np)
            }
            Msg::Resolved(id, url) => {
                let mut np = packet();
                np.set_string("url", &url);
                np.set_string("title", &url);
                (id, np)
            }
            Msg::Ended(id) => {
                if id == current {
                    self.stop();
                }
                (id, ended_packet())
            }
        };
        if id != current || device.is_empty() {
            return Out::default();
        }
        Out { to: vec![(device, np)], ..Out::default() }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "sync-play" => {
                let (q, src) = crate::more::word(rest);
                let (src, device) = (src.trim(), resolve(&self.paired, q));
                Some(match device {
                    Ok(_) if src.is_empty() => Err("usage: sync-play <device> <link|file>".into()),
                    Ok(d) => self.start(&d, src).map(|out| (Target::Device(d), out)),
                    Err(e) => Err(e),
                })
            }
            "sync-stop" => Some(match self.stop() {
                // The phone already left: only mpv to close.
                Some(d) if d.is_empty() => Ok((Target::Local, Out::default())),
                Some(d) => Ok((Target::Device(d), Out::send(ended_packet()))),
                None => Err("nothing is sync playing".into()),
            }),
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "sync-play <device> <link|file> (play here and on the phone together; mpv)",
            "sync-stop (close sync play)",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpv_lines() {
        let mut paused = true;
        let pause = r#"{"event":"property-change","id":1,"name":"pause","data":false}"#;
        assert_eq!(mpv_line(pause, &mut paused), Some(MpvLine::AskPosition));
        assert!(!paused);
        assert_eq!(mpv_line(r#"{"event":"playback-restart"}"#, &mut paused), Some(MpvLine::AskPosition));
        assert_eq!(
            mpv_line(r#"{"data":12.5,"request_id":7,"error":"success"}"#, &mut paused),
            Some(MpvLine::Position(12.5))
        );
        // Not ours, or no position yet (before the file loads).
        assert_eq!(mpv_line(r#"{"data":3.0,"request_id":0,"error":"success"}"#, &mut paused), None);
        assert_eq!(mpv_line(r#"{"data":null,"request_id":7,"error":"property unavailable"}"#, &mut paused), None);
        assert_eq!(mpv_line(r#"{"event":"end-file","reason":"quit"}"#, &mut paused), Some(MpvLine::Ended));
        assert_eq!(mpv_line("not json", &mut paused), None);
    }

    #[test]
    fn position_request_carries_its_id() {
        let ask = mpv_command(serde_json::json!(["get_property", "time-pos"]))
            .replace("}\n", &format!(",\"request_id\":{POS_REQUEST}}}\n"));
        let v: Value = serde_json::from_str(ask.trim()).unwrap();
        assert_eq!(v["request_id"], POS_REQUEST);
        assert_eq!(v["command"][1], "time-pos");
    }
}
