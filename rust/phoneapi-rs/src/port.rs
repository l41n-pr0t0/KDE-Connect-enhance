//! The Rust port of the wave-4 phone plugins: notifications, receive notifications, telephony
//! and connectivity report. The rules live in `phone`; the top-level functions are the
//! recorded facade around them.

#![forbid(unsafe_code)]

use api_rs::port::NetworkPacket;
use api_rs::port::kjson::{self, Map, Value};

pub mod phone {
    use super::*;
    use md5::{Digest, Md5};

    pub const PACKET_TYPE_NOTIFICATION: &str = "kdeconnect.notification";
    pub const PACKET_TYPE_NOTIFICATION_REQUEST: &str = "kdeconnect.notification.request";
    pub const PACKET_TYPE_NOTIFICATION_REPLY: &str = "kdeconnect.notification.reply";
    pub const PACKET_TYPE_NOTIFICATION_ACTION: &str = "kdeconnect.notification.action";
    pub const PACKET_TYPE_TELEPHONY: &str = "kdeconnect.telephony";
    pub const PACKET_TYPE_TELEPHONY_REQUEST_MUTE: &str = "kdeconnect.telephony.request_mute";
    pub const PACKET_TYPE_CONNECTIVITY_REPORT: &str = "kdeconnect.connectivity_report";
    pub const PACKET_TYPE_FINDMYPHONE_REQUEST: &str = "kdeconnect.findmyphone.request";

    pub const FLAG_ONGOING_EVENT: i32 = 0x2;
    pub const FLAG_ONLY_ALERT_ONCE: i32 = 0x8;
    pub const FLAG_FOREGROUND_SERVICE: i32 = 0x40;
    pub const FLAG_LOCAL_ONLY: i32 = 0x100;
    pub const FLAG_GROUP_SUMMARY: i32 = 0x200;

    /// `NotificationsPlugin.onNotificationRemoved`'s packet.
    pub fn cancel_packet(id: &str) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_NOTIFICATION);
        np.set_string("id", id);
        np.set_boolean("isCancel", true);
        np
    }

    /// The early returns of `sendNotification`.
    pub fn wanted(
        flags: i32,
        category: Option<&str>,
        package: &str,
        tag: Option<&str>,
        channel: Option<&str>,
    ) -> bool {
        if flags
            & (FLAG_FOREGROUND_SERVICE | FLAG_ONGOING_EVENT | FLAG_LOCAL_ONLY | FLAG_GROUP_SUMMARY)
            != 0
            || category == Some("transport")
        {
            return false;
        }
        if package == "com.android.systemui"
            && (tag == Some("low_battery") || channel == Some("MediaOngoingActivity"))
        {
            return false;
        }
        !(package == "org.kde.kdeconnect_tp" || package == "org.kde.kdeconnect_tp.debug")
    }

    /// A MessagingStyle message.
    #[derive(Debug, Clone, Default)]
    pub struct Message {
        pub sender: Option<String>,
        pub content: Option<String>,
    }

    /// What `sendNotification` reads from a notification.
    #[derive(Debug, Clone, Default)]
    pub struct Notification {
        pub key: String,
        pub is_update: bool,
        pub silent: bool,
        pub flags: i32,
        pub icon_hash: Option<String>,
        pub actions: Option<Vec<String>>,
        pub is_clearable: bool,
        pub app_name: String,
        pub post_time: i64,
        pub block_contents: bool,
        pub reply_id: Option<String>,
        pub ticker: String,
        pub messages: Option<Vec<Message>>,
        pub is_group_conversation_style: bool,
        pub conversation_title: Option<String>,
        pub extra_title: Option<String>,
        pub extra_text: Option<String>,
    }

    pub const UNKNOWN_SENDER: &str = "Unknown sender";

    /// The packet `sendNotification` builds. Fails like `List.get` for a group conversation
    /// without messages.
    pub fn notification_packet(
        n: &Notification,
        unknown_sender: &str,
    ) -> Result<NetworkPacket, String> {
        let mut np = NetworkPacket::new(PACKET_TYPE_NOTIFICATION);
        if let Some(hash) = &n.icon_hash {
            np.set_string("payloadHash", hash);
        }
        let is_conversation = n.messages.is_some();
        let is_group =
            is_conversation && n.is_group_conversation_style && n.conversation_title.is_some();
        np.set_json(
            "actions",
            n.actions
                .as_ref()
                .map(|a| Value::Array(a.iter().map(|t| Value::string(t.clone())).collect())),
        );
        let is_silent =
            n.silent || (n.is_update && n.flags & FLAG_ONLY_ALERT_ONCE != 0 && !is_conversation);
        np.set_string("id", &n.key);
        np.set_boolean("isClearable", n.is_clearable);
        np.set_string("appName", &n.app_name);
        np.set_string("time", &n.post_time.to_string());
        np.set_boolean("silent", is_silent);
        if !n.block_contents {
            if let Some(id) = &n.reply_id {
                np.set_string("requestReplyId", id);
            }
            np.set_string("ticker", &n.ticker);
            let messages = n.messages.as_deref().unwrap_or(&[]);
            let name = |m: &Message| {
                m.sender
                    .clone()
                    .unwrap_or_else(|| unknown_sender.to_string())
            };
            let text = |m: &Message| m.content.clone().unwrap_or_default();
            if is_conversation && !messages.is_empty() {
                let conversation = messages
                    .iter()
                    .map(|m| {
                        let mut o = Map::new();
                        o.insert("sender".into(), Value::string(name(m)));
                        o.insert("content".into(), Value::string(text(m)));
                        Value::Object(o)
                    })
                    .collect();
                np.set_json("conversation", Some(Value::Array(conversation)));
            }
            if is_group {
                let group = n.conversation_title.clone().unwrap_or_default();
                np.set_string("groupName", &group);
                np.set_string("title", &group);
                let Some(last) = messages.last() else {
                    return Err(
                        "IndexOutOfBoundsException: Index -1 out of bounds for length 0".into(),
                    );
                };
                np.set_string("text", &format!("{}: {}", name(last), text(last)));
            } else {
                if let Some(t) = &n.extra_title {
                    np.set_string("title", t);
                }
                if let Some(t) = &n.extra_text {
                    np.set_string("text", t);
                }
            }
        }
        Ok(np)
    }

    /// `getTickerText`.
    pub fn ticker_text(
        title: Option<&str>,
        text: Option<&str>,
        ticker_text: Option<&str>,
    ) -> String {
        let ticker = match (title, text) {
            (Some(t), Some(x)) if !x.is_empty() => format!("{t}: {x}"),
            (Some(t), _) => t.to_string(),
            (None, Some(x)) => x.to_string(),
            (None, None) => String::new(),
        };
        if ticker.is_empty() {
            ticker_text.unwrap_or("").to_string()
        } else {
            ticker
        }
    }

    /// What a desktop asks of the notifications plugin.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Request {
        Action { key: String, action: String },
        SendAll,
        Cancel(String),
        Reply { id: String, message: String },
        Nothing,
    }

    /// `NotificationsPlugin.onPacketReceived`'s decision.
    pub fn request(np: &NetworkPacket) -> Request {
        if np.r#type == PACKET_TYPE_NOTIFICATION_ACTION {
            Request::Action {
                key: np.get_string("key", ""),
                action: np.get_string("action", ""),
            }
        } else if np.get_boolean("request", false) {
            Request::SendAll
        } else if np.has("cancel") {
            Request::Cancel(np.get_string("cancel", ""))
        } else if np.has("requestReplyId") && np.has("message") {
            Request::Reply {
                id: np.get_string("requestReplyId", ""),
                message: np.get_string("message", ""),
            }
        } else {
            Request::Nothing
        }
    }

    /// `getNotificationKeyCompat`.
    pub fn notification_key(tag: Option<&str>, id: i32, key: &str) -> String {
        match tag {
            Some(t) if t.starts_with("kdeconnectId:") => id.to_string(),
            _ => key.to_string(),
        }
    }

    /// `getChecksum`: MD5 in lowercase hex.
    pub fn checksum(data: &[u8]) -> String {
        Md5::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// `ReceiveNotificationsPlugin.onCreate`'s packet.
    pub fn notification_request_packet() -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_NOTIFICATION_REQUEST);
        np.set_boolean("request", true);
        np
    }

    /// A notification `ReceiveNotificationsPlugin` shows.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Shown {
        pub app_name: String,
        pub ticker: String,
        pub silent: bool,
        pub tag: String,
        pub int_id: i32,
    }

    pub fn shown(np: &NetworkPacket) -> Option<Shown> {
        if !np.has("ticker") || !np.has("appName") || !np.has("id") {
            return None;
        }
        let id = np.get_string("id", "");
        Some(Shown {
            app_name: np.get_string("appName", ""),
            ticker: np.get_string("ticker", ""),
            silent: np.get_boolean("silent", false),
            tag: format!("kdeconnectId:{id}"),
            int_id: kjson::kotlin_to_int(&id).unwrap_or(0) as i32,
        })
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum CallState {
        Idle,
        Ringing,
        Offhook,
    }

    impl CallState {
        /// `TelephonyManager.EXTRA_STATE_*` to a call state.
        pub fn from_extra(state: Option<&str>) -> CallState {
            match state {
                Some("RINGING") => CallState::Ringing,
                Some("OFFHOOK") => CallState::Offhook,
                _ => CallState::Idle,
            }
        }
    }

    /// One phone-state broadcast.
    #[derive(Debug, Clone, Default)]
    pub struct CallEvent {
        pub state: Option<String>,
        pub has_number: bool,
        pub number: Option<String>,
        pub blocked: bool,
        pub contacts_allowed: bool,
        pub contact_name: Option<String>,
        pub thumbnail: Option<String>,
    }

    /// `TelephonyPlugin`'s call tracking.
    #[derive(Debug, Default)]
    pub struct Telephony {
        last_state: Option<CallState>,
        last_packet: Option<NetworkPacket>,
    }

    impl Telephony {
        /// The broadcast receiver: the packets to send for [e].
        pub fn on_receive(&mut self, e: &CallEvent) -> Vec<NetworkPacket> {
            let state = CallState::from_extra(e.state.as_deref());
            if !e.has_number || state == self.last_state.unwrap_or(CallState::Idle) {
                return Vec::new();
            }
            self.last_state = Some(state);
            self.call_broadcast_received(state, e)
        }

        fn call_broadcast_received(
            &mut self,
            state: CallState,
            e: &CallEvent,
        ) -> Vec<NetworkPacket> {
            let mut sent = Vec::new();
            if e.blocked {
                return sent;
            }
            let mut np = NetworkPacket::new(PACKET_TYPE_TELEPHONY);
            let number = e.number.as_deref();
            if e.contacts_allowed && number.is_some() {
                if let Some(name) = &e.contact_name {
                    np.set_string("contactName", name);
                }
                if let Some(t) = e.thumbnail.as_deref().filter(|t| !t.is_empty()) {
                    np.set_string("phoneThumbnail", t);
                }
            } else if let Some(n) = number {
                np.set_string("contactName", n);
            }
            if let Some(n) = number {
                np.set_string("phoneNumber", n);
            }
            match state {
                CallState::Ringing => {
                    np.set_string("event", "ringing");
                    sent.push(np.clone());
                }
                CallState::Offhook => {
                    np.set_string("event", "talking");
                    sent.push(np.clone());
                }
                CallState::Idle => {
                    let Some(last) = self.last_packet.as_mut() else {
                        return sent;
                    };
                    last.set_string("isCancel", "true");
                    sent.push(last.clone());
                    if last.get_string("event", "") == "ringing" {
                        np.set_string("event", "missedCall");
                        if let Some(n) = last.get_string_or_null("phoneNumber") {
                            np.set_string("phoneNumber", &n);
                        }
                        if let Some(n) = last.get_string_or_null("contactName") {
                            np.set_string("contactName", &n);
                        }
                        sent.push(np.clone());
                    }
                }
            }
            self.last_packet = Some(np);
            sent
        }
    }

    /// `ConnectivityListener.SubscriptionState`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SubscriptionState {
        pub signal_strength: i32,
        pub network_type: String,
        pub is_off: bool,
        pub name: Option<String>,
        pub slot: i32,
    }

    /// The order a `java.util.HashMap<Int, _>` iterates keys put in this order (no removals).
    pub fn java_int_hashmap_order(keys: &[i32]) -> Vec<i32> {
        let mut unique: Vec<i32> = Vec::new();
        let mut cap = 16usize;
        for &k in keys {
            if !unique.contains(&k) {
                unique.push(k);
                if unique.len() > cap * 3 / 4 {
                    cap *= 2;
                }
            }
        }
        let bucket = |k: i32| {
            let h = k as u32;
            ((h ^ (h >> 16)) as usize) & (cap - 1)
        };
        let mut order: Vec<(usize, usize, i32)> = unique
            .iter()
            .enumerate()
            .map(|(i, &k)| (bucket(k), i, k))
            .collect();
        order.sort();
        order.into_iter().map(|(_, _, k)| k).collect()
    }

    /// `ConnectivityReportPlugin`'s listener: the packet for [states], in the map's order.
    pub fn connectivity_packet(states: &[(i32, SubscriptionState)]) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_CONNECTIVITY_REPORT);
        let mut strengths = Map::new();
        for (sub, s) in states.iter().filter(|(_, s)| !s.is_off) {
            let mut o = Map::new();
            o.insert("networkType".into(), Value::string(s.network_type.clone()));
            o.insert(
                "signalStrength".into(),
                Value::int(i64::from(s.signal_strength)),
            );
            if let Some(n) = &s.name {
                o.insert("name".into(), Value::string(n.clone()));
            }
            if s.slot >= 0 {
                o.insert("slot".into(), Value::int(i64::from(s.slot)));
            }
            strengths.insert(sub.to_string(), Value::Object(o));
        }
        np.set_json("signalStrengths", Some(Value::Object(strengths)));
        np
    }

    /// `DeviceConnectivityInfo.fromPacket`: (subscription, network type, signal strength).
    pub fn connectivity_from_packet(
        np: &NetworkPacket,
    ) -> Result<Vec<(String, String, i32)>, String> {
        if np.r#type != PACKET_TYPE_CONNECTIVITY_REPORT {
            return Err(
                "IllegalArgumentException: Packet type must be PACKET_TYPE_CONNECTIVITY_REPORT"
                    .into(),
            );
        }
        let Some(map) = np.get_json_object("signalStrengths") else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (key, v) in map.iter() {
            let Value::Object(o) = v else { continue };
            let Some(Value::Literal {
                content: network_type,
                ..
            }) = o.get("networkType")
            else {
                continue;
            };
            let Some(Value::Literal {
                content: strength, ..
            }) = o.get("signalStrength")
            else {
                continue;
            };
            let Some(strength) = kjson::kotlin_to_int(strength) else {
                continue;
            };
            out.push((key.clone(), network_type.clone(), strength as i32));
        }
        Ok(out)
    }

    /// `ASUUtils.networkTypeToString`.
    pub fn network_type_to_string(network_type: i32) -> &'static str {
        match network_type {
            20 => "5G",
            13 => "LTE",
            4 | 17 => "CDMA",
            2 => "EDGE",
            1 => "GPRS",
            16 => "GSM",
            8 | 10 | 15 | 9 => "HSPA",
            3 => "UMTS",
            14 | 5 | 6 | 12 | 7 => "CDMA2000",
            11 => "iDEN",
            _ => "Unknown",
        }
    }
}

use phone::*;

fn parse(line: &str) -> Result<NetworkPacket, String> {
    NetworkPacket::unserialize(line).map_err(|e| e.to_string())
}

fn wire(p: &NetworkPacket) -> Result<String, String> {
    p.serialize_with_id(0).map_err(|e| e.to_string())
}

// The facade's kotlinx JsonElement accessors, with the exceptions they throw.
fn json_array(s: &str) -> Result<Vec<Value>, String> {
    match kjson::parse_to_json_element(s).map_err(|e| e.to_string())? {
        Value::Array(items) => Ok(items),
        other => Err(not_a(&other, "JsonArray")),
    }
}

fn class_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "kotlinx.serialization.json.JsonNull",
        Value::Literal { .. } => "kotlinx.serialization.json.JsonLiteral",
        Value::Object(_) => "kotlinx.serialization.json.JsonObject",
        Value::Array(_) => "kotlinx.serialization.json.JsonArray",
    }
}

fn not_a(v: &Value, what: &str) -> String {
    format!(
        "IllegalArgumentException: Element class {} is not a {what}",
        class_of(v)
    )
}

fn json_object(v: &Value) -> Result<&Map, String> {
    match v {
        Value::Object(m) => Ok(m),
        other => Err(not_a(other, "JsonObject")),
    }
}

/// `jsonPrimitive.content`, with `None` for JsonNull (`contentOrNull`).
fn primitive(v: &Value) -> Result<Option<&str>, String> {
    match v {
        Value::Null => Ok(None),
        Value::Literal { content, .. } => Ok(Some(content)),
        other => Err(not_a(other, "JsonPrimitive")),
    }
}

/// `this[k]?.jsonPrimitive?.contentOrNull`.
fn str_of(o: &Map, k: &str) -> Result<Option<String>, String> {
    match o.get(k) {
        None => Ok(None),
        Some(v) => Ok(primitive(v)?.map(str::to_string)),
    }
}

fn required<'a>(o: &'a Map, k: &str) -> Result<&'a Value, String> {
    o.get(k)
        .ok_or_else(|| "NullPointerException: null".to_string())
}

fn content_of(v: &Value) -> Result<String, String> {
    Ok(primitive(v)?.map_or_else(|| "null".to_string(), str::to_string))
}

/// `jsonPrimitive.boolean`.
fn boolean(v: &Value) -> Result<bool, String> {
    let c = content_of(v)?;
    if kjson::kotlin_eq_ignore_case(&c, "true") {
        Ok(true)
    } else if kjson::kotlin_eq_ignore_case(&c, "false") {
        Ok(false)
    } else {
        Err(format!(
            "IllegalStateException: {c} does not represent a Boolean"
        ))
    }
}

/// `jsonPrimitive.int`.
fn int(v: &Value) -> Result<i32, String> {
    let c = content_of(v)?;
    let n = kjson::primitive_to_long(&c).map_err(|e| e.to_string())?;
    i32::try_from(n).map_err(|_| format!("NumberFormatException: {c} is not an Int"))
}

/// Port of `notificationCancelPacket`.
pub fn notification_cancel_packet(id: String) -> Result<String, String> {
    wire(&cancel_packet(&id))
}

/// Port of `notificationWanted`.
pub fn notification_wanted(
    flags: i64,
    category: Option<String>,
    package_name: String,
    tag: Option<String>,
    channel_id: Option<String>,
) -> Result<bool, String> {
    Ok(wanted(
        flags as i32,
        category.as_deref(),
        &package_name,
        tag.as_deref(),
        channel_id.as_deref(),
    ))
}

/// Port of `notificationPacket`.
#[allow(clippy::too_many_arguments)]
pub fn notification_packet(
    key: String,
    is_update: bool,
    silent: bool,
    flags: i64,
    icon_hash: Option<String>,
    actions: Option<Vec<String>>,
    is_clearable: bool,
    app_name: String,
    post_time: i64,
    block_contents: bool,
    reply_id: Option<String>,
    ticker: String,
    messages_json: Option<String>,
    is_group_conversation_style: bool,
    conversation_title: Option<String>,
    extra_title: Option<String>,
    extra_text: Option<String>,
) -> Result<String, String> {
    let messages = match messages_json {
        None => None,
        Some(s) => {
            let mut out = Vec::new();
            for m in json_array(&s)? {
                let o = json_object(&m)?;
                out.push(Message {
                    sender: str_of(o, "sender")?,
                    content: str_of(o, "content")?,
                });
            }
            Some(out)
        }
    };
    let n = Notification {
        key,
        is_update,
        silent,
        flags: flags as i32,
        icon_hash,
        actions,
        is_clearable,
        app_name,
        post_time,
        block_contents,
        reply_id,
        ticker,
        messages,
        is_group_conversation_style,
        conversation_title,
        extra_title,
        extra_text,
    };
    wire(&phone::notification_packet(&n, UNKNOWN_SENDER)?)
}

/// Port of `tickerText`.
pub fn ticker_text(
    extra_title: Option<String>,
    extra_text: Option<String>,
    ticker_text: Option<String>,
) -> Result<String, String> {
    Ok(phone::ticker_text(
        extra_title.as_deref(),
        extra_text.as_deref(),
        ticker_text.as_deref(),
    ))
}

/// Port of `notificationReceived`.
pub fn notification_received(line: String) -> Result<Vec<String>, String> {
    Ok(match request(&parse(&line)?) {
        Request::Action { key, action } => vec!["action".into(), key, action],
        Request::SendAll => vec!["request".into()],
        Request::Cancel(id) => vec!["cancel".into(), id],
        Request::Reply { id, message } => vec!["reply".into(), id, message],
        Request::Nothing => vec![],
    })
}

/// Port of `notificationKey`.
pub fn notification_key(tag: Option<String>, id: i64, key: String) -> Result<String, String> {
    Ok(phone::notification_key(tag.as_deref(), id as i32, &key))
}

/// Port of `iconChecksum`.
pub fn icon_checksum(data: String) -> Result<String, String> {
    Ok(checksum(data.as_bytes()))
}

/// Port of `notificationRequestPacket`.
pub fn notification_request_packet() -> Result<String, String> {
    wire(&phone::notification_request_packet())
}

/// Port of `notificationShown`.
pub fn notification_shown(line: String) -> Result<Vec<String>, String> {
    Ok(match shown(&parse(&line)?) {
        None => vec![],
        Some(s) => vec![
            s.app_name,
            s.ticker,
            s.silent.to_string(),
            s.tag,
            s.int_id.to_string(),
        ],
    })
}

/// Port of `telephonyRun`.
pub fn telephony_run(events_json: String) -> Result<Vec<String>, String> {
    let mut t = Telephony::default();
    let mut sent = Vec::new();
    for e in json_array(&events_json)? {
        let o = json_object(&e)?;
        let event = CallEvent {
            state: str_of(o, "state")?,
            has_number: boolean(required(o, "hasNumber")?)?,
            number: str_of(o, "number")?,
            blocked: boolean(required(o, "blocked")?)?,
            contacts_allowed: boolean(required(o, "contacts")?)?,
            contact_name: str_of(o, "name")?,
            thumbnail: str_of(o, "thumbnail")?,
        };
        for np in t.on_receive(&event) {
            sent.push(wire(&np)?);
        }
    }
    Ok(sent)
}

/// Port of `connectivityPacket`.
pub fn connectivity_packet(states_json: String) -> Result<String, String> {
    let mut puts: Vec<(i32, SubscriptionState)> = Vec::new();
    for e in json_array(&states_json)? {
        let o = json_object(&e)?;
        let sub = int(required(o, "sub")?)?;
        let signal_strength = int(required(o, "signalStrength")?)?;
        let network_type = str_of(o, "networkType")?.ok_or("NullPointerException: null")?;
        let is_off = boolean(required(o, "isOff")?)?;
        let name = str_of(o, "name")?;
        let slot = int(required(o, "slot")?)?;
        puts.push((
            sub,
            SubscriptionState {
                signal_strength,
                network_type,
                is_off,
                name,
                slot,
            },
        ));
    }
    // `HashMap.put`: a repeated key keeps its place and takes the new value.
    let mut latest: Vec<(i32, SubscriptionState)> = Vec::new();
    for (k, s) in puts {
        match latest.iter_mut().find(|(p, _)| *p == k) {
            Some(slot) => slot.1 = s,
            None => latest.push((k, s)),
        }
    }
    let keys: Vec<i32> = latest.iter().map(|(k, _)| *k).collect();
    let order = java_int_hashmap_order(&keys);
    latest.sort_by_key(|(k, _)| order.iter().position(|o| o == k));
    let states = latest;
    wire(&phone::connectivity_packet(&states))
}

/// Port of `connectivityFromPacket`.
pub fn connectivity_from_packet(line: String) -> Result<Vec<String>, String> {
    Ok(phone::connectivity_from_packet(&parse(&line)?)?
        .into_iter()
        .map(|(k, t, s)| format!("{k}\u{0}{t}\u{0}{s}"))
        .collect())
}

/// Port of `networkTypeToString`.
pub fn network_type_to_string(network_type: i64) -> Result<String, String> {
    Ok(phone::network_type_to_string(network_type as i32).to_string())
}
