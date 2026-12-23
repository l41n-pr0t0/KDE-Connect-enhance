//! This device's identity, key and certificate, and the store of trusted devices.
//!
//! Ports `DeviceHelper.initializeDeviceId`, `RsaHelper.initialiseRsaKeys` (EC secp384r1) and
//! `SslHelper.initialiseCertificate`, plus `TrustedDevices` and `DeviceInfo.saveInSettings`,
//! with files in a config directory in place of SharedPreferences.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use klink_protocol::identity::{DeviceType, filter_name, valid_device_id};
use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, PKCS_ECDSA_P384_SHA384, SerialNumber};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct MyDeviceFile {
    device_id: String,
    device_name: String,
    device_type: String,
}

/// A paired device, as `DeviceInfo.saveInSettings` keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustedDevice {
    pub device_id: String,
    pub device_name: String,
    pub device_type: String,
    pub protocol_version: i32,
    /// The device's certificate, DER in base64.
    pub certificate: String,
}

impl TrustedDevice {
    pub fn certificate_der(&self) -> Option<Vec<u8>> {
        B64.decode(&self.certificate).ok()
    }
}

pub struct Config {
    dir: PathBuf,
    pub device_id: String,
    pub device_name: String,
    pub device_type: DeviceType,
    pub key_pem: String,
    pub cert_der: Vec<u8>,
}

impl Config {
    /// Loads this device's identity from `dir`, creating the id, key and certificate on
    /// first use, as the Android app does on first start.
    pub fn load_or_create(dir: &Path, name: Option<&str>) -> io::Result<Config> {
        fs::create_dir_all(dir.join("trusted"))?;
        let me_path = dir.join("device.json");
        let mut me: MyDeviceFile = match fs::read(&me_path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other)?,
            Err(_) => MyDeviceFile {
                device_id: String::new(),
                device_name: hostname(),
                device_type: "desktop".into(),
            },
        };
        if !valid_device_id(&me.device_id) {
            // DeviceHelper.initializeDeviceId: a UUID without its dashes.
            me.device_id = uuid::Uuid::new_v4().simple().to_string();
        }
        if let Some(name) = name {
            me.device_name = filter_name(name);
        }
        fs::write(&me_path, serde_json::to_vec_pretty(&me).map_err(io::Error::other)?)?;

        let key_path = dir.join("private_key.pem");
        let cert_path = dir.join("certificate.der");
        let key_pem = match fs::read_to_string(&key_path) {
            Ok(pem) => pem,
            Err(_) => {
                let key = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).map_err(io::Error::other)?;
                let pem = key.serialize_pem();
                fs::write(&key_path, &pem)?;
                let _ = fs::remove_file(&cert_path);
                pem
            }
        };
        // Private, and ssh ignores a key others can read (`browse`, ADR-023).
        #[cfg(unix)]
        let _ = fs::set_permissions(&key_path, std::os::unix::fs::PermissionsExt::from_mode(0o600));
        let cert_der = match fs::read(&cert_path) {
            Ok(der) if cert_common_name(&der).as_deref() == Some(me.device_id.as_str()) => der,
            _ => {
                let der = make_certificate(&me.device_id, &key_pem)?;
                fs::write(&cert_path, &der)?;
                der
            }
        };
        Ok(Config {
            dir: dir.to_path_buf(),
            device_id: me.device_id,
            device_name: me.device_name,
            device_type: DeviceType::from_name(&me.device_type),
            key_pem,
            cert_der,
        })
    }

    /// Saves a new name for this device in `device.json`; it is used from the next start.
    pub fn save_name(&self, name: &str) -> io::Result<String> {
        let path = self.dir.join("device.json");
        let mut me: MyDeviceFile = serde_json::from_slice(&fs::read(&path)?).map_err(io::Error::other)?;
        me.device_name = filter_name(name);
        if me.device_name.trim().is_empty() {
            return Err(io::Error::other("empty name"));
        }
        fs::write(&path, serde_json::to_vec_pretty(&me).map_err(io::Error::other)?)?;
        Ok(me.device_name)
    }

    fn trusted_path(&self, device_id: &str) -> Option<PathBuf> {
        valid_device_id(device_id).then(|| self.dir.join("trusted").join(format!("{device_id}.json")))
    }

    pub fn trusted(&self, device_id: &str) -> Option<TrustedDevice> {
        let bytes = fs::read(self.trusted_path(device_id)?).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn trusted_devices(&self) -> Vec<TrustedDevice> {
        let Ok(entries) = fs::read_dir(self.dir.join("trusted")) else {
            return Vec::new();
        };
        let mut list: Vec<TrustedDevice> = entries
            .filter_map(|e| fs::read(e.ok()?.path()).ok())
            .filter_map(|b| serde_json::from_slice(&b).ok())
            .collect();
        list.sort_by(|a, b| a.device_name.cmp(&b.device_name));
        list
    }

    pub fn save_trusted(&self, device: &TrustedDevice) -> io::Result<()> {
        let path =
            self.trusted_path(&device.device_id).ok_or_else(|| io::Error::other("invalid device id"))?;
        fs::write(path, serde_json::to_vec_pretty(device).map_err(io::Error::other)?)
    }

    pub fn remove_trusted(&self, device_id: &str) {
        if let Some(path) = self.trusted_path(device_id) {
            let _ = fs::remove_file(path);
        }
        let mut known = self.known_addresses();
        if known.remove(device_id).is_some() {
            self.save_known_addresses(&known);
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where each paired device was last reached directly (`addresses.json`), so it can be
    /// found again without a broadcast: on a network that drops them, or another network.
    pub fn known_addresses(&self) -> BTreeMap<String, KnownAddress> {
        fs::read(self.dir.join("addresses.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save_known_addresses(&self, known: &BTreeMap<String, KnownAddress>) {
        if let Ok(bytes) = serde_json::to_vec_pretty(known) {
            let _ = fs::write(self.dir.join("addresses.json"), bytes);
        }
    }

    /// Records a paired device's address; a port is kept when the new one is not known.
    pub fn remember_address(&self, device_id: &str, ip: IpAddr, port: Option<u16>) {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK.lock().unwrap();
        let mut known = self.known_addresses();
        let old_port = known.get(device_id).filter(|k| k.ip == ip).and_then(|k| k.port);
        let entry = KnownAddress { ip, port: port.or(old_port) };
        if known.get(device_id) != Some(&entry) {
            known.insert(device_id.to_string(), entry);
            self.save_known_addresses(&known);
        }
    }
}

/// A paired device's last direct address; the port is its TCP listener's, when known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownAddress {
    pub ip: IpAddr,
    pub port: Option<u16>,
}

pub fn encode_certificate(der: &[u8]) -> String {
    B64.encode(der)
}

fn hostname() -> String {
    let name = fs::read_to_string("/etc/hostname").unwrap_or_default();
    let name = filter_name(name.trim());
    if name.is_empty() { "Knit".into() } else { name }
}

/// `SslHelper.initialiseCertificate`: self-signed, CN = device id (the only field peers read), OU = O = Knit,
/// serial 1, valid from a year ago to ten years ahead.
fn make_certificate(device_id: &str, key_pem: &str) -> io::Result<Vec<u8>> {
    let key = KeyPair::from_pem(key_pem).map_err(io::Error::other)?;
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, device_id);
    dn.push(DnType::OrganizationalUnitName, "KLINK");
    dn.push(DnType::OrganizationName, "KLINK");
    params.distinguished_name = dn;
    params.serial_number = Some(SerialNumber::from(vec![1u8]));
    let today = time::OffsetDateTime::now_utc().replace_time(time::Time::MIDNIGHT);
    params.not_before = today - time::Duration::days(365);
    params.not_after = today + time::Duration::days(3650);
    let cert = params.self_signed(&key).map_err(io::Error::other)?;
    Ok(cert.der().to_vec())
}

/// `SslHelper.getCommonNameFromCertificate`.
pub fn cert_common_name(der: &[u8]) -> Option<String> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    let cn = cert.subject().iter_common_name().next()?;
    cn.as_str().ok().map(str::to_string)
}

/// The certificate's SubjectPublicKeyInfo, which is what Java's `publicKey.encoded` returns.
pub fn cert_public_key(der: &[u8]) -> Option<Vec<u8>> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    Some(cert.tbs_certificate.subject_pki.raw.to_vec())
}

/// `SslHelper.getCertificateHash`: SHA-256 of the certificate, as `aa:bb:...:`.
pub fn certificate_hash(der: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(der).iter().map(|b| format!("{b:02x}:")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_is_saved_for_the_next_start() {
        let dir = std::env::temp_dir().join(format!("klink-rename-{}", std::process::id()));
        let c = Config::load_or_create(&dir, Some("Old")).unwrap();
        assert_eq!(c.save_name("New desk").unwrap(), "New desk");
        assert!(c.save_name("   ").is_err());
        assert_eq!(Config::load_or_create(&dir, None).unwrap().device_name, "New desk");
        let _ = fs::remove_dir_all(dir);
    }
}
