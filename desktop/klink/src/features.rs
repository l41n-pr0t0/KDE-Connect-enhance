//! Features turned off per paired device (the phone's Plugins grid). An off feature's packets
//! are dropped both ways: `Link::send` and `Core::packet_received` ask [allowed]. Kept in
//! `features.json` in the config folder: `{ "<device>": ["clipboard", ...] }`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Feature key → the packet types it covers (a type matches itself and `type.*`).
pub const FEATURES: &[(&str, &[&str])] = &[
    ("remote-input", &["kdeconnect.mousepad"]),
    // The TV remote sends Remote input's packets: its switch only hides the tile on the phone.
    ("tv", &[]),
    ("presentation", &["kdeconnect.presenter"]),
    ("drawing", &["kdeconnect.digitizer"]),
    ("gamepad", &["kdeconnect.klink.gamepad"]),
    ("run-command", &["kdeconnect.runcommand"]),
    // Windows only: Linux unlocks with a Run command.
    ("unlock", &["kdeconnect.klink.unlock"]),
    // Media's page has the volume too.
    ("media", &["kdeconnect.mpris", "kdeconnect.systemvolume"]),
    ("sound", &["kdeconnect.klink.sound"]),
    ("monitor", &["kdeconnect.klink.monitor"]),
    ("mirror", &["kdeconnect.klink.usb"]),
    ("share", &["kdeconnect.share"]),
    ("files", &["kdeconnect.sftp"]),
    ("photos", &["kdeconnect.klink.photos"]),
    // This computer's files on the phone; "files" is the way round.
    ("computer-files", &["kdeconnect.klink.files"]),
    ("sync", &["kdeconnect.klink.sync"]),
    ("clipboard", &["kdeconnect.clipboard", "kdeconnect.klink.clipboard"]),
    ("notifications", &["kdeconnect.notification"]),
    ("sms", &["kdeconnect.sms"]),
    ("calls", &["kdeconnect.telephony"]),
    ("contacts", &["kdeconnect.contacts"]),
    ("find", &["kdeconnect.findmyphone"]),
    // The phone's battery and signal, as the device card shows them. Ping is not here: it is a
    // Run command button.
    ("battery", &["kdeconnect.battery", "kdeconnect.connectivity_report"]),
];

struct State {
    file: Option<PathBuf>,
    off: BTreeMap<String, BTreeSet<String>>,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State { file: None, off: BTreeMap::new() }))
}

/// Reads `features.json` from the config folder; a missing or broken file means all on.
pub fn load(dir: &Path) {
    let file = dir.join("features.json");
    let off =
        std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    *state().lock().unwrap() = State { file: Some(file), off };
}

fn feature_of(packet_type: &str) -> Option<&'static str> {
    FEATURES.iter().find_map(|(key, types)| {
        types
            .iter()
            .any(|t| packet_type == *t || packet_type.strip_prefix(t).is_some_and(|r| r.starts_with('.')))
            .then_some(*key)
    })
}

/// Whether a packet of this type may go to or come from this device.
pub fn allowed(device: &str, packet_type: &str) -> bool {
    let Some(key) = feature_of(packet_type) else { return true };
    !state().lock().unwrap().off.get(device).is_some_and(|s| s.contains(key))
}

/// The features a device cannot do: it announced none of their packet types (a Windows computer
/// without the sound plugin, say). A device that announced nothing is taken to do everything.
pub fn missing(caps: Option<Vec<&str>>) -> Vec<&'static str> {
    let Some(caps) = caps else { return vec![] };
    let has: BTreeSet<&str> = caps.into_iter().filter_map(feature_of).collect();
    let has = |k: &str| has.contains(k) || (k == "tv" && has.contains("remote-input"));
    FEATURES.iter().map(|(k, _)| *k).filter(|k| !has(k)).collect()
}

/// `features <device> off=[...] missing=[...]` for the phone.
pub fn line(device: &str, missing: &[&str]) -> String {
    let s = state().lock().unwrap();
    let off: Vec<&String> = s.off.get(device).map(|s| s.iter().collect()).unwrap_or_default();
    let json = |v: &[&str]| serde_json::to_string(v).unwrap_or_default();
    format!(
        "features {device} off={} missing={}",
        json(&off.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
        json(missing)
    )
}

/// Turns a feature on or off for a device and saves the list.
pub fn set(device: &str, key: &str, on: bool) -> Result<(), String> {
    if !FEATURES.iter().any(|(k, _)| *k == key) {
        let keys: Vec<&str> = FEATURES.iter().map(|(k, _)| *k).collect();
        return Err(format!("unknown feature {key} (one of {})", keys.join(" ")));
    }
    let mut s = state().lock().unwrap();
    let set = s.off.entry(device.to_string()).or_default();
    if on {
        set.remove(key);
    } else {
        set.insert(key.to_string());
    }
    if set.is_empty() {
        s.off.remove(device);
    }
    if let Some(file) = &s.file {
        let json = serde_json::to_string_pretty(&s.off).map_err(|e| e.to_string())?;
        std::fs::write(file, json).map_err(|e| format!("cannot save {}: {e}", file.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_features_drop_their_packets_only() {
        let dir = std::env::temp_dir().join(format!("klink-features-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        load(&dir);
        assert!(allowed("d1", "kdeconnect.clipboard"));
        set("d1", "clipboard", false).unwrap();
        assert!(!allowed("d1", "kdeconnect.clipboard"));
        assert!(!allowed("d1", "kdeconnect.clipboard.connect"));
        assert!(allowed("d2", "kdeconnect.clipboard"), "other devices keep it");
        assert!(allowed("d1", "kdeconnect.ping"));
        assert!(allowed("d1", "kdeconnect.pair"), "pairing is never a feature");
        assert!(allowed("d1", "kdeconnect.smsx"), "a prefix alone does not match");
        assert_eq!(line("d1", &["sound"]), r#"features d1 off=["clipboard"] missing=["sound"]"#);
        let caps =
            vec!["kdeconnect.presenter", "kdeconnect.klink.usb.request", "kdeconnect.mousepad.request"];
        let gone = missing(Some(caps));
        assert!(
            !gone.contains(&"presentation") && !gone.contains(&"mirror") && !gone.contains(&"remote-input")
        );
        assert!(!gone.contains(&"tv"), "the TV remote comes with remote input");
        assert!(missing(Some(vec!["kdeconnect.presenter"])).contains(&"tv"));
        set("d1", "tv", false).unwrap();
        assert!(allowed("d1", "kdeconnect.mousepad.request"), "off TV remote keeps remote input");
        set("d1", "tv", true).unwrap();
        assert!(gone.contains(&"sound") && gone.contains(&"clipboard"));
        assert!(missing(None).is_empty(), "nothing announced: nothing hidden");
        load(&dir);
        assert!(!allowed("d1", "kdeconnect.clipboard"), "saved for the next start");
        set("d1", "clipboard", true).unwrap();
        assert!(allowed("d1", "kdeconnect.clipboard"));
        assert!(set("d1", "nope", false).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux {
    #[test]
    fn a_linux_computer_misses_only_the_windows_unlock() {
        let (i, o) = (crate::plugins::incoming_capabilities(), crate::plugins::outgoing_capabilities());
        let caps = i.iter().chain(&o).map(String::as_str).collect();
        assert_eq!(super::missing(Some(caps)), ["unlock"]);
    }
}

#[cfg(all(test, windows))]
mod windows {
    #[test]
    fn a_windows_computer_misses_the_second_monitor_and_undriven_gamepads() {
        let (i, o) = (crate::plugins::incoming_capabilities(), crate::plugins::outgoing_capabilities());
        let caps = i.iter().chain(&o).map(String::as_str).collect();
        let missing = if crate::gamepad::available() { vec!["monitor"] } else { vec!["gamepad", "monitor"] };
        assert_eq!(super::missing(Some(caps)), missing);
    }
}
