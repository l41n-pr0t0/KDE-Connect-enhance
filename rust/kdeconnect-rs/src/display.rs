//! Extended second monitor for phones and tablets (ADR-040).
//!
//! Uses KDE Plasma's `krdpserver --virtual-monitor WxH@S --mode AdditionalDisplay --plasma`
//! together with `kscreen-doctor` to create a real, independent KWin Wayland display (not
//! mirroring): users drag their cursor and windows straight onto the tablet/phone, and can
//! configure resolution, scale, orientation and position live.

use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::net::{IpAddr, TcpListener, UdpSocket};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use api_rs::port::NetworkPacket;
use rand::Rng;
use serde::Serialize;

use crate::core::emit;
use crate::more::{Out, PairedDevice, Plugin, Target, word};

const DEFAULT_PORT: u16 = 3389;
const DEFAULT_USER: &str = "rustconnect";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    Left,
    Right,
    Above,
    Below,
}

impl Position {
    fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            "above" | "top" => Ok(Self::Above),
            "below" | "bottom" => Ok(Self::Below),
            _ => Err(format!("bad position {s:?}: use left, right, above or below")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Rotation {
    None,
    Left,
    Right,
    Inverted,
}

impl Rotation {
    fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "none" | "landscape" | "normal" | "0" => Ok(Self::None),
            "left" | "90" => Ok(Self::Left),
            "right" | "270" => Ok(Self::Right),
            "inverted" | "flipped" | "180" => Ok(Self::Inverted),
            _ => Err(format!("bad rotation {s:?}: use none, left, right or inverted")),
        }
    }

    fn kscreen_arg(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Left => "left",
            Self::Right => "right",
            Self::Inverted => "inverted",
        }
    }

    fn swaps_axes(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayConfig {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub position: Position,
    pub rotation: Rotation,
    pub quality: u32,
    pub port: Option<u16>,
    pub device: Option<String>,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1200,
            scale: 1.0,
            position: Position::Right,
            rotation: Rotation::None,
            quality: 85,
            port: None,
            device: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputInfo {
    pub name: String,
    pub enabled: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub rot_swapped: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DisplayStatus {
    pub active: bool,
    pub connected: bool,
    pub available: bool,
    pub output: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub position: Position,
    pub rotation: Rotation,
    pub quality: u32,
    pub error: String,
}

impl Default for DisplayStatus {
    fn default() -> Self {
        let cfg = DisplayConfig::default();
        Self {
            active: false,
            connected: false,
            available: has_tool("krdpserver") && has_tool("kscreen-doctor"),
            output: String::new(),
            host: String::new(),
            port: DEFAULT_PORT,
            user: DEFAULT_USER.into(),
            password: String::new(),
            url: String::new(),
            width: cfg.width,
            height: cfg.height,
            scale: cfg.scale,
            position: cfg.position,
            rotation: cfg.rotation,
            quality: cfg.quality,
            error: String::new(),
        }
    }
}

fn has_tool(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for n in chars.by_ref() {
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parses `kscreen-doctor -o` output into logical monitor rectangles.
pub fn parse_outputs(raw: &str) -> Vec<OutputInfo> {
    let text = strip_ansi(raw);
    let mut outputs = Vec::new();
    let mut cur: Option<OutputInfo> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Output:") {
            if let Some(prev) = cur.take() {
                outputs.push(prev);
            }
            let mut parts = rest.split_whitespace();
            let _idx = parts.next();
            if let Some(name) = parts.next() {
                cur = Some(OutputInfo {
                    name: name.to_string(),
                    enabled: false,
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                    rot_swapped: false,
                });
            }
        } else if let Some(info) = cur.as_mut() {
            if trimmed == "enabled" {
                info.enabled = true;
            } else if let Some(rot) = trimmed.strip_prefix("Rotation:") {
                let code = rot.trim();
                info.rot_swapped = matches!(code, "2" | "8");
            } else if let Some(geom) = trimmed.strip_prefix("Geometry:") {
                let mut parts = geom.split_whitespace();
                if let (Some(pos), Some(size)) = (parts.next(), parts.next())
                    && let (Some((xs, ys)), Some((ws, hs))) = (pos.split_once(','), size.split_once('x'))
                    && let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                        xs.parse::<i32>(),
                        ys.parse::<i32>(),
                        ws.parse::<i32>(),
                        hs.parse::<i32>(),
                    )
                {
                    info.x = x;
                    info.y = y;
                    info.width = w;
                    info.height = h;
                    info.enabled = true;
                }
            }
        }
    }
    if let Some(prev) = cur {
        outputs.push(prev);
    }
    outputs
}

/// Computes non-negative top-left logical positions for `(primary, virtual)` so KWin accepts
/// `left` and `above` placement (which would otherwise yield negative coordinates).
pub fn compute_positions(
    primary: &OutputInfo,
    virt_w: i32,
    virt_h: i32,
    scale: f64,
    position: Position,
    rotation: Rotation,
) -> ((i32, i32), (i32, i32)) {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let mut lw = (f64::from(virt_w) / scale).round() as i32;
    let mut lh = (f64::from(virt_h) / scale).round() as i32;
    if rotation.swaps_axes() {
        std::mem::swap(&mut lw, &mut lh);
    }
    match position {
        Position::Right => ((0, 0), (primary.width, 0)),
        Position::Left => ((lw, 0), (0, 0)),
        Position::Above => ((0, lh), (0, 0)),
        Position::Below => ((0, 0), (0, primary.height)),
    }
}

fn parse_spec(s: &str) -> Result<(u32, u32, f64), String> {
    let (res, scale_opt) = s.split_once('@').map_or((s, None), |(r, sc)| (r, Some(sc)));
    let (ws, hs) = res
        .split_once(['x', 'X'])
        .ok_or_else(|| format!("bad mode {s:?}: use WIDTHxHEIGHT[@SCALE], e.g. 1920x1200@1"))?;
    let w: u32 = ws.parse().map_err(|_| format!("bad width {ws:?}"))?;
    let h: u32 = hs.parse().map_or(Err(format!("bad height {hs:?}")), Ok)?;
    if !(640..=4096).contains(&w) || !(480..=4096).contains(&h) {
        return Err("resolution must be between 640x480 and 4096x4096".into());
    }
    let scale = match scale_opt {
        Some(sc) => sc.parse::<f64>().map_err(|_| format!("bad scale {sc:?}"))?,
        None => 1.0,
    };
    if !scale.is_finite() || !(0.5..=3.0).contains(&scale) {
        return Err("scale must be between 0.5 and 3.0".into());
    }
    Ok((w, h, scale))
}

pub fn parse_start_args(rest: &str) -> Result<DisplayConfig, String> {
    let mut cfg = DisplayConfig::default();
    for tok in rest.split_whitespace() {
        if let Some(v) = tok.strip_prefix("pos=").or_else(|| tok.strip_prefix("position=")) {
            cfg.position = Position::parse(v)?;
        } else if let Some(v) = tok.strip_prefix("rot=").or_else(|| tok.strip_prefix("rotation=")) {
            cfg.rotation = Rotation::parse(v)?;
        } else if let Some(v) = tok.strip_prefix("quality=") {
            let q: u32 = v.parse().map_err(|_| format!("bad quality {v:?}"))?;
            if !(10..=100).contains(&q) {
                return Err("quality must be between 10 and 100".into());
            }
            cfg.quality = q;
        } else if let Some(v) = tok.strip_prefix("port=") {
            let p: u16 = v.parse().map_err(|_| format!("bad port {v:?}"))?;
            if p < 1024 {
                return Err("port must be 1024 or higher".into());
            }
            cfg.port = Some(p);
        } else if let Some(v) = tok.strip_prefix("scale=") {
            let s: f64 = v.parse().map_err(|_| format!("bad scale {v:?}"))?;
            if !s.is_finite() || !(0.5..=3.0).contains(&s) {
                return Err("scale must be between 0.5 and 3.0".into());
            }
            cfg.scale = s;
        } else if let Some(v) = tok.strip_prefix("device=") {
            cfg.device = Some(v.to_string());
        } else if tok.contains('x') || tok.contains('X') {
            let (w, h, s) = parse_spec(tok)?;
            cfg.width = w;
            cfg.height = h;
            cfg.scale = s;
        } else {
            return Err(format!("unknown display option {tok:?}"));
        }
    }
    Ok(cfg)
}

fn generate_password() -> String {
    const CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789";
    let mut rng = rand::rng();
    (0..12).map(|_| CHARS[rng.random_range(0..CHARS.len())] as char).collect()
}

fn pick_port(wanted: Option<u16>) -> Result<u16, String> {
    if let Some(p) = wanted {
        return TcpListener::bind(("0.0.0.0", p))
            .map(|_| p)
            .map_err(|e| format!("port {p} is unavailable: {e}"));
    }
    for p in DEFAULT_PORT..=(DEFAULT_PORT + 10) {
        if TcpListener::bind(("0.0.0.0", p)).is_ok() {
            return Ok(p);
        }
    }
    Err("no free port in 3389..3399".into())
}

fn pick_host(paired: &[PairedDevice], device: Option<&str>) -> String {
    if let Some(peer_ip) = device
        .and_then(|q| paired.iter().find(|d| d.id == q || d.id.starts_with(q)))
        .or_else(|| paired.iter().find(|d| d.address.is_some()))
        .and_then(|d| d.address)
    {
        let sock = UdpSocket::bind(("0.0.0.0", 0));
        if let Ok(s) = sock
            && s.connect((peer_ip, 1716)).is_ok()
            && let Ok(addr) = s.local_addr()
        {
            return addr.ip().to_string();
        }
    }
    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in ifaces {
            if !iface.is_loopback()
                && let IpAddr::V4(v4) = iface.ip()
            {
                return v4.to_string();
            }
        }
    }
    "127.0.0.1".into()
}

fn cert_paths() -> Option<(PathBuf, PathBuf)> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    let dir = base.join("krdpserver");
    let crt = dir.join("krdp.crt");
    let key = dir.join("krdp.key");
    if crt.is_file() && key.is_file() { Some((crt, key)) } else { None }
}

fn read_kscreen_outputs() -> Vec<OutputInfo> {
    match Command::new("kscreen-doctor").arg("-o").output() {
        Ok(out) => parse_outputs(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => Vec::new(),
    }
}

fn apply_kscreen_layout(output_name: &str, cfg: &DisplayConfig) -> Result<(), String> {
    let outputs = read_kscreen_outputs();
    let Some(virt) = outputs.iter().find(|o| o.name == output_name) else {
        return Err(format!("output {output_name} is not present"));
    };
    let primary = outputs
        .iter()
        .find(|o| o.enabled && o.name != output_name && !o.name.starts_with("Virtual-"));
    let mut args = vec![
        format!("output.{output_name}.rotation.{}", cfg.rotation.kscreen_arg()),
        format!("output.{output_name}.scale.{}", cfg.scale),
    ];
    if let Some(p) = primary {
        // Recover the virtual output's unrotated logical size before applying the target rotation.
        let (mut vw, mut vh) = if virt.width > 0 && virt.height > 0 {
            (virt.width, virt.height)
        } else {
            (cfg.width as i32, cfg.height as i32)
        };
        if virt.rot_swapped {
            std::mem::swap(&mut vw, &mut vh);
        }
        let scale = if virt.width > 0 { 1.0 } else { cfg.scale };
        let ((px, py), (vx, vy)) = compute_positions(p, vw, vh, scale, cfg.position, cfg.rotation);
        args.push(format!("output.{}.position.{px},{py}", p.name));
        args.push(format!("output.{output_name}.position.{vx},{vy}"));
    }
    let out = Command::new("kscreen-doctor")
        .args(&args)
        .output()
        .map_err(|e| format!("kscreen-doctor failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("kscreen-doctor failed: {}", err.trim()));
    }
    Ok(())
}

fn status_line(st: &DisplayStatus) -> String {
    format!("display-status {}", serde_json::to_string(st).unwrap_or_default())
}

struct Running {
    child: Child,
    stop_flag: Arc<AtomicBool>,
}

struct Shared {
    status: DisplayStatus,
    cfg: DisplayConfig,
    /// krdpserver's last stderr line, shown when it exits on its own.
    last_err: String,
}

pub struct DisplayPlugin {
    paired: Vec<PairedDevice>,
    running: Option<Running>,
    shared: Arc<Mutex<Shared>>,
}

impl Default for DisplayPlugin {
    fn default() -> Self {
        Self {
            paired: Vec::new(),
            running: None,
            shared: Arc::new(Mutex::new(Shared {
                status: DisplayStatus::default(),
                cfg: DisplayConfig::default(),
                last_err: String::new(),
            })),
        }
    }
}

impl DisplayPlugin {
    fn lock_shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stop(&mut self) -> DisplayStatus {
        let had_output = !self.lock_shared().status.output.is_empty();
        if let Some(mut r) = self.running.take() {
            r.stop_flag.store(true, Ordering::SeqCst);
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
        if had_output {
            let outputs = read_kscreen_outputs();
            if let Some(p) = outputs.iter().find(|o| o.enabled && !o.name.starts_with("Virtual-"))
                && (p.x != 0 || p.y != 0)
            {
                let _ = Command::new("kscreen-doctor")
                    .arg(format!("output.{}.position.0,0", p.name))
                    .output();
            }
        }
        let mut s = self.lock_shared();
        s.status.active = false;
        s.status.connected = false;
        s.status.output.clear();
        s.status.password.clear();
        s.status.url.clear();
        s.status.error.clear();
        s.status.available = has_tool("krdpserver") && has_tool("kscreen-doctor");
        s.status.clone()
    }

    fn start_display(&mut self, cfg: DisplayConfig) -> Result<DisplayStatus, String> {
        if !has_tool("krdpserver") {
            return Err("krdpserver is not installed (install krdp on Plasma 6)".into());
        }
        if !has_tool("kscreen-doctor") {
            return Err("kscreen-doctor is not installed".into());
        }
        let _ = self.stop();
        let port = pick_port(cfg.port)?;
        let host = pick_host(&self.paired, cfg.device.as_deref());
        let password = generate_password();
        let baseline: HashSet<String> = read_kscreen_outputs().into_iter().map(|o| o.name).collect();

        let scale_str = if (cfg.scale - cfg.scale.round()).abs() < 1e-6 {
            format!("{}", cfg.scale.round() as i64)
        } else {
            format!("{}", cfg.scale)
        };
        let spec = format!("{}x{}@{scale_str}", cfg.width, cfg.height);
        let mut cmd = Command::new("krdpserver");
        cmd.args([
            "--virtual-monitor",
            &spec,
            "--mode",
            "AdditionalDisplay",
            "--plasma",
            "--address",
            "0.0.0.0",
            "--port",
            &port.to_string(),
            "--quality",
            &cfg.quality.to_string(),
            "-u",
            DEFAULT_USER,
            "-p",
            &password,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
        if let Some((crt, key)) = cert_paths() {
            cmd.arg("--certificate").arg(crt).arg("--certificate-key").arg(key);
        }
        let mut child = cmd.spawn().map_err(|e| format!("could not start krdpserver: {e}"))?;
        if let Some(err) = child.stderr.take() {
            let shared = self.shared.clone();
            thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    eprintln!("krdpserver: {line}");
                    if !line.trim().is_empty() {
                        shared.lock().unwrap_or_else(|e| e.into_inner()).last_err = line;
                    }
                }
            });
        }
        let stop_flag = Arc::new(AtomicBool::new(false));
        let url = format!("rdp://full%20address=s:{host}:{port}&username=s:{DEFAULT_USER}");

        let st = DisplayStatus {
            active: true,
            connected: false,
            available: true,
            output: String::new(),
            host,
            port,
            user: DEFAULT_USER.into(),
            password,
            url,
            width: cfg.width,
            height: cfg.height,
            scale: cfg.scale,
            position: cfg.position,
            rotation: cfg.rotation,
            quality: cfg.quality,
            error: String::new(),
        };
        {
            let mut s = self.lock_shared();
            s.status = st.clone();
            s.cfg = cfg;
            s.last_err.clear();
        }
        self.running = Some(Running { child, stop_flag: stop_flag.clone() });

        let shared = self.shared.clone();
        thread::spawn(move || watch_virtual_output(shared, baseline, stop_flag));
        Ok(st)
    }

    fn update_layout(&mut self, rest: &str) -> Result<DisplayStatus, String> {
        let mut cfg = self.lock_shared().cfg.clone();
        for tok in rest.split_whitespace() {
            if let Some(v) = tok.strip_prefix("pos=").or_else(|| tok.strip_prefix("position=")) {
                cfg.position = Position::parse(v)?;
            } else if let Some(v) = tok.strip_prefix("rot=").or_else(|| tok.strip_prefix("rotation=")) {
                cfg.rotation = Rotation::parse(v)?;
            } else if let Some(v) = tok.strip_prefix("scale=") {
                let s: f64 = v.parse().map_err(|_| format!("bad scale {v:?}"))?;
                if !s.is_finite() || !(0.5..=3.0).contains(&s) {
                    return Err("scale must be between 0.5 and 3.0".into());
                }
                cfg.scale = s;
            } else {
                return Err(format!("unknown layout option {tok:?}"));
            }
        }
        let output_name = {
            let mut s = self.lock_shared();
            s.cfg = cfg.clone();
            s.status.position = cfg.position;
            s.status.rotation = cfg.rotation;
            s.status.scale = cfg.scale;
            s.status.output.clone()
        };
        if !output_name.is_empty() {
            apply_kscreen_layout(&output_name, &cfg)?;
        }
        Ok(self.lock_shared().status.clone())
    }
}

fn watch_virtual_output(shared: Arc<Mutex<Shared>>, baseline: HashSet<String>, stop: Arc<AtomicBool>) {
    let mut applied_for = String::new();
    while !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_secs(1));
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let outputs = read_kscreen_outputs();
        let found = outputs
            .iter()
            .find(|o| o.name.starts_with("Virtual-") && !baseline.contains(&o.name))
            .map(|o| o.name.clone());
        match found {
            Some(name) if name != applied_for => {
                let cfg = shared.lock().unwrap_or_else(|e| e.into_inner()).cfg.clone();
                let err = apply_kscreen_layout(&name, &cfg).err().unwrap_or_default();
                let snap = {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    s.status.connected = true;
                    s.status.output.clone_from(&name);
                    s.status.error = err;
                    s.status.clone()
                };
                emit(status_line(&snap));
                applied_for = name;
            }
            None if !applied_for.is_empty() => {
                applied_for.clear();
                let snap = {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    s.status.connected = false;
                    s.status.output.clear();
                    s.status.clone()
                };
                emit(status_line(&snap));
            }
            _ => {}
        }
    }
}

impl Drop for DisplayPlugin {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

impl Plugin for DisplayPlugin {
    fn incoming(&self) -> &'static [&'static str] {
        &[]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[]
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        self.paired = paired.to_vec();
    }
    fn packet(&mut self, _device: &str, _np: &NetworkPacket) -> Out {
        Out::default()
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let (verb, _) = word(w);
        match verb {
            "display-start" => Some(
                parse_start_args(rest)
                    .and_then(|cfg| self.start_display(cfg))
                    .map(|st| (Target::Local, Out::event(status_line(&st)))),
            ),
            "display-stop" => Some(Ok((Target::Local, Out::event(status_line(&self.stop()))))),
            "display-layout" => Some(
                self.update_layout(rest).map(|st| (Target::Local, Out::event(status_line(&st)))),
            ),
            "display-status" => {
                // Reap krdpserver if it exited unexpectedly.
                if let Some(r) = self.running.as_mut()
                    && let Ok(Some(_)) = r.child.try_wait()
                {
                    let why = std::mem::take(&mut self.lock_shared().last_err);
                    let mut st = self.stop();
                    st.error = format!("krdpserver stopped: {}", if why.is_empty() { "no message" } else { &why });
                    self.lock_shared().status.error.clone_from(&st.error);
                    return Some(Ok((Target::Local, Out::event(status_line(&st)))));
                }
                let mut st = self.lock_shared().status.clone();
                st.available = has_tool("krdpserver") && has_tool("kscreen-doctor");
                Some(Ok((Target::Local, Out::event(status_line(&st)))))
            }
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "display-start [WxH[@S]] [pos=right|left|above|below] [rot=none|left|right|inverted] [quality=85] [port=3389] [device=<id>]",
            "display-layout [pos=right|left|above|below] [rot=none|left|right|inverted] [scale=<S>]",
            "display-stop",
            "display-status",
        ]
    }
}

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(DisplayPlugin::default())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kscreen_output_with_ansi_codes() {
        let sample = "\
\x1b[01;32mOutput: \x1b[0;0m1 Virtual-1280x720@1 abc
\tModes:  1:1024x768@60.00*!
\x1b[01;33m\tGeometry: \x1b[0;0m2048,0 1024x768
\tScale: 1
\x1b[01;32mOutput: \x1b[0;0m2 eDP-1 def
\tenabled
\x1b[01;33m\tGeometry: \x1b[0;0m0,0 2048x1280
";
        let outs = parse_outputs(sample);
        assert_eq!(outs.len(), 2);
        assert_eq!(outs[0].name, "Virtual-1280x720@1");
        assert_eq!((outs[0].x, outs[0].y, outs[0].width, outs[0].height), (2048, 0, 1024, 768));
        assert_eq!(outs[1].name, "eDP-1");
        assert_eq!((outs[1].x, outs[1].y, outs[1].width, outs[1].height), (0, 0, 2048, 1280));
    }

    #[test]
    fn computes_positions_with_scale_and_rotation() {
        let primary = OutputInfo {
            name: "eDP-1".into(),
            enabled: true,
            x: 0,
            y: 0,
            width: 2048,
            height: 1280,
            rot_swapped: false,
        };
        assert_eq!(
            compute_positions(&primary, 1920, 1200, 1.0, Position::Right, Rotation::None),
            ((0, 0), (2048, 0))
        );
        assert_eq!(
            compute_positions(&primary, 1920, 1200, 1.5, Position::Left, Rotation::None),
            ((1280, 0), (0, 0))
        );
        assert_eq!(
            compute_positions(&primary, 1920, 1200, 1.0, Position::Above, Rotation::Left),
            ((0, 1920), (0, 0))
        );
        assert_eq!(
            compute_positions(&primary, 1920, 1200, 1.0, Position::Below, Rotation::None),
            ((0, 0), (0, 1280))
        );
    }

    #[test]
    fn validates_start_args() {
        let cfg = parse_start_args("1920x1200@1.25 pos=left rot=portrait").unwrap_err();
        assert!(cfg.contains("bad rotation"));
        let ok = parse_start_args("1600x1000@1.25 pos=left rot=left quality=75 port=3395").unwrap();
        assert_eq!((ok.width, ok.height, ok.quality, ok.port), (1600, 1000, 75, Some(3395)));
        assert_eq!(ok.position, Position::Left);
        assert_eq!(ok.rotation, Rotation::Left);
        assert!(parse_start_args("320x200").is_err());
        assert!(parse_start_args("1920x1080@9").is_err());
        assert!(parse_start_args("port=80").is_err());
    }
}
