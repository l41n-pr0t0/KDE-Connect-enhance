//! Wave 4: the phone-side plugins. Their rules come from the gated `phoneapi-rs` port; here
//! they are driven by commands, since a computer has no notification shade, modem or SIM.
//!
//! - `FindMyPhonePlugin` / `FindRemoteDevicePlugin`: ring requests both ways.
//! - `NotificationsPlugin`: notifications posted with `notify` go to every paired device, and
//!   the desktop can ask for all of them, dismiss them, reply and trigger actions.
//! - `ReceiveNotificationsPlugin`: off by default, as on Android (`receive-notifications on`).
//! - `TelephonyPlugin`: `call` reports phone-state changes; a mute request is printed.
//! - `ConnectivityReportPlugin`: `signal` sets a subscription's network type and strength.

use std::collections::{HashMap, HashSet};

use api_rs::port::NetworkPacket;
use phoneapi_rs::port::phone::{self, CallEvent, Notification, Request, SubscriptionState, Telephony};

use crate::more::{Out, Plugin, Target, json, word};

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![
        Box::new(FindMyPhone),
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

/// Rings this computer: the request is printed, with a terminal bell on stderr.
struct FindMyPhone;

impl Plugin for FindMyPhone {
    fn incoming(&self) -> &'static [&'static str] {
        &[phone::PACKET_TYPE_FINDMYPHONE_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[]
    }
    fn packet(&mut self, device: &str, _np: &NetworkPacket) -> Out {
        eprint!("\x07");
        Out::event(format!("find-my-phone {device}"))
    }
    fn command(&mut self, _: &str, _: &str) -> Option<Result<(Target, Out), String>> {
        None
    }
    fn usage(&self) -> &'static [&'static str] {
        &[]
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
            flags: 0,
            icon_hash: None,
            actions: p.actions.clone(),
            is_clearable: true,
            app_name: p.app.clone(),
            post_time: p.post_time,
            block_contents: false,
            reply_id: p.reply_id.clone(),
            ticker: phone::ticker_text(p.title.as_deref(), p.text.as_deref(), None),
            messages: None,
            is_group_conversation_style: false,
            conversation_title: None,
            extra_title: p.title.clone(),
            extra_text: p.text.clone(),
        };
        phone::notification_packet(&n, phone::UNKNOWN_SENDER).ok()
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

#[derive(Default)]
struct ReceiveNotifications {
    enabled: bool,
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
        match phone::shown(np) {
            Some(s) => Out::event(format!(
                "notification {device} {} app={} ticker={} silent={}",
                s.int_id,
                json(&s.app_name),
                json(&s.ticker),
                s.silent
            )),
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
    /// `ConnectivityListener.states`, in put order (iterated in `HashMap` order when sent).
    states: Vec<(i32, SubscriptionState)>,
}

impl ConnectivityReport {
    fn report_packet(&self) -> NetworkPacket {
        let keys: Vec<i32> = self.states.iter().map(|(k, _)| *k).collect();
        let ordered: Vec<(i32, SubscriptionState)> = phone::java_int_hashmap_order(&keys)
            .into_iter()
            .filter_map(|k| self.states.iter().find(|(p, _)| *p == k).cloned())
            .collect();
        phone::connectivity_packet(&ordered)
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
