//! This computer's files on the phone (ADR-067), the other way round from [crate::browse]. The
//! phone asks for a folder's list or for one file; a file comes as an ordinary shared one.
//!
//! Only what is in the user's home folder, and nothing hidden: that is where keys, passwords and
//! programs' settings are. A link that leads there or out of the home folder is refused too.

use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use klink_protocol::NetworkPacket;
use klink_protocol::share::PACKET_TYPE_SHARE_REQUEST;
use serde_json::{Value, json};

use crate::control::text_arg;
use crate::more::{Local, LocalMsg, Out, Plugin, Target, json as quoted, word};

pub const PACKET_TYPE_FILES: &str = "kdeconnect.klink.files";
pub const PACKET_TYPE_FILES_REQUEST: &str = "kdeconnect.klink.files.request";

/// Entries of one folder that are sent; the phone says when there are more.
const MOST: usize = 2000;

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    // The variable is for e2e/files.sh, which has no Android.
    if cfg!(target_os = "android") || std::env::var_os("KLINK_FILES_PHONE").is_some() {
        vec![Box::new(Phone)]
    } else {
        vec![Box::new(Computer::default())]
    }
}

fn hidden_name(name: &str) -> bool {
    name.starts_with('.')
}

/// Windows marks hidden and system files instead of naming them so.
#[cfg(windows)]
fn hidden(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    std::fs::symlink_metadata(path).map_or(true, |m| m.file_attributes() & HIDDEN_OR_SYSTEM != 0)
}
#[cfg(not(windows))]
fn hidden(_: &Path) -> bool {
    false
}

/// Where a path of the phone's leads, if it may go there. `home` has no links in it.
fn resolve(home: &Path, asked: &str) -> Option<PathBuf> {
    let asked = Path::new(asked);
    if !asked.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let real = home.join(asked).canonicalize().ok()?;
    let mut at = home.to_path_buf();
    for c in real.strip_prefix(home).ok()?.components() {
        at.push(c);
        if hidden_name(&c.as_os_str().to_string_lossy()) || hidden(&at) {
            return None;
        }
    }
    Some(real)
}

/// Folders first, then by name; and whether some were left out.
fn list(home: &Path, asked: &str) -> Option<(Vec<Value>, bool)> {
    let folder = resolve(home, asked)?;
    let mut found: Vec<(bool, String, u64, u64)> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|e| {
            // A name that is not text cannot be asked for.
            let name = e.file_name().into_string().ok()?;
            let path = if asked.is_empty() { name.clone() } else { format!("{asked}/{name}") };
            let m = resolve(home, &path)?.metadata().ok()?;
            let at = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            (m.is_dir() || m.is_file()).then(|| (!m.is_dir(), name, m.len(), at))
        })
        .collect();
    found.sort_by_cached_key(|(file, name, ..)| (*file, name.to_lowercase()));
    let more = found.len() > MOST;
    found.truncate(MOST);
    let items = found.into_iter().map(|(file, name, size, at)| {
        if file { json!({ "name": name, "size": size, "at": at }) } else { json!({ "name": name, "dir": true }) }
    });
    Some((items.collect(), more))
}

fn packet_of(r#type: &str, body: &Value) -> NetworkPacket {
    let mut np = NetworkPacket::new(r#type);
    for (k, v) in body.as_object().into_iter().flatten() {
        np.set_json(k, Some(v.clone()));
    }
    np
}

/// What the phone gets for `want` (`list` or `get`) and `path`.
fn answer(home: &Path, want: &str, path: &str) -> Out {
    let body = match want {
        "get" => match resolve(home, path).filter(|p| p.is_file()) {
            Some(file) => {
                let mut np = NetworkPacket::new(PACKET_TYPE_SHARE_REQUEST);
                np.set_string("filename", path.rsplit('/').next().unwrap_or(path));
                return Out { files: vec![(np, file)], ..Out::default() };
            }
            None => json!({ "path": path, "want": want, "error": "unreadable" }),
        },
        _ => match list(home, path) {
            Some((items, more)) => json!({ "path": path, "want": want, "items": items, "more": more }),
            None => json!({ "path": path, "want": want, "error": "unreadable" }),
        },
    };
    Out::send(packet_of(PACKET_TYPE_FILES, &body))
}

/// The side with the files.
#[derive(Default)]
struct Computer {
    local: Option<Local>,
}

/// An answer that is ready, and the device it is for.
struct Ready(String, Out);

impl Plugin for Computer {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_FILES_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_FILES]
    }
    fn start(&mut self, local: Local) {
        self.local = Some(local);
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let (want, path) = (np.get_string("want", ""), np.get_string("path", ""));
        let (Some(local), device) = (self.local.clone(), device.to_string()) else { return Out::default() };
        // Away from the service's own thread: a network folder can take its time.
        std::thread::spawn(move || {
            let home = std::env::home_dir().and_then(|h| h.canonicalize().ok());
            let out = home.map_or_else(
                || Out::send(packet_of(PACKET_TYPE_FILES, &json!({ "path": path, "want": want, "error": "unreadable" }))),
                |home| answer(&home, &want, &path),
            );
            local.send(Ready(device, out));
        });
        Out::default()
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        let Ok(ready) = msg.downcast::<Ready>() else { return Out::default() };
        let Ready(device, out) = *ready;
        Out { device: Some(device), ..out }
    }
    fn command(&mut self, _: &str, _: &str) -> Option<Result<(Target, Out), String>> {
        None
    }
    fn usage(&self) -> &'static [&'static str] {
        &[]
    }
}

/// The phone: the app asks with `files` and `file-get`, and gets `files <device> <json>`.
struct Phone;

impl Plugin for Phone {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_FILES]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_FILES_REQUEST]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let mut body = json!({
            "path": np.get_string("path", ""), "want": np.get_string("want", ""),
            "items": np.get_json_array("items").unwrap_or_default(), "more": np.get_boolean("more", false),
        });
        if np.has("error") {
            body["error"] = np.get_string("error", "").into();
        }
        Out::event(format!("files {device} {body}"))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let want = match w {
            "files" => "list",
            "file-get" => "get",
            _ => return None,
        };
        let (device, path) = word(rest);
        if device.is_empty() {
            return Some(Err(format!("usage: {w} <device> {}", quoted("path"))));
        }
        let np = packet_of(PACKET_TYPE_FILES_REQUEST, &json!({ "want": want, "path": text_arg(path) }));
        Some(Ok((Target::Device(device.into()), Out::send(np))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["files <device> \"<folder>\"   (in the computer's home folder; \"\" is that one)", "file-get <device> \"<file>\""]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_in_the_home_folder_and_not_hidden() {
        let base = std::env::temp_dir().join(format!("klink-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("home/Pictures/b")).unwrap();
        std::fs::create_dir_all(base.join("home/.ssh")).unwrap();
        for f in ["secret", "home/.ssh/id", "home/.env", "home/Pictures/a é.jpg", "home/Pictures/Z.png"] {
            std::fs::write(base.join(f), "123").unwrap();
        }
        let home = base.join("home").canonicalize().unwrap();
        #[cfg(unix)]
        for (to, link) in [("../secret", "out"), (".ssh", "keys"), ("Pictures", "pics")] {
            std::os::unix::fs::symlink(to, home.join(link)).unwrap();
        }

        for bad in ["..", "../secret", "/etc/passwd", ".ssh", ".ssh/id", ".env", "Pictures/../.env", "./.env", "nothing", "out", "keys", "keys/id"] {
            assert!(resolve(&home, bad).is_none(), "{bad}");
            let out = answer(&home, "get", bad);
            assert!(out.files.is_empty() && out.send[0].get_string("error", "") == "unreadable", "{bad}");
        }
        let names = |path: &str| list(&home, path).unwrap().0.iter().map(|i| i["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(names("Pictures"), ["b", "a é.jpg", "Z.png"]);
        assert_eq!(names(""), if cfg!(unix) { vec!["pics", "Pictures"] } else { vec!["Pictures"] });
        assert!(answer(&home, "get", "Pictures").files.is_empty(), "a folder is not a file");
        let out = answer(&home, "get", "Pictures/a é.jpg");
        assert_eq!(out.files[0].0.get_string("filename", ""), "a é.jpg");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_phone_asks_and_hears() {
        let (target, out) = Phone.command("files", "pc \"a \\\"b\\\"\"").unwrap().unwrap();
        assert_eq!(target, Target::Device("pc".into()));
        assert_eq!((out.send[0].get_string("want", ""), out.send[0].get_string("path", "")), ("list".into(), "a \"b\"".into()));
        assert!(Phone.command("file-get", "").unwrap().is_err());
        let np = packet_of(PACKET_TYPE_FILES, &json!({ "path": "x", "want": "list", "error": "unreadable" }));
        assert!(Phone.packet("pc", &np).events[0].contains(r#""error":"unreadable""#));
    }
}
