//! SMS and contacts, the phone side (Android's `SMSPlugin` and `ContactsPlugin`).
//!
//! A computer has no SMS database or address book, so this client keeps both itself:
//!
//! - Messages live in `messages.json` in the config folder. Incoming ones are added with
//!   `sms-receive`; the ones the desktop asks to send are stored as sent, as Android's provider
//!   does once a message goes out. Every change is reported to the devices that asked for
//!   messages, as `SMSPlugin`'s content observer does. Attachments are files kept next to it.
//!   On a phone (`sms-forward`) Android's provider holds the messages instead: requests become
//!   `sms-want-*` event lines for the app, which answers with `sms-push` and `sms-push-file`.
//! - Contacts are the vCard files in the folder given with `--contacts` (or `contacts-dir`).
//!   Without one the plugin stays quiet, as Android's does until the user agrees to share.
//!
//! The packets, their field order and the selection rules (`getConversations`,
//! `getMessagesInRange`, `VCardBuilder`) follow the Android sources.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use api_rs::port::NetworkPacket;
use api_rs::port::kjson::{Map, Value};
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::more::{Out, Plugin, Target, json, word};

pub const PACKET_TYPE_SMS_MESSAGE: &str = "kdeconnect.sms.messages";
pub const PACKET_TYPE_SMS_REQUEST: &str = "kdeconnect.sms.request";
pub const PACKET_TYPE_SMS_REQUEST_CONVERSATIONS: &str = "kdeconnect.sms.request_conversations";
pub const PACKET_TYPE_SMS_REQUEST_CONVERSATION: &str = "kdeconnect.sms.request_conversation";
pub const PACKET_TYPE_SMS_REQUEST_ATTACHMENT: &str = "kdeconnect.sms.request_attachment";
pub const PACKET_TYPE_SMS_ATTACHMENT_FILE: &str = "kdeconnect.sms.attachment_file";
const SMS_MESSAGE_PACKET_VERSION: i64 = 2;

pub const PACKET_TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS: &str =
    "kdeconnect.contacts.request_all_uids_timestamps";
pub const PACKET_TYPE_CONTACTS_REQUEST_VCARDS_BY_UIDS: &str = "kdeconnect.contacts.request_vcards_by_uid";
pub const PACKET_TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS: &str =
    "kdeconnect.contacts.response_uids_timestamps";
pub const PACKET_TYPE_CONTACTS_RESPONSE_VCARDS: &str = "kdeconnect.contacts.response_vcards";
const PACKET_UIDS_KEY: &str = "uids";

/// `Telephony.TextBasedSmsColumns.MESSAGE_TYPE_INBOX` / `_SENT`.
pub const MESSAGE_TYPE_INBOX: i32 = 1;
pub const MESSAGE_TYPE_SENT: i32 = 2;
/// `SMSHelper.Message.EVENT_*`.
pub const EVENT_TEXT_MESSAGE: i32 = 0x1;
pub const EVENT_MULTI_TARGET: i32 = 0x2;
/// The subscription a message uses when the request names none (Android's default SIM).
const DEFAULT_SUBSCRIPTION: i32 = 1;

struct Paths {
    data: Option<PathBuf>,
    contacts: Option<PathBuf>,
}

static PATHS: Mutex<Paths> = Mutex::new(Paths { data: None, contacts: None });

/// Where `messages.json` and attachments are kept (the client's config folder).
pub fn set_data_dir(dir: &Path) {
    PATHS.lock().unwrap_or_else(|e| e.into_inner()).data = Some(dir.to_path_buf());
}

/// The folder of vCard files shared as this device's contacts.
pub fn set_contacts_dir(dir: &Path) {
    PATHS.lock().unwrap_or_else(|e| e.into_inner()).contacts = Some(dir.to_path_buf());
}

pub(crate) fn data_dir() -> Option<PathBuf> {
    PATHS.lock().unwrap_or_else(|e| e.into_inner()).data.clone()
}

fn contacts_dir() -> Option<PathBuf> {
    PATHS.lock().unwrap_or_else(|e| e.into_inner()).contacts.clone()
}

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(Sms::default()), Box::new(Contacts)]
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

// ---------------------------------------------------------------------------------------------
// SMS

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub part_id: i64,
    pub mime_type: String,
    pub unique_identifier: String,
    pub path: PathBuf,
}

/// `SMSHelper.Message`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub addresses: Vec<String>,
    pub body: String,
    pub date: i64,
    pub r#type: i32,
    pub read: i32,
    pub thread_id: i64,
    pub uid: i64,
    pub sub_id: i32,
    pub event: i32,
    pub attachments: Option<Vec<Attachment>>,
}

impl Message {
    /// `Message.toJsonObject`, in its field order.
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        let addresses = self
            .addresses
            .iter()
            .map(|a| {
                let mut m = Map::new();
                m.insert("address".into(), Value::string(a.clone()));
                Value::Object(m)
            })
            .collect();
        o.insert("addresses".into(), Value::Array(addresses));
        o.insert("body".into(), Value::string(self.body.clone()));
        o.insert("date".into(), Value::int(self.date));
        o.insert("type".into(), Value::int(self.r#type.into()));
        o.insert("read".into(), Value::int(self.read.into()));
        o.insert("thread_id".into(), Value::int(self.thread_id));
        o.insert("_id".into(), Value::int(self.uid));
        o.insert("sub_id".into(), Value::int(self.sub_id.into()));
        o.insert("event".into(), Value::int(self.event.into()));
        if let Some(atts) = &self.attachments {
            let list = atts
                .iter()
                .map(|a| {
                    // `Attachment.toJson`; no `encoded_thumbnail`: no thumbnailer here.
                    let mut m = Map::new();
                    m.insert("part_id".into(), Value::int(a.part_id));
                    m.insert("mime_type".into(), Value::string(a.mime_type.clone()));
                    m.insert("unique_identifier".into(), Value::string(a.unique_identifier.clone()));
                    Value::Object(m)
                })
                .collect();
            o.insert("attachments".into(), Value::Array(list));
        }
        Value::Object(o)
    }

    /// The other way, for a desktop reading a phone's `kdeconnect.sms.messages`. Numbers may come
    /// quoted and `read` as a boolean; a message without `thread_id` or `_id` is dropped.
    pub fn from_json(v: &Value) -> Option<Message> {
        fn lit<'a>(o: &'a Map, k: &str) -> Option<&'a str> {
            match o.get(k) {
                Some(Value::Literal { content, .. }) => Some(content),
                _ => None,
            }
        }
        let num = |o: &Map, k: &str| match lit(o, k)? {
            "true" => Some(1),
            "false" => Some(0),
            n => n.parse::<i64>().ok(),
        };
        let small = |o: &Map, k: &str| num(o, k).and_then(|n| i32::try_from(n).ok());
        let Value::Object(o) = v else { return None };
        let objects = |k: &str| match o.get(k) {
            Some(Value::Array(a)) => {
                a.iter().filter_map(|v| if let Value::Object(m) = v { Some(m) } else { None }).collect()
            }
            _ => Vec::new(),
        };
        let attachments: Vec<Attachment> = objects("attachments")
            .into_iter()
            .map(|a| Attachment {
                part_id: num(a, "part_id").unwrap_or(0),
                mime_type: lit(a, "mime_type").unwrap_or_default().to_string(),
                unique_identifier: lit(a, "unique_identifier").unwrap_or_default().to_string(),
                path: PathBuf::new(),
            })
            .collect();
        Some(Message {
            addresses: objects("addresses")
                .into_iter()
                .filter_map(|a| lit(a, "address"))
                .map(String::from)
                .collect(),
            body: lit(o, "body").unwrap_or_default().to_string(),
            date: num(o, "date").unwrap_or(0),
            r#type: small(o, "type").unwrap_or(MESSAGE_TYPE_INBOX),
            read: small(o, "read").unwrap_or(0),
            thread_id: num(o, "thread_id")?,
            uid: num(o, "_id")?,
            sub_id: small(o, "sub_id").unwrap_or(-1),
            event: small(o, "event").unwrap_or(EVENT_TEXT_MESSAGE),
            attachments: (!attachments.is_empty()).then_some(attachments),
        })
    }
}

/// `constructBulkMessagePacket`.
pub fn bulk_message_packet<'a>(messages: impl IntoIterator<Item = &'a Message>) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SMS_MESSAGE);
    np.set_json("messages", Some(Value::Array(messages.into_iter().map(Message::to_json).collect())));
    np.set_json("version", Some(Value::int(SMS_MESSAGE_PACKET_VERSION)));
    np
}

/// This computer's message database.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Store {
    pub messages: Vec<Message>,
    /// Each thread's participants (`Threads.getOrCreateThreadId`).
    pub threads: Vec<(i64, Vec<String>)>,
    next_part: i64,
}

fn same_number(a: &str, b: &str) -> bool {
    crate::phone::same_number(a, b) || a == b
}

impl Store {
    fn path(dir: &Path) -> PathBuf {
        dir.join("messages.json")
    }

    pub fn load(dir: &Path) -> Store {
        std::fs::read(Self::path(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("messages.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, Self::path(dir))
    }

    /// `Threads.getOrCreateThreadId`: the thread whose participants are the same set.
    pub fn thread_for(&mut self, addresses: &[String]) -> i64 {
        let matches = |t: &[String]| {
            t.len() == addresses.len()
                && t.iter().all(|a| addresses.iter().any(|b| same_number(a, b)))
                && addresses.iter().all(|a| t.iter().any(|b| same_number(a, b)))
        };
        if let Some((id, _)) = self.threads.iter().find(|(_, t)| matches(t)) {
            return *id;
        }
        let id = self.threads.iter().map(|(id, _)| *id).max().unwrap_or(0) + 1;
        self.threads.push((id, addresses.to_vec()));
        id
    }

    /// Keeps a message as the phone numbered it (a desktop's cache); `true` when it is new.
    pub fn upsert(&mut self, m: Message) -> bool {
        match self.threads.iter_mut().find(|(id, _)| *id == m.thread_id) {
            Some((_, who)) if who.is_empty() => who.clone_from(&m.addresses),
            Some(_) => {}
            None => self.threads.push((m.thread_id, m.addresses.clone())),
        }
        match self.messages.iter_mut().find(|o| o.uid == m.uid && o.thread_id == m.thread_id) {
            Some(old) => {
                // A downloaded attachment keeps its local path.
                let paths: Vec<(i64, PathBuf)> =
                    old.attachments.iter().flatten().map(|a| (a.part_id, a.path.clone())).collect();
                *old = m;
                for a in old.attachments.iter_mut().flatten() {
                    if let Some((_, p)) = paths.iter().find(|(id, _)| *id == a.part_id) {
                        a.path.clone_from(p);
                    }
                }
                false
            }
            None => {
                self.messages.push(m);
                true
            }
        }
    }

    pub fn next_part_id(&mut self) -> i64 {
        self.next_part += 1;
        self.next_part
    }

    /// Adds a message with the next `_id`, its date no earlier than the newest one's.
    pub fn add(&mut self, mut m: Message) -> &Message {
        m.uid = self.messages.iter().map(|m| m.uid).max().unwrap_or(0) + 1;
        self.messages.push(m);
        self.messages.last().expect("just pushed")
    }

    /// `getMessagesInRange`: newest first; whole groups of equal dates until `number` is reached.
    pub fn in_range(
        &self,
        thread: Option<i64>,
        start: i64,
        number: Option<i64>,
        older: bool,
    ) -> Vec<Message> {
        let mut found: Vec<&Message> = self
            .messages
            .iter()
            .filter(|m| if older { m.date <= start } else { m.date >= start })
            .filter(|m| thread.is_none_or(|t| m.thread_id == t))
            .collect();
        // `DATE DESC`; equal dates in the provider's order, newest row first.
        found.sort_by(|a, b| b.date.cmp(&a.date).then(b.uid.cmp(&a.uid)));
        let mut out: Vec<Message> = Vec::new();
        let mut i = 0;
        while i < found.len() {
            let date = found[i].date;
            while i < found.len() && found[i].date == date {
                out.push(found[i].clone());
                i += 1;
            }
            if number.is_some_and(|n| out.len() as i64 >= n) {
                break;
            }
        }
        out
    }

    /// `getNewestMessageTimestamp`.
    pub fn newest_timestamp(&self) -> i64 {
        self.in_range(None, i64::MAX, Some(1), true).iter().map(|m| m.date).max().unwrap_or(i64::MIN)
    }

    /// `getConversations`: the newest message of each thread, most recent thread first.
    pub fn conversations(&self) -> Vec<Message> {
        let mut threads: Vec<(i64, i64)> = self
            .threads
            .iter()
            .map(|(id, _)| {
                (*id, self.messages.iter().filter(|m| m.thread_id == *id).map(|m| m.date).max().unwrap_or(-1))
            })
            .collect();
        threads.sort_by_key(|t| std::cmp::Reverse(t.1));
        threads
            .into_iter()
            .filter_map(|(id, _)| self.in_range(Some(id), i64::MAX, Some(1), true).into_iter().next())
            .collect()
    }
}

/// What a `kdeconnect.sms.request` asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct SendRequest {
    pub body: String,
    pub sub_id: i64,
    pub addresses: Vec<String>,
    /// File name, MIME type, contents.
    pub attachments: Vec<(String, String, Vec<u8>)>,
}

/// `onPacketReceived` for `PACKET_TYPE_SMS_REQUEST` (`jsonArrayToAddressList`,
/// `jsonArrayToAttachmentsList`).
pub fn send_request(np: &NetworkPacket) -> SendRequest {
    let field = |v: &Value, k: &str| match v {
        Value::Object(o) => match o.get(k) {
            Some(Value::Literal { content, .. }) => Some(content.clone()),
            _ => None,
        },
        _ => None,
    };
    let addresses = match np.get_json_array("addresses") {
        // An older desktop sends one `phoneNumber`.
        None => vec![np.get_string("phoneNumber", "")],
        // A malformed entry stops the list there, as the exception does.
        Some(list) => list.iter().map_while(|v| field(v, "address")).collect(),
    };
    let mut attachments = Vec::new();
    for v in np.get_json_array("attachments").unwrap_or(&[]) {
        let (Some(data), Some(mime), Some(name)) =
            (field(v, "base64EncodedFile"), field(v, "mimeType"), field(v, "fileName"))
        else {
            break;
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data.trim()) else { break };
        // The desktop sends an empty attachment for a file it could not read: nothing to keep.
        if name.is_empty() && bytes.is_empty() {
            continue;
        }
        attachments.push((name, mime, bytes));
    }
    SendRequest {
        body: np.get_string("messageBody", ""),
        sub_id: np.get_long("subID", -1),
        addresses,
        attachments,
    }
}

/// A file's MIME type from its extension, for attachments added with `sms-receive`.
pub(crate) fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("mp4") => "video/mp4",
        Some("3gp") => "video/3gpp",
        Some("mp3") => "audio/mpeg",
        Some("ogg") => "audio/ogg",
        Some("txt") => "text/plain",
        Some("vcf") => "text/x-vcard",
        _ => "application/octet-stream",
    }
}

#[derive(Default)]
struct Sms {
    store: Option<Store>,
    /// `haveMessagesBeenRequested`, per device.
    requested: HashSet<String>,
    /// `mostRecentTimestamp`, per device.
    most_recent: HashMap<String, i64>,
    /// The app answers requests from Android's provider (`sms-forward`).
    forward: bool,
}

impl Sms {
    fn store(&mut self) -> &mut Store {
        self.store.get_or_insert_with(|| data_dir().map(|d| Store::load(&d)).unwrap_or_default())
    }

    fn save(&mut self) -> Option<String> {
        let dir = data_dir()?;
        self.store().save(&dir).err().map(|e| format!("error cannot save messages: {e}"))
    }

    /// The content observer's `onChange`: `sendLatestMessage` in each device's plugin.
    fn changed(&mut self) -> Out {
        let mut out = Out::default();
        if let Some(e) = self.save() {
            out.events.push(e);
        }
        let mut devices: Vec<String> = self.requested.iter().cloned().collect();
        devices.sort();
        for d in devices {
            let since = self.most_recent.get(&d).copied().unwrap_or(i64::MIN);
            let messages = self.store().in_range(None, since, None, false);
            let newest = messages.iter().map(|m| m.date).fold(since, i64::max);
            self.most_recent.insert(d.clone(), newest);
            out.to.push((d, bulk_message_packet(&messages)));
        }
        out
    }

    fn attachments_dir() -> Option<PathBuf> {
        data_dir().map(|d| d.join("attachments"))
    }

    /// Copies or writes an attachment into the store's folder.
    fn keep_attachment(&mut self, name: &str, mime: &str, bytes: &[u8]) -> Result<Attachment, String> {
        let dir = Self::attachments_dir().ok_or("no folder for attachments")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let part_id = self.store().next_part_id();
        let safe: String =
            name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c }).collect();
        let path = dir.join(format!("{part_id}-{safe}"));
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        Ok(Attachment { part_id, mime_type: mime.to_string(), unique_identifier: name.to_string(), path })
    }

    fn sms_sent(&mut self, device: &str, req: SendRequest) -> Out {
        let mut out = Out::default();
        let mut attachments = Vec::new();
        for (name, mime, bytes) in &req.attachments {
            match self.keep_attachment(name, mime, bytes) {
                Ok(a) => attachments.push(a),
                Err(e) => out.events.push(format!("error attachment {}: {e}", json(name))),
            }
        }
        let addresses: Vec<String> = req.addresses.iter().filter(|a| !a.is_empty()).cloned().collect();
        if addresses.is_empty() {
            return out;
        }
        let mms = !attachments.is_empty() || addresses.len() > 1;
        let mut event = if !mms || !req.body.is_empty() { EVENT_TEXT_MESSAGE } else { 0 };
        if addresses.len() > 1 {
            event |= EVENT_MULTI_TARGET;
        }
        let store = self.store();
        let thread_id = store.thread_for(&addresses);
        let m = store.add(Message {
            addresses: addresses.clone(),
            body: req.body.clone(),
            date: now_millis(),
            r#type: MESSAGE_TYPE_SENT,
            read: 1,
            thread_id,
            uid: 0,
            sub_id: i32::try_from(req.sub_id).ok().filter(|s| *s > 0).unwrap_or(DEFAULT_SUBSCRIPTION),
            event,
            attachments: (!attachments.is_empty()).then_some(attachments),
        });
        let list: Vec<String> = addresses.iter().map(|a| json(a)).collect();
        out.events.push(format!(
            "sms-send {device} thread={} to=[{}] body={} attachments={}",
            m.thread_id,
            list.join(","),
            json(&req.body),
            m.attachments.as_ref().map_or(0, Vec::len)
        ));
        let more = self.changed();
        merge(&mut out, more);
        out
    }

    fn receive(&mut self, rest: &str) -> Result<Out, String> {
        const USAGE: &str = "usage: sms-receive <number>[,<number>...] <text> [| <file>[,<file>...]]";
        let (who, rest) = word(rest);
        let (text, files) = match rest.split_once(" | ") {
            Some((t, f)) => (t, Some(f)),
            None => (rest, None),
        };
        let addresses: Vec<String> =
            who.split(',').map(str::trim).filter(|a| !a.is_empty()).map(String::from).collect();
        if addresses.is_empty() || (text.trim().is_empty() && files.is_none()) {
            return Err(USAGE.into());
        }
        let mut attachments = Vec::new();
        for f in files.unwrap_or("").split(',').map(str::trim).filter(|f| !f.is_empty()) {
            let path = PathBuf::from(f);
            let bytes = std::fs::read(&path).map_err(|e| format!("{f}: {e}"))?;
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("attachment").to_string();
            attachments.push(self.keep_attachment(&name, mime_of(&path), &bytes)?);
        }
        let mms = !attachments.is_empty() || addresses.len() > 1;
        let mut event = if !mms || !text.is_empty() { EVENT_TEXT_MESSAGE } else { 0 };
        if addresses.len() > 1 {
            event |= EVENT_MULTI_TARGET;
        }
        let store = self.store();
        let thread_id = store.thread_for(&addresses);
        let m = store.add(Message {
            addresses,
            body: text.to_string(),
            date: now_millis(),
            r#type: MESSAGE_TYPE_INBOX,
            read: 0,
            thread_id,
            uid: 0,
            sub_id: DEFAULT_SUBSCRIPTION,
            event,
            attachments: (!attachments.is_empty()).then_some(attachments),
        });
        let line = format!("sms-stored thread={} id={}", m.thread_id, m.uid);
        let mut out = self.changed();
        out.events.insert(0, line);
        Ok(out)
    }

    /// A request for the app, as one event line.
    fn ask_app(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let line = match np.r#type.as_str() {
            PACKET_TYPE_SMS_REQUEST_CONVERSATIONS => {
                self.requested.insert(device.to_string());
                format!("sms-want-conversations {device}")
            }
            PACKET_TYPE_SMS_REQUEST_CONVERSATION => {
                self.requested.insert(device.to_string());
                format!(
                    "sms-want-thread {device} {} {} {}",
                    np.get_long("threadID", 0),
                    np.get_long("rangeStartTimestamp", -1),
                    np.get_long("numberToRequest", -1)
                )
            }
            PACKET_TYPE_SMS_REQUEST => {
                let r = send_request(np);
                let ask = serde_json::json!({
                    "to": r.addresses, "body": r.body, "sub": r.sub_id, "attachments": r.attachments.len()
                });
                format!("sms-want-send {device} {ask}")
            }
            PACKET_TYPE_SMS_REQUEST_ATTACHMENT => format!(
                "sms-want-attachment {device} {} {}",
                np.get_long("part_id", 0),
                json(&np.get_string("unique_identifier", ""))
            ),
            _ => return Out::default(),
        };
        Out::event(line)
    }

    /// `sms-push`: messages from the app to one device, or with `*` to every device that asked.
    fn push(&self, rest: &str) -> Result<(Target, Out), String> {
        const USAGE: &str = "usage: sms-push <device|*> <messages as a JSON array>";
        let (who, list) = word(rest);
        let Ok(Value::Array(list)) = api_rs::port::kjson::parse_to_json_element(list.trim()) else {
            return Err(USAGE.into());
        };
        let np = bulk_message_packet(&list.iter().filter_map(Message::from_json).collect::<Vec<_>>());
        match who {
            "" => Err(USAGE.into()),
            "*" => {
                let to = self.requested.iter().map(|d| (d.clone(), np.clone())).collect();
                Ok((Target::AllPaired, Out { to, ..Out::default() }))
            }
            d => Ok((Target::Device(d.into()), Out::send(np))),
        }
    }

    fn list(&mut self) -> Out {
        let mut out = Out::default();
        for m in self.store().conversations() {
            out.events.push(format!(
                "sms-thread {} [{}] {} {}",
                m.thread_id,
                m.addresses.iter().map(|a| json(a)).collect::<Vec<_>>().join(","),
                if m.r#type == MESSAGE_TYPE_SENT { "sent" } else { "received" },
                json(&m.body)
            ));
        }
        out
    }
}

fn merge(into: &mut Out, from: Out) {
    into.send.extend(from.send);
    into.broadcast.extend(from.broadcast);
    into.to.extend(from.to);
    into.files.extend(from.files);
    into.events.extend(from.events);
}

impl Plugin for Sms {
    fn incoming(&self) -> &'static [&'static str] {
        &[
            PACKET_TYPE_SMS_REQUEST,
            PACKET_TYPE_SMS_REQUEST_CONVERSATIONS,
            PACKET_TYPE_SMS_REQUEST_CONVERSATION,
            PACKET_TYPE_SMS_REQUEST_ATTACHMENT,
        ]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SMS_MESSAGE, PACKET_TYPE_SMS_ATTACHMENT_FILE]
    }
    fn loaded(&mut self, device: &str) -> Vec<NetworkPacket> {
        // `onCreate`.
        let newest = self.store().newest_timestamp();
        self.most_recent.insert(device.to_string(), newest);
        Vec::new()
    }
    fn unloaded(&mut self, device: &str) {
        self.requested.remove(device);
        self.most_recent.remove(device);
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if self.forward {
            return self.ask_app(device, np);
        }
        match np.r#type.as_str() {
            PACKET_TYPE_SMS_REQUEST_CONVERSATIONS => {
                self.requested.insert(device.to_string());
                // One packet per conversation, as `handleRequestAllConversations` sends them.
                let send = self.store().conversations().iter().map(|m| bulk_message_packet([m])).collect();
                Out { send, ..Out::default() }
            }
            PACKET_TYPE_SMS_REQUEST_CONVERSATION => {
                self.requested.insert(device.to_string());
                let thread = np.get_long("threadID", 0);
                let start = np.get_long("rangeStartTimestamp", -1);
                let number = Some(np.get_long("numberToRequest", -1)).filter(|n| *n >= 0);
                let start = if start < 0 { i64::MAX } else { start };
                let messages = self.store().in_range(Some(thread), start, number, true);
                Out::send(bulk_message_packet(&messages))
            }
            PACKET_TYPE_SMS_REQUEST => {
                let req = send_request(np);
                self.sms_sent(device, req)
            }
            PACKET_TYPE_SMS_REQUEST_ATTACHMENT => {
                let part_id = np.get_long("part_id", 0);
                let name = np.get_string("unique_identifier", "");
                let found = self
                    .store()
                    .messages
                    .iter()
                    .flat_map(|m| m.attachments.iter().flatten())
                    .find(|a| a.part_id == part_id)
                    .map(|a| a.path.clone());
                match found {
                    Some(path) => {
                        let mut reply = NetworkPacket::new(PACKET_TYPE_SMS_ATTACHMENT_FILE);
                        reply.set_string("filename", &name);
                        Out { files: vec![(reply, path)], ..Out::default() }
                    }
                    None => Out::event(format!("error no attachment {part_id}")),
                }
            }
            _ => Out::default(),
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "sms-receive" => Some(self.receive(rest).map(|o| (Target::AllPaired, o))),
            "sms-list" => Some(Ok((Target::AllPaired, self.list()))),
            "sms-forward" => {
                self.forward = true;
                Some(Ok((Target::Local, Out::default())))
            }
            "sms-push" => Some(self.push(rest)),
            "sms-push-file" => {
                let (who, path) = word(rest);
                let path = PathBuf::from(path.trim());
                let Some(name) = path.file_name().and_then(|n| n.to_str()).filter(|_| !who.is_empty()) else {
                    return Some(Err("usage: sms-push-file <device> <file>".into()));
                };
                let mut reply = NetworkPacket::new(PACKET_TYPE_SMS_ATTACHMENT_FILE);
                reply.set_string("filename", name);
                Some(Ok((Target::Device(who.into()), Out { files: vec![(reply, path)], ..Out::default() })))
            }
            "sms-read" => {
                let Ok(thread) = rest.trim().parse::<i64>() else {
                    return Some(Err("usage: sms-read <thread>".into()));
                };
                for m in self.store().messages.iter_mut().filter(|m| m.thread_id == thread) {
                    m.read = 1;
                }
                Some(Ok((Target::AllPaired, self.changed())))
            }
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &["sms-receive <number>[,<number>...] <text> [| <file>[,<file>...]]", "sms-list", "sms-read <thread>"]
    }
}

// ---------------------------------------------------------------------------------------------
// Contacts

/// One contact: its uID (Android's `LOOKUP_KEY`), last-changed time and vCard.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub uid: String,
    pub timestamp: i64,
    /// The vCard up to, not including, `END:VCARD` (`VCardBuilder`'s body).
    pub body: String,
}

const VCARD_BEGIN: &str = "BEGIN:VCARD";
const VCARD_END: &str = "END:VCARD";

/// A uID safe as a file name on the desktop (which stores `<uid>.vcf`).
fn clean_uid(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect()
}

/// The contacts in one vCard file's text: uIDs from `UID:` or from `stem` and the card's place.
pub fn parse_vcards(text: &str, stem: &str, timestamp: i64) -> Vec<Card> {
    let mut cards = Vec::new();
    let mut rest = text;
    while let Some(b) = rest.find(VCARD_BEGIN) {
        let after = &rest[b..];
        let Some(e) = after.find(VCARD_END) else { break };
        let body = &after[..e];
        let uid = body
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                (k.trim().eq_ignore_ascii_case("UID")).then(|| clean_uid(v.trim()))
            })
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| {
                let base = clean_uid(stem);
                if cards.is_empty() { base } else { format!("{base}-{}", cards.len()) }
            });
        cards.push(Card { uid, timestamp, body: body.to_string() });
        rest = &after[e + VCARD_END.len()..];
    }
    cards
}

/// Every contact in [dir]'s `.vcf` files, in file-name order; a repeated uID gets a suffix.
pub fn load_contacts(dir: &Path) -> Vec<Card> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vcf")))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut cards: Vec<Card> = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let ts = std::fs::metadata(&f)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
        let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("contact");
        for mut c in parse_vcards(&text, stem, ts) {
            let base = if c.uid.is_empty() { "contact".to_string() } else { c.uid.clone() };
            let mut uid = base.clone();
            let mut n = 1;
            while cards.iter().any(|o| o.uid == uid) {
                uid = format!("{base}-{n}");
                n += 1;
            }
            c.uid = uid;
            cards.push(c);
        }
    }
    cards
}

/// `addVCardMetadata` and `VCardBuilder.toString`.
pub fn vcard_with_metadata(card: &Card, device_id: &str) -> String {
    format!("{}X-KDECONNECT-ID-DEV-{device_id}:{}\nREV:{}\n{VCARD_END}", card.body, card.uid, card.timestamp)
}

/// `handleRequestAllUIDsTimestamps`.
pub fn uids_timestamps_packet(cards: &[Card]) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS);
    for c in cards {
        np.set_long(&c.uid, c.timestamp);
    }
    let uids: Vec<String> = cards.iter().map(|c| c.uid.clone()).collect();
    np.set_string_list(PACKET_UIDS_KEY, &uids);
    np
}

/// `handleRequestVCardsByUIDs`; `None` for a malformed request.
pub fn vcards_packet(cards: &[Card], request: &NetworkPacket, device_id: &str) -> Option<NetworkPacket> {
    if !request.has(PACKET_UIDS_KEY) {
        return None;
    }
    let mut wanted = request.get_string_list(PACKET_UIDS_KEY)?;
    let mut seen = HashSet::new();
    wanted.retain(|u| seen.insert(u.clone()));
    let mut np = NetworkPacket::new(PACKET_TYPE_CONTACTS_RESPONSE_VCARDS);
    let mut uids = Vec::new();
    for uid in wanted {
        if let Some(c) = cards.iter().find(|c| c.uid == uid) {
            uids.push(uid.clone());
            np.set_string(&uid, &vcard_with_metadata(c, device_id));
        }
    }
    np.set_string_list(PACKET_UIDS_KEY, &uids);
    Some(np)
}

/// A vCard 2.1 like the ones Android's contacts provider gives.
pub fn new_vcard(name: &str, numbers: &[&str]) -> String {
    let mut v = format!("{VCARD_BEGIN}\r\nVERSION:2.1\r\nN:;{name};;;\r\nFN:{name}\r\n");
    for n in numbers {
        v.push_str(&format!("TEL;CELL:{n}\r\n"));
    }
    v.push_str(VCARD_END);
    v.push_str("\r\n");
    v
}

struct Contacts;

impl Plugin for Contacts {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS, PACKET_TYPE_CONTACTS_REQUEST_VCARDS_BY_UIDS]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_CONTACTS_RESPONSE_UIDS_TIMESTAMPS, PACKET_TYPE_CONTACTS_RESPONSE_VCARDS]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        // No folder: like Android before the user agrees to share contacts, nothing is sent.
        let Some(dir) = contacts_dir() else { return Out::default() };
        let cards = load_contacts(&dir);
        match np.r#type.as_str() {
            PACKET_TYPE_CONTACTS_REQUEST_ALL_UIDS_TIMESTAMPS => Out::send(uids_timestamps_packet(&cards)),
            PACKET_TYPE_CONTACTS_REQUEST_VCARDS_BY_UIDS => match vcards_packet(&cards, np, device) {
                Some(reply) => {
                    let n = reply.get_string_list(PACKET_UIDS_KEY).map_or(0, |l| l.len());
                    Out {
                        send: vec![reply],
                        events: vec![format!("contacts-sent {device} {n}")],
                        ..Out::default()
                    }
                }
                None => Out::default(),
            },
            _ => Out::default(),
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "contacts-dir" => {
                let dir = rest.trim();
                if dir.is_empty() {
                    return Some(Err("usage: contacts-dir <folder>".into()));
                }
                set_contacts_dir(Path::new(dir));
                Some(Ok((Target::AllPaired, Out::default())))
            }
            "contact-add" => {
                const USAGE: &str = "usage: contact-add <name> | <number>[,<number>...]";
                let Some(dir) = contacts_dir() else {
                    return Some(Err("no contacts folder: start with --contacts or use contacts-dir".into()));
                };
                let Some((name, numbers)) = rest.split_once(" | ") else { return Some(Err(USAGE.into())) };
                let numbers: Vec<&str> =
                    numbers.split(',').map(str::trim).filter(|n| !n.is_empty()).collect();
                if name.trim().is_empty() || numbers.is_empty() {
                    return Some(Err(USAGE.into()));
                }
                let uid = uuid::Uuid::new_v4().simple().to_string();
                let path = dir.join(format!("{uid}.vcf"));
                let result = std::fs::create_dir_all(&dir)
                    .and_then(|()| std::fs::write(&path, new_vcard(name.trim(), &numbers)));
                Some(match result {
                    Ok(()) => Ok((Target::AllPaired, Out::event(format!("contact-added {uid}")))),
                    Err(e) => Err(format!("{}: {e}", path.display())),
                })
            }
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &["contacts-dir <folder>", "contact-add <name> | <number>[,<number>...]"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarding_asks_the_app() {
        let mut p = Sms::default();
        p.command("sms-forward", "").unwrap().unwrap();
        let mut np = NetworkPacket::new(PACKET_TYPE_SMS_REQUEST_CONVERSATION);
        np.set_long("threadID", 7);
        np.set_long("rangeStartTimestamp", 500);
        np.set_long("numberToRequest", 20);
        assert_eq!(p.packet("dev", &np).events, ["sms-want-thread dev 7 500 20"]);
        let (_, out) = p
            .command("sms-push", r#"* [{"addresses":[{"address":"+1555"}],"body":"hi","date":9,"type":1,"read":0,"thread_id":7,"_id":3}]"#)
            .unwrap()
            .unwrap();
        assert_eq!(out.to.len(), 1);
        assert_eq!(out.to[0].0, "dev");
        assert!(out.to[0].1.serialize().unwrap().contains(r#""body":"hi""#));
    }

    fn msg(thread: i64, date: i64, uid: i64) -> Message {
        Message {
            addresses: vec!["+15550001".into()],
            body: format!("m{uid}"),
            date,
            r#type: MESSAGE_TYPE_INBOX,
            read: 0,
            thread_id: thread,
            uid,
            sub_id: 1,
            event: EVENT_TEXT_MESSAGE,
            attachments: None,
        }
    }

    fn store() -> Store {
        Store {
            messages: vec![msg(1, 100, 1), msg(1, 200, 2), msg(2, 150, 3), msg(1, 200, 4), msg(2, 300, 5)],
            threads: vec![(1, vec!["+15550001".into()]), (2, vec!["+15550002".into()])],
            next_part: 0,
        }
    }

    #[test]
    fn message_json_field_order() {
        let mut np = bulk_message_packet([&msg(7, 1518846484880, 9)]);
        np.set_json("x", None);
        let s = np.serialize_with_id(1).unwrap();
        assert!(s.contains(
            r#""messages":[{"addresses":[{"address":"+15550001"}],"body":"m9","date":1518846484880,"type":1,"read":0,"thread_id":7,"_id":9,"sub_id":1,"event":1}],"version":2"#
        ), "{s}");
    }

    #[test]
    fn range_keeps_whole_date_groups() {
        let s = store();
        let got: Vec<i64> = s.in_range(Some(1), i64::MAX, Some(1), true).iter().map(|m| m.uid).collect();
        assert_eq!(got, vec![4, 2]); // both messages at 200, as Android's TreeMap groups them
        let got: Vec<i64> = s.in_range(Some(1), 150, None, true).iter().map(|m| m.uid).collect();
        assert_eq!(got, vec![1]);
        let got: Vec<i64> = s.in_range(None, 200, None, false).iter().map(|m| m.uid).collect();
        assert_eq!(got, vec![5, 4, 2]);
        assert_eq!(s.newest_timestamp(), 300);
        assert_eq!(Store::default().newest_timestamp(), i64::MIN);
    }

    #[test]
    fn conversations_newest_thread_first() {
        let got: Vec<(i64, i64)> = store().conversations().iter().map(|m| (m.thread_id, m.uid)).collect();
        assert_eq!(got, vec![(2, 5), (1, 4)]);
    }

    #[test]
    fn threads_match_numbers_loosely() {
        let mut s = Store::default();
        let a = s.thread_for(&["+1 (555) 123-4567".into()]);
        assert_eq!(s.thread_for(&["5551234567".into()]), a);
        let b = s.thread_for(&["5551234567".into(), "+15557654321".into()]);
        assert_ne!(a, b);
        assert_eq!(s.thread_for(&["15557654321".into(), "555-123-4567".into()]), b);
    }

    #[test]
    fn send_request_both_shapes() {
        let np = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.sms.request","body":{"version":2,"addresses":[{"address":"123"},{"address":"456"}],"messageBody":"hi","subID":3,"attachments":[{"fileName":"a.txt","mimeType":"text/plain","base64EncodedFile":"aGk="}]}}"#,
        )
        .unwrap();
        let r = send_request(&np);
        assert_eq!(r.addresses, vec!["123", "456"]);
        assert_eq!((r.body.as_str(), r.sub_id), ("hi", 3));
        assert_eq!(r.attachments, vec![("a.txt".into(), "text/plain".into(), b"hi".to_vec())]);
        let old = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.sms.request","body":{"sendSms":true,"phoneNumber":"789","messageBody":"yo"}}"#,
        )
        .unwrap();
        let r = send_request(&old);
        assert_eq!((r.addresses, r.sub_id), (vec!["789".to_string()], -1));
    }

    #[test]
    fn vcards_with_metadata() {
        let text = "BEGIN:VCARD\r\nVERSION:2.1\r\nFN:Ann\r\nEND:VCARD\r\nBEGIN:VCARD\r\nUID:x/y 1\r\nFN:Bo\r\nEND:VCARD\r\n";
        let cards = parse_vcards(text, "people", 42);
        assert_eq!(cards.iter().map(|c| c.uid.as_str()).collect::<Vec<_>>(), vec!["people", "xy1"]);
        assert_eq!(
            vcard_with_metadata(&cards[0], "dev1"),
            "BEGIN:VCARD\r\nVERSION:2.1\r\nFN:Ann\r\nX-KDECONNECT-ID-DEV-dev1:people\nREV:42\nEND:VCARD"
        );
        let all = uids_timestamps_packet(&cards).serialize_with_id(1).unwrap();
        assert!(all.contains(r#""body":{"people":42,"xy1":42,"uids":["people","xy1"]}"#), "{all}");
        let req = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.contacts.request_vcards_by_uid","body":{"uids":["xy1","nope","xy1"]}}"#,
        )
        .unwrap();
        let reply = vcards_packet(&cards, &req, "dev1").unwrap();
        assert_eq!(reply.get_string_list("uids").unwrap(), vec!["xy1"]);
        assert!(reply.get_string("xy1", "").ends_with("X-KDECONNECT-ID-DEV-dev1:xy1\nREV:42\nEND:VCARD"));
        let bad = NetworkPacket::new(PACKET_TYPE_CONTACTS_REQUEST_VCARDS_BY_UIDS);
        assert!(vcards_packet(&cards, &bad, "dev1").is_none());
    }
}
