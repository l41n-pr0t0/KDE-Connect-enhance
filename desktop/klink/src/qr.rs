//! QR-code pairing (`knit://pair?...`): carries the desktop's current local/VPN IPs, port, TLS
//! certificate SHA-256 fingerprint, a single-use short-lived token, and optional `klink-relay`
//! settings so a phone pairs in one scan without discovery broadcasts or comparing 6 digits.

use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;

use klink_protocol::identity::valid_device_id;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// How long a generated QR pairing token stays valid (2 minutes).
pub const TOKEN_TTL_MS: i64 = 120_000;
/// Tolerance for slight clock skew between phone and computer.
pub const CLOCK_SKEW_MS: i64 = 30_000;
const MAX_IPS: usize = 6;
const RELAY_FILE: &str = "relay.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayInfo {
    pub address: String,
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrPayload {
    pub device_id: String,
    pub ips: Vec<String>,
    pub port: u16,
    /// Lowercase hex SHA-256 of the desktop's DER certificate (64 chars).
    pub fingerprint: String,
    pub token: String,
    pub expires_at: i64,
    pub relay: Option<RelayInfo>,
}

pub fn cert_fingerprint_hex(der: &[u8]) -> String {
    Sha256::digest(der).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn fresh_token() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn load_relay(dir: &Path) -> Option<RelayInfo> {
    let bytes = std::fs::read(dir.join(RELAY_FILE)).ok()?;
    let info: RelayInfo = serde_json::from_slice(&bytes).ok()?;
    (!info.address.trim().is_empty() && !info.group.is_empty()).then_some(info)
}

pub fn save_relay(dir: &Path, info: &RelayInfo) -> io::Result<()> {
    let bytes = serde_json::to_vec(info).map_err(io::Error::other)?;
    crate::clips::write_private(&dir.join(RELAY_FILE), &bytes)
}

pub fn clear_relay(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(RELAY_FILE));
}

fn is_cgnat(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..=127).contains(&b)
}

/// Non-loopback, non-link-local interface addresses, preferring LAN and VPN IPv4 addresses.
pub fn local_ips() -> Vec<String> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else { return Vec::new() };
    let mut ranked: Vec<(u8, String)> = Vec::new();
    for iface in ifaces {
        let ip = iface.addr.ip();
        let rank = match ip {
            IpAddr::V4(v4) if v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() => continue,
            IpAddr::V4(v4) if v4.is_private() => 0,
            IpAddr::V4(v4) if is_cgnat(v4) => 1, // Tailscale / WireGuard overlay ranges
            IpAddr::V4(_) => 2,
            IpAddr::V6(v6) if v6.is_loopback() || v6.is_unspecified() || v6.is_unicast_link_local() => continue,
            IpAddr::V6(_) => 3,
        };
        let s = ip.to_string();
        if !ranked.iter().any(|(_, existing)| existing == &s) {
            ranked.push((rank, s));
        }
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().take(MAX_IPS).map(|(_, ip)| ip).collect()
}

fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':' | b',') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn pct_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

impl QrPayload {
    pub fn encode(&self) -> String {
        let mut s = format!(
            "knit://pair?v=1&id={}&ips={}&port={}&fp={}&tok={}&exp={}",
            pct_encode(&self.device_id),
            pct_encode(&self.ips.join(",")),
            self.port,
            self.fingerprint,
            self.token,
            self.expires_at,
        );
        if let Some(relay) = &self.relay {
            s.push_str(&format!("&relay={}&group={}", pct_encode(&relay.address), pct_encode(&relay.group)));
            if let Some(key) = relay.key.as_deref().filter(|k| !k.is_empty()) {
                s.push_str(&format!("&rkey={}", pct_encode(key)));
            }
        }
        s
    }

    pub fn parse(uri: &str, now_ms: i64) -> Result<Self, String> {
        let query = uri
            .trim()
            .strip_prefix("knit://pair?")
            .ok_or_else(|| "not a Knit pairing QR code".to_string())?;
        let mut v = None;
        let mut device_id = None;
        let mut ips = Vec::new();
        let mut port = None;
        let mut fingerprint = None;
        let mut token = None;
        let mut expires_at = None;
        let mut relay_addr = None;
        let mut relay_group = None;
        let mut relay_key = None;

        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, raw_val) = pair.split_once('=').ok_or("bad QR parameter")?;
            let val = pct_decode(raw_val).ok_or("bad QR encoding")?;
            match k {
                "v" => v = Some(val),
                "id" => device_id = Some(val),
                "ips" => {
                    ips = val
                        .split(',')
                        .map(str::trim)
                        .filter(|s| s.parse::<IpAddr>().is_ok())
                        .take(MAX_IPS)
                        .map(str::to_string)
                        .collect();
                }
                "port" => port = val.parse::<u16>().ok(),
                "fp" => fingerprint = Some(val.to_ascii_lowercase()),
                "tok" => token = Some(val.to_ascii_lowercase()),
                "exp" => expires_at = val.parse::<i64>().ok(),
                "relay" if !val.is_empty() => relay_addr = Some(val),
                "group" if !val.is_empty() => relay_group = Some(val),
                "rkey" if !val.is_empty() => relay_key = Some(val),
                _ => {}
            }
        }

        if v.as_deref() != Some("1") {
            return Err("unsupported QR version".into());
        }
        let device_id = device_id.filter(|id| valid_device_id(id)).ok_or("invalid device id in QR")?;
        let port = port.filter(|&p| p > 0).ok_or("invalid port in QR")?;
        let fingerprint = fingerprint
            .filter(|f| f.len() == 64 && f.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("invalid certificate fingerprint in QR")?;
        let token = token
            .filter(|t| (16..=128).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("invalid token in QR")?;
        let expires_at = expires_at.ok_or("missing expiry in QR")?;
        if now_ms > expires_at + CLOCK_SKEW_MS {
            return Err("QR code expired — refresh it on the computer".into());
        }
        let relay = match (relay_addr, relay_group) {
            (Some(address), Some(group)) => Some(RelayInfo { address, group, key: relay_key }),
            (None, None) => None,
            _ => return Err("incomplete relay settings in QR".into()),
        };
        if ips.is_empty() && relay.is_none() {
            return Err("no reachable address or relay in QR".into());
        }
        Ok(QrPayload { device_id, ips, port, fingerprint, token, expires_at, relay })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_with_and_without_relay() {
        let base = QrPayload {
            device_id: "0123456789abcdef0123456789abcdef".into(),
            ips: vec!["192.168.1.42".into(), "100.64.0.9".into(), "fd00::1".into()],
            port: 1716,
            fingerprint: "a".repeat(64),
            token: "b".repeat(32),
            expires_at: 200_000,
            relay: None,
        };
        let enc = base.encode();
        assert_eq!(QrPayload::parse(&enc, 100_000).unwrap(), base);

        let with_relay = QrPayload {
            relay: Some(RelayInfo {
                address: "relay.example.org:1780".into(),
                group: "home & studio!".into(),
                key: Some("s3cr=t/k+y".into()),
            }),
            ..base
        };
        let enc2 = with_relay.encode();
        assert_eq!(QrPayload::parse(&enc2, 100_000).unwrap(), with_relay);
        assert!(QrPayload::parse(&enc2, 200_000 + CLOCK_SKEW_MS + 1).is_err(), "expired");
    }

    #[test]
    fn rejects_bad_uris_and_constant_time_checks() {
        assert!(QrPayload::parse("https://example.com", 0).is_err());
        assert!(QrPayload::parse("knit://pair?v=2&id=abc", 0).is_err());
        assert!(constant_time_eq("abc123", "abc123"));
        assert!(!constant_time_eq("abc123", "abc124"));
        assert!(!constant_time_eq("abc", "abcd"));
    }

    #[test]
    fn saves_and_loads_relay_privately() {
        let dir = std::env::temp_dir().join(format!("klink-qr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let info = RelayInfo { address: "1.2.3.4:1780".into(), group: "grp".into(), key: Some("k".into()) };
        save_relay(&dir, &info).unwrap();
        assert_eq!(load_relay(&dir), Some(info));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join(RELAY_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
