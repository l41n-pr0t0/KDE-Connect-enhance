//! The wave-1 plugins: `PingPlugin`, `BatteryPlugin` and `ClipboardPlugin`, with
//! `ClipboardListener` reduced to the client's own clipboard; what the other device sends is also
//! put on this computer's clipboard (`session::set_clipboard`).

use klink_protocol::NetworkPacket;
use klink_protocol::sftp;
use klink_protocol::share;

pub const PACKET_TYPE_PING: &str = "kdeconnect.ping";
pub const PACKET_TYPE_BATTERY: &str = "kdeconnect.battery";
pub const PACKET_TYPE_CLIPBOARD: &str = "kdeconnect.clipboard";
pub const PACKET_TYPE_CLIPBOARD_CONNECT: &str = "kdeconnect.clipboard.connect";

const COMMON: [&str; 4] =
    [PACKET_TYPE_PING, PACKET_TYPE_BATTERY, PACKET_TYPE_CLIPBOARD, PACKET_TYPE_CLIPBOARD_CONNECT];

/// `PluginFactory.incomingCapabilities` for the loaded plugins.
pub fn incoming_capabilities() -> Vec<String> {
    let more = [
        share::PACKET_TYPE_SHARE_REQUEST,
        share::PACKET_TYPE_SHARE_REQUEST_UPDATE,
        sftp::PACKET_TYPE_SFTP_REQUEST,
    ];
    let extra = crate::more::all();
    COMMON
        .iter()
        .chain(more.iter())
        .chain(extra.iter().flat_map(|p| p.incoming().iter()))
        .map(|s| s.to_string())
        .collect()
}

/// `PluginFactory.outgoingCapabilities` for the loaded plugins.
pub fn outgoing_capabilities() -> Vec<String> {
    let extra = crate::more::all();
    COMMON
        .iter()
        .chain([share::PACKET_TYPE_SHARE_REQUEST, sftp::PACKET_TYPE_SFTP].iter())
        .chain(extra.iter().flat_map(|p| p.outgoing().iter()))
        .map(|s| s.to_string())
        .collect()
}

/// `DeviceBatteryInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryInfo {
    pub current_charge: i32,
    pub is_charging: bool,
    pub threshold_event: i32,
}

impl BatteryInfo {
    pub fn from_packet(np: &NetworkPacket) -> Self {
        BatteryInfo {
            current_charge: np.get_int("currentCharge", -1),
            is_charging: np.get_boolean("isCharging", false),
            threshold_event: np.get_int("thresholdEvent", 0),
        }
    }

    pub fn to_packet(self) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_BATTERY);
        np.set_int("currentCharge", self.current_charge);
        np.set_boolean("isCharging", self.is_charging);
        np.set_int("thresholdEvent", self.threshold_event);
        np
    }
}

pub fn ping_packet(message: Option<&str>) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_PING);
    if let Some(message) = message {
        np.set_string("message", message);
    }
    np
}

/// `ClipboardListener`'s state.
#[derive(Debug, Default, Clone)]
pub struct Clipboard {
    pub current_content: Option<String>,
    pub current_html: Option<String>,
    pub update_timestamp: i64,
}

impl Clipboard {
    /// `setText`: a change that came from a peer. Observers are not told.
    pub fn set_text(&mut self, text: &str, now_millis: i64) {
        self.set_text_html(text, None, now_millis);
    }

    pub fn set_text_html(&mut self, text: &str, html: Option<&str>, now_millis: i64) {
        if self.current_content.as_deref() == Some(text) && self.current_html.as_deref() == html {
            return;
        }
        self.update_timestamp = now_millis;
        self.current_content = Some(text.to_string());
        self.current_html = html.map(str::to_string);
    }

    /// `onPrimaryClipChanged`: a local change. Returns true when observers are told, which
    /// makes every paired device's plugin `propagateClipboard`.
    pub fn local_change(&mut self, text: &str, now_millis: i64) -> bool {
        self.local_change_html(text, None, now_millis)
    }

    pub fn local_change_html(&mut self, text: &str, html: Option<&str>, now_millis: i64) -> bool {
        if self.current_content.as_deref() == Some(text) && (html.is_none() || self.current_html.as_deref() == html) {
            return false;
        }
        self.update_timestamp = now_millis;
        self.current_content = Some(text.to_string());
        self.current_html = html.map(str::to_string);
        true
    }

    /// `sendConnectPacket`, sent when the plugin loads for a device.
    pub fn connect_packet(&self) -> Option<NetworkPacket> {
        let content = self.current_content.as_deref()?;
        let mut np = NetworkPacket::new(PACKET_TYPE_CLIPBOARD_CONNECT);
        np.set_long("timestamp", self.update_timestamp);
        np.set_string("content", content);
        if let Some(html) = &self.current_html {
            np.set_string("html", html);
        }
        Some(np)
    }
}

/// `propagateClipboard`.
pub fn clipboard_packet(content: &str) -> NetworkPacket {
    clipboard_packet_with_html(content, None, false)
}

pub fn clipboard_packet_with_html(content: &str, html: Option<&str>, manual: bool) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_CLIPBOARD);
    np.set_string("content", content);
    if let Some(h) = html.filter(|s| !s.is_empty()) {
        np.set_string("html", h);
    }
    if manual {
        np.set_boolean("manual", true);
    }
    np
}

/// What a plugin did with a packet from a paired device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginEvent {
    /// `PingPlugin` shows a notification with this text.
    Ping(String),
    Battery(BatteryInfo),
    /// The clipboard was set to this text (with optional HTML and whether it was a manual send).
    Clipboard { content: String, html: Option<String>, manual: bool },
}

/// `Device.notifyPluginPacketReceived` for a paired device, over the loaded plugins.
pub fn packet_received(
    np: &NetworkPacket,
    clipboard: &mut Clipboard,
    now_millis: i64,
) -> Option<PluginEvent> {
    match np.r#type.as_str() {
        PACKET_TYPE_PING => {
            let message = if np.has("message") { np.get_string("message", "") } else { "Ping!".into() };
            Some(PluginEvent::Ping(message))
        }
        PACKET_TYPE_BATTERY => Some(PluginEvent::Battery(BatteryInfo::from_packet(np))),
        PACKET_TYPE_CLIPBOARD => {
            let content = np.get_string("content", "");
            let html = np.has("html").then(|| np.get_string("html", "")).filter(|s| !s.is_empty());
            let manual = np.get_boolean("manual", false);
            clipboard.set_text_html(&content, html.as_deref(), now_millis);
            Some(PluginEvent::Clipboard { content, html, manual })
        }
        PACKET_TYPE_CLIPBOARD_CONNECT => {
            let content = np.get_string("content", "");
            let html = np.has("html").then(|| np.get_string("html", "")).filter(|s| !s.is_empty());
            let packet_time = np.get_long("timestamp", -1);
            // A timestamp of 0 means unknown, so nothing changes.
            if packet_time == 0 || packet_time < clipboard.update_timestamp {
                return None;
            }
            if np.has("content") {
                clipboard.set_text_html(&content, html.as_deref(), now_millis);
                return Some(PluginEvent::Clipboard { content, html, manual: false });
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(np: &NetworkPacket) -> String {
        np.serialize_with_id(0).unwrap()
    }

    #[test]
    fn ping() {
        let mut cb = Clipboard::default();
        assert_eq!(packet_received(&ping_packet(None), &mut cb, 1), Some(PluginEvent::Ping("Ping!".into())));
        assert_eq!(
            packet_received(&ping_packet(Some("hi")), &mut cb, 1),
            Some(PluginEvent::Ping("hi".into()))
        );
        assert_eq!(wire(&ping_packet(None)), "{\"id\":0,\"type\":\"kdeconnect.ping\",\"body\":{}}\n");
    }

    #[test]
    fn battery() {
        let info = BatteryInfo { current_charge: 42, is_charging: true, threshold_event: 0 };
        assert_eq!(
            wire(&info.to_packet()),
            "{\"id\":0,\"type\":\"kdeconnect.battery\",\"body\":{\"currentCharge\":42,\"isCharging\":true,\"thresholdEvent\":0}}\n"
        );
        let mut cb = Clipboard::default();
        let np = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.battery","body":{"currentCharge":"7.9","isCharging":"TRUE"}}"#,
        )
        .unwrap();
        assert_eq!(
            packet_received(&np, &mut cb, 1),
            Some(PluginEvent::Battery(BatteryInfo {
                current_charge: 7,
                is_charging: true,
                threshold_event: 0
            }))
        );
    }

    #[test]
    fn clipboard_connect_rules() {
        let mut cb = Clipboard::default();
        assert!(cb.connect_packet().is_none());
        let connect = |ts: Option<i64>, content: Option<&str>| {
            let mut np = NetworkPacket::new(PACKET_TYPE_CLIPBOARD_CONNECT);
            if let Some(ts) = ts {
                np.set_long("timestamp", ts);
            }
            if let Some(c) = content {
                np.set_string("content", c);
            }
            np
        };
        assert_eq!(packet_received(&connect(Some(0), Some("a")), &mut cb, 100), None);
        assert_eq!(packet_received(&connect(None, Some("a")), &mut cb, 100), None);
        assert_eq!(
            packet_received(&connect(Some(5), Some("a")), &mut cb, 100),
            Some(PluginEvent::Clipboard { content: "a".into(), html: None, manual: false })
        );
        assert_eq!(cb.update_timestamp, 100);
        // Older than our last change: ignored.
        assert_eq!(packet_received(&connect(Some(99), Some("b")), &mut cb, 200), None);
        assert_eq!(packet_received(&connect(Some(100), None), &mut cb, 200), None);
        assert_eq!(cb.current_content.as_deref(), Some("a"));
        assert!(wire(&cb.connect_packet().unwrap()).contains("\"timestamp\":100,\"content\":\"a\""));
    }

    #[test]
    fn clipboard_changes() {
        let mut cb = Clipboard::default();
        assert!(cb.local_change("x", 5));
        assert!(!cb.local_change("x", 6));
        assert_eq!(cb.update_timestamp, 5);
        packet_received(&clipboard_packet("x"), &mut cb, 9);
        assert_eq!(cb.update_timestamp, 5);
        packet_received(&clipboard_packet("y"), &mut cb, 9);
        assert_eq!((cb.current_content.as_deref(), cb.update_timestamp), (Some("y"), 9));
    }
}
