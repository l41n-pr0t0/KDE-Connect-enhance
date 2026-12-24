//! SMS, contacts and calls, the desktop side (the desktop's `sms`, `contacts`, `telephony` and
//! `pausemusic` plugins): what a computer does with a paired phone's messages, address book and
//! calls. `messages.rs` and `phone.rs` are the other side, so two copies of this client can
//! stand for a phone and a computer.
//!
//! - SMS: conversations are asked for when the device loads (which also makes Android push new
//!   messages), and every message received is kept in `sms-cache/<device>/messages.json` in the
//!   config folder, so listing and reading work while the phone is away. Attachments are
//!   downloaded into `sms-cache/<device>/attachments/`.
//! - Contacts: synchronised as the desktop does (uIDs and timestamps, then the changed vCards)
//!   into `kpeoplevcard/kdeconnect-<device>/<uid>.vcf` in the config folder, the desktop's
//!   per-device layout. Names in `sms-send` resolve to numbers through them.
//! - Calls: an event line and a `notify-send` notification; playing MPRIS players are paused
//!   while the phone rings or talks and resumed when the call ends.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::Engine;
use klink_protocol::NetworkPacket;
use klink_protocol::packet::{Map, Value};
use klink_protocol::phone::{PACKET_TYPE_TELEPHONY, PACKET_TYPE_TELEPHONY_REQUEST_MUTE};

use crate::messages::{
    self, MESSAGE_TYPE_SENT, Message, PACKET_TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS,
    PACKET_TYPE_CONTACTS_REQUEST_VCARDS_BY_UIDS, PACKET_TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS,
    PACKET_TYPE_CONTACTS_RESPONSE_VCARDS, PACKET_TYPE_SMS_ATTACHMENT_FILE, PACKET_TYPE_SMS_MESSAGE,
    PACKET_TYPE_SMS_REQUEST, PACKET_TYPE_SMS_REQUEST_ATTACHMENT, PACKET_TYPE_SMS_REQUEST_CONVERSATION,
    PACKET_TYPE_SMS_REQUEST_CONVERSATIONS, Store,
};
#[cfg(not(windows))]
use crate::mprisbus as players;
#[cfg(windows)]
use crate::winmedia as players;
use crate::more::{Out, PairedDevice, Plugin, Target, json, word};

/// Messages asked for per `sms-thread` page.
const PAGE: i64 = 20;
/// `SMS_REQUEST_PACKET_VERSION` in the desktop's `smsplugin.h`.
const SMS_REQUEST_PACKET_VERSION: i64 = 2;

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::<SmsDesk>::default(), Box::<ContactsDesk>::default(), Box::<CallsDesk>::default()]
}

/// A device id as a folder name.
fn safe(device: &str) -> String {
    device.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect()
}

fn cache_dir(device: &str) -> Option<PathBuf> {
    messages::data_dir().map(|d| d.join("sms-cache").join(safe(device)))
}

fn contacts_dir(device: &str) -> Option<PathBuf> {
    messages::data_dir().map(|d| d.join("kpeoplevcard").join(format!("kdeconnect-{}", safe(device))))
}

/// A paired device by id or unique id prefix.
fn resolve<'a>(paired: &'a [PairedDevice], q: &str) -> Result<&'a PairedDevice, String> {
    if let Some(d) = paired.iter().find(|d| d.id == q) {
        return Ok(d);
    }
    let found: Vec<&PairedDevice> = paired.iter().filter(|d| !q.is_empty() && d.id.starts_with(q)).collect();
    match found.as_slice() {
        [d] => Ok(d),
        [] => Err(format!("no paired device {q}")),
        _ => Err(format!("ambiguous device {q}")),
    }
}

/// Sends to the device while it is reachable; otherwise only prints, from the local copies.
fn target(d: &PairedDevice, mut out: Out, offline_note: &str) -> (Target, Out) {
    if d.address.is_some() {
        (Target::Device(d.id.clone()), out)
    } else {
        out.send.clear();
        out.events.push(format!("{offline_note} {} offline", d.id));
        (Target::Local, out)
    }
}

// ---------------------------------------------------------------------------------------------
// SMS

/// One message as an event line.
pub fn message_line(kind: &str, device: &str, m: &Message) -> String {
    let who: Vec<String> = m.addresses.iter().map(|a| json(a)).collect();
    let mut line = format!(
        "{kind} {device} thread={} id={} date={} {} [{}] {}",
        m.thread_id,
        m.uid,
        m.date,
        if m.r#type == MESSAGE_TYPE_SENT { "sent" } else { "received" },
        who.join(","),
        json(&m.body)
    );
    if let Some(atts) = &m.attachments {
        let list: Vec<String> = atts
            .iter()
            .map(|a| format!("{}:{}:{}", a.part_id, a.mime_type, json(&a.unique_identifier)))
            .collect();
        line.push_str(&format!(" attachments=[{}]", list.join(",")));
    }
    line
}

/// The desktop's `SmsPlugin::sendSms`: a message to [addresses] (a new or group conversation),
/// with files sent inline as base64.
pub fn send_packet(
    addresses: &[String],
    body: &str,
    sub_id: Option<i64>,
    files: &[PathBuf],
) -> Result<NetworkPacket, String> {
    let mut np = NetworkPacket::new(PACKET_TYPE_SMS_REQUEST);
    np.set_json("version", Some(Value::from(SMS_REQUEST_PACKET_VERSION)));
    let list = addresses
        .iter()
        .map(|a| {
            let mut m = Map::new();
            m.insert("address".into(), Value::from(a.clone()));
            Value::Object(m)
        })
        .collect();
    np.set_json("addresses", Some(Value::Array(list)));
    if !body.is_empty() {
        np.set_string("messageBody", body);
    }
    if let Some(s) = sub_id {
        np.set_long("subID", s);
    }
    let mut attachments = Vec::new();
    for f in files {
        let bytes = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let mut m = Map::new();
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("attachment");
        m.insert("fileName".into(), Value::from(name));
        m.insert(
            "base64EncodedFile".into(),
            Value::from(base64::engine::general_purpose::STANDARD.encode(bytes)),
        );
        m.insert("mimeType".into(), Value::from(messages::mime_of(f)));
        attachments.push(Value::Object(m));
    }
    if !attachments.is_empty() {
        np.set_json("attachments", Some(Value::Array(attachments)));
    }
    Ok(np)
}

/// `<text> [| <file>[,<file>...]]`.
fn text_and_files(rest: &str) -> (String, Vec<PathBuf>) {
    let (text, files) = rest.split_once(" | ").unwrap_or((rest, ""));
    let files = files.split(',').map(str::trim).filter(|f| !f.is_empty()).map(PathBuf::from).collect();
    (text.trim().to_string(), files)
}

#[derive(Default)]
struct SmsDesk {
    paired: Vec<PairedDevice>,
    caches: std::collections::HashMap<String, Store>,
    /// The threads each device was asked for, until their replies come.
    pending: std::collections::HashMap<String, std::collections::HashSet<i64>>,
}

impl SmsDesk {
    fn cache(&mut self, device: &str) -> &mut Store {
        self.caches
            .entry(device.to_string())
            .or_insert_with(|| cache_dir(device).map(|d| Store::load(&d)).unwrap_or_default())
    }

    fn save(&mut self, device: &str, out: &mut Out) {
        let Some(dir) = cache_dir(device) else { return };
        if let Err(e) = self.cache(device).save(&dir) {
            out.events.push(format!("error cannot save the message cache: {e}"));
        }
    }

    fn messages(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let list: Vec<Message> =
            np.get_json_array("messages").unwrap_or(&[]).iter().filter_map(Message::from_json).collect();
        let reply_to = list.first().map(|m| m.thread_id).filter(|t| {
            list.iter().all(|m| m.thread_id == *t) && self.pending.get(device).is_some_and(|p| p.contains(t))
        });
        let store = self.cache(device);
        let before = store.newest_timestamp();
        let mut out = Out::default();
        let mut cached = 0;
        for m in &list {
            let new = store.upsert(m.clone());
            if reply_to.is_some() || !new {
                continue;
            }
            // Newer than anything seen: a message that just came or went; else history.
            if before != i64::MIN && m.date > before {
                out.events.push(message_line("sms-message", device, m));
            } else {
                cached += 1;
            }
        }
        if let Some(t) = reply_to {
            self.pending.entry(device.to_string()).or_default().remove(&t);
            let mut page = list;
            page.sort_by_key(|m| (m.date, m.uid));
            out.events.extend(page.iter().map(|m| message_line("sms-msg", device, m)));
            out.events.push(format!("sms-thread-loaded {device} {t} {}", page.len()));
        }
        if cached > 0 {
            out.events.push(format!("sms-cached {device} {cached}"));
        }
        self.save(device, &mut out);
        out
    }

    fn send(&mut self, rest: &str, reply: bool) -> Result<(Target, Out), String> {
        let usage = if reply {
            "usage: sms-reply <device> <thread> <text> [| <file>[,<file>...]]"
        } else {
            "usage: sms-send <device> <number|contact name>[,...] | <text> [| <file>[,<file>...]]"
        };
        let (dev, rest) = word(rest);
        let d = resolve(&self.paired, dev)?.clone();
        let (addresses, sub_id, text, files) = if reply {
            let (thread, rest) = word(rest);
            let thread: i64 = thread.parse().map_err(|_| usage.to_string())?;
            let store = self.cache(&d.id);
            let who = store
                .threads
                .iter()
                .find(|(id, _)| *id == thread)
                .map(|(_, w)| w.clone())
                .ok_or(format!("thread {thread} is not known yet: sms-conversations {dev}"))?;
            let sub = store
                .in_range(Some(thread), i64::MAX, Some(1), true)
                .first()
                .map(|m| i64::from(m.sub_id))
                .filter(|s| *s > 0);
            let (text, files) = text_and_files(rest);
            (who, sub, text, files)
        } else {
            let (to, rest) = rest.split_once(" | ").ok_or(usage.to_string())?;
            let people = contacts_dir(&d.id).map(|dir| people(&dir)).unwrap_or_default();
            let to = to
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(|t| resolve_recipient(&people, t))
                .collect::<Result<Vec<String>, String>>()?;
            let (text, files) = text_and_files(rest);
            (to, None, text, files)
        };
        if addresses.is_empty() || (text.is_empty() && files.is_empty()) {
            return Err(usage.into());
        }
        let np = send_packet(&addresses, &text, sub_id, &files)?;
        Ok((Target::Device(d.id), Out::send(np)))
    }
}

impl Plugin for SmsDesk {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SMS_MESSAGE, PACKET_TYPE_SMS_ATTACHMENT_FILE]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[
            PACKET_TYPE_SMS_REQUEST,
            PACKET_TYPE_SMS_REQUEST_CONVERSATIONS,
            PACKET_TYPE_SMS_REQUEST_CONVERSATION,
            PACKET_TYPE_SMS_REQUEST_ATTACHMENT,
        ]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        vec![NetworkPacket::new(PACKET_TYPE_SMS_REQUEST_CONVERSATIONS)]
    }
    fn unloaded(&mut self, device: &str) {
        self.pending.remove(device);
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        self.paired = paired.to_vec();
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.r#type == PACKET_TYPE_SMS_MESSAGE { self.messages(device, np) } else { Out::default() }
    }
    fn payload_to(&mut self, device: &str, np: &NetworkPacket) -> Option<(PathBuf, String)> {
        if np.r#type != PACKET_TYPE_SMS_ATTACHMENT_FILE {
            return None;
        }
        let name = np.get_string("filename", "");
        // Only the last part of the phone's name, as the desktop refuses to leave its folder.
        let file = Path::new(&name).file_name().filter(|f| *f != "..")?.to_owned();
        let dir = cache_dir(device)?.join("attachments");
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(file);
        for a in self.cache(device).messages.iter_mut().flat_map(|m| m.attachments.iter_mut().flatten()) {
            if a.unique_identifier == name {
                a.path.clone_from(&path);
            }
        }
        let mut out = Out::default();
        self.save(device, &mut out);
        let line = format!("sms-attachment-saved {device} {}", json(&path.display().to_string()));
        Some((path, line))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        Some(match w {
            "sms-conversations" => (|| {
                let d = resolve(&self.paired, rest.trim())?.clone();
                let mut out = Out::send(NetworkPacket::new(PACKET_TYPE_SMS_REQUEST_CONVERSATIONS));
                let list = self.cache(&d.id).conversations();
                out.events.extend(list.iter().map(|m| message_line("sms-conversation", &d.id, m)));
                Ok(target(&d, out, "sms-cached-only"))
            })(),
            "sms-thread" => (|| {
                const USAGE: &str = "usage: sms-thread <device> <thread> [older]";
                let (dev, rest) = word(rest);
                let (thread, rest) = word(rest);
                let thread: i64 = thread.parse().map_err(|_| USAGE.to_string())?;
                let d = resolve(&self.paired, dev)?.clone();
                let cached = self.cache(&d.id).in_range(Some(thread), i64::MAX, None, true);
                if d.address.is_none() {
                    let mut out = Out::default();
                    out.events.extend(cached.iter().rev().map(|m| message_line("sms-msg", &d.id, m)));
                    out.events.push(format!("sms-thread-loaded {} {thread} {} cached", d.id, cached.len()));
                    return Ok(target(&d, out, "sms-cached-only"));
                }
                // The newest page (-1, `getMessagesInThread`), or the one before the oldest kept.
                let start = if rest.trim() == "older" { cached.last().map_or(-1, |m| m.date) } else { -1 };
                let mut np = NetworkPacket::new(PACKET_TYPE_SMS_REQUEST_CONVERSATION);
                np.set_long("threadID", thread);
                np.set_long("rangeStartTimestamp", start);
                np.set_long("numberToRequest", PAGE);
                self.pending.entry(d.id.clone()).or_default().insert(thread);
                Ok((Target::Device(d.id), Out::send(np)))
            })(),
            "sms-send" => self.send(rest, false),
            "sms-reply" => self.send(rest, true),
            "sms-attachment" => (|| {
                const USAGE: &str = "usage: sms-attachment <device> <part id>";
                let (dev, part) = word(rest);
                let part: i64 = part.trim().parse().map_err(|_| USAGE.to_string())?;
                let d = resolve(&self.paired, dev)?.clone();
                let a = self
                    .cache(&d.id)
                    .messages
                    .iter()
                    .flat_map(|m| m.attachments.iter().flatten())
                    .find(|a| a.part_id == part)
                    .cloned()
                    .ok_or(format!("no attachment {part} in the cached messages"))?;
                let mut np = NetworkPacket::new(PACKET_TYPE_SMS_REQUEST_ATTACHMENT);
                np.set_long("part_id", part);
                np.set_string("unique_identifier", &a.unique_identifier);
                Ok((Target::Device(d.id), Out::send(np)))
            })(),
            _ => return None,
        })
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "sms-conversations <device>",
            "sms-thread <device> <thread> [older]",
            "sms-send <device> <number|contact name>[,...] | <text> [| <file>[,<file>...]]",
            "sms-reply <device> <thread> <text> [| <file>[,<file>...]]",
            "sms-attachment <device> <part id>",
        ]
    }
}

// ---------------------------------------------------------------------------------------------
// Contacts

/// Quoted-printable, as Android writes non-ASCII names in vCard 2.1.
fn quoted_printable(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'=' && i + 2 < b.len())
            .then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()))
            .flatten();
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A vCard's display name and phone numbers.
pub fn name_and_numbers(card: &str) -> (String, Vec<String>) {
    let mut text = card.replace("\r\n ", "").replace("\n ", "");
    if text.to_ascii_uppercase().contains("QUOTED-PRINTABLE") {
        text = text.replace("=\r\n", "").replace("=\n", "");
    }
    let (mut name, mut fallback, mut numbers) = (String::new(), String::new(), Vec::new());
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let params = key.to_ascii_uppercase();
        let value =
            if params.contains("QUOTED-PRINTABLE") { quoted_printable(value) } else { value.to_string() };
        let value = value.replace("\\,", ",").replace("\\;", ";");
        match params.split(';').next().unwrap_or("") {
            "FN" => name = value.trim().to_string(),
            "N" => {
                let parts: Vec<&str> = value.split(';').collect();
                let given = parts.get(1).copied().unwrap_or("");
                fallback = format!("{given} {}", parts[0]).trim().to_string();
            }
            "TEL" if !value.trim().is_empty() => numbers.push(value.trim().to_string()),
            _ => {}
        }
    }
    (if name.is_empty() { fallback } else { name }, numbers)
}

/// Every (name, number) in a device's synchronised contacts.
fn people(dir: &Path) -> Vec<(String, String)> {
    messages::load_contacts(dir)
        .iter()
        .flat_map(|c| {
            let (name, numbers) = name_and_numbers(&c.body);
            numbers.into_iter().map(move |n| (name.clone(), n))
        })
        .collect()
}

fn looks_like_number(s: &str) -> bool {
    s.chars().all(|c| c.is_ascii_digit() || "+-(). ".contains(c))
        && s.chars().filter(char::is_ascii_digit).count() >= 3
}

/// A number, or the one number of the contact whose name matches (exactly, else in part).
pub fn resolve_recipient(people: &[(String, String)], q: &str) -> Result<String, String> {
    let q = q.trim();
    if looks_like_number(q) {
        return Ok(q.to_string());
    }
    let lower = q.to_lowercase();
    let mut found: Vec<&(String, String)> =
        people.iter().filter(|(n, _)| n.to_lowercase() == lower).collect();
    if found.is_empty() {
        found = people.iter().filter(|(n, _)| n.to_lowercase().contains(&lower)).collect();
    }
    let mut unique: Vec<&(String, String)> = Vec::new();
    for p in found {
        if !unique.iter().any(|u| crate::phone::same_number(&u.1, &p.1)) {
            unique.push(p);
        }
    }
    match unique.as_slice() {
        [] => Err(format!("no contact matches {}", json(q))),
        [(_, number)] => Ok(number.clone()),
        many => {
            let list: Vec<String> = many.iter().map(|(n, num)| format!("{n} <{num}>")).collect();
            Err(format!("{} matches several numbers: {}", json(q), list.join(", ")))
        }
    }
}

/// A uID that stays a file name in the contacts folder (the desktop's traversal check).
fn valid_uid(u: &str) -> bool {
    !u.is_empty() && u != "." && u != ".." && !u.contains(['/', '\\', '\0'])
}

/// The `REV:` timestamp Android's `VCardBuilder` adds to a stored card.
fn stored_rev(path: &Path) -> Option<i64> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().find_map(|l| l.trim().strip_prefix("REV:")?.trim().parse().ok())
}

/// `handleResponseUIDsTimestamps`: the uIDs to fetch, after removing cards the phone no longer has.
fn sync_uids(dir: &Path, np: &NetworkPacket) -> (Vec<String>, usize) {
    let uids: Vec<String> =
        np.get_string_list("uids").unwrap_or_default().into_iter().filter(|u| valid_uid(u)).collect();
    let mut removed = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        if p.extension().is_some_and(|x| x == "vcf")
            && !uids.contains(&stem)
            && std::fs::remove_file(&p).is_ok()
        {
            removed += 1;
        }
    }
    let want = uids
        .into_iter()
        .filter(|u| stored_rev(&dir.join(format!("{u}.vcf"))) != Some(np.get_long(u, i64::MIN)))
        .collect();
    (want, removed)
}

#[derive(Default)]
struct ContactsDesk {
    paired: Vec<PairedDevice>,
}

impl Plugin for ContactsDesk {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS, PACKET_TYPE_CONTACTS_RESPONSE_VCARDS]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS, PACKET_TYPE_CONTACTS_REQUEST_VCARDS_BY_UIDS]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        vec![NetworkPacket::new(PACKET_TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS)]
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        self.paired = paired.to_vec();
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let Some(dir) = contacts_dir(device) else { return Out::default() };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return Out::event(format!("error {}: {e}", dir.display()));
        }
        if np.r#type == PACKET_TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS {
            if !np.has("uids") {
                return Out::default();
            }
            let (want, removed) = sync_uids(&dir, np);
            let mut out =
                Out::event(format!("contacts-sync {device} fetch={} removed={removed}", want.len()));
            if !want.is_empty() {
                let mut req = NetworkPacket::new(PACKET_TYPE_CONTACTS_REQUEST_VCARDS_BY_UIDS);
                req.set_string_list("uids", &want);
                out.send.push(req);
            }
            return out;
        }
        let mut n = 0;
        for uid in np.get_string_list("uids").unwrap_or_default().iter().filter(|u| valid_uid(u)) {
            if std::fs::write(dir.join(format!("{uid}.vcf")), np.get_string(uid, "")).is_ok() {
                n += 1;
            }
        }
        Out::event(format!("contacts-received {device} {n}"))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "contacts" {
            return None;
        }
        let (dev, search) = word(rest);
        Some(resolve(&self.paired, dev).map(|d| {
            let (search, digits) = (
                search.trim().to_lowercase(),
                search.chars().filter(char::is_ascii_digit).collect::<String>(),
            );
            let mut out = Out::send(NetworkPacket::new(PACKET_TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS));
            for (name, number) in contacts_dir(&d.id).map(|dir| people(&dir)).unwrap_or_default() {
                let num: String = number.chars().filter(char::is_ascii_digit).collect();
                if name.to_lowercase().contains(&search) || (digits.len() >= 3 && num.contains(&digits)) {
                    out.events.push(format!("contact {} {} {}", d.id, json(&name), json(&number)));
                }
            }
            target(d, out, "contacts-cached-only")
        }))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["contacts <device> [name or number]"]
    }
}

// ---------------------------------------------------------------------------------------------
// Calls

/// What a `kdeconnect.telephony` packet says: event, caller's name, number, cancelled.
pub fn call_of(np: &NetworkPacket) -> (String, String, String, bool) {
    let number = np.get_string_or_null("phoneNumber").unwrap_or_default();
    let name = np
        .get_string_or_null("contactName")
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| if number.is_empty() { "unknown number".into() } else { number.clone() });
    // Android sends "true" as a string; the desktop reads it with `QVariant::toBool`.
    let cancel = np.get_string_or_null("isCancel").is_some_and(|v| v == "true");
    (np.get_string("event", ""), name, number, cancel)
}

#[cfg(windows)]
pub fn notify(title: &str, text: &str, _icon: &str) {
    crate::wintoast::show("", title, text, "call");
}

/// `notify-send`, when it is installed.
#[cfg(not(windows))]
pub fn notify(title: &str, text: &str, icon: &str) {
    if let Ok(mut child) = std::process::Command::new("notify-send")
        .args(["--app-name=Knit", "-i", icon, title, text])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        std::thread::spawn(move || child.wait());
    }
}

#[derive(Default)]
struct CallsDesk {
    paired: Vec<PairedDevice>,
    /// The players paused for the current call (`pausedSources`).
    paused: Arc<Mutex<Vec<String>>>,
}

impl CallsDesk {
    /// `PauseMusicPlugin::receivePacket` with its defaults: pause as soon as it rings.
    fn pause_music(&self, pause: bool) {
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let paused = self.paused.clone();
        tokio::spawn(async move {
            let known = paused.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if pause {
                if let Ok(names) = players::pause_playing(&known).await {
                    for n in &names {
                        crate::core::emit(format!("call-paused {}", json(n)));
                    }
                    paused.lock().unwrap_or_else(|e| e.into_inner()).extend(names);
                }
            } else if !known.is_empty() {
                paused.lock().unwrap_or_else(|e| e.into_inner()).clear();
                if players::resume(&known).await.is_ok() {
                    for n in &known {
                        crate::core::emit(format!("call-resumed {}", json(n)));
                    }
                }
            }
        });
    }
}

impl Plugin for CallsDesk {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_TELEPHONY]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_TELEPHONY_REQUEST_MUTE]
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        self.paired = paired.to_vec();
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let (event, name, number, cancel) = call_of(np);
        let line = format!(
            "telephony {device} {event} name={} number={}{}",
            json(&name),
            json(&number),
            if cancel { " cancel" } else { "" }
        );
        if matches!(event.as_str(), "ringing" | "talking") {
            self.pause_music(!cancel);
        }
        let text = match event.as_str() {
            "ringing" => format!("Incoming call from {name}"),
            "missedCall" => format!("Missed call from {name}"),
            _ => String::new(),
        };
        if !cancel && !text.is_empty() {
            let title = self.paired.iter().find(|d| d.id == device).map_or(device, |d| d.name.as_str());
            // The caller's photo, when the phone sent one, else the desktop's icon.
            let photo = np
                .get_string_or_null("phoneThumbnail")
                .and_then(|t| base64::engine::general_purpose::STANDARD.decode(t.trim()).ok())
                .zip(cache_dir(device))
                .and_then(|(bytes, dir)| {
                    let p = dir.join("caller.jpg");
                    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&p, bytes)).ok().map(|()| p)
                });
            let icon = photo.map_or("call-start".to_string(), |p| p.display().to_string());
            notify(title, &text, &icon);
        }
        Out::event(line)
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "mute" {
            return None;
        }
        if rest.trim().is_empty() {
            return Some(Err("usage: mute <device>".into()));
        }
        // `TelephonyPlugin::sendMutePacket`.
        let mut np = NetworkPacket::new(PACKET_TYPE_TELEPHONY_REQUEST_MUTE);
        np.set_string("action", "mute");
        Some(Ok((Target::Device(rest.trim().to_string()), Out::send(np))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["mute <device>"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_from_a_phone_keep_emoji_and_attachments() {
        // Escaped surrogate pair, raw emoji, quoted numbers and a boolean `read`, as phones vary.
        let np = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.sms.messages","body":{"version":2,"messages":[{"addresses":[{"address":"+1555"}],"body":"hi \ud83d\ude00 ✓ 👍🏽","date":"1700000000000","type":2,"read":true,"thread_id":4,"_id":"9","sub_id":1,"event":1,"attachments":[{"part_id":7,"mime_type":"image/png","unique_identifier":"a.png","encoded_thumbnail":"xx"}]}]}}"#,
        )
        .unwrap();
        let m = Message::from_json(&np.get_json_array("messages").unwrap()[0]).unwrap();
        assert_eq!(m.body, "hi 😀 ✓ 👍🏽");
        assert_eq!((m.date, m.r#type, m.read, m.thread_id, m.uid), (1700000000000, 2, 1, 4, 9));
        let a = &m.attachments.as_ref().unwrap()[0];
        assert_eq!(
            (a.part_id, a.mime_type.as_str(), a.unique_identifier.as_str()),
            (7, "image/png", "a.png")
        );
        assert_eq!(
            message_line("sms-msg", "dev", &m),
            r#"sms-msg dev thread=4 id=9 date=1700000000000 sent ["+1555"] "hi 😀 ✓ 👍🏽" attachments=[7:image/png:"a.png"]"#
        );
        // Round trip through the phone side's encoder.
        assert_eq!(Message::from_json(&m.to_json()).unwrap().body, m.body);
    }

    #[test]
    fn cache_upserts_and_keeps_downloads() {
        let np = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.sms.messages","body":{"messages":[{"addresses":[{"address":"1"}],"body":"x","date":5,"type":1,"read":0,"thread_id":2,"_id":3,"attachments":[{"part_id":1,"mime_type":"t","unique_identifier":"f"}]}]}}"#,
        )
        .unwrap();
        let m = Message::from_json(&np.get_json_array("messages").unwrap()[0]).unwrap();
        let mut s = Store::default();
        assert!(s.upsert(m.clone()));
        s.messages[0].attachments.as_mut().unwrap()[0].path = "/tmp/f".into();
        assert!(!s.upsert(m));
        assert_eq!(s.messages.len(), 1);
        assert_eq!(s.messages[0].attachments.as_ref().unwrap()[0].path, PathBuf::from("/tmp/f"));
        assert_eq!(s.conversations().len(), 1);
    }

    #[test]
    fn send_packet_shape() {
        let dir = std::env::temp_dir().join(format!("deskphone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("p.png");
        std::fs::write(&f, b"hi").unwrap();
        let np = send_packet(&["1".into(), "2".into()], "yo 😀", Some(3), std::slice::from_ref(&f)).unwrap();
        let req = messages::send_request(&np);
        assert_eq!(req.addresses, vec!["1", "2"]);
        assert_eq!((req.body.as_str(), req.sub_id), ("yo 😀", 3));
        assert_eq!(req.attachments, vec![("p.png".into(), "image/png".into(), b"hi".to_vec())]);
        let bare = send_packet(&["1".into()], "", None, &[]).unwrap();
        assert!(!bare.has("messageBody") && !bare.has("subID") && !bare.has("attachments"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn vcards_names_and_recipients() {
        let card = "BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:;Ren=C3=A9e;;;\r\nFN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Ren=C3=A9e =\r\nO\r\nTEL;CELL:+1 555 123 4567\r\nTEL;HOME:555-000-1111\r\n";
        assert_eq!(
            name_and_numbers(card),
            ("Renée O".into(), vec!["+1 555 123 4567".into(), "555-000-1111".into()])
        );
        assert_eq!(name_and_numbers("N:Doe;Jane;;;\nTEL:1").0, "Jane Doe");
        let people = vec![
            ("Ann Example".to_string(), "+15551234567".to_string()),
            ("Ann Example".to_string(), "5551234567".to_string()),
            ("Annabel".to_string(), "+15550000001".to_string()),
            ("Bob".to_string(), "+15550000002".to_string()),
            ("Bob".to_string(), "+15550000003".to_string()),
        ];
        assert_eq!(resolve_recipient(&people, "ann example").unwrap(), "+15551234567");
        assert_eq!(resolve_recipient(&people, "+1 (555) 999-0000").unwrap(), "+1 (555) 999-0000");
        assert_eq!(resolve_recipient(&people, "bel").unwrap(), "+15550000001");
        let e = resolve_recipient(&people, "Ann").unwrap_err();
        assert!(e.contains("Ann Example <+15551234567>") && e.contains("Annabel <+15550000001>"), "{e}");
        assert!(resolve_recipient(&people, "Bob").unwrap_err().contains("several"));
        assert!(resolve_recipient(&people, "Zed").unwrap_err().contains("no contact"));
    }

    #[test]
    fn contact_sync_fetches_changed_and_removes_gone() {
        let dir = std::env::temp_dir().join(format!("deskphone-c-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("same.vcf"), "BEGIN:VCARD\nFN:A\nREV:10\nEND:VCARD").unwrap();
        std::fs::write(dir.join("old.vcf"), "BEGIN:VCARD\nFN:B\nREV:10\nEND:VCARD").unwrap();
        std::fs::write(dir.join("gone.vcf"), "x").unwrap();
        let np = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.contacts.response_uids_timestamps","body":{"same":10,"old":11,"new":1,"../x":1,"uids":["same","old","new","../x"]}}"#,
        )
        .unwrap();
        assert_eq!(sync_uids(&dir, &np), (vec!["old".to_string(), "new".to_string()], 1));
        assert!(!dir.join("gone.vcf").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn telephony_events() {
        let np = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.telephony","body":{"contactName":"Ann","phoneNumber":"+1555","event":"ringing","isCancel":"true"}}"#,
        )
        .unwrap();
        assert_eq!(call_of(&np), ("ringing".into(), "Ann".into(), "+1555".into(), true));
        let np = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.telephony","body":{"event":"missedCall"}}"#,
        )
        .unwrap();
        assert_eq!(call_of(&np), ("missedCall".into(), "unknown number".into(), String::new(), false));
    }

    #[test]
    fn device_prefixes() {
        let d = |id: &str| PairedDevice { id: id.into(), name: id.into(), address: None };
        let paired = vec![d("abc1"), d("abc2"), d("xyz")];
        assert_eq!(resolve(&paired, "x").unwrap().id, "xyz");
        assert_eq!(resolve(&paired, "abc1").unwrap().id, "abc1");
        assert!(resolve(&paired, "abc").unwrap_err().contains("ambiguous"));
        assert!(resolve(&paired, "").is_err());
    }

    #[test]
    fn several_threads_requested_at_once_all_load() {
        let reply = |t: i64| {
            NetworkPacket::unserialize(&format!(
                r#"{{"id":1,"type":"kdeconnect.sms.messages","body":{{"messages":[{{"addresses":[{{"address":"1"}}],"body":"x","date":{t},"type":1,"read":0,"thread_id":{t},"_id":{t}}}]}}}}"#
            ))
            .unwrap()
        };
        let mut sms = SmsDesk::default();
        sms.pending.entry("dev".into()).or_default().extend([3, 5]);
        for t in [5, 3] {
            let events = sms.messages("dev", &reply(t)).events;
            assert!(events.iter().any(|e| e == &format!("sms-thread-loaded dev {t} 1")), "{events:?}");
        }
        assert!(sms.pending["dev"].is_empty());
    }
}
