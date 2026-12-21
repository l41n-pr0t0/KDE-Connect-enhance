//! Phone features: notifications both ways, calls and the network signal.

use crate::{Map, NetworkPacket, Value};

pub const PACKET_TYPE_NOTIFICATION: &str = "kdeconnect.notification";
pub const PACKET_TYPE_NOTIFICATION_REQUEST: &str = "kdeconnect.notification.request";
pub const PACKET_TYPE_NOTIFICATION_REPLY: &str = "kdeconnect.notification.reply";
pub const PACKET_TYPE_NOTIFICATION_ACTION: &str = "kdeconnect.notification.action";
pub const PACKET_TYPE_TELEPHONY: &str = "kdeconnect.telephony";
pub const PACKET_TYPE_TELEPHONY_REQUEST_MUTE: &str = "kdeconnect.telephony.request_mute";
pub const PACKET_TYPE_CONNECTIVITY_REPORT: &str = "kdeconnect.connectivity_report";
pub const PACKET_TYPE_FINDMYPHONE_REQUEST: &str = "kdeconnect.findmyphone.request";

/// A notification gone from this device.
pub fn cancel_packet(id: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_NOTIFICATION);
    np.set_string("id", id);
    np.set_boolean("isCancel", true);
    np
}

/// A notification to show on the other device.
#[derive(Debug, Clone, Default)]
pub struct Notification {
    pub key: String,
    /// Updates of a notification already sent make no sound.
    pub is_update: bool,
    pub silent: bool,
    /// Buttons, by label.
    pub actions: Option<Vec<String>>,
    pub is_clearable: bool,
    pub app_name: String,
    /// Milliseconds since 1970.
    pub post_time: i64,
    /// Set when the notification takes a typed reply.
    pub reply_id: Option<String>,
    pub ticker: String,
    pub title: Option<String>,
    pub text: Option<String>,
}

pub fn notification_packet(n: &Notification) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_NOTIFICATION);
    np.set_json("actions", n.actions.as_ref().map(|a| a.as_slice().into()));
    np.set_string("id", &n.key);
    np.set_boolean("isClearable", n.is_clearable);
    np.set_string("appName", &n.app_name);
    np.set_string("time", &n.post_time.to_string());
    np.set_boolean("silent", n.silent);
    if let Some(id) = &n.reply_id {
        np.set_string("requestReplyId", id);
    }
    np.set_string("ticker", &n.ticker);
    if let Some(t) = &n.title {
        np.set_string("title", t);
    }
    if let Some(t) = &n.text {
        np.set_string("text", t);
    }
    np
}

/// One line for the notification: "title: text", whichever is there, else the app's ticker.
pub fn ticker_text(title: Option<&str>, text: Option<&str>, ticker: Option<&str>) -> String {
    let line = match (title, text) {
        (Some(t), Some(x)) if !x.is_empty() => format!("{t}: {x}"),
        (Some(t), _) => t.to_string(),
        (None, Some(x)) => x.to_string(),
        (None, None) => String::new(),
    };
    if line.is_empty() { ticker.unwrap_or_default().to_string() } else { line }
}

/// What the other device asks of our notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Action { key: String, action: String },
    SendAll,
    Cancel(String),
    Reply { id: String, message: String },
    Nothing,
}

pub fn request(np: &NetworkPacket) -> Request {
    if np.r#type == PACKET_TYPE_NOTIFICATION_ACTION {
        Request::Action { key: np.get_string("key", ""), action: np.get_string("action", "") }
    } else if np.get_boolean("request", false) {
        Request::SendAll
    } else if np.has("cancel") {
        Request::Cancel(np.get_string("cancel", ""))
    } else if np.has("requestReplyId") && np.has("message") {
        Request::Reply { id: np.get_string("requestReplyId", ""), message: np.get_string("message", "") }
    } else {
        Request::Nothing
    }
}

/// Asks the other device for all its notifications.
pub fn notification_request_packet() -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_NOTIFICATION_REQUEST);
    np.set_boolean("request", true);
    np
}

/// A notification from the other device, as we show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub app_name: String,
    pub ticker: String,
    pub silent: bool,
    pub tag: String,
    /// The id when it is a number, else 0.
    pub int_id: i32,
}

/// None unless the packet has a ticker, an app name and an id.
pub fn shown(np: &NetworkPacket) -> Option<Shown> {
    if !np.has("ticker") || !np.has("appName") || !np.has("id") {
        return None;
    }
    let id = np.get_string("id", "");
    Some(Shown {
        app_name: np.get_string("appName", ""),
        ticker: np.get_string("ticker", ""),
        silent: np.get_boolean("silent", false),
        int_id: id.parse().unwrap_or(0),
        tag: format!("kdeconnectId:{id}"),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CallState {
    #[default]
    Idle,
    Ringing,
    Offhook,
}

impl CallState {
    /// Android's `EXTRA_STATE` names.
    pub fn from_extra(state: Option<&str>) -> CallState {
        match state {
            Some("RINGING") => CallState::Ringing,
            Some("OFFHOOK") => CallState::Offhook,
            _ => CallState::Idle,
        }
    }
}

/// A change of the phone's call state.
#[derive(Debug, Clone, Default)]
pub struct CallEvent {
    pub state: Option<String>,
    /// Android sends each change twice, once without the number: only the one with it counts.
    pub has_number: bool,
    pub number: Option<String>,
    pub blocked: bool,
    /// Whether contact names may be shared.
    pub contacts_allowed: bool,
    pub contact_name: Option<String>,
    pub thumbnail: Option<String>,
}

/// Turns call state changes into telephony packets: ringing, talking, and when the call ends,
/// the last packet again as cancelled, plus a missed call if it was never answered.
#[derive(Debug, Default)]
pub struct Telephony {
    last_state: CallState,
    last_packet: Option<NetworkPacket>,
}

impl Telephony {
    pub fn on_receive(&mut self, e: &CallEvent) -> Vec<NetworkPacket> {
        let state = CallState::from_extra(e.state.as_deref());
        if !e.has_number || state == self.last_state {
            return Vec::new();
        }
        self.last_state = state;
        if e.blocked {
            return Vec::new();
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
        let mut sent = Vec::new();
        match state {
            CallState::Ringing | CallState::Offhook => {
                np.set_string("event", if state == CallState::Ringing { "ringing" } else { "talking" });
                sent.push(np.clone());
            }
            CallState::Idle => {
                let Some(last) = self.last_packet.as_mut() else { return sent };
                last.set_string("isCancel", "true");
                sent.push(last.clone());
                if last.get_string("event", "") == "ringing" {
                    np.set_string("event", "missedCall");
                    for key in ["phoneNumber", "contactName"] {
                        if let Some(v) = last.get_string_or_null(key) {
                            np.set_string(key, &v);
                        }
                    }
                    sent.push(np.clone());
                }
            }
        }
        self.last_packet = Some(np);
        sent
    }
}

/// One SIM's network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionState {
    /// 0 to 4 bars.
    pub signal_strength: i32,
    pub network_type: String,
    pub is_off: bool,
    pub name: Option<String>,
    /// The SIM slot, or -1 when unknown.
    pub slot: i32,
}

/// The signal of every SIM that is on, keyed by subscription id in ascending order.
pub fn connectivity_packet(states: &[(i32, SubscriptionState)]) -> NetworkPacket {
    let mut on: Vec<&(i32, SubscriptionState)> = states.iter().filter(|(_, s)| !s.is_off).collect();
    on.sort_by_key(|(sub, _)| *sub);
    let mut strengths = Map::new();
    for (sub, s) in on {
        let mut o = Map::new();
        o.insert("networkType".into(), s.network_type.as_str().into());
        o.insert("signalStrength".into(), s.signal_strength.into());
        if let Some(n) = &s.name {
            o.insert("name".into(), n.as_str().into());
        }
        if s.slot >= 0 {
            o.insert("slot".into(), s.slot.into());
        }
        strengths.insert(sub.to_string(), Value::Object(o));
    }
    let mut np = NetworkPacket::new(PACKET_TYPE_CONNECTIVITY_REPORT);
    np.set_json("signalStrengths", Some(Value::Object(strengths)));
    np
}

/// (subscription, network type, signal strength) for each SIM; entries missing either value are skipped.
pub fn connectivity_from_packet(np: &NetworkPacket) -> Result<Vec<(String, String, i32)>, String> {
    if np.r#type != PACKET_TYPE_CONNECTIVITY_REPORT {
        return Err("not a connectivity report".into());
    }
    let Some(map) = np.get_json_object("signalStrengths") else { return Ok(Vec::new()) };
    let scalar = |v: Option<&Value>| match v {
        Some(Value::String(s)) => Some(s.clone()),
        Some(v @ (Value::Number(_) | Value::Bool(_))) => Some(v.to_string()),
        _ => None,
    };
    Ok(map
        .iter()
        .filter_map(|(sub, v)| {
            let network_type = scalar(v.get("networkType"))?;
            let strength = scalar(v.get("signalStrength"))?.parse().ok()?;
            Some((sub.clone(), network_type, strength))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missed_call() {
        let mut t = Telephony::default();
        let event = |state: &str| CallEvent {
            state: Some(state.into()),
            has_number: true,
            number: Some("123".into()),
            ..CallEvent::default()
        };
        assert_eq!(t.on_receive(&event("RINGING"))[0].get_string("event", ""), "ringing");
        let ended = t.on_receive(&event("IDLE"));
        assert_eq!(ended[0].get_string("isCancel", ""), "true");
        assert_eq!(ended[1].get_string("event", ""), "missedCall");
        assert_eq!(ended[1].get_string("contactName", ""), "123");
    }

    #[test]
    fn connectivity_round_trip() {
        let sim = |n: i32| SubscriptionState {
            signal_strength: n,
            network_type: "LTE".into(),
            is_off: false,
            name: None,
            slot: -1,
        };
        let np = connectivity_packet(&[(2, sim(3)), (1, sim(4))]);
        assert_eq!(
            connectivity_from_packet(&np).unwrap(),
            [("1".into(), "LTE".into(), 4), ("2".into(), "LTE".into(), 3)]
        );
    }
}
