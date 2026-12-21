//! The Rust port of the identity and pairing excerpts (`excerpts/DeviceIdentity.kt`) and their
//! facade `identityapi/IdentityApi.kt`: device name filtering, device id and identity packet
//! validation, the identity packet itself, and the pairing verification key.

#![forbid(unsafe_code)]

use api_rs::port::{NetworkPacket, kjson};

/// The identity and pairing logic, used by the facade below and by the CLI client.
pub mod identity {
    use super::{NetworkPacket, kjson};
    use sha2::{Digest, Sha256};

    pub const PROTOCOL_VERSION: i32 = 8;
    pub const PACKET_TYPE_IDENTITY: &str = "kdeconnect.identity";
    pub const PACKET_TYPE_PAIR: &str = "kdeconnect.pair";
    pub const MAX_DEVICE_NAME_LENGTH: usize = 32;
    const ALLOWED_TIMESTAMP_DIFFERENCE_SECONDS: i64 = 1_800;

    /// `DeviceType`: unknown names read as desktop.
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
                DeviceType::Tablet => "tablet",
                DeviceType::Phone => "phone",
                DeviceType::Tv => "tv",
                DeviceType::Laptop => "laptop",
                DeviceType::Desktop => "desktop",
            }
        }
    }

    /// `DeviceHelper.filterInvalidCharactersFromDeviceNameAndLimitLength`.
    pub fn filter_name(input: &str) -> String {
        let kept: Vec<u16> = input
            .encode_utf16()
            .filter(|&c| {
                !matches!(
                    u8::try_from(c),
                    Ok(b'"'
                        | b'\''
                        | b','
                        | b';'
                        | b':'
                        | b'.'
                        | b'!'
                        | b'?'
                        | b'('
                        | b')'
                        | b'['
                        | b']'
                        | b'<'
                        | b'>')
                )
            })
            .collect();
        let trimmed = kjson::kotlin_trim(&kept);
        String::from_utf16_lossy(&trimmed[..trimmed.len().min(MAX_DEVICE_NAME_LENGTH)])
    }

    /// `^[a-zA-Z0-9_-]{32,38}$`
    pub fn valid_device_id(id: &str) -> bool {
        (32..=38).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }

    /// The identity parts of `DeviceInfo`.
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
            np.set_string_set(
                "incomingCapabilities",
                self.incoming_capabilities.as_deref().unwrap_or_default(),
            );
            np.set_string_set(
                "outgoingCapabilities",
                self.outgoing_capabilities.as_deref().unwrap_or_default(),
            );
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

        pub fn is_valid_identity_packet(np: &NetworkPacket) -> bool {
            np.r#type == PACKET_TYPE_IDENTITY
                && !kjson::kotlin_is_blank(&filter_name(&np.get_string("deviceName", "")))
                && valid_device_id(&np.get_string("deviceId", ""))
        }
    }

    /// `PairingHandler.getVerificationKey` over the two encoded public keys.
    pub fn verification_key_bytes(a: &[u8], b: &[u8], timestamp: Option<i64>) -> String {
        let (first, second) = if a < b { (b, a) } else { (a, b) };
        let mut hasher = Sha256::new();
        hasher.update(first);
        hasher.update(second);
        if let Some(ts) = timestamp {
            hasher.update(ts.to_string().as_bytes());
        }
        let hash = hasher.finalize();
        // KLINK: 6 digits, easier to compare than hex; must match PairingHandler.humanReadableHash on the phone.
        let n = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]);
        format!("{:06}", n % 1_000_000)
    }

    pub fn timestamp_accepted(pairing: i64, now: i64) -> bool {
        let diff = ALLOWED_TIMESTAMP_DIFFERENCE_SECONDS;
        !(pairing < now.wrapping_sub(diff) || pairing > now.wrapping_add(diff))
    }
}

use identity::{
    DeviceIdentity, DeviceType, filter_name, timestamp_accepted, valid_device_id,
    verification_key_bytes,
};

/// `Character.digit(ch, 16)`.
fn hex_digit(c: u16) -> Option<i32> {
    match c {
        0x30..=0x39 => Some(i32::from(c - 0x30)),
        0x41..=0x46 => Some(i32::from(c - 0x41 + 10)),
        0x61..=0x66 => Some(i32::from(c - 0x61 + 10)),
        0xFF21..=0xFF26 => Some(i32::from(c - 0xFF21 + 10)),
        0xFF41..=0xFF46 => Some(i32::from(c - 0xFF41 + 10)),
        _ => kjson::kotlin_to_int(&String::from_utf16_lossy(&[c])).map(|v| v as i32),
    }
}

/// The facade's `hex()`: each pair through Kotlin's `toInt(16)`, then `toByte()`.
fn hex(s: &str) -> Result<Vec<u8>, String> {
    let units: Vec<u16> = s.encode_utf16().collect();
    if !units.len().is_multiple_of(2) {
        return Err("IllegalArgumentException: odd hex length".into());
    }
    units
        .chunks(2)
        .map(|pair| {
            let bad = || {
                format!(
                    "NumberFormatException: Invalid number format: '{}'",
                    String::from_utf16_lossy(pair)
                )
            };
            let value = match pair[0] {
                0x2d => -hex_digit(pair[1]).ok_or_else(bad)?,
                0x2b => hex_digit(pair[1]).ok_or_else(bad)?,
                c if c < 0x30 => return Err(bad()),
                c => hex_digit(c).ok_or_else(bad)? * 16 + hex_digit(pair[1]).ok_or_else(bad)?,
            };
            Ok(value as u8)
        })
        .collect()
}

fn parse(line: &str) -> Result<NetworkPacket, String> {
    NetworkPacket::unserialize(line).map_err(|e| e.to_string())
}

pub fn filter_device_name(input: String) -> Result<String, String> {
    Ok(filter_name(&input))
}

pub fn is_valid_device_id(device_id: String) -> Result<bool, String> {
    Ok(valid_device_id(&device_id))
}

pub fn device_type_name(s: String) -> Result<String, String> {
    Ok(DeviceType::from_name(&s).name().to_string())
}

pub fn accepts_identity(line: String) -> Result<bool, String> {
    match NetworkPacket::unserialize(&line) {
        Ok(np) => Ok(DeviceIdentity::is_valid_identity_packet(&np)),
        Err(e) if e.is_serialization_exception() => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

pub fn identity_packet(
    id: String,
    name: String,
    r#type: String,
    protocol_version: i64,
    incoming: Vec<String>,
    outgoing: Vec<String>,
) -> Result<String, String> {
    let identity = DeviceIdentity {
        id,
        name,
        device_type: DeviceType::from_name(&r#type),
        protocol_version: protocol_version as i32,
        incoming_capabilities: Some(incoming),
        outgoing_capabilities: Some(outgoing),
    };
    identity
        .to_identity_packet()
        .serialize_with_id(0)
        .map_err(|e| e.to_string())
}

pub fn peer_name(line: String) -> Result<String, String> {
    Ok(DeviceIdentity::from_identity_packet(&parse(&line)?).name)
}

pub fn peer_type(line: String) -> Result<String, String> {
    Ok(DeviceIdentity::from_identity_packet(&parse(&line)?)
        .device_type
        .name()
        .to_string())
}

pub fn peer_protocol_version(line: String) -> Result<i64, String> {
    Ok(i64::from(
        DeviceIdentity::from_identity_packet(&parse(&line)?).protocol_version,
    ))
}

pub fn peer_incoming_capabilities(line: String) -> Result<Option<Vec<String>>, String> {
    Ok(DeviceIdentity::from_identity_packet(&parse(&line)?).incoming_capabilities)
}

pub fn verification_key(
    public_key_a: String,
    public_key_b: String,
    timestamp: i64,
) -> Result<String, String> {
    Ok(verification_key_bytes(
        &hex(&public_key_a)?,
        &hex(&public_key_b)?,
        Some(timestamp),
    ))
}

pub fn verification_key_v7(public_key_a: String, public_key_b: String) -> Result<String, String> {
    Ok(verification_key_bytes(
        &hex(&public_key_a)?,
        &hex(&public_key_b)?,
        None,
    ))
}

pub fn pair_timestamp_accepted(
    pairing_timestamp: i64,
    current_timestamp: i64,
) -> Result<bool, String> {
    Ok(timestamp_accepted(pairing_timestamp, current_timestamp))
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
        let k1 = verification_key_bytes(&[1, 2], &[3], Some(5));
        let k2 = verification_key_bytes(&[3], &[1, 2], Some(5));
        assert_eq!(k1, k2);
        assert_eq!(k1.len(), 6);
        assert!(k1.bytes().all(|b| b.is_ascii_digit()));
    }
}
