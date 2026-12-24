//! The phone's photos and wallpaper in the Knit window (ADR-066). The computer asks, the phone
//! app answers from Android's media list; the core only carries it:
//!
//! - A page of the newest photos and videos after a given one: one packet with the list, and as
//!   its payload all small pictures (JPEG) one after the other.
//! - One photo large enough for the window. The original goes as an ordinary shared file.
//! - The wallpaper, with a key, so that it only travels when it has changed.
//!
//! The computer keeps them in `photos/<device>` in the config folder, readable only by this user:
//! pictures for a day, the wallpaper until the device is unpaired or stops sharing it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use klink_protocol::NetworkPacket;
use serde_json::{Value, json};

use crate::clips::write_private;
use crate::lan::IncomingPayload;
use crate::more::{Out, PairedDevice, Plugin, Target, json as quoted, word};

pub const PACKET_TYPE_PHOTOS: &str = "kdeconnect.klink.photos";
pub const PACKET_TYPE_PHOTOS_REQUEST: &str = "kdeconnect.klink.photos.request";

/// A page of small pictures, one large one or a wallpaper is far below this.
const MAX_PAYLOAD: u64 = 32 * 1024 * 1024;
/// The kinds that can be asked for alone.
const KINDS: [&str; 2] = ["camera", "screenshots"];
const USAGE: &str = "usage: photos <device> [camera|screenshots] [<at> <id>]";
const KEEP: Duration = Duration::from_secs(24 * 3600);

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    // The variable is for e2e/photos.sh, which has no Android.
    if cfg!(target_os = "android") || std::env::var_os("KLINK_PHOTOS_PHONE").is_some() {
        vec![Box::new(Phone)]
    } else {
        vec![Box::new(Computer)]
    }
}

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Where the pictures go. Those of the last run are dropped.
pub fn load(config: &Path) {
    let dir = DIR.get_or_init(|| config.join("photos"));
    for d in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        tidy(&d.path(), Duration::ZERO);
    }
}

fn folder(device: &str) -> Option<PathBuf> {
    // The id becomes a folder's name.
    klink_protocol::identity::valid_device_id(device).then(|| DIR.get().map(|d| d.join(device)))?
}

/// Deletes the pictures older than `age`; the wallpaper stays.
fn tidy(dir: &Path, age: Duration) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() >= age);
        if old && !f.file_name().to_string_lossy().starts_with("wallpaper-") {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    write_private(path, bytes)
}

/// The wallpaper kept in `dir`: its key and its file.
fn wallpaper(dir: &Path) -> Option<(String, PathBuf)> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|f| {
        let key = f.file_name().to_str()?.strip_prefix("wallpaper-")?.strip_suffix(".jpg")?.to_string();
        Some((key, f.path()))
    })
}

/// A key becomes part of a file's name.
fn valid_key(key: &str) -> bool {
    (1..=64).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn wallpaper_line(device: &str) -> String {
    let file = folder(device).and_then(|d| wallpaper(&d));
    format!("wallpaper {device} {}", file.map_or("-".into(), |(_, f)| quoted(&f.to_string_lossy())))
}

fn request(body: Value) -> NetworkPacket {
    packet_of(PACKET_TYPE_PHOTOS_REQUEST, &body)
}

fn packet_of(r#type: &str, body: &Value) -> NetworkPacket {
    let mut np = NetworkPacket::new(r#type);
    for (k, v) in body.as_object().into_iter().flatten() {
        np.set_json(k, Some(v.clone()));
    }
    np
}

fn ask_wallpaper(device: &str) -> NetworkPacket {
    let have = folder(device).and_then(|d| wallpaper(&d)).map_or(String::new(), |(k, _)| k);
    request(json!({ "want": "wallpaper", "have": have }))
}

/// Saves what the phone sent; returns the line that tells the window.
fn receive(device: &str, dir: &Path, np: &NetworkPacket, bytes: &[u8]) -> io::Result<String> {
    let bad = |what: &str| io::Error::other(what.to_string());
    match np.get_string("kind", "").as_str() {
        "page" => {
            let first = !np.has("at");
            if first {
                tidy(dir, KEEP);
            }
            let (mut items, mut rest) = (Vec::new(), bytes);
            for p in np.get_json_array("items").unwrap_or_default() {
                let (Some(id), Some(at)) = (p["id"].as_u64(), p["at"].as_u64()) else { return Err(bad("a photo without an id")) };
                let len = usize::try_from(p["len"].as_u64().unwrap_or(0)).unwrap_or(usize::MAX);
                let (jpeg, after) = rest.split_at_checked(len).ok_or_else(|| bad("the photos did not arrive whole"))?;
                rest = after;
                let file = dir.join(format!("{id}-{at}.jpg"));
                if len > 0 {
                    save(&file, jpeg)?;
                }
                items.push(json!({
                    "id": id, "at": at, "day": p["day"].as_i64().unwrap_or(0), "name": p["name"].as_str().unwrap_or(""), "video": p["video"] == true,
                    "file": (len > 0).then(|| file.to_string_lossy().into_owned()),
                }));
            }
            let mut page = json!({
                "first": first, "more": np.get_boolean("more", false), "items": items,
                "only": np.get_string("only", ""), "today": np.get_long("today", 0),
            });
            if np.has("error") {
                page["error"] = np.get_string("error", "").into();
            }
            Ok(format!("photos {device} {page}"))
        }
        "view" => {
            let id = np.get_long("id", -1);
            if id < 0 || bytes.is_empty() {
                return Ok(format!("photo {device} {id} -"));
            }
            let file = dir.join(format!("{id}-view.jpg"));
            save(&file, bytes)?;
            Ok(format!("photo {device} {id} {}", quoted(&file.to_string_lossy())))
        }
        "wallpaper" => {
            let key = np.get_string("key", "");
            let old = wallpaper(dir);
            if !bytes.is_empty() {
                if !valid_key(&key) {
                    return Err(bad("a wallpaper with a bad key"));
                }
                save(&dir.join(format!("wallpaper-{key}.jpg")), bytes)?;
            }
            // No picture and no key: the phone shares none any more.
            if let Some((_, file)) = old.filter(|(k, _)| *k != key) {
                std::fs::remove_file(file)?;
            }
            Ok(wallpaper_line(device))
        }
        _ => Err(bad("unknown kind")),
    }
}

async fn received(device: String, np: NetworkPacket, payload: Option<IncomingPayload>) {
    use tokio::io::AsyncReadExt;
    let line = async {
        let mut bytes = Vec::new();
        if let Some(p) = payload {
            crate::share::copy_until_closed(&mut p.take(MAX_PAYLOAD), &mut bytes).await?;
            if np.payload_size() >= 0 && bytes.len() as i64 != np.payload_size() {
                return Err(io::Error::other("it did not arrive whole"));
            }
        }
        let dir = folder(&device).ok_or_else(|| io::Error::other("no config folder"))?;
        receive(&device, &dir, &np, &bytes)
    }
    .await;
    crate::core::emit(line.unwrap_or_else(|e| format!("photos-failed {device} {}", quoted(&e.to_string()))));
}

/// The side with the window.
struct Computer;

impl Plugin for Computer {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_PHOTOS]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_PHOTOS_REQUEST]
    }
    fn loaded(&mut self, device: &str) -> Vec<NetworkPacket> {
        vec![ask_wallpaper(device)]
    }
    /// An unpaired device leaves nothing behind.
    fn devices(&mut self, paired: &[PairedDevice]) {
        for d in DIR.get().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            if !paired.iter().any(|p| d.file_name() == p.id.as_str()) {
                let _ = std::fs::remove_dir_all(d.path());
            }
        }
    }
    fn take_payload(&mut self, device: &str, np: &NetworkPacket, payload: IncomingPayload) -> Option<IncomingPayload> {
        tokio::spawn(received(device.into(), np.clone(), Some(payload)));
        None
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.get_string("kind", "") == "changed" {
            return match np.get_string("what", "").as_str() {
                "wallpaper" => Out::send(ask_wallpaper(device)),
                _ => Out::event(format!("photos-changed {device}")),
            };
        }
        if !np.has_payload() {
            tokio::spawn(received(device.into(), np.clone(), None));
        }
        Out::default()
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let (device, rest) = word(rest);
        let to = |body| Some(Ok((Target::Device(device.into()), Out::send(request(body)))));
        let number = |s: &str| s.trim().parse::<u64>().ok();
        match w {
            "wallpaper" => Some(Ok((Target::Local, Out::event(wallpaper_line(device))))),
            "photos" if !device.is_empty() => {
                let mut ask = json!({ "want": "page" });
                let (only, after) = word(rest);
                let rest = if KINDS.contains(&only) {
                    ask["only"] = only.into();
                    after
                } else {
                    rest
                };
                let (at, id) = word(rest);
                match (number(at), number(id)) {
                    (Some(at), Some(id)) => (ask["at"], ask["id"]) = (at.into(), id.into()),
                    _ if rest.is_empty() => {}
                    _ => return Some(Err(USAGE.into())),
                }
                to(ask)
            }
            "photo-view" | "photo-save" => match number(rest) {
                Some(id) => to(json!({ "want": if w == "photo-view" { "view" } else { "save" }, "id": id })),
                None => Some(Err(format!("usage: {w} <device> <id>"))),
            },
            "photos" => Some(Err(USAGE.into())),
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &["photos <device> [camera|screenshots] [<at> <id>]   (the newest ones, or those before that one)", "photo-view <device> <id>", "photo-save <device> <id>", "wallpaper <device>"]
    }
}

/// The phone: the app has the photos, and answers `photos-want` with `photos-push`.
struct Phone;

impl Plugin for Phone {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_PHOTOS_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_PHOTOS]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let want = np.get_string("want", "");
        let mut ask = json!({ "want": want });
        match want.as_str() {
            "page" => {
                if np.has("at") {
                    ask["at"] = np.get_long("at", 0).into();
                    ask["id"] = np.get_long("id", 0).into();
                }
                if np.has("only") {
                    ask["only"] = np.get_string("only", "").into();
                }
            }
            "view" | "save" => ask["id"] = np.get_long("id", -1).into(),
            "wallpaper" => ask["have"] = np.get_string("have", "").into(),
            _ => return Out::default(),
        }
        Out::event(format!("photos-want {device} {ask}"))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "photos-push" => {
                let (device, rest) = word(rest);
                let (file, body) = word(rest);
                let Ok(body) = serde_json::from_str::<Value>(body) else {
                    return Some(Err("usage: photos-push <device> <file|-> <json>".into()));
                };
                let np = packet_of(PACKET_TYPE_PHOTOS, &body);
                let out = if file == "-" { Out::send(np) } else { Out { files: vec![(np, file.into())], ..Out::default() } };
                Some(Ok((Target::Device(device.into()), out)))
            }
            "photos-changed" => {
                let np = packet_of(PACKET_TYPE_PHOTOS, &json!({ "kind": "changed", "what": rest.trim() }));
                Some(Ok((Target::AllPaired, Out { broadcast: vec![np], ..Out::default() })))
            }
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &["photos-push <device> <file|-> <json>", "photos-changed photos|wallpaper"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: &str = "0123456789abcdef0123456789abcdef";

    fn answer(body: &Value) -> NetworkPacket {
        packet_of(PACKET_TYPE_PHOTOS, body)
    }

    #[test]
    fn the_phone_hears_what_the_window_asks() {
        for (line, heard) in [
            ("photos pc", r#"photos-want pc {"want":"page"}"#),
            ("photos pc 170 12", r#"photos-want pc {"want":"page","at":170,"id":12}"#),
            ("photos pc camera", r#"photos-want pc {"want":"page","only":"camera"}"#),
            ("photos pc screenshots 170 12", r#"photos-want pc {"want":"page","at":170,"id":12,"only":"screenshots"}"#),
            ("photo-view pc 12", r#"photos-want pc {"want":"view","id":12}"#),
            ("photo-save pc 12", r#"photos-want pc {"want":"save","id":12}"#),
        ] {
            let (w, rest) = word(line);
            let (target, out) = Computer.command(w, rest).unwrap().unwrap();
            assert_eq!(target, Target::Device("pc".into()));
            assert_eq!(Phone.packet("pc", &out.send[0]).events, [heard]);
        }
        for bad in ["photos", "photos pc x", "photo-view pc", "photo-save pc ../x"] {
            let (w, rest) = word(bad);
            assert!(Computer.command(w, rest).unwrap().is_err(), "{bad}");
        }
    }

    #[test]
    fn pages_views_and_wallpapers_become_files() {
        let config = std::env::temp_dir().join(format!("klink-photos-{}", std::process::id()));
        load(&config);
        let dir = folder(DEVICE).unwrap();
        assert!(folder("../../etc").is_none());

        let page = answer(&json!({ "kind": "page", "more": true, "items": [
            { "id": 9, "at": 200, "name": "a \"b\".jpg", "len": 3 },
            { "id": 8, "at": 100, "name": "c.mp4", "video": true, "len": 0 },
        ]}));
        let line = receive(DEVICE, &dir, &page, b"one").unwrap();
        let v: Value = serde_json::from_str(line.strip_prefix(&format!("photos {DEVICE} ")).unwrap()).unwrap();
        assert!(v["first"] == true && v["more"] == true && v["items"][1]["video"] == true && v["items"][1]["file"].is_null());
        assert_eq!(std::fs::read(v["items"][0]["file"].as_str().unwrap()).unwrap(), b"one");
        assert!(receive(DEVICE, &dir, &page, b"on").is_err(), "cut short");
        let huge = answer(&json!({ "kind": "page", "items": [{ "id": 1, "at": 1, "len": u64::MAX }] }));
        assert!(receive(DEVICE, &dir, &huge, b"").is_err());
        let refused = receive(DEVICE, &dir, &answer(&json!({ "kind": "page", "error": "no-access" })), b"").unwrap();
        assert!(refused.contains(r#""error":"no-access""#));

        assert!(receive(DEVICE, &dir, &answer(&json!({ "kind": "view", "id": 9 })), b"big").unwrap().ends_with("9-view.jpg\""));
        assert_eq!(receive(DEVICE, &dir, &answer(&json!({ "kind": "view", "id": 9 })), b"").unwrap(), format!("photo {DEVICE} 9 -"));

        let wall = |key: &str, bytes: &[u8]| receive(DEVICE, &dir, &answer(&json!({ "kind": "wallpaper", "key": key })), bytes);
        assert!(wall("w1", b"red").unwrap().ends_with("wallpaper-w1.jpg\""));
        assert_eq!(ask_wallpaper(DEVICE).get_string("have", ""), "w1");
        assert!(wall("w1", b"").unwrap().ends_with("wallpaper-w1.jpg\""), "still the same one");
        assert!(wall("w2", b"blue").unwrap().ends_with("wallpaper-w2.jpg\""));
        assert!(!dir.join("wallpaper-w1.jpg").exists());
        assert!(wall("../x", b"no").is_err());
        load(&config);
        assert!(!dir.join("9-200.jpg").exists() && dir.join("wallpaper-w2.jpg").exists());
        assert_eq!(wall("", b"").unwrap(), format!("wallpaper {DEVICE} -"));

        Computer.devices(&[]);
        assert!(!dir.exists(), "unpaired: gone");
        std::fs::remove_dir_all(config).ok();
    }
}
