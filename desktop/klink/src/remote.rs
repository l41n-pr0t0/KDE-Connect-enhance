//! Controlling another device: Android's `RunCommandPlugin` (run the commands a computer
//! offers) and `MousePadPlugin` (its touchpad, keyboard and TV remote), driven by commands.
//!
//! The receiving side of both lives elsewhere: typing and the mouse on this computer are
//! `present::RemoteInputReceiver` (which also echoes keys back for the remote keyboard).
//!
//! Ported by reading `plugins/runcommand/RunCommandPlugin.kt`, `plugins/mousepad/MousePadPlugin.kt`
//! and `KeyListenerView.kt` (ADR-016).

use std::collections::HashMap;

use klink_protocol::NetworkPacket;
use klink_protocol::packet::{self, Value};

use crate::more::{Out, Plugin, Target, json, word};
use crate::present::{PACKET_TYPE_MOUSEPAD_KEYBOARDSTATE, PACKET_TYPE_MOUSEPAD_REQUEST};

pub const PACKET_TYPE_RUNCOMMAND: &str = "kdeconnect.runcommand";
pub const PACKET_TYPE_RUNCOMMAND_OUTPUT: &str = "kdeconnect.runcommand.output";
pub const PACKET_TYPE_RUNCOMMAND_REQUEST: &str = "kdeconnect.runcommand.request";

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    let mut list: Vec<Box<dyn Plugin>> = vec![Box::new(RunCommand::default()), Box::new(MousePad::default())];
    // A phone runs no commands for the computer.
    if !cfg!(target_os = "android") {
        list.push(Box::new(RunCommandHost::default()));
    }
    list
}

/// `CommandInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandInfo {
    pub key: String,
    pub name: String,
    pub command: String,
    /// Knit: the phone asks for the owner's fingerprint (or PIN) before running it.
    pub biometric: bool,
}

/// A kotlinx `String` property: only a quoted literal decodes (the app's `Json` is not lenient).
fn string_field(obj: &packet::Map, key: &str) -> Option<String> {
    obj.get(key)?.as_str().map(str::to_string)
}

/// `onPacketReceived`'s reading of `commandList`: a JSON object (sent as a string) of
/// `key -> {name, command}`. An entry that is not a valid command is skipped; a list that is not
/// a JSON object of objects gives no commands at all. In the list's own order: the order they
/// were made in, or as the user arranged them (Knit keeps it; KDE Connect sorts by name).
pub fn parse_command_list(text: &str) -> Vec<CommandInfo> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    // `decodeFromString<Map<String, JsonObject>>` fails as a whole on a non-object value.
    if map.iter().any(|(_, v)| !matches!(v, Value::Object(_))) {
        return Vec::new();
    }
    let list: Vec<CommandInfo> = map
        .iter()
        .filter_map(|(key, v)| {
            let Value::Object(obj) = v else { return None };
            Some(CommandInfo {
                key: key.clone(),
                name: string_field(obj, "name")?,
                command: string_field(obj, "command")?,
                biometric: matches!(obj.get("biometric"), Some(Value::Bool(true))),
            })
        })
        .collect();
    list
}

fn request(field: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND_REQUEST);
    np.set_boolean(field, true);
    np
}

fn command_json(c: &CommandInfo) -> String {
    let mut v = serde_json::json!({ "key": c.key, "name": c.name, "command": c.command });
    if c.biometric {
        v["biometric"] = true.into();
    }
    v.to_string()
}

/// Android's `RunCommandPlugin`: the remote device's commands, and the output of the ones that
/// are running (newer desktops report it).
#[derive(Default)]
struct RunCommand {
    lists: HashMap<String, Vec<CommandInfo>>,
    can_add: HashMap<String, bool>,
    running: HashMap<String, Vec<i32>>,
}

impl RunCommand {
    /// A command's key: the key itself, or the name of one of the device's known commands.
    fn key_for(&self, device: &str, what: &str) -> String {
        let known = self.lists.iter().filter(|(id, _)| id.starts_with(device)).flat_map(|(_, l)| l);
        let mut by_name = None;
        for c in known {
            if c.key == what {
                return what.to_string();
            }
            if by_name.is_none() && c.name.to_lowercase() == what.to_lowercase() {
                by_name = Some(c.key.clone());
            }
        }
        by_name.unwrap_or_else(|| what.to_string())
    }
}

impl Plugin for RunCommand {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_RUNCOMMAND, PACKET_TYPE_RUNCOMMAND_OUTPUT]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_RUNCOMMAND_REQUEST]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        vec![request("requestCommandList")]
    }
    fn unloaded(&mut self, device: &str) {
        // No commandFinished will come for what was running.
        self.running.remove(device);
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.has("commandList") {
            let list = parse_command_list(&np.get_string("commandList", ""));
            let can_add = np.get_boolean("canAddCommand", false);
            let items: Vec<String> = list.iter().map(command_json).collect();
            let line = format!("commands {device} can-add={can_add} [{}]", items.join(","));
            self.lists.insert(device.to_string(), list);
            self.can_add.insert(device.to_string(), can_add);
            Out::event(line)
        } else if np.has("commandStarted") {
            let id = np.get_int("id", -1);
            self.running.entry(device.to_string()).or_default().push(id);
            Out::event(format!("command-started {device} {id} {}", json(&np.get_string("command", ""))))
        } else if np.has("commandOutput") {
            let id = np.get_int("id", -1);
            let mut events = Vec::new();
            for (stream, key) in [("stdout", "stdout"), ("stderr", "stderr")] {
                for line in np.get_string_list(key).unwrap_or_default() {
                    events.push(format!("command-output {device} {id} {stream} {}", json(&line)));
                }
            }
            Out { events, ..Out::default() }
        } else if np.has("commandFinished") {
            let id = np.get_int("id", -1);
            let ok = np.get_boolean("success", true);
            if let Some(r) = self.running.get_mut(device) {
                r.retain(|x| *x != id);
            }
            Out::event(format!("command-finished {device} {id} {}", if ok { "success" } else { "failed" }))
        } else {
            Out::default()
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let (device, arg) = word(rest);
        let arg = arg.trim();
        let np = match w {
            "commands" => request("requestCommandList"),
            "run" => {
                if arg.is_empty() {
                    return Some(Err("usage: run <device> <command key or name>".into()));
                }
                let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND_REQUEST);
                np.set_string("key", &self.key_for(device, arg));
                np
            }
            "run-setup" => request("setup"),
            "run-stop" => request("stop"),
            // Knit's own: the computer deletes the command (`removeCommand`).
            "run-remove" => {
                if arg.is_empty() {
                    return Some(Err("usage: run-remove <device> <command key or name>".into()));
                }
                let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND_REQUEST);
                np.set_string("removeCommand", &self.key_for(device, arg));
                np
            }
            // Knit's own: Lock, Unlock and Ping back after they were deleted (`restoreDefaults`).
            "run-restore" => {
                let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND_REQUEST);
                np.set_boolean("restoreDefaults", true);
                np
            }
            // Knit's own: the commands in this order (`commandOrder`).
            "run-order" => {
                let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND_REQUEST);
                np.set_string_list(
                    "commandOrder",
                    &arg.split_whitespace().map(str::to_string).collect::<Vec<_>>(),
                );
                np
            }
            _ => return None,
        };
        if device.is_empty() {
            return Some(Err(format!("usage: {w} <device>{}", if w == "run" { " <command>" } else { "" })));
        }
        Some(Ok((Target::Device(device.to_string()), Out::send(np))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "commands <device>   (asks for its command list)",
            "run <device> <command key or name>",
            "run-setup <device>   (opens its command settings)",
            "run-stop <device>   (stops its running commands)",
            "run-remove <device> <command key or name>   (deletes it on that computer)",
            "run-restore <device>   (Lock, Unlock and Ping back on that computer)",
            "run-order <device> <key> <key> ...   (that computer's commands in this order)",
        ]
    }
}

/// The desktop's `commands` setting: a JSON object of `key -> {name, command}`.
/// Written by hand, in the list's order: serde_json's map would sort the keys.
pub fn command_list_json(list: &[CommandInfo]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|c| {
            let mut v = serde_json::json!({ "name": c.name, "command": c.command });
            if c.biometric {
                v["biometric"] = true.into();
            }
            format!("{}:{}", json(&c.key), v)
        })
        .collect();
    format!("{{{}}}", items.join(","))
}

/// The commands a new install starts with. Added once, when there is no `runcommand.json` yet:
/// one deleted stays deleted, through updates too, until the user asks for the defaults back.
/// Lock and Unlock ask for the phone owner's fingerprint first.
fn default_commands() -> Vec<CommandInfo> {
    // This program, quoted for sh: it does the locking on any desktop (`session::lock`).
    let me =
        std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "klink".into());
    // For cmd on Windows: a path cannot hold a double quote.
    let me = if cfg!(windows) { format!("\"{me}\"") } else { format!("'{}'", me.replace('\'', r"'\''")) };
    let mut list = vec![CommandInfo {
        key: "lock".into(),
        name: "Lock".into(),
        command: format!("{me} session lock"),
        biometric: true,
    }];
    // Windows needs the password for it: that is `unlock.rs`, not a command.
    if !cfg!(windows) {
        list.push(CommandInfo {
            key: "unlock".into(),
            name: "Unlock".into(),
            command: format!("{me} session unlock"),
            biometric: true,
        });
    }
    let ping = if cfg!(windows) {
        r#"powershell -NoProfile -Command "Add-Type -A System.Windows.Forms; [Windows.Forms.MessageBox]::Show('From your phone', 'Ping')""#
    } else {
        "notify-send -a Knit -i phone Ping 'From your phone'"
    };
    list.push(CommandInfo { key: "ping".into(), name: "Ping".into(), command: ping.into(), biometric: false });
    list
}

/// Runs a command line as a terminal would.
#[cfg(not(windows))]
fn shell(command: &str) -> tokio::process::Command {
    let mut c = tokio::process::Command::new("/bin/sh");
    c.args(["-c", command]);
    c
}

/// cmd reads its line itself and does not know the `\"` that `arg` writes for a quote: with /S it
/// drops the outer quotes and takes the rest as it stands.
#[cfg(windows)]
fn shell(command: &str) -> tokio::process::Command {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = tokio::process::Command::new("cmd");
    c.raw_arg(format!("/D /S /C \"{command}\"")).creation_flags(CREATE_NO_WINDOW);
    c
}

/// Adds back the defaults the user deleted (none with the same key or name is there); returns
/// how many. The rest of the list and its order stay.
fn restore_defaults(list: &mut Vec<CommandInfo>) -> usize {
    let missing: Vec<CommandInfo> = default_commands()
        .into_iter()
        .filter(|d| !list.iter().any(|c| c.key == d.key || c.name.eq_ignore_ascii_case(&d.name)))
        .collect();
    let n = missing.len();
    list.extend(missing);
    n
}

/// Puts `order`'s keys first, in that order; commands it leaves out keep their place after them.
fn reorder(list: &mut Vec<CommandInfo>, order: &[String]) {
    let mut rest = std::mem::take(list);
    for key in order {
        if let Some(i) = rest.iter().position(|c| &c.key == key) {
            list.push(rest.remove(i));
        }
    }
    list.append(&mut rest);
}

/// The desktop's `RunCommandPlugin` (ADR-025): this computer's commands, kept in
/// `runcommand.json` in the config folder, offered to paired devices and run on request.
#[derive(Default)]
struct RunCommandHost {
    /// Loaded on first use (capabilities build the plugins too).
    list: Option<Vec<CommandInfo>>,
    /// A device whose + asked for the command settings: told to the panel on its next
    /// `command-list`, as it polls and hears no events.
    setup: Option<String>,
}

impl RunCommandHost {
    fn path() -> Option<std::path::PathBuf> {
        crate::messages::data_dir().map(|d| d.join("runcommand.json"))
    }
    fn list(&mut self) -> &mut Vec<CommandInfo> {
        if self.list.is_none() {
            let path = Self::path();
            match path.as_ref().map(std::fs::read_to_string) {
                Some(Ok(text)) => self.list = Some(parse_command_list(&text)),
                Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                    self.list = Some(default_commands());
                    let _ = self.save();
                }
                _ => self.list = Some(Vec::new()),
            }
        }
        self.list.get_or_insert_with(Vec::new)
    }
    /// `sendConfig`.
    fn list_packet(&mut self) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND);
        np.set_string("commandList", &command_list_json(self.list()));
        np.set_boolean("canAddCommand", true);
        // Knit's own: the phone may reorder and delete (`commandOrder`, `removeCommand`).
        np.set_boolean("canEditCommands", true);
        np
    }
    fn save(&mut self) -> Result<(), String> {
        let path = Self::path().ok_or("no config folder")?;
        let text = command_list_json(self.list());
        std::fs::write(path, text).map_err(|e| format!("cannot save commands: {e}"))
    }
}

impl Plugin for RunCommandHost {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_RUNCOMMAND_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_RUNCOMMAND]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        vec![self.list_packet()]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.get_boolean("requestCommandList", false) {
            return Out::send(self.list_packet());
        }
        if np.has("key") {
            let key = np.get_string("key", "");
            let Some(c) = self.list().iter().find(|c| c.key == key).cloned() else {
                return Out::event(format!("error command-unknown {device} {}", json(&key)));
            };
            let child = shell(&c.command)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            return match child {
                Ok(mut child) => {
                    // Waited on so it leaves no zombie.
                    tokio::spawn(async move { child.wait().await });
                    Out::event(format!("command-run {device} {} {}", json(&c.key), json(&c.name)))
                }
                Err(e) => Out::event(format!("error command-run {device} {}: {e}", json(&c.key))),
            };
        }
        if np.has("setup") {
            self.setup = Some(device.to_string());
            // Opens the panel as a window; it goes to its command settings on its next poll.
            if let Ok(mut child) = tokio::process::Command::new("plasmawindowed")
                .arg("io.github.l41n_pr0t0.klink")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                tokio::spawn(async move { child.wait().await });
            }
            return Out::event(format!("command-setup-requested {device}"));
        }
        let edited = if let Some(order) = np.get_string_list("commandOrder") {
            reorder(self.list(), &order);
            format!("commands-reordered {device}")
        } else if np.get_boolean("restoreDefaults", false) {
            let n = restore_defaults(self.list());
            format!("commands-restored {device} {n}")
        } else if np.has("removeCommand") {
            let key = np.get_string("removeCommand", "");
            self.list().retain(|c| c.key != key);
            format!("command-removed {device} {}", json(&key))
        } else {
            return Out::default();
        };
        match self.save() {
            Ok(()) => Out { broadcast: vec![self.list_packet()], events: vec![edited], ..Out::default() },
            Err(e) => {
                Out { send: vec![self.list_packet()], events: vec![format!("error {e}")], ..Out::default() }
            }
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let rest = rest.trim();
        match w {
            "command-add" => {
                let Some((name, cmd)) = rest.split_once(" | ").map(|(n, c)| (n.trim(), c.trim())) else {
                    return Some(Err("usage: command-add <name> | <shell command>".into()));
                };
                if name.is_empty() || cmd.is_empty() {
                    return Some(Err("usage: command-add <name> | <shell command>".into()));
                }
                let list = self.list();
                match list.iter_mut().find(|c| c.name == name) {
                    Some(c) => c.command = cmd.to_string(),
                    None => list.push(CommandInfo {
                        key: uuid::Uuid::new_v4().simple().to_string(),
                        name: name.to_string(),
                        command: cmd.to_string(),
                        biometric: false,
                    }),
                }
            }
            "command-remove" => {
                let list = self.list();
                let before = list.len();
                list.retain(|c| c.key != rest && c.name != rest);
                if list.len() == before {
                    return Some(Err(format!("no command {rest}")));
                }
            }
            "command-defaults" => {
                let n = restore_defaults(self.list());
                if n == 0 {
                    return Some(Err("all the default commands are there".into()));
                }
            }
            "command-list" => {
                let items: Vec<String> = self.list().iter().map(command_json).collect();
                let mut out = Out::event(format!("command-list [{}]", items.join(",")));
                if let Some(d) = self.setup.take() {
                    out.events.push(format!("command-setup-requested {d}"));
                }
                return Some(Ok((Target::Local, out)));
            }
            _ => return None,
        }
        if let Err(e) = self.save() {
            return Some(Err(e));
        }
        Some(Ok((Target::AllPaired, Out { broadcast: vec![self.list_packet()], ..Out::default() })))
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "command-add <name> | <shell command>   (offered to paired devices)",
            "command-remove <name|key>",
            "command-defaults   (adds back deleted default commands: Lock, Unlock, Ping)",
            "command-list",
        ]
    }
}

/// `KeyListenerView.SpecialKeysMap`, by the names the commands take.
pub fn special_key(name: &str) -> Option<i32> {
    let n = name.to_ascii_lowercase();
    Some(match n.as_str() {
        "backspace" | "bksp" => 1,
        "tab" => 2,
        "left" => 4,
        "up" => 5,
        "right" => 6,
        "down" => 7,
        "pageup" | "pgup" => 8,
        "pagedown" | "pgdn" => 9,
        "home" => 10,
        "end" => 11,
        "enter" | "return" => 12,
        "delete" | "del" => 13,
        "escape" | "esc" => 14,
        "sysrq" | "printscreen" => 15,
        "scrolllock" => 16,
        "ctrl" | "control" => 17,
        "alt" => 18,
        "shift" => 19,
        "super" | "meta" | "win" => 20,
        _ => {
            let f: i32 = n.strip_prefix('f')?.parse().ok()?;
            if !(1..=12).contains(&f) {
                return None;
            }
            20 + f
        }
    })
}

/// A key press as `KeyListenerView.onKeyUp` sends it: `combo` is `[mod+]...key`, where the key is
/// a special key's name or one character (`ctrl++` is Ctrl and `+`).
pub fn key_packet(combo: &str) -> Result<NetworkPacket, String> {
    let (mods, key) = match combo.strip_suffix("++") {
        Some(m) => (m, "+"),
        None if combo == "+" => ("", "+"),
        None => combo.rsplit_once('+').map_or(("", combo), |(m, k)| (m, k)),
    };
    let (mut alt, mut ctrl, mut meta, mut shift) = (false, false, false, false);
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        match m.to_ascii_lowercase().as_str() {
            "alt" => alt = true,
            "ctrl" | "control" => ctrl = true,
            "super" | "meta" | "win" => meta = true,
            "shift" => shift = true,
            other => return Err(format!("unknown modifier {other}")),
        }
    }
    let modifier = alt || ctrl || meta;
    let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_REQUEST);
    if alt {
        np.set_boolean("alt", true);
    }
    if ctrl {
        np.set_boolean("ctrl", true);
    }
    if meta {
        np.set_boolean("super", true);
    }
    let special = if key.chars().count() == 1 { None } else { special_key(key) };
    // Shift is already in a printable character, so it only goes with special keys or modifiers.
    if shift && (special.is_some() || modifier) {
        np.set_boolean("shift", true);
    }
    match special {
        Some(s) => np.set_int("specialKey", s),
        None if key.chars().count() == 1 => {
            // With a modifier the plain, lowercase letter is sent.
            let k = if modifier { key.to_lowercase() } else { key.to_string() };
            np.set_string("key", &k);
            // Android reads a missing specialKey as -1 and drops the key; the desktop sends 0.
            np.set_int("specialKey", 0);
        }
        None => return Err(format!("unknown key {key}")),
    }
    Ok(np)
}

/// Android's `MousePadPlugin`: the touchpad, keyboard and TV remote, driven by commands.
#[derive(Default)]
struct MousePad {
    keyboard: HashMap<String, bool>,
}

fn flag(field: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_REQUEST);
    np.set_boolean(field, true);
    np
}

fn two_numbers(s: &str) -> Option<(f64, f64)> {
    let mut it = s.split_whitespace().map(str::parse::<f64>);
    match (it.next(), it.next(), it.next()) {
        (Some(Ok(a)), Some(Ok(b)), None) if a.is_finite() && b.is_finite() => Some((a, b)),
        _ => None,
    }
}

const MOUSE_USAGE: &str = "usage: mouse <device> move <dx> <dy>|scroll <dx> <dy>|click|double-click|middle-click|right-click|hold|release";
const TV_USAGE: &str = "usage: tv <device> left|right|up|down|select|home|back|close";

fn mouse_packet(args: &str) -> Result<NetworkPacket, String> {
    let (action, nums) = word(args);
    Ok(match action {
        "move" => {
            let (dx, dy) = two_numbers(nums).ok_or(MOUSE_USAGE)?;
            let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_REQUEST);
            np.set_double("dx", dx);
            np.set_double("dy", dy);
            np
        }
        "scroll" => {
            let (dx, dy) = two_numbers(nums).ok_or(MOUSE_USAGE)?;
            let mut np = flag("scroll");
            np.set_double("dx", dx);
            np.set_double("dy", dy);
            np
        }
        "click" => flag("singleclick"),
        "double-click" => flag("doubleclick"),
        "middle-click" => flag("middleclick"),
        "right-click" => flag("rightclick"),
        "hold" => flag("singlehold"),
        "release" => flag("singlerelease"),
        _ => return Err(MOUSE_USAGE.into()),
    })
}

/// `BigscreenActivity`'s buttons (`sendLeft` ... `sendClose`).
fn tv_packet(button: &str) -> Result<NetworkPacket, String> {
    let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_REQUEST);
    let special = match button {
        "left" => 4,
        "up" => 5,
        "right" => 6,
        "down" => 7,
        "select" => 12,
        "back" => 14,
        "home" => {
            np.set_boolean("super", true);
            20
        }
        "close" => {
            np.set_boolean("alt", true);
            24
        }
        _ => return Err(TV_USAGE.into()),
    };
    np.set_int("specialKey", special);
    Ok(np)
}

impl Plugin for MousePad {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MOUSEPAD_KEYBOARDSTATE]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MOUSEPAD_REQUEST]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let state = np.get_boolean("state", true);
        self.keyboard.insert(device.to_string(), state);
        Out::event(format!("keyboard-state {device} {}", if state { "on" } else { "off" }))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let (device, args) = word(rest);
        let np = match w {
            "mouse" => mouse_packet(args.trim()),
            "type" => {
                // `sendText`: the text as typed, spaces included.
                if args.is_empty() {
                    Err("usage: type <device> <text>".to_string())
                } else {
                    let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_REQUEST);
                    np.set_string("key", args);
                    // Android reads a missing specialKey as -1 and drops the key; the desktop sends 0.
                    np.set_int("specialKey", 0);
                    Ok(np)
                }
            }
            "key" => {
                let combo = args.trim();
                if combo.is_empty() {
                    Err("usage: key <device> [ctrl+][alt+][shift+][super+]<key>".to_string())
                } else {
                    key_packet(combo)
                }
            }
            "tv" => tv_packet(args.trim()),
            _ => return None,
        };
        if device.is_empty() {
            return Some(Err(format!("usage: {w} <device> ...")));
        }
        Some(np.map(|np| (Target::Device(device.to_string()), Out::send(np))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "mouse <device> move <dx> <dy>|scroll <dx> <dy>|click|double-click|middle-click|right-click|hold|release",
            "type <device> <text>",
            "key <device> [ctrl+][alt+][shift+][super+]<key>   (a character, or enter, tab, esc, left, f5...)",
            "tv <device> left|right|up|down|select|home|back|close",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_list_is_parsed_in_its_own_order() {
        let list = parse_command_list(
            r#"{"b":{"name":"zeta","command":"z"},"a":{"name":"Alpha","command":"echo 1","key":"a"},"c":{"name":"beta","command":"b"}}"#,
        );
        let names: Vec<_> = list.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["zeta", "Alpha", "beta"]);
        assert_eq!(list[1].key, "a");
        assert_eq!(list[1].command, "echo 1");
    }

    #[test]
    fn order_survives_saving_and_the_phone_can_reorder_and_delete() {
        let c = |k: &str| CommandInfo {
            key: k.into(),
            name: k.to_uppercase(),
            command: "true".into(),
            ..Default::default()
        };
        let mut list = vec![c("z"), c("a"), c("m")];
        let keys = |l: &[CommandInfo]| l.iter().map(|c| c.key.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&parse_command_list(&command_list_json(&list))), ["z", "a", "m"], "saved in order");
        reorder(&mut list, &["m".into(), "gone".into(), "z".into()]);
        assert_eq!(keys(&list), ["m", "z", "a"], "listed first, the rest after, unknown keys ignored");

        let mut host = RunCommandHost { list: Some(list), setup: None };
        let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND_REQUEST);
        np.set_string("removeCommand", "z");
        // No config folder in tests is fine: the list in memory changes either way.
        let _ = host.packet("dev", &np);
        assert_eq!(keys(host.list()), ["m", "a"]);
        assert!(host.list_packet().get_boolean("canEditCommands", false));

        // The phone's + is told to the panel once, on its next poll.
        host.setup = Some("dev".into());
        let events = |h: &mut RunCommandHost| h.command("command-list", "").unwrap().unwrap().1.events;
        assert_eq!(events(&mut host).last().unwrap(), "command-setup-requested dev");
        assert_eq!(events(&mut host).len(), 1);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_command_keeps_its_quotes() {
        let dir = std::env::temp_dir().join(format!("klink run {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out file.txt");
        let line = format!("echo \"a b\"> \"{}\"", out.display());
        assert!(shell(&line).status().await.unwrap().success());
        assert_eq!(std::fs::read_to_string(&out).unwrap().trim(), "\"a b\"");
        // The shape of the Lock command: a quoted program first.
        let program = dir.join("say hi.cmd");
        std::fs::write(&program, "@echo hi %1> \"%~dp0hi.txt\"\r\n").unwrap();
        assert!(shell(&format!("\"{}\" there", program.display())).status().await.unwrap().success());
        assert_eq!(std::fs::read_to_string(dir.join("hi.txt")).unwrap().trim(), "hi there");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_defaults_are_lock_and_ping() {
        let d = default_commands();
        assert_eq!(d.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Lock", "Ping"]);
        assert!(d[0].biometric && d[0].command.starts_with('"') && d[0].command.ends_with("\" session lock"));
    }

    #[cfg(unix)]
    #[test]
    fn defaults_are_lock_unlock_ping_and_come_back_when_asked() {
        let d = default_commands();
        assert_eq!(d.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Lock", "Unlock", "Ping"]);
        assert!(d[0].biometric && d[1].biometric && !d[2].biometric, "lock and unlock ask for a fingerprint");
        assert!(d[0].command.ends_with(" session lock") && d[1].command.ends_with(" session unlock"));

        // The user deleted Lock and renamed nothing; a Ping of their own (other key) counts as Ping.
        let mut list = vec![
            CommandInfo {
                key: "mine".into(),
                name: "Backup".into(),
                command: "true".into(),
                ..Default::default()
            },
            CommandInfo {
                key: "x1".into(),
                name: "ping".into(),
                command: "true".into(),
                ..Default::default()
            },
            d[1].clone(),
        ];
        assert_eq!(restore_defaults(&mut list), 1, "only Lock was missing");
        assert_eq!(list.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["mine", "x1", "unlock", "lock"]);
        assert_eq!(restore_defaults(&mut list), 0);
    }

    #[test]
    fn command_list_json_round_trips_in_the_desktop_format() {
        let list = vec![
            CommandInfo {
                key: "k1".into(),
                name: "Lock".into(),
                command: "loginctl lock-session".into(),
                biometric: true,
            },
            CommandInfo {
                key: "k2".into(),
                name: "quote \"x\"".into(),
                command: "echo 'a' | wc".into(),
                ..Default::default()
            },
        ];
        let text = command_list_json(&list);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            v["k1"],
            serde_json::json!({ "name": "Lock", "command": "loginctl lock-session", "biometric": true })
        );
        assert_eq!(v["k2"].get("biometric"), None, "written only when set");
        assert_eq!(parse_command_list(&text), list);
        assert!(parse_command_list(&command_list_json(&[])).is_empty());
    }

    #[test]
    fn bad_command_lists() {
        assert!(parse_command_list("this is not json").is_empty());
        assert!(parse_command_list(r#"{"a":1}"#).is_empty());
        // One bad entry is skipped, the rest stay.
        let l = parse_command_list(r#"{"a":{"name":1,"command":"x"},"b":{"name":"B","command":"y"}}"#);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].key, "b");
        assert_eq!(parse_command_list(r#"{"a":{"name":"A"}}"#), Vec::new());
    }

    #[test]
    fn run_command_packets() {
        let mut p = RunCommand::default();
        assert!(p.loaded("dev")[0].get_boolean("requestCommandList", false));
        let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND);
        np.set_string(
            "commandList",
            r#"{"k1":{"name":"Lock screen","command":"loginctl lock-session"},"k2":{"name":"Off","command":"poweroff","biometric":true}}"#,
        );
        np.set_boolean("canAddCommand", true);
        let out = p.packet("dev", &np);
        assert_eq!(
            out.events,
            [
                r#"commands dev can-add=true [{"key":"k1","name":"Lock screen","command":"loginctl lock-session"},{"key":"k2","name":"Off","command":"poweroff","biometric":true}]"#
            ]
        );
        let (t, out) = p.command("run", "de lock screen").unwrap().unwrap();
        assert_eq!(t, Target::Device("de".into()));
        assert_eq!(out.send[0].get_string("key", ""), "k1");
        let (_, out) = p.command("run", "dev other").unwrap().unwrap();
        assert_eq!(out.send[0].get_string("key", ""), "other");
        let (_, out) = p.command("run-stop", "dev").unwrap().unwrap();
        assert!(out.send[0].get_boolean("stop", false));
        let (_, out) = p.command("run-remove", "de Lock Screen").unwrap().unwrap();
        assert_eq!(out.send[0].get_string("removeCommand", ""), "k1");
        assert!(p.command("run-remove", "dev").unwrap().is_err());
        assert!(p.command("run", "dev").unwrap().is_err());
        assert!(p.command("ping", "dev").is_none());

        let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND_OUTPUT);
        np.set_boolean("commandOutput", true);
        np.set_int("id", 3);
        np.set_string_list("stdout", &["hi".into()]);
        np.set_string_list("stderr", &["oops".into()]);
        assert_eq!(
            p.packet("dev", &np).events,
            ["command-output dev 3 stdout \"hi\"", "command-output dev 3 stderr \"oops\""]
        );
        let mut np = NetworkPacket::new(PACKET_TYPE_RUNCOMMAND_OUTPUT);
        np.set_boolean("commandFinished", true);
        np.set_int("id", 3);
        np.set_boolean("success", false);
        assert_eq!(p.packet("dev", &np).events, ["command-finished dev 3 failed"]);
    }

    #[test]
    fn typed_text_carries_special_key_zero() {
        let (_, out) = MousePad::default().command("type", "dev hello there").unwrap().unwrap();
        assert_eq!(out.send[0].get_string("key", ""), "hello there");
        assert_eq!(out.send[0].get_int("specialKey", -1), 0);
    }

    #[test]
    fn keys_follow_key_listener_view() {
        let np = key_packet("a").unwrap();
        assert_eq!(np.get_string("key", ""), "a");
        // An Android receiver drops a key without specialKey (getInt defaults to -1).
        assert_eq!(np.get_int("specialKey", -1), 0);
        assert!(!np.has("shift") && !np.has("ctrl"));
        let np = key_packet("ctrl+shift+T").unwrap();
        assert!(np.get_boolean("ctrl", false) && np.get_boolean("shift", false));
        assert_eq!(np.get_string("key", ""), "t");
        // Shift alone with a character is dropped: it is already in the character.
        let np = key_packet("shift+A").unwrap();
        assert!(!np.has("shift"));
        assert_eq!(np.get_string("key", ""), "A");
        let np = key_packet("shift+tab").unwrap();
        assert!(np.get_boolean("shift", false));
        assert_eq!(np.get_int("specialKey", 0), 2);
        assert_eq!(key_packet("enter").unwrap().get_int("specialKey", 0), 12);
        assert_eq!(key_packet("F12").unwrap().get_int("specialKey", 0), 32);
        assert_eq!(key_packet("esc").unwrap().get_int("specialKey", 0), 14);
        assert_eq!(key_packet("ctrl++").unwrap().get_string("key", ""), "+");
        assert_eq!(key_packet("+").unwrap().get_string("key", ""), "+");
        assert!(key_packet("hyper+a").is_err());
        assert!(key_packet("nosuchkey").is_err());
    }

    #[test]
    fn mouse_and_tv_packets() {
        let np = mouse_packet("move 3.5 -2").unwrap();
        assert_eq!((np.get_double("dx", 0.0), np.get_double("dy", 0.0)), (3.5, -2.0));
        assert!(!np.has("scroll"));
        let np = mouse_packet("scroll 0 -1").unwrap();
        assert!(np.get_boolean("scroll", false));
        assert!(mouse_packet("right-click").unwrap().get_boolean("rightclick", false));
        assert!(mouse_packet("hold").unwrap().get_boolean("singlehold", false));
        assert!(mouse_packet("move 1").is_err());
        assert!(mouse_packet("move nan 1").is_err());
        let np = tv_packet("home").unwrap();
        assert!(np.get_boolean("super", false));
        assert_eq!(np.get_int("specialKey", 0), 20);
        let np = tv_packet("close").unwrap();
        assert!(np.get_boolean("alt", false));
        assert_eq!(np.get_int("specialKey", 0), 24);
        assert!(tv_packet("jump").is_err());
    }

    #[test]
    fn keyboard_state() {
        let mut p = MousePad::default();
        let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_KEYBOARDSTATE);
        np.set_boolean("state", false);
        assert_eq!(p.packet("dev", &np).events, ["keyboard-state dev off"]);
        let (_, out) = p.command("type", "dev hello world").unwrap().unwrap();
        assert_eq!(out.send[0].get_string("key", ""), "hello world");
    }
}
