//! Wave 4: the phone-side plugins. Their rules are in `klink_protocol::phone`; here
//! they are driven by commands, since a computer has no notification shade, modem or SIM.
//!
//! - `FindMyPhonePlugin` / `FindRemoteDevicePlugin`: ring requests both ways.
//! - `NotificationsPlugin`: notifications posted with `notify` go to every paired device, and
//!   the desktop can ask for all of them, dismiss them, reply and trigger actions.
//! - `ReceiveNotificationsPlugin`: on by default on a computer, unlike Android (ADR-025;
//!   `receive-notifications off`).
//! - `TelephonyPlugin`: `call` reports phone-state changes; a mute request is printed.
//! - `ConnectivityReportPlugin`: `signal` sets a subscription's network type and strength.

use std::collections::{HashMap, HashSet};

use klink_protocol::NetworkPacket;
use klink_protocol::phone::{self, CallEvent, Notification, Request, SubscriptionState, Telephony};

use crate::more::{Local, LocalMsg, Out, Plugin, Target, json, word};

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![
        Box::new(FindMyPhone::default()),
        Box::new(FindRemoteDevice),
        Box::new(Notifications::default()),
        Box::new(ReceiveNotifications::default()),
        Box::new(TelephonyPlugin::default()),
        Box::new(ConnectivityReport::default()),
    ]
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// How long a ring lasts unless `found` stops it.
const RING_SECS: u64 = 30;

/// The first of these sound players that is installed, and its arguments.
#[cfg(windows)]
fn sound_player() -> Option<(&'static str, Vec<String>)> {
    let cmd = r#"(New-Object Media.SoundPlayer "$env:WINDIR\Media\Ring01.wav").PlaySync()"#;
    Some(("powershell", ["-NoProfile", "-NonInteractive", "-Command", cmd].map(String::from).to_vec()))
}

#[cfg(unix)]
fn sound_player() -> Option<(&'static str, Vec<String>)> {
    let on_path =
        |p: &str| std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(p)).find(|f| f.is_file());
    if on_path("canberra-gtk-play").is_some() {
        return Some(("canberra-gtk-play", vec!["-i".into(), "phone-incoming-call".into()]));
    }
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let sound = dirs
        .split(':')
        .map(|d| std::path::Path::new(d).join("sounds/freedesktop/stereo/phone-incoming-call.oga"))
        .find(|f| f.is_file())?;
    let player = ["pw-play", "paplay"].into_iter().find(|p| on_path(p).is_some())?;
    Some((player, vec![sound.to_string_lossy().into_owned()]))
}

fn quiet(program: &str, args: &[String]) -> std::io::Result<tokio::process::Child> {
    tokio::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
}

/// Rings this computer like the desktop's `findthisdevice`: a freedesktop ring tone, looped
/// for up to [RING_SECS] or until `found`, and a desktop notification. `ringing yes|no` says when
/// it starts and ends, so that the window and the tray can offer to stop it.
#[derive(Default)]
struct FindMyPhone {
    names: HashMap<String, String>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    rings: u64,
    /// The device that made it ring last.
    ringing_for: String,
    local: Option<Local>,
}

/// From the ring's task: ring [0] ended by itself.
struct RingEnded(u64);

impl Plugin for FindMyPhone {
    fn incoming(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_FINDMYPHONE_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[]
    }
    fn devices(&mut self, paired: &[crate::more::PairedDevice]) {
        self.names = paired.iter().map(|d| (d.id.clone(), d.name.clone())).collect();
    }
    fn start(&mut self, local: Local) {
        self.local = Some(local);
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        match msg.downcast::<RingEnded>() {
            Ok(e) if e.0 == self.rings && self.stop.take().is_some() => Out::event("ringing no".into()),
            _ => Out::default(),
        }
    }
    fn packet(&mut self, device: &str, _np: &NetworkPacket) -> Out {
        eprint!("\x07");
        let name = self.names.get(device).map_or(device, String::as_str);
        #[cfg(windows)]
        crate::wintoast::show("", &format!("{name} is looking for this computer"), "", "find");
        #[cfg(not(windows))]
        if let Ok(mut child) = quiet(
            "notify-send",
            &["-a".into(), "Knit".into(), format!("{name} is looking for this computer")],
        ) {
            tokio::spawn(async move { child.wait().await });
        }
        // A new request restarts the ring; dropping the old sender stops the old one.
        let mut out = Out::event(format!("find-my-phone {device}"));
        if let Some((player, args)) = sound_player() {
            let (tx, mut stop) = tokio::sync::oneshot::channel();
            self.stop = Some(tx);
            self.rings += 1;
            self.ringing_for = device.into();
            let (ring, local) = (self.rings, self.local.clone());
            out.events.push("ringing yes".into());
            tokio::spawn(async move {
                let deadline = tokio::time::sleep(std::time::Duration::from_secs(RING_SECS));
                tokio::pin!(deadline);
                loop {
                    let Ok(mut child) = quiet(player, &args) else { break };
                    tokio::select! {
                        _ = child.wait() => {}
                        _ = &mut deadline => break,
                        _ = &mut stop => return,
                    }
                    // A player that fails at once must not spin.
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                }
                if let Some(l) = local {
                    l.send(RingEnded(ring));
                }
            });
        }
        out
    }
    fn command(&mut self, w: &str, _: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "found" => {
                #[cfg(windows)]
                crate::wintoast::remove("find");
                if self.stop.take().is_some() {
                    return Some(Ok((Target::Local, Out::event("ringing no".into()))));
                }
            }
            // The ring task drops its receiver when the ring ends by itself.
            "ringing" => {
                let on = self.stop.as_ref().is_some_and(|s| !s.is_closed());
                let mut out = Out::default();
                if on {
                    out.events.push(format!("ringing-for {}", self.ringing_for));
                }
                out.events.push(format!("ringing {}", if on { "yes" } else { "no" }));
                return Some(Ok((Target::Local, out)));
            }
            _ => return None,
        }
        Some(Ok((Target::Local, Out::default())))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["found   (stops this computer ringing)", "ringing   (yes while this computer rings)"]
    }
}

struct FindRemoteDevice;

impl Plugin for FindRemoteDevice {
    fn incoming(&self) -> &'static [&'static str] {
        &[]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_FINDMYPHONE_REQUEST]
    }
    fn packet(&mut self, _: &str, _: &NetworkPacket) -> Out {
        Out::default()
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "find" {
            return None;
        }
        if rest.is_empty() {
            return Some(Err("usage: find <device>".into()));
        }
        let np = NetworkPacket::new(phone::PACKET_TYPE_FINDMYPHONE_REQUEST);
        Some(Ok((Target::Device(rest.trim().into()), Out::send(np))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["find <device>"]
    }
}

/// A notification in this computer's "shade".
#[derive(Debug, Clone)]
struct Posted {
    key: String,
    app: String,
    title: Option<String>,
    text: Option<String>,
    actions: Option<Vec<String>>,
    reply_id: Option<String>,
    post_time: i64,
}

#[derive(Default)]
struct Notifications {
    shade: Vec<Posted>,
    /// `currentNotifications` of each device's plugin.
    current: HashMap<String, HashSet<String>>,
}

impl Notifications {
    fn packet_for(&mut self, device: &str, p: &Posted, silent: bool) -> Option<NetworkPacket> {
        let current = self.current.entry(device.to_string()).or_default();
        let is_update = !current.insert(p.key.clone());
        let n = Notification {
            key: p.key.clone(),
            is_update,
            silent,
            actions: p.actions.clone(),
            is_clearable: true,
            app_name: p.app.clone(),
            post_time: p.post_time,
            reply_id: p.reply_id.clone(),
            ticker: phone::ticker_text(p.title.as_deref(), p.text.as_deref(), None),
            title: p.title.clone(),
            text: p.text.clone(),
        };
        Some(phone::notification_packet(&n))
    }

    /// `onNotificationRemoved`: the cancel goes to every device.
    fn remove(&mut self, key: &str) -> Out {
        self.shade.retain(|p| p.key != key);
        for set in self.current.values_mut() {
            set.remove(key);
        }
        Out { broadcast: vec![phone::cancel_packet(key)], ..Out::default() }
    }
}

impl Plugin for Notifications {
    fn incoming(&self) -> &'static [&'static str] {
        &[
            phone::PACKET_TYPE_NOTIFICATION_REQUEST,
            phone::PACKET_TYPE_NOTIFICATION_REPLY,
            phone::PACKET_TYPE_NOTIFICATION_ACTION,
        ]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_NOTIFICATION]
    }
    fn loaded(&mut self, device: &str) -> Vec<NetworkPacket> {
        self.current.entry(device.to_string()).or_default();
        Vec::new()
    }
    fn unloaded(&mut self, device: &str) {
        self.current.remove(device);
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        match phone::request(np) {
            Request::SendAll => {
                let shade = self.shade.clone();
                let send = shade.iter().filter_map(|p| self.packet_for(device, p, true)).collect();
                Out { send, ..Out::default() }
            }
            Request::Cancel(key) => {
                let mut out = self.remove(&key);
                out.events.push(format!("notification-dismissed {device} {}", json(&key)));
                out
            }
            Request::Reply { id, message } => {
                let key =
                    self.shade.iter().find(|p| p.reply_id.as_deref() == Some(&id)).map(|p| p.key.clone());
                match key {
                    Some(key) => {
                        Out::event(format!("notification-reply {device} {} {}", json(&key), json(&message)))
                    }
                    None => Out::default(),
                }
            }
            Request::Action { key, action } => {
                let known = self
                    .shade
                    .iter()
                    .any(|p| p.key == key && p.actions.as_ref().is_some_and(|a| a.contains(&action)));
                if known {
                    Out::event(format!("notification-action {device} {} {}", json(&key), json(&action)))
                } else {
                    Out::default()
                }
            }
            Request::Nothing => Out::default(),
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "notify" => Some(self.notify(rest)),
            "notify-cancel" => {
                if rest.is_empty() {
                    return Some(Err("usage: notify-cancel <key>".into()));
                }
                Some(Ok((Target::AllPaired, self.remove(rest.trim()))))
            }
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &["notify <key> <app> | <title> | <text> [| <action>,<action>...] [| reply]", "notify-cancel <key>"]
    }
}

impl Notifications {
    fn notify(&mut self, rest: &str) -> Result<(Target, Out), String> {
        const USAGE: &str = "usage: notify <key> <app> | <title> | <text> [| <actions>] [| reply]";
        let (key, rest) = word(rest);
        let parts: Vec<&str> = rest.split(" | ").collect();
        if key.is_empty() || parts.len() < 3 {
            return Err(USAGE.into());
        }
        let mut posted = Posted {
            key: key.to_string(),
            app: parts[0].trim().to_string(),
            title: Some(parts[1].to_string()),
            text: Some(parts[2].to_string()),
            actions: None,
            reply_id: None,
            post_time: now_millis(),
        };
        for extra in &parts[3..] {
            if extra.trim() == "reply" {
                posted.reply_id = Some(uuid::Uuid::new_v4().to_string());
            } else {
                posted.actions =
                    Some(extra.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect());
            }
        }
        if let Some(old) = self.shade.iter_mut().find(|p| p.key == posted.key) {
            posted.reply_id = posted.reply_id.or(old.reply_id.take());
            *old = posted.clone();
        } else {
            self.shade.push(posted.clone());
        }
        // `sendNotification` runs in each device's plugin, which knows if it is an update.
        let devices: Vec<String> = self.current.keys().cloned().collect();
        let mut out = Out::default();
        for d in devices {
            if let Some(np) = self.packet_for(&d, &posted, false) {
                out.to.push((d, np));
            }
        }
        Ok((Target::AllPaired, out))
    }
}

struct ReceiveNotifications {
    enabled: bool,
    /// Phone notification id -> desktop popup id, so updates replace and cancels close.
    popups: HashMap<String, u32>,
}

impl Default for ReceiveNotifications {
    fn default() -> Self {
        ReceiveNotifications { enabled: true, popups: HashMap::new() }
    }
}

/// A phone notification's title and body.
fn popup_text(np: &NetworkPacket, app: &str, ticker: &str) -> [String; 2] {
    let (title, text) = (np.get_string("title", ""), np.get_string("text", ""));
    if title.is_empty() { [app.to_string(), ticker.to_string()] } else { [title, text] }
}

/// `notify-send` arguments for a phone notification: app name, title and body kept apart.
#[cfg_attr(windows, allow(dead_code))]
fn popup_args(np: &NetworkPacket, app: &str, ticker: &str, replace: Option<u32>) -> Vec<String> {
    let [summary, body] = popup_text(np, app, ticker);
    let mut a = vec!["-a".into(), app.to_string(), "-i".into(), "smartphone".into(), "-p".into()];
    if let Some(id) = replace {
        a.push("-r".into());
        a.push(id.to_string());
    }
    a.extend(["--".into(), summary, body]);
    a
}

impl Plugin for ReceiveNotifications {
    fn incoming(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_NOTIFICATION]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_NOTIFICATION_REQUEST]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        if self.enabled { vec![phone::notification_request_packet()] } else { Vec::new() }
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if !self.enabled {
            return Out::default();
        }
        let key = np.get_string("id", "");
        if np.get_boolean("isCancel", false) {
            #[cfg(windows)]
            if self.popups.remove(&key).is_some() {
                crate::wintoast::remove(&key);
            }
            #[cfg(not(windows))]
            if let Some(id) = self.popups.remove(&key) {
                // shortcut: blocking CLI calls per packet; move to zbus if notification bursts lag.
                let _ = std::process::Command::new("gdbus")
                    .args(["call", "--session", "--dest", "org.freedesktop.Notifications"])
                    .args(["--object-path", "/org/freedesktop/Notifications"])
                    .args(["--method", "org.freedesktop.Notifications.CloseNotification", &id.to_string()])
                    .output();
            }
            return Out::default();
        }
        match phone::shown(np) {
            Some(s) => {
                let old = self.popups.get(&key).copied();
                // Silent = already shown on the phone (backlog on reconnect): only update a popup we own.
                if !s.silent || old.is_some() {
                    #[cfg(windows)]
                    {
                        let [summary, body] = popup_text(np, &s.app_name, &s.ticker);
                        crate::wintoast::show(&s.app_name, &summary, &body, &key);
                        self.popups.insert(key, 0);
                    }
                    #[cfg(not(windows))]
                    let out = std::process::Command::new("notify-send")
                        .args(popup_args(np, &s.app_name, &s.ticker, old))
                        .output();
                    #[cfg(not(windows))]
                    if let Some(id) =
                        out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
                    {
                        self.popups.insert(key, id);
                    }
                }
                Out::event(format!(
                    "notification {device} {} app={} ticker={} silent={}",
                    s.int_id,
                    json(&s.app_name),
                    json(&s.ticker),
                    s.silent
                ))
            }
            None => Out::default(),
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "receive-notifications" {
            return None;
        }
        Some(match rest.trim() {
            "on" => {
                self.enabled = true;
                Ok((
                    Target::AllPaired,
                    Out { broadcast: vec![phone::notification_request_packet()], ..Out::default() },
                ))
            }
            "off" => {
                self.enabled = false;
                Ok((Target::AllPaired, Out::default()))
            }
            _ => Err("usage: receive-notifications on|off".into()),
        })
    }
    fn usage(&self) -> &'static [&'static str] {
        &["receive-notifications on|off"]
    }
}

#[cfg(test)]
mod popup_tests {
    use super::*;

    #[test]
    fn popup_keeps_app_title_and_body_apart() {
        let mut np = NetworkPacket::new(phone::PACKET_TYPE_NOTIFICATION);
        np.set_string("title", "Ana");
        np.set_string("text", "hi");
        let a = popup_args(&np, "WhatsApp", "Ana: hi", Some(7));
        assert_eq!(a, ["-a", "WhatsApp", "-i", "smartphone", "-p", "-r", "7", "--", "Ana", "hi"]);
        let bare = NetworkPacket::new(phone::PACKET_TYPE_NOTIFICATION);
        assert_eq!(popup_args(&bare, "App", "tick", None)[5..], ["--", "App", "tick"]);
    }
}

#[derive(Default)]
struct TelephonyPlugin {
    telephony: Telephony,
    blocked: Vec<String>,
}

/// `PhoneNumberUtils.compare`, reduced to its common case: the dialable digits match, or one
/// ends with the other's last 7 or more digits (a country or trunk prefix left out).
pub(crate) fn same_number(a: &str, b: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (a, b) = (digits(a), digits(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    short == long || (short.len() >= 7 && long.ends_with(short.as_str()))
}

impl Plugin for TelephonyPlugin {
    fn incoming(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_TELEPHONY_REQUEST_MUTE]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_TELEPHONY]
    }
    fn packet(&mut self, device: &str, _np: &NetworkPacket) -> Out {
        Out::event(format!("mute-requested {device}"))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "call" => {
                let (state, rest) = word(rest);
                let state = match state {
                    "ringing" => "RINGING",
                    "talking" => "OFFHOOK",
                    "idle" => "IDLE",
                    _ => {
                        return Some(
                            Err("usage: call ringing|talking|idle <number|-> [contact name]".into()),
                        );
                    }
                };
                let (number, name) = word(rest);
                let number = (!number.is_empty() && number != "-").then(|| number.to_string());
                let name = (!name.trim().is_empty()).then(|| name.trim().to_string());
                let blocked =
                    number.as_deref().is_some_and(|n| self.blocked.iter().any(|b| same_number(n, b)));
                let event = CallEvent {
                    state: Some(state.into()),
                    has_number: true,
                    number,
                    blocked,
                    contacts_allowed: name.is_some(),
                    contact_name: name,
                    thumbnail: None,
                };
                let sent = self.telephony.on_receive(&event);
                Some(Ok((Target::AllPaired, Out { broadcast: sent, ..Out::default() })))
            }
            "block-number" => {
                if rest.trim().is_empty() {
                    return Some(Err("usage: block-number <number>".into()));
                }
                self.blocked.push(rest.trim().to_string());
                Some(Ok((Target::AllPaired, Out::default())))
            }
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &["call ringing|talking|idle <number|-> [contact name]", "block-number <number>"]
    }
}

#[derive(Default)]
struct ConnectivityReport {
    /// One entry per subscription.
    states: Vec<(i32, SubscriptionState)>,
}

impl ConnectivityReport {
    fn report_packet(&self) -> NetworkPacket {
        phone::connectivity_packet(&self.states)
    }
}

impl Plugin for ConnectivityReport {
    fn incoming(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_CONNECTIVITY_REPORT]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_CONNECTIVITY_REPORT]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        vec![self.report_packet()]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        match phone::connectivity_from_packet(np) {
            Ok(subs) if !subs.is_empty() => {
                let list: Vec<String> = subs.iter().map(|(k, t, s)| format!("{k}={}/{s}", json(t))).collect();
                Out::event(format!("connectivity {device} {}", list.join(" ")).trim_end().to_string())
            }
            _ => Out::default(),
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "signal" {
            return None;
        }
        const USAGE: &str = "usage: signal <subscription> <network type|off> [strength 0-4] [carrier name]";
        let (sub, rest) = word(rest);
        let (kind, rest) = word(rest);
        let Ok(sub) = sub.parse::<i32>() else { return Some(Err(USAGE.into())) };
        if kind.is_empty() {
            return Some(Err(USAGE.into()));
        }
        let (strength, name) = word(rest);
        let state = SubscriptionState {
            signal_strength: strength.parse().unwrap_or(0).clamp(0, 4),
            network_type: if kind == "off" { "Unknown".into() } else { kind.to_string() },
            is_off: kind == "off",
            name: (!name.trim().is_empty()).then(|| name.trim().to_string()),
            slot: -1,
        };
        match self.states.iter_mut().find(|(k, _)| *k == sub) {
            Some(slot) => slot.1 = state,
            None => self.states.push((sub, state)),
        }
        Some(Ok((Target::AllPaired, Out { broadcast: vec![self.report_packet()], ..Out::default() })))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["signal <subscription> <network type|off> [strength 0-4] [carrier name]"]
    }
}
