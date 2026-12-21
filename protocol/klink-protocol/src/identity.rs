//! Who a device is (the identity packet sent first on every connection) and the pairing checks.

use crate::NetworkPacket;
use sha2::{Digest, Sha256};

pub const PROTOCOL_VERSION: i32 = 8;
pub const PACKET_TYPE_IDENTITY: &str = "kdeconnect.identity";
pub const PACKET_TYPE_PAIR: &str = "kdeconnect.pair";
/// In UTF-16 units, as the other apps count.
pub const MAX_DEVICE_NAME_LENGTH: usize = 32;
/// How far a pairing request's clock may be from ours.
const PAIR_TIMESTAMP_WINDOW_SECONDS: i64 = 1_800;

/// Unknown names read as desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceType {
    Phone,
    Tablet,
    Desktop,
    Laptop,
    Tv,
}

impl DeviceType {
    pub fn from_name(s: &str) -> Self {
        match s {
            "phone" => DeviceType::Phone,
            "tablet" => DeviceType::Tablet,
            "tv" => DeviceType::Tv,
            "laptop" => DeviceType::Laptop,
            _ => DeviceType::Desktop,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DeviceType::Phone => "phone",
            DeviceType::Tablet => "tablet",
            DeviceType::Tv => "tv",
            DeviceType::Laptop => "laptop",
            DeviceType::Desktop => "desktop",
        }
    }
}

/// A device name as shown: without quotes and punctuation, trimmed, at most 32 UTF-16 units.
pub fn filter_name(input: &str) -> String {
    let kept: String = input.chars().filter(|c| !"\"',;:.!?()[]<>".contains(*c)).collect();
    // The whitespace the other apps trim: Unicode spaces, \t to \r and \x1c to \x1f, not U+0085.
    let space = |c: char| c.is_whitespace() && c != '\u{85}' || ('\u{1c}'..='\u{1f}').contains(&c);
    let units: Vec<u16> = kept.trim_matches(space).encode_utf16().take(MAX_DEVICE_NAME_LENGTH).collect();
    String::from_utf16_lossy(&units)
}

/// 32 to 38 letters, digits, `_` or `-`.
pub fn valid_device_id(id: &str) -> bool {
    (32..=38).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceIdentity {
    pub id: String,
    pub name: String,
    pub device_type: DeviceType,
    pub protocol_version: i32,
    pub incoming_capabilities: Option<Vec<String>>,
    pub outgoing_capabilities: Option<Vec<String>>,
}

impl DeviceIdentity {
    pub fn to_identity_packet(&self) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_IDENTITY);
        np.set_string("deviceId", &self.id);
        np.set_string("deviceName", &self.name);
        np.set_int("protocolVersion", self.protocol_version);
        np.set_string("deviceType", self.device_type.name());
        np.set_string_set("incomingCapabilities", self.incoming_capabilities.as_deref().unwrap_or_default());
        np.set_string_set("outgoingCapabilities", self.outgoing_capabilities.as_deref().unwrap_or_default());
        np
    }

    pub fn from_identity_packet(np: &NetworkPacket) -> Self {
        DeviceIdentity {
            id: np.get_string("deviceId", ""),
            name: filter_name(&np.get_string("deviceName", "unknown")),
            device_type: DeviceType::from_name(&np.get_string("deviceType", "desktop")),
            protocol_version: np.get_int("protocolVersion", -1),
            incoming_capabilities: np.get_string_set("incomingCapabilities"),
            outgoing_capabilities: np.get_string_set("outgoingCapabilities"),
        }
    }

    /// An identity packet with a usable name and a well-formed id.
    pub fn is_valid_identity_packet(np: &NetworkPacket) -> bool {
        np.r#type == PACKET_TYPE_IDENTITY
            && !filter_name(&np.get_string("deviceName", "")).is_empty()
            && valid_device_id(&np.get_string("deviceId", ""))
    }
}

/// The 6-digit key both screens show while pairing: SHA-256 over the two certificates' public
/// keys (larger first) and, from protocol 8, the pairing timestamp. Both apps run this code.
pub fn verification_key_bytes(a: &[u8], b: &[u8], timestamp: Option<i64>) -> String {
    let hash = verification_hash(a, b, timestamp);
    let n = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]);
    format!("{:06}", n % 1_000_000)
}

/// The hash behind the key. KDE Connect shows its first 4 bytes as hex instead.
pub fn verification_hash(a: &[u8], b: &[u8], timestamp: Option<i64>) -> [u8; 32] {
    let (first, second) = if a < b { (b, a) } else { (a, b) };
    let mut hasher = Sha256::new();
    hasher.update(first);
    hasher.update(second);
    if let Some(ts) = timestamp {
        hasher.update(ts.to_string().as_bytes());
    }
    hasher.finalize().into()
}

/// Whether a pairing request's timestamp (seconds) is within half an hour of ours.
pub fn timestamp_accepted(pairing: i64, now: i64) -> bool {
    let w = PAIR_TIMESTAMP_WINDOW_SECONDS;
    pairing >= now.saturating_sub(w) && pairing <= now.saturating_add(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_ids() {
        assert_eq!(filter_name("  Navi's (Phone).  "), "Navis Phone");
        assert_eq!(filter_name(&"x".repeat(40)).len(), 32);
        assert!(valid_device_id("_0123456789abcdef0123456789abcde"));
        assert!(!valid_device_id("short"));
    }

    #[test]
    fn verification_key_is_symmetric() {
        let k = verification_key_bytes(&[1, 2], &[3], Some(5));
        assert_eq!(k, verification_key_bytes(&[3], &[1, 2], Some(5)));
        assert!(k.len() == 6 && k.bytes().all(|b| b.is_ascii_digit()));
    }
}
