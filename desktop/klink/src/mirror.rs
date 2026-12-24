//! Android screen mirroring and control over USB, with scrcpy and adb (ADR-018).
//!
//! A watcher polls `adb devices -l`. When a phone with USB debugging is plugged in and has
//! authorized this computer, the watcher works out which paired KDE Connect device it is
//! (a serial pinned earlier, then the phone's IP addresses against the device's link, then
//! its names) and, in `auto` mode (not the default), opens a scrcpy window for it with keyboard and mouse
//! control. Unplugging closes the window; closing the window leaves the phone alone until it
//! is plugged in again or `mirror` is typed.
//!
//! Commands: `usb`, `mirror [device|serial] [scrcpy args]`, `mirror-stop [device|serial]`,
//! `usb-link <serial> <device>`, `usb-input <device|serial> key|text|tap|swipe ...`.
//!
//! Events: `usb-unauthorized`, `usb-connected`, `usb-unpaired`, `usb-ambiguous`,
//! `usb-unplugged`, `mirror-started`, `mirror-stopped`, `mirror-failed`, `usb-input`,
//! `usb-input-failed`.

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use klink_protocol::NetworkPacket;

use crate::more::{Local, Out, PairedDevice, Plugin, Target, json, word};

/// To a Knit phone: whether it is plugged in here (and authorized) and mirrored, so it
/// shows its USB actions only then (ADR-031). Sent when that changes, and on request.
pub const USB_STATE: &str = "kdeconnect.klink.usb";
/// From a Knit phone: `action` mirror, camera, audio, wifi or stop; none asks for the state.
pub const USB_REQUEST: &str = "kdeconnect.klink.usb.request";

const POLL: Duration = Duration::from_millis(1500);
/// The port `adb tcpip` opens for wireless mirroring (Android 10 and older, and the fallback).
const ADB_TCP_PORT: u16 = 5555;
/// The Knit phone app: granted WRITE_SECURE_SETTINGS over the cable once, so it can turn
/// Android 11+'s Wireless debugging back on by itself after a restart.
const KLINK_PACKAGE: &str = "io.github.l41n_pr0t0.klink";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Mirror a paired phone as soon as it is plugged in and authorized.
    Auto,
    /// Watch and report; mirror only on `mirror`.
    Manual,
    /// No watcher; `mirror` still works.
    Off,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub mode: Mode,
    pub adb: String,
    pub scrcpy: String,
    /// Extra scrcpy arguments; `None` means the defaults ([DEFAULT_SCRCPY_ARGS]).
    pub scrcpy_args: Option<Vec<String>>,
    /// Where `usb.json` (serial to device pins) is kept.
    pub store: Option<PathBuf>,
}

/// Keep the phone's screen on while it is mirrored; scrcpy restores the setting on exit.
pub const DEFAULT_SCRCPY_ARGS: &[&str] = &["--stay-awake"];
/// Over Wi-Fi (an `ip:port` serial): full resolution at 8 Mbit/s stalls on an ordinary home link, and
/// 50 ms of audio buffer crackles with Wi-Fi jitter. Given first, so `scrcpy_args` can override them.
const WIFI_SCRCPY_ARGS: &[&str] = &["--max-size=1280", "--video-bit-rate=4M", "--audio-buffer=120"];

/// [name] from the `scrcpy` folder beside this program when there is one (the Windows install
/// puts scrcpy and its adb there), else from the PATH.
fn bundled(name: &str) -> String {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    std::env::current_exe()
        .ok()
        .and_then(|me| Some(me.parent()?.join("scrcpy").join(&exe)))
        .filter(|p| p.is_file())
        .map_or_else(|| name.to_string(), |p| p.to_string_lossy().into_owned())
}

impl Default for Options {
    fn default() -> Self {
        Options {
            // Opening a window on every plug-in surprised people; `--mirror auto` asks for it.
            mode: Mode::Manual,
            adb: std::env::var("ADB").unwrap_or_else(|_| bundled("adb")),
            scrcpy: std::env::var("SCRCPY").unwrap_or_else(|_| bundled("scrcpy")),
            scrcpy_args: None,
            store: None,
        }
    }
}

impl Mode {
    pub fn parse(s: &str) -> Result<Mode, String> {
        match s {
            "auto" => Ok(Mode::Auto),
            "manual" => Ok(Mode::Manual),
            "off" => Ok(Mode::Off),
            _ => Err(format!("--mirror: expected auto, manual or off, got {s}")),
        }
    }
}

static OPTIONS: Mutex<Option<Options>> = Mutex::new(None);
/// The one running watcher's state, for `shutdown`.
static SHARED: Mutex<Option<Arc<Mutex<State>>>> = Mutex::new(None);

/// Set from the command line before the core starts.
pub fn configure(options: Options) {
    *OPTIONS.lock().unwrap_or_else(|e| e.into_inner()) = Some(options);
}

fn options() -> Options {
    OPTIONS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// Closes every scrcpy window this client opened; call before exiting.
pub fn shutdown() {
    let shared = SHARED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(shared) = shared {
        let mut state = lock(&shared);
        for phone in state.phones.values_mut() {
            if let Some(mut child) = phone.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        state.stopped = true;
    }
}

// ---- adb output ----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDevice {
    pub serial: String,
    /// `device` (authorized), `unauthorized`, `offline`, ...
    pub state: String,
    /// `model:` from `adb devices -l`, with its underscores.
    pub model: String,
}

/// `adb devices -l`: the phones attached over USB (not emulators or adb over TCP).
pub fn parse_devices(out: &str) -> Vec<UsbDevice> {
    out.lines()
        .filter(|l| !l.starts_with("List of devices") && !l.starts_with('*'))
        .filter_map(|l| {
            let mut fields = l.split_whitespace();
            let serial = fields.next()?.to_string();
            let state = fields.next()?.to_string();
            let rest: Vec<&str> = fields.collect();
            let usb = rest.iter().any(|f| f.starts_with("usb:"))
                || (!serial.contains(':') && !serial.starts_with("emulator-"));
            if !usb {
                return None;
            }
            let model = rest.iter().find_map(|f| f.strip_prefix("model:")).unwrap_or("").to_string();
            Some(UsbDevice { serial, state, model })
        })
        .collect()
}

/// What the phone says about itself, for matching it to a paired device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Settings' device name, Bluetooth name, manufacturer + model, model.
    pub names: Vec<String>,
    pub addresses: Vec<IpAddr>,
    pub app_installed: bool,
}

const SEP: &str = "--klink--";

fn facts_script() -> String {
    format!(
        "settings get global device_name; echo {SEP}; settings get secure bluetooth_name; echo {SEP}; \
         getprop ro.product.manufacturer; echo {SEP}; getprop ro.product.model; echo {SEP}; \
         ip -o addr 2>/dev/null; echo {SEP}; pm path {KLINK_PACKAGE} 2>/dev/null"
    )
}

pub fn parse_facts(out: &str) -> Facts {
    let parts: Vec<&str> = out.split(SEP).map(str::trim).collect();
    let part = |i: usize| parts.get(i).copied().unwrap_or("");
    let clean = |s: &str| {
        let s = s.trim();
        (!s.is_empty() && s != "null").then(|| s.to_string())
    };
    let mut names = Vec::new();
    let mut add = |n: Option<String>| {
        if let Some(n) = n
            && !names.contains(&n)
        {
            names.push(n);
        }
    };
    add(clean(part(0)));
    add(clean(part(1)));
    let (manufacturer, model) = (clean(part(2)), clean(part(3)));
    if let (Some(a), Some(b)) = (&manufacturer, &model) {
        add(Some(format!("{a} {b}")));
    }
    add(model);
    let addresses = part(4)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            it.position(|w| w == "inet" || w == "inet6")?;
            it.next()?.split('/').next()?.parse::<IpAddr>().ok()
        })
        .filter(|ip| !ip.is_loopback())
        .collect();
    Facts { names, addresses, app_installed: part(5).contains("package:") }
}

// ---- matching ------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Match {
    Device(String),
    None,
    Ambiguous(Vec<String>),
}

/// Lower case, letters and digits only: "Pixel 8 Pro" and "pixel_8_pro" are the same name.
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Which paired device a USB phone is: a shared IP address (the device connected right now),
/// then a pinned serial, then a name. Only paired devices are candidates. The address comes
/// first so a reinstalled app (a new device id on the same phone) beats an old pin.
pub fn match_phone(facts: &Facts, model: &str, paired: &[PairedDevice], pinned: Option<&str>) -> Match {
    let by_ip: Vec<&PairedDevice> =
        paired.iter().filter(|p| p.address.is_some_and(|a| facts.addresses.contains(&a))).collect();
    if by_ip.len() == 1 {
        return Match::Device(by_ip[0].id.clone());
    }
    if let Some(id) = pinned
        && paired.iter().any(|p| p.id == id)
    {
        return Match::Device(id.to_string());
    }
    let mut names: Vec<String> = facts.names.iter().map(|n| norm(n)).collect();
    if !model.is_empty() {
        names.push(norm(model));
    }
    names.retain(|n| !n.is_empty());
    let by_name: Vec<String> =
        paired.iter().filter(|p| names.contains(&norm(&p.name))).map(|p| p.id.clone()).collect();
    match by_name.len() {
        0 => Match::None,
        1 => Match::Device(by_name[0].clone()),
        _ => Match::Ambiguous(by_name),
    }
}

/// A phone matched to a device that is not connected: the one paired device connected from one
/// of the phone's own addresses, if that is another (a reinstalled app has a new device id).
fn follow(addresses: &[IpAddr], current: Option<&str>, paired: &[PairedDevice]) -> Option<String> {
    if paired.iter().any(|p| Some(p.id.as_str()) == current && p.address.is_some()) {
        return None;
    }
    let mut by_ip = paired.iter().filter(|p| p.address.is_some_and(|a| addresses.contains(&a)));
    match (by_ip.next(), by_ip.next()) {
        (Some(p), None) if Some(p.id.as_str()) != current => Some(p.id.clone()),
        _ => None,
    }
}

/// `usb-input` as `adb shell input` arguments.
pub fn input_args(rest: &str) -> Result<Vec<String>, String> {
    let (what, args) = word(rest);
    let nums = |n: usize| -> Result<Vec<String>, String> {
        let v: Vec<&str> = args.split_whitespace().collect();
        if v.len() < n || v.len() > n + 1 || v.iter().any(|a| a.parse::<u32>().is_err()) {
            return Err(format!("usage: usb-input <device> {what} needs {n} numbers"));
        }
        Ok(v.iter().map(|s| s.to_string()).collect())
    };
    let mut out = vec!["input".to_string()];
    match what {
        "key" => {
            let key = args.trim();
            if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err("usage: usb-input <device> key HOME|BACK|APP_SWITCH|POWER|<keycode>".into());
            }
            let upper = key.to_ascii_uppercase();
            out.push("keyevent".into());
            out.push(if upper.parse::<u32>().is_ok() || upper.starts_with("KEYCODE_") {
                upper
            } else {
                format!("KEYCODE_{upper}")
            });
        }
        "text" => {
            if args.is_empty() {
                return Err("usage: usb-input <device> text <text>".into());
            }
            // `input text` reads %s as a space; the whole line goes through the phone's shell.
            let text = args.replace(' ', "%s");
            out.push("text".into());
            out.push(format!("'{}'", text.replace('\'', "'\\''")));
        }
        "tap" => {
            out.push("tap".into());
            out.extend(nums(2)?.into_iter().take(2));
        }
        "swipe" => {
            out.push("swipe".into());
            out.extend(nums(4)?);
        }
        _ => return Err("usage: usb-input <device|serial> key <key> | text <text> | tap <x> <y> | swipe <x1> <y1> <x2> <y2> [ms]".into()),
    }
    Ok(out)
}

/// `phone-set` as an `adb shell` command line: what users ask KDE Connect to switch remotely.
pub fn setting_args(rest: &str) -> Result<String, String> {
    const USAGE: &str = "usage: phone-set <device|serial> wifi|bluetooth|data|dnd|location on|off";
    let (what, state) = word(rest);
    let on = match state.trim() {
        "on" => true,
        "off" => false,
        _ => return Err(USAGE.into()),
    };
    let svc = |name: &str| format!("svc {name} {}", if on { "enable" } else { "disable" });
    Ok(match what {
        "wifi" => svc("wifi"),
        "bluetooth" => svc("bluetooth"),
        "data" => svc("data"),
        "dnd" => format!("cmd notification set_dnd {}", if on { "on" } else { "off" }),
        "location" => format!("cmd location set-location-enabled {on}"),
        _ => return Err(USAGE.into()),
    })
}

// ---- state ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// Plugged in; the phone has not accepted this computer's key yet.
    Unauthorized,
    /// Authorized, but no paired device is this phone.
    Unpaired,
    Ambiguous,
    /// Matched (or mirrored by hand) and not mirroring: manual mode, or the window was closed.
    Idle,
    Mirroring,
}

struct Phone {
    state: String,
    model: String,
    device: Option<String>,
    status: Status,
    child: Option<Child>,
    /// The paired-list generation the match was made with.
    matched_with: u64,
    /// The phone's own addresses, read at the match: an old pairing gives way to the device
    /// connected from one of them (#14).
    addresses: Vec<IpAddr>,
}

#[derive(Default)]
struct State {
    paired: Vec<PairedDevice>,
    generation: u64,
    phones: BTreeMap<String, Phone>,
    pins: BTreeMap<String, String>,
    /// `adb connect`ed phones (`ip:port` serials), mirrored over Wi-Fi.
    wireless: BTreeSet<String>,
    watching: bool,
    stopped: bool,
    /// Where the watcher reports USB state changes for [USB_STATE].
    local: Option<Local>,
    reported: BTreeMap<String, (bool, bool)>,
}

/// Per matched device: (plugged in by cable and authorized, mirroring).
fn usb_report(state: &State) -> BTreeMap<String, (bool, bool)> {
    let mut r = BTreeMap::new();
    for (serial, p) in &state.phones {
        let Some(id) = &p.device else { continue };
        let e = r.entry(id.clone()).or_insert((false, false));
        e.0 |= p.state == "device" && !state.wireless.contains(serial);
        e.1 |= p.status == Status::Mirroring;
    }
    r
}

/// `wifi`: this computer can mirror over Wi-Fi (adb works here), plugged in or not.
/// A Wi-Fi mirror that failed in the background, for the phone that asked: (device, why).
struct WifiFailed(String, String);

/// Asks a KLINK phone to turn on Wireless debugging (it can once granted; see [KLINK_PACKAGE]).
struct WifiEnable(String);

/// The phone's Wireless debugging address (Android 11+), from adb's mDNS discovery.
fn tls_serial(services: &str, ip: IpAddr) -> Option<String> {
    services
        .lines()
        .filter(|l| l.contains("_adb-tls-connect._tcp"))
        .filter_map(|l| l.split_whitespace().last())
        .find(|a| a.parse::<std::net::SocketAddr>().is_ok_and(|s| s.ip() == ip))
        .map(String::from)
}

/// Polls mDNS for up to `secs` seconds: Wireless debugging takes a moment to announce itself.
fn wait_tls(opts: &Options, ip: IpAddr, secs: u64) -> Option<String> {
    for i in 0..=secs {
        if i > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        if let Some(s) = adb(opts, None, &["mdns", "services"]).ok().and_then(|o| tls_serial(&o, ip)) {
            return Some(s);
        }
    }
    None
}

fn tell_failed(shared: &Mutex<State>, id: &str, why: String) {
    if let Some(local) = &lock(shared).local {
        local.send(WifiFailed(id.to_string(), why));
    }
}

fn usb_packet((usb, mirroring): (bool, bool), error: Option<&str>, wifi: bool) -> NetworkPacket {
    let mut np = NetworkPacket::new(USB_STATE);
    np.set_boolean("usb", usb);
    np.set_boolean("mirroring", mirroring);
    np.set_boolean("wifi", wifi);
    if let Some(e) = error {
        np.set_string("error", e);
    }
    np
}

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn emit(line: String) {
    crate::core::emit(line);
}

/// Why a helper program did not start, in words that say what to do when it is not installed.
fn cannot_run(program: &str, e: &std::io::Error) -> String {
    if e.kind() != std::io::ErrorKind::NotFound {
        return format!("{program}: {e}");
    }
    let name = Path::new(program).file_stem().map_or(program.into(), |n| n.to_string_lossy());
    format!("{name} is not installed. Mirroring and the camera need it: run Knit's installer again to add it")
}

fn adb(opts: &Options, serial: Option<&str>, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(&opts.adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    let out = cmd.args(args).stdin(Stdio::null()).output().map_err(|e| cannot_run(&opts.adb, &e))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn pins_path(opts: &Options) -> Option<PathBuf> {
    opts.store.as_ref().map(|d| d.join("usb.json"))
}

fn load_pins(opts: &Options) -> BTreeMap<String, String> {
    pins_path(opts)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_pins(opts: &Options, pins: &BTreeMap<String, String>) {
    if let Some(p) = pins_path(opts)
        && let Ok(bytes) = serde_json::to_vec_pretty(pins)
    {
        let _ = std::fs::write(p, bytes);
    }
}

fn device_name(state: &State, id: &str) -> String {
    state.paired.iter().find(|p| p.id == id).map_or_else(|| id.to_string(), |p| p.name.clone())
}

/// The v4l2loopback device named "Knit Camera", which apps see as a webcam. Only by that name: any
/// other loopback belongs to another program.
fn camera_sink(class: &Path) -> Option<String> {
    std::fs::read_dir(class).ok()?.flatten().find_map(|d| {
        let name = std::fs::read_to_string(d.path().join("name")).ok()?;
        (name.trim() == "Knit Camera").then(|| format!("/dev/{}", d.file_name().to_string_lossy()))
    })
}

/// scrcpy 2.2+, Android 12+.
fn camera_args(facing: &str, sink: Option<&str>) -> Result<Vec<String>, String> {
    let facing = match facing {
        "" | "back" => "back",
        "front" => "front",
        _ => return Err("usage: camera [device] [front|back]".into()),
    };
    let mut args =
        vec!["--video-source=camera".into(), format!("--camera-facing={facing}"), "--no-audio".into()];
    args.extend(sink.map(|s| format!("--v4l2-sink={s}")));
    Ok(args)
}

/// Opens scrcpy for [serial]; the caller holds the lock.
fn start_mirror(opts: &Options, state: &mut State, serial: &str, extra: &[String]) -> Result<(), String> {
    let title = {
        let phone = state.phones.get(serial).ok_or_else(|| format!("no USB phone {serial}"))?;
        if phone.child.is_some() {
            return Err(format!("already mirroring {serial}"));
        }
        if phone.state != "device" {
            return Err(format!("{serial} is {}: accept the USB debugging prompt on the phone", phone.state));
        }
        let name = match &phone.device {
            Some(id) => device_name(state, id),
            None if !phone.model.is_empty() => phone.model.replace('_', " "),
            None => serial.to_string(),
        };
        format!("{name} (Knit)")
    };
    let mut cmd = Command::new(&opts.scrcpy);
    cmd.args(["--serial", serial, "--window-title", &title]);
    if serial.contains(':') {
        cmd.args(WIFI_SCRCPY_ARGS);
    }
    match &opts.scrcpy_args {
        Some(args) => cmd.args(args),
        None => cmd.args(DEFAULT_SCRCPY_ARGS),
    };
    cmd.args(extra);
    // scrcpy's own log goes to stderr; stdout carries this client's events.
    cmd.env("ADB", &opts.adb).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::inherit());
    let child = cmd.spawn().map_err(|e| format!("cannot start {}: {e}", opts.scrcpy))?;
    let phone = state.phones.get_mut(serial).expect("checked above");
    phone.child = Some(child);
    phone.status = Status::Mirroring;
    emit(format!(
        "mirror-started {serial} device={} name={}",
        phone.device.as_deref().unwrap_or("-"),
        json(&title)
    ));
    Ok(())
}

fn stop_mirror(state: &mut State, serial: &str) -> bool {
    let Some(phone) = state.phones.get_mut(serial) else { return false };
    let Some(mut child) = phone.child.take() else { return false };
    let _ = child.kill();
    let _ = child.wait();
    phone.status = Status::Idle;
    emit(format!("mirror-stopped {serial} closed"));
    true
}

/// Works out which device [serial] is and reports it; in auto mode, mirrors it.
fn identify(opts: &Options, shared: &Mutex<State>, serial: &str) {
    let facts =
        adb(opts, Some(serial), &["shell", &facts_script()]).map(|o| parse_facts(&o)).unwrap_or_default();
    let mut state = lock(shared);
    let (paired, generation) = (state.paired.clone(), state.generation);
    let pinned = state.pins.get(serial).cloned();
    let Some(phone) = state.phones.get_mut(serial) else { return };
    let result = match_phone(&facts, &phone.model, &paired, pinned.as_deref());
    phone.matched_with = generation;
    phone.addresses = facts.addresses.clone();
    let names = json(&facts.names.first().cloned().unwrap_or_else(|| phone.model.replace('_', " ")));
    let app = if facts.app_installed { "app=yes" } else { "app=no" };
    match result {
        Match::Device(id) => {
            phone.device = Some(id.clone());
            phone.status = Status::Idle;
            emit(format!("usb-connected {serial} device={id} name={names} {app}"));
            // Learn a match made by address, so a later plug-in matches without Wi-Fi.
            if pinned.as_deref() != Some(id.as_str())
                && paired
                    .iter()
                    .any(|p| p.id == id && p.address.is_some_and(|a| facts.addresses.contains(&a)))
            {
                state.pins.insert(serial.to_string(), id.clone());
                save_pins(opts, &state.pins);
            }
            // `mirror-wifi` restarts adbd, which looks like a re-plug: one window per device.
            let shown = state.phones.values().any(|p| p.device.as_deref() == Some(&id) && p.child.is_some());
            if opts.mode == Mode::Auto
                && !shown
                && let Err(e) = start_mirror(opts, &mut state, serial, &[])
            {
                emit(format!("mirror-failed {serial} {}", json(&e)));
            }
        }
        Match::None => {
            phone.status = Status::Unpaired;
            emit(format!("usb-unpaired {serial} name={names} {app}"));
        }
        Match::Ambiguous(ids) => {
            phone.status = Status::Ambiguous;
            emit(format!("usb-ambiguous {serial} name={names} devices={}", ids.join(",")));
        }
    }
}

/// One poll: plug-ins, unplugs, authorizations, closed windows.
fn poll(opts: &Options, shared: &Mutex<State>) {
    let Ok(out) = adb(opts, None, &["devices", "-l"]) else { return };
    let now = parse_devices(&out);
    let mut to_identify = Vec::new();
    {
        let mut state = lock(shared);
        let generation = state.generation;
        let listed =
            |s: &str| out.lines().any(|l| l.split_whitespace().next() == Some(s) && l.contains(" device"));
        let gone: Vec<String> = state
            .phones
            .keys()
            .filter(|s| !now.iter().any(|d| &d.serial == *s) && !(state.wireless.contains(*s) && listed(s)))
            .cloned()
            .collect();
        for serial in gone {
            state.wireless.remove(&serial);
            if let Some(mut phone) = state.phones.remove(&serial) {
                if let Some(mut child) = phone.child.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                    emit(format!("mirror-stopped {serial} unplugged"));
                }
                emit(format!("usb-unplugged {serial}"));
            }
        }
        let reachable: BTreeSet<String> =
            state.paired.iter().filter(|p| p.address.is_some()).map(|p| p.id.clone()).collect();
        let paired = state.paired.clone();
        let mut moved = Vec::new();
        for d in &now {
            let phone = state.phones.entry(d.serial.clone()).or_insert_with(|| Phone {
                state: String::new(),
                model: d.model.clone(),
                device: None,
                status: Status::Unauthorized,
                child: None,
                matched_with: 0,
                addresses: Vec::new(),
            });
            if !d.model.is_empty() {
                phone.model = d.model.clone();
            }
            let changed = phone.state != d.state;
            phone.state = d.state.clone();
            if d.state == "device"
                && phone.status == Status::Idle
                && let Some(id) = follow(&phone.addresses, phone.device.as_deref(), &paired)
            {
                phone.device = Some(id.clone());
                emit(format!(
                    "usb-connected {} device={id} name={}",
                    d.serial,
                    json(&phone.model.replace('_', " "))
                ));
                moved.push((d.serial.clone(), id));
            }
            if d.state == "device" {
                // Newly authorized, or not matched yet and the paired list changed.
                // Also a phone matched to a device that is offline: it may be an old pairing.
                let offline = phone.status == Status::Idle
                    && phone.device.as_ref().is_some_and(|id| !reachable.contains(id));
                let rematch = (offline || matches!(phone.status, Status::Unpaired | Status::Ambiguous))
                    && phone.matched_with != generation;
                if changed || rematch {
                    to_identify.push(d.serial.clone());
                }
            } else if changed && d.state == "unauthorized" {
                phone.status = Status::Unauthorized;
                emit(format!(
                    "usb-unauthorized {} name={} (allow USB debugging on the phone)",
                    d.serial,
                    json(&d.model.replace('_', " "))
                ));
            }
        }
        if !moved.is_empty() {
            state.pins.extend(moved);
            save_pins(opts, &state.pins);
        }
        for (serial, phone) in &mut state.phones {
            if let Some(child) = phone.child.as_mut()
                && let Ok(Some(status)) = child.try_wait()
            {
                phone.child = None;
                phone.status = Status::Idle;
                let code = status.code().map_or_else(|| "signal".to_string(), |c| c.to_string());
                emit(format!("mirror-stopped {serial} exit={code}"));
            }
        }
    }
    for serial in to_identify {
        identify(opts, shared, &serial);
    }
}

fn watch(opts: Options, shared: Arc<Mutex<State>>) {
    if adb(&opts, None, &["version"]).is_err() {
        // No adb: nothing to watch. `usb` says so.
        lock(&shared).watching = false;
        return;
    }
    loop {
        if lock(&shared).stopped {
            return;
        }
        poll(&opts, &shared);
        let mut state = lock(&shared);
        let now = usb_report(&state);
        if now != state.reported {
            if let Some(local) = &state.local {
                local.send(now.clone());
            }
            state.reported = now;
        }
        drop(state);
        std::thread::sleep(POLL);
    }
}

// ---- the plugin ----------------------------------------------------------------------------

pub struct UsbMirror {
    opts: Option<Options>,
    shared: Arc<Mutex<State>>,
    /// What each phone was last told.
    told: BTreeMap<String, (bool, bool)>,
}

impl Default for UsbMirror {
    fn default() -> Self {
        UsbMirror { opts: None, shared: Arc::new(Mutex::new(State::default())), told: BTreeMap::new() }
    }
}

impl UsbMirror {
    fn opts(&mut self) -> Options {
        self.opts.get_or_insert_with(options).clone()
    }

    /// A phone by serial, by the device it was matched to (id, id prefix or name prefix), or
    /// the only one.
    fn find(&self, state: &State, q: &str) -> Result<String, String> {
        if q.is_empty() {
            let ready: Vec<&String> =
                state.phones.iter().filter(|(_, p)| p.state == "device").map(|(s, _)| s).collect();
            return match ready.as_slice() {
                [one] => Ok((*one).clone()),
                [] => Err("no authorized USB phone".into()),
                _ => Err("several USB phones: name one".into()),
            };
        }
        if state.phones.contains_key(q) {
            return Ok(q.to_string());
        }
        let hits: Vec<&String> = state
            .phones
            .iter()
            .filter(|(_, p)| {
                p.device
                    .as_ref()
                    .is_some_and(|d| d.starts_with(q) || norm(&device_name(state, d)).starts_with(&norm(q)))
            })
            .map(|(s, _)| s)
            .collect();
        // One phone on both USB and Wi-Fi is one device: take the cable.
        let same = hits.windows(2).all(|w| state.phones[w[0]].device == state.phones[w[1]].device);
        if same && let Some(first) = hits.iter().min_by_key(|s| state.wireless.contains(**s)) {
            return Ok((*first).clone());
        }
        match hits.as_slice() {
            [one] => Ok((*one).clone()),
            [] => Err(format!("no USB phone {q}")),
            _ => Err(format!("ambiguous {q}")),
        }
    }
}

impl UsbMirror {
    fn wifi(&self) -> bool {
        lock(&self.shared).watching
    }

    fn current(&self, device: &str) -> (bool, bool) {
        usb_report(&lock(&self.shared)).get(device).copied().unwrap_or_default()
    }

    /// Mirrors a paired phone over Wi-Fi. Android 11+: Wireless debugging, found by mDNS; when
    /// plugged in it is switched on through the cable and the phone app is granted the right to
    /// switch it on itself, so after a restart no cable is needed. Older phones: `adb tcpip`
    /// through the cable, which lasts until the phone restarts.
    fn mirror_wifi(
        &self,
        opts: &Options,
        state: &mut State,
        q: &str,
        extra: &[String],
    ) -> Result<(), String> {
        let usb = self.find(state, q).ok().filter(|s| !state.wireless.contains(s));
        let id = match usb.as_ref().and_then(|s| state.phones[s].device.clone()) {
            Some(id) => id,
            None => {
                let hits: Vec<&PairedDevice> = state
                    .paired
                    .iter()
                    .filter(|p| q.is_empty() || p.id.starts_with(q) || norm(&p.name).starts_with(&norm(q)))
                    .collect();
                match hits.as_slice() {
                    [one] => one.id.clone(),
                    [] => return Err(format!("no paired device {q}")),
                    _ => return Err("several paired devices: name one".into()),
                }
            }
        };
        let addr = state
            .paired
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.address)
            .ok_or("it is not connected over Wi-Fi now, so its address is unknown")?;
        // Still connected from an earlier mirror (adb stays connected after its window closes): mirror again.
        if let Some(s) = state
            .wireless
            .iter()
            .find(|s| s.parse::<std::net::SocketAddr>().is_ok_and(|a| a.ip() == addr))
            .filter(|s| state.phones.get(*s).is_some_and(|p| p.state == "device"))
            .cloned()
        {
            return start_mirror(opts, state, &s, extra);
        }
        let (opts, shared, extra) = (opts.clone(), self.shared.clone(), extra.to_vec());
        std::thread::spawn(move || {
            let tls = match &usb {
                Some(usb) => {
                    let sh = |cmd: &str| adb(&opts, Some(usb), &["shell", cmd]);
                    let sdk: u32 = sh("getprop ro.build.version.sdk")
                        .ok()
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if sdk >= 30 {
                        // Fails harmlessly on a phone without the Knit app.
                        let _ =
                            sh(&format!("pm grant {KLINK_PACKAGE} android.permission.WRITE_SECURE_SETTINGS"));
                        let _ = sh("settings put global adb_wifi_enabled 1");
                        wait_tls(&opts, addr, 10)
                    } else {
                        None
                    }
                }
                None => wait_tls(&opts, addr, 0).or_else(|| {
                    if let Some(local) = &lock(&shared).local {
                        local.send(WifiEnable(id.clone()));
                    }
                    wait_tls(&opts, addr, 10)
                }),
            };
            let serial = match tls {
                Some(s) => s,
                None => {
                    if let Some(usb) = &usb {
                        if let Err(e) = adb(&opts, Some(usb), &["tcpip", &ADB_TCP_PORT.to_string()]) {
                            tell_failed(&shared, &id, e.clone());
                            return emit(format!("mirror-wifi-failed {usb} {}", json(&e)));
                        }
                        std::thread::sleep(Duration::from_secs(2)); // adbd restarts in TCP mode
                    }
                    std::net::SocketAddr::new(addr, ADB_TCP_PORT).to_string()
                }
            };
            // `adb connect` exits 0 even when it fails; its message says which.
            match adb(&opts, None, &["connect", &serial]) {
                Ok(o) if o.contains("connected to") => {}
                Ok(o) | Err(o) => {
                    // Without adb here, a cable would not help.
                    let hint = if usb.is_none() && !o.contains("is not installed") {
                        " (plug it in once: then Knit turns on Wireless debugging by itself)"
                    } else {
                        ""
                    };
                    tell_failed(&shared, &id, format!("Mirror over Wi-Fi failed: {}{hint}", o.trim()));
                    return emit(format!("mirror-wifi-failed {serial} {}{hint}", json(o.trim())));
                }
            }
            let mut state = lock(&shared);
            state.wireless.insert(serial.clone());
            let generation = state.generation;
            state.phones.insert(
                serial.clone(),
                Phone {
                    state: "device".into(),
                    model: String::new(),
                    device: Some(id),
                    status: Status::Idle,
                    child: None,
                    matched_with: generation,
                    addresses: Vec::new(),
                },
            );
            if let Err(e) = start_mirror(&opts, &mut state, &serial, &extra) {
                emit(format!("mirror-failed {serial} {}", json(&e)));
            }
        });
        Ok(())
    }
}

impl Plugin for UsbMirror {
    fn incoming(&self) -> &'static [&'static str] {
        &[USB_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[USB_STATE]
    }
    fn start(&mut self, local: Local) {
        lock(&self.shared).local = Some(local);
    }
    fn local(&mut self, msg: crate::more::LocalMsg) -> Out {
        let wifi = lock(&self.shared).watching;
        let msg = match msg.downcast::<WifiEnable>() {
            Ok(e) => {
                let WifiEnable(id) = *e;
                let mut np = usb_packet(self.told.get(&id).copied().unwrap_or_default(), None, wifi);
                np.set_boolean("enableAdbWifi", true);
                return Out { to: vec![(id, np)], ..Out::default() };
            }
            Err(msg) => msg,
        };
        let msg = match msg.downcast::<WifiFailed>() {
            Ok(f) => {
                let WifiFailed(id, why) = *f;
                let v = self.told.get(&id).copied().unwrap_or_default();
                return Out { to: vec![(id, usb_packet(v, Some(&why), wifi))], ..Out::default() };
            }
            Err(msg) => msg,
        };
        let Ok(now) = msg.downcast::<BTreeMap<String, (bool, bool)>>() else { return Out::default() };
        let mut out = Out::default();
        for id in now.keys().chain(self.told.keys()).collect::<BTreeSet<_>>() {
            let v = now.get(id).copied().unwrap_or_default();
            if self.told.get(id).copied().unwrap_or_default() != v {
                out.to.push((id.clone(), usb_packet(v, None, wifi)));
            }
        }
        self.told = *now;
        out
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let action = np.get_string("action", "");
        let (word, rest) = match action.as_str() {
            "" => ("", device.to_string()),
            "mirror" => ("mirror", device.to_string()),
            // The phone's camera in a window (scrcpy 2.2+, Android 12+).
            "camera" => ("camera", device.to_string()),
            "audio" => ("mirror-audio", device.to_string()),
            "wifi" => ("mirror-wifi", device.to_string()),
            "stop" => ("mirror-stop", device.to_string()),
            other => {
                let why = format!("unknown action {other}");
                return Out {
                    send: vec![usb_packet(self.current(device), Some(&why), self.wifi())],
                    ..Out::default()
                };
            }
        };
        if word.is_empty() {
            return Out { send: vec![usb_packet(self.current(device), None, self.wifi())], ..Out::default() };
        }
        match self.command(word, &rest) {
            Some(Ok((_, out))) => out,
            Some(Err(e)) => {
                Out { send: vec![usb_packet(self.current(device), Some(&e), self.wifi())], ..Out::default() }
            }
            None => Out::default(),
        }
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        let opts = self.opts();
        let mut state = lock(&self.shared);
        if state.paired.as_slice() != paired {
            state.paired = paired.to_vec();
            state.generation += 1;
        }
        if !state.watching && !state.stopped && opts.mode != Mode::Off {
            state.watching = true;
            state.pins = load_pins(&opts);
            *SHARED.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.shared.clone());
            let shared = self.shared.clone();
            let _ = std::thread::Builder::new().name("usb-watch".into()).spawn(move || watch(opts, shared));
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if !matches!(
            w,
            "usb"
                | "mirror"
                | "mirror-audio"
                | "camera"
                | "mirror-wifi"
                | "mirror-stop"
                | "usb-link"
                | "usb-input"
                | "phone-set"
        ) {
            return None;
        }
        let opts = self.opts();
        let shared = self.shared.clone();
        let mut state = lock(&shared);
        if opts.mode == Mode::Off && state.phones.is_empty() && w != "usb" {
            // No watcher: look once, so `mirror` works without one.
            drop(state);
            poll(&opts, &shared);
            state = lock(&shared);
        }
        let r = match w {
            "usb" => {
                let mut out = Out::default();
                if !state.watching && opts.mode != Mode::Off {
                    out.events.push(format!("usb-watch off: {} not found", opts.adb));
                }
                for (serial, p) in &state.phones {
                    out.events.push(format!(
                        "usb {serial} {} {:?} device={} model={}",
                        p.state,
                        p.status,
                        p.device.as_deref().unwrap_or("-"),
                        json(&p.model.replace('_', " "))
                    ));
                }
                out.events.push("end".into());
                Ok(out)
            }
            "mirror" | "mirror-audio" => {
                let (q, args) = if rest.trim_start().starts_with('-') { ("", rest) } else { word(rest) };
                let mut extra: Vec<String> = args.split_whitespace().map(str::to_string).collect();
                if w == "mirror-audio" {
                    // scrcpy forwards the phone's sound (Android 11+); without video it needs no window.
                    extra.extend(["--no-video".to_string(), "--no-window".to_string()]);
                }
                match self.find(&state, q.trim()) {
                    Ok(serial) => start_mirror(&opts, &mut state, &serial, &extra),
                    // No cable: the sound alone goes over Wi-Fi as well (Wireless debugging).
                    Err(_) if w == "mirror-audio" => self.mirror_wifi(&opts, &mut state, q.trim(), &extra),
                    Err(e) => Err(e),
                }
                .map(|()| Out::default())
            }
            // The phone's camera here: over the cable when it is plugged in, else over Wi-Fi.
            "camera" => {
                let (q, facing) = word(rest);
                match camera_args(facing.trim(), camera_sink(Path::new("/sys/class/video4linux")).as_deref()) {
                    Ok(extra) => match self.find(&state, q) {
                        Ok(serial) => start_mirror(&opts, &mut state, &serial, &extra),
                        Err(_) => self.mirror_wifi(&opts, &mut state, q, &extra),
                    },
                    Err(e) => Err(e),
                }
                .map(|()| Out::default())
            }
            "mirror-stop" => {
                let serials: Vec<String> = if rest.trim().is_empty() {
                    state.phones.iter().filter(|(_, p)| p.child.is_some()).map(|(s, _)| s.clone()).collect()
                } else {
                    // A phone on both the cable and Wi-Fi is one device: `find` names the cable,
                    // but the mirror may run over Wi-Fi. Stop every link of that device.
                    match self.find(&state, rest.trim()) {
                        Ok(s) => match state.phones[&s].device.clone() {
                            Some(d) => state
                                .phones
                                .iter()
                                .filter(|(_, p)| p.device.as_ref() == Some(&d))
                                .map(|(s, _)| s.clone())
                                .collect(),
                            None => vec![s],
                        },
                        Err(e) => return Some(Err(e)),
                    }
                };
                let n = serials.iter().filter(|s| stop_mirror(&mut state, s)).count();
                if n == 0 { Err("nothing is being mirrored".into()) } else { Ok(Out::default()) }
            }
            "usb-link" => {
                let (serial, q) = word(rest);
                let q = q.trim();
                let ids: Vec<&PairedDevice> = state.paired.iter().filter(|p| p.id.starts_with(q)).collect();
                match (serial.is_empty() || q.is_empty(), ids.as_slice()) {
                    (true, _) => Err("usage: usb-link <serial> <device>".into()),
                    (false, [one]) => {
                        let id = one.id.clone();
                        state.pins.insert(serial.to_string(), id.clone());
                        save_pins(&opts, &state.pins);
                        if let Some(p) = state.phones.get_mut(serial) {
                            p.device = Some(id.clone());
                            // Rematched by the next poll, which then mirrors in auto mode.
                            if matches!(p.status, Status::Unpaired | Status::Ambiguous) {
                                p.matched_with = 0;
                                p.state = String::new();
                            }
                        }
                        Ok(Out::event(format!("usb-linked {serial} device={id}")))
                    }
                    (false, []) => Err(format!("no paired device {q}")),
                    (false, _) => Err(format!("ambiguous device {q}")),
                }
            }
            "mirror-wifi" => self.mirror_wifi(&opts, &mut state, rest.trim(), &[]).map(|()| Out::default()),
            _ => {
                let (q, args) = word(rest);
                let line = if w == "phone-set" {
                    setting_args(args).map(|l| (l, args.trim().to_string()))
                } else {
                    input_args(args).map(|a| (a.join(" "), a[1].clone()))
                };
                match (self.find(&state, q), line) {
                    (Err(e), _) | (_, Err(e)) => Err(e),
                    (Ok(serial), Ok((line, label))) => {
                        let opts = opts.clone();
                        let w = w.to_string();
                        std::thread::spawn(move || match adb(&opts, Some(&serial), &["shell", &line]) {
                            Ok(_) => emit(format!("{w} {serial} {label}")),
                            Err(e) => emit(format!("{w}-failed {serial} {}", json(&e))),
                        });
                        Ok(Out::default())
                    }
                }
            }
        };
        Some(r.map(|out| (Target::Local, out)))
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "usb (USB phones and their mirroring state)",
            "mirror [device|name|serial] [scrcpy args] (show and control the phone over USB)",
            "mirror-audio [device|serial] (the phone's sound here, no window; over Wi-Fi without the cable; Android 11+)",
            "camera [device] [front|back] (the phone's camera in a window; a webcam too with a Knit Camera loopback)",
            "mirror-wifi [device] (mirror over Wi-Fi; turns on adb over Wi-Fi when plugged in)",
            "mirror-stop [device|serial]",
            "phone-set <device|serial> wifi|bluetooth|data|dnd|location on|off",
            "usb-link <serial> <device> (this USB phone is that paired device)",
            "usb-input <device|serial> key <key> | text <text> | tap <x> <y> | swipe <x1> <y1> <x2> <y2> [ms]",
        ]
    }
}

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(UsbMirror::default())]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb_phone(state: &str, device: Option<&str>, status: Status) -> Phone {
        Phone {
            state: state.into(),
            model: String::new(),
            device: device.map(str::to_string),
            status,
            child: None,
            matched_with: 0,
            addresses: Vec::new(),
        }
    }

    #[test]
    fn camera_goes_to_knits_own_loopback_only() {
        let dir = std::env::temp_dir().join(format!("klink-v4l-{}", std::process::id()));
        for (d, name) in [("video0", "Integrated Camera"), ("video10", "Enhanced Camera")] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
            std::fs::write(dir.join(d).join("name"), format!("{name}\n")).unwrap();
        }
        assert_eq!(camera_sink(&dir), None);
        std::fs::create_dir_all(dir.join("video11")).unwrap();
        std::fs::write(dir.join("video11/name"), "Knit Camera\n").unwrap();
        let sink = camera_sink(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            camera_args("front", sink.as_deref()).unwrap(),
            ["--video-source=camera", "--camera-facing=front", "--no-audio", "--v4l2-sink=/dev/video11"]
        );
        assert_eq!(camera_args("", None).unwrap().len(), 3);
        assert!(camera_args("--record=/x", None).is_err());
    }

    #[test]
    fn usb_report_counts_cable_and_mirroring_per_device() {
        let mut st = State::default();
        st.phones.insert("R58".into(), usb_phone("device", Some("a"), Status::Idle));
        st.phones.insert("10.0.0.2:5555".into(), usb_phone("device", Some("b"), Status::Mirroring));
        st.wireless.insert("10.0.0.2:5555".into());
        st.phones.insert("X1".into(), usb_phone("unauthorized", Some("c"), Status::Unauthorized));
        st.phones.insert("X2".into(), usb_phone("device", None, Status::Idle));
        let r = usb_report(&st);
        assert_eq!(r.get("a"), Some(&(true, false)));
        assert_eq!(r.get("b"), Some(&(false, true)), "Wi-Fi is not a cable");
        assert_eq!(r.get("c"), Some(&(false, false)), "not authorized yet");
        assert_eq!(r.len(), 3, "unmatched phones belong to no device");
    }

    #[test]
    fn phone_is_told_on_change_and_when_unplugged() {
        let mut m = UsbMirror::default();
        let send = |m: &mut UsbMirror, map: &[(&str, (bool, bool))]| {
            let map: BTreeMap<String, (bool, bool)> = map.iter().map(|(k, v)| (k.to_string(), *v)).collect();
            m.local(Box::new(map))
                .to
                .into_iter()
                .map(|(id, np)| (id, np.get_boolean("usb", false), np.get_boolean("mirroring", false)))
                .collect::<Vec<_>>()
        };
        assert_eq!(send(&mut m, &[("a", (true, false))]), vec![("a".into(), true, false)]);
        assert_eq!(send(&mut m, &[("a", (true, false))]), vec![], "no change, nothing sent");
        assert_eq!(send(&mut m, &[]), vec![("a".into(), false, false)], "unplugged");
        let out = m.local(Box::new(WifiFailed("a".into(), "plug it in once".into())));
        assert_eq!(out.to.len(), 1);
        assert_eq!(
            out.to[0].1.get_string("error", ""),
            "plug it in once",
            "a background failure reaches the phone"
        );
    }

    #[test]
    fn wireless_debugging_address_comes_from_mdns() {
        let services = "List of discovered mdns services\n\
            adb-R58-x\t_adb._tcp\t192.168.1.20:5555\n\
            adb-R58-x\t_adb-tls-pairing._tcp\t192.168.1.20:37111\n\
            adb-R58-x\t_adb-tls-connect._tcp\t192.168.1.20:41235\n\
            adb-P8-y\t_adb-tls-connect._tcp\t192.168.1.30:40001\n";
        assert_eq!(
            tls_serial(services, "192.168.1.20".parse().unwrap()).as_deref(),
            Some("192.168.1.20:41235")
        );
        assert_eq!(tls_serial(services, "192.168.1.99".parse().unwrap()), None);
    }

    #[test]
    fn state_request_and_unknown_action_answer_with_the_state() {
        let mut m = UsbMirror::default();
        lock(&m.shared).phones.insert("R58".into(), usb_phone("device", Some("a"), Status::Idle));
        let out = m.packet("a", &NetworkPacket::new(USB_REQUEST));
        assert_eq!(out.send.len(), 1);
        assert!(out.send[0].get_boolean("usb", false));
        let mut np = NetworkPacket::new(USB_REQUEST);
        np.set_string("action", "dance");
        let out = m.packet("a", &np);
        assert_eq!(out.send[0].get_string("error", ""), "unknown action dance");
    }

    // The stand-in scrcpy is `sleep`.
    #[cfg(unix)]
    #[test]
    fn stop_reaches_a_wifi_mirror_while_the_cable_is_plugged_in() {
        let mut m = UsbMirror::default();
        let mut wifi = usb_phone("device", Some("a"), Status::Mirroring);
        wifi.child = Some(std::process::Command::new("sleep").arg("30").spawn().unwrap());
        {
            let mut state = lock(&m.shared);
            state.phones.insert("R58".into(), usb_phone("device", Some("a"), Status::Idle));
            state.phones.insert("10.0.0.5:5555".into(), wifi);
            state.wireless.insert("10.0.0.5:5555".into());
        }
        let mut np = NetworkPacket::new(USB_REQUEST);
        np.set_string("action", "stop");
        let out = m.packet("a", &np);
        assert!(out.send.is_empty(), "stopped: no \"nothing is being mirrored\" error");
        let state = lock(&m.shared);
        assert!(state.phones.values().all(|p| p.child.is_none() && p.status == Status::Idle));
    }

    fn paired(id: &str, name: &str, ip: Option<&str>) -> PairedDevice {
        PairedDevice { id: id.into(), name: name.into(), address: ip.map(|i| i.parse().unwrap()) }
    }

    #[test]
    fn devices_list() {
        let out = "List of devices attached\n\
            * daemon started successfully\n\
            R58M12345ABC           device usb:1-1 product:beyond1lteeea model:SM_G973F device:beyond1 transport_id:1\n\
            0A1B2C3D               unauthorized usb:1-2 transport_id:3\n\
            emulator-5554          device product:sdk model:sdk_gphone device:generic transport_id:4\n\
            192.168.1.20:5555      device product:x model:Pixel_8 device:shiba transport_id:5\n\n";
        assert_eq!(
            parse_devices(out),
            vec![
                UsbDevice { serial: "R58M12345ABC".into(), state: "device".into(), model: "SM_G973F".into() },
                UsbDevice { serial: "0A1B2C3D".into(), state: "unauthorized".into(), model: String::new() },
            ]
        );
    }

    #[test]
    fn facts() {
        let out = format!(
            "Navi's Pixel\n{SEP}\nnull\n{SEP}\nGoogle\n{SEP}\nPixel 8\n{SEP}\n\
             1: lo    inet 127.0.0.1/8 scope host lo\\       valid_lft forever\n\
             30: wlan0    inet 192.168.1.20/24 brd 192.168.1.255 scope global wlan0\n\
             30: wlan0    inet6 fe80::1/64 scope link\n{SEP}\npackage:/data/app/org.kde.kdeconnect_tp-1/base.apk\n"
        );
        let f = parse_facts(&out);
        assert_eq!(f.names, vec!["Navi's Pixel", "Google Pixel 8", "Pixel 8"]);
        assert_eq!(f.addresses, vec!["192.168.1.20".parse::<IpAddr>().unwrap(), "fe80::1".parse().unwrap()]);
        assert!(f.app_installed);
        assert_eq!(parse_facts(""), Facts::default());
    }

    #[test]
    fn matching() {
        let list = [
            paired("aaa", "Pixel 8", Some("192.168.1.20")),
            paired("bbb", "Galaxy S10", None),
            paired("ccc", "Galaxy S10", None),
        ];
        let f = |names: &[&str], ips: &[&str]| Facts {
            names: names.iter().map(|s| s.to_string()).collect(),
            addresses: ips.iter().map(|i| i.parse().unwrap()).collect(),
            app_installed: true,
        };
        // Address beats name.
        assert_eq!(
            match_phone(&f(&["Galaxy S10"], &["192.168.1.20"]), "", &list, None),
            Match::Device("aaa".into())
        );
        // Name, ignoring case, spaces and underscores, including adb's model.
        assert_eq!(match_phone(&f(&[], &[]), "pixel_8", &list, None), Match::Device("aaa".into()));
        assert_eq!(
            match_phone(&f(&["Galaxy S10"], &[]), "", &list, None),
            Match::Ambiguous(vec!["bbb".into(), "ccc".into()])
        );
        // A pin wins, but only for a paired device.
        assert_eq!(
            match_phone(&f(&["Galaxy S10"], &[]), "", &list, Some("ccc")),
            Match::Device("ccc".into())
        );
        assert_eq!(match_phone(&f(&["Moto"], &[]), "", &list, Some("gone")), Match::None);
        // The device connected from the phone's address beats an old pin (app reinstalled).
        assert_eq!(
            match_phone(&f(&[], &["192.168.1.20"]), "", &list, Some("bbb")),
            Match::Device("aaa".into())
        );
    }

    #[test]
    fn an_old_pairing_gives_way_to_the_connected_one() {
        let ips: Vec<IpAddr> = vec!["192.168.1.20".parse().unwrap()];
        let old = paired("old", "S24", None);
        let new = paired("new", "S24", Some("192.168.1.20"));
        assert_eq!(follow(&ips, Some("old"), &[old.clone(), new.clone()]).as_deref(), Some("new"));
        assert_eq!(follow(&ips, Some("new"), &[old.clone(), new.clone()]), None, "connected: stays");
        assert_eq!(follow(&[], Some("old"), &[old.clone(), new.clone()]), None, "no addresses read");
        let other = paired("other", "Tab", Some("192.168.1.30"));
        assert_eq!(follow(&ips, Some("old"), &[old, other]), None, "not this phone's address");
    }

    #[test]
    fn input() {
        assert_eq!(input_args("key home").unwrap(), ["input", "keyevent", "KEYCODE_HOME"]);
        assert_eq!(input_args("key 26").unwrap(), ["input", "keyevent", "26"]);
        assert_eq!(input_args("text it's 100% ok").unwrap(), ["input", "text", "'it'\\''s%s100%%sok'"]);
        assert_eq!(input_args("tap 10 20").unwrap(), ["input", "tap", "10", "20"]);
        assert_eq!(input_args("swipe 1 2 3 4 300").unwrap(), ["input", "swipe", "1", "2", "3", "4", "300"]);
        assert!(input_args("tap 10").is_err());
        assert!(input_args("key ;rm").is_err());
        assert!(input_args("dance").is_err());
    }

    #[test]
    fn settings() {
        assert_eq!(setting_args("wifi on").unwrap(), "svc wifi enable");
        assert_eq!(setting_args("bluetooth off").unwrap(), "svc bluetooth disable");
        assert_eq!(setting_args("dnd on").unwrap(), "cmd notification set_dnd on");
        assert_eq!(setting_args("location off").unwrap(), "cmd location set-location-enabled false");
        assert!(setting_args("wifi maybe").is_err() && setting_args("nfc on").is_err());
    }
}
