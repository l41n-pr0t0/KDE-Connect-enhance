//! Browsing this device's files over SFTP: the packets, the password check and which paths the
//! shared folders make visible. SFTP paths are absolute with "/" as the root; relative paths
//! start at "/".

use crate::NetworkPacket;
use sha2::{Digest, Sha256};

pub const PACKET_TYPE_SFTP: &str = "kdeconnect.sftp";
pub const PACKET_TYPE_SFTP_REQUEST: &str = "kdeconnect.sftp.request";
pub const USER: &str = "kdeconnect";

pub fn wants_browsing(np: &NetworkPacket) -> bool {
    np.get_boolean("startBrowsing", false)
}

pub fn server_stopped_packet() -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
    np.set_boolean("serverRunning", false);
    np
}

pub fn error_packet(message: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
    np.set_string("errorMessage", message);
    np
}

/// Where to connect and which folders to show. One folder opens directly; several show under "/".
pub fn server_packet(
    local_ip: &str,
    port: i32,
    user: &str,
    password: &str,
    paths: &[String],
    path_names: &[String],
) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
    np.set_string("ip", local_ip);
    np.set_int("port", port);
    np.set_string("user", user);
    np.set_string("password", password);
    np.set_string("path", if paths.len() == 1 { &paths[0] } else { "/" });
    if !paths.is_empty() {
        np.set_string_list("multiPaths", paths);
        np.set_string_list("pathNames", path_names);
    }
    np
}

/// Keeps only the password's SHA-256 and compares in constant time.
pub struct PasswordAuthenticator {
    password_hash: [u8; 32],
}

impl PasswordAuthenticator {
    pub fn new(password: &str) -> Self {
        PasswordAuthenticator { password_hash: Sha256::digest(password).into() }
    }

    pub fn authenticate(&self, user: &str, password: &str) -> bool {
        let received: [u8; 32] = Sha256::digest(password).into();
        let differ = self.password_hash.iter().zip(received).fold(0, |acc, (a, b)| acc | (a ^ b));
        user == USER && differ == 0
    }
}

/// The path's names once `.` and `..` are applied; `..` at the root stays at the root.
fn names(path: &str) -> Vec<&str> {
    let mut names = Vec::new();
    for n in path.split('/') {
        match n {
            "" | "." => {}
            ".." => {
                names.pop();
            }
            n => names.push(n),
        }
    }
    names
}

/// The absolute, normal form: `a/./b/../c` is `/a/c`.
pub fn normalize(path: &str) -> String {
    format!("/{}", names(path).join("/"))
}

/// The shared folders strictly inside `path`, normalized.
pub fn storage_dirs_under(storage_dirs: &[String], path: &str) -> Vec<String> {
    let base = names(path);
    storage_dirs
        .iter()
        .map(|d| names(d))
        .filter(|d| d.len() > base.len() && d.starts_with(&base))
        .map(|d| format!("/{}", d.join("/")))
        .collect()
}

/// What a folder above the shared folders lists: each distinct next step towards them.
pub fn children_toward_storage(storage_dirs: &[String], dir: &str) -> Vec<String> {
    let base = names(dir);
    let mut children: Vec<String> = Vec::new();
    for d in storage_dirs.iter().map(|d| names(d)) {
        if d.len() > base.len() && d.starts_with(&base) {
            let child = format!("/{}", d[..=base.len()].join("/"));
            if !children.contains(&child) {
                children.push(child);
            }
        }
    }
    children
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(normalize("a/./b/../c/"), "/a/c");
        assert_eq!(normalize("/../.."), "/");
        let dirs = ["/home/u/Music".to_string(), "/home/u/Pictures/".to_string(), "/mnt/x".to_string()];
        assert_eq!(storage_dirs_under(&dirs, "/home"), ["/home/u/Music", "/home/u/Pictures"]);
        assert_eq!(children_toward_storage(&dirs, "/"), ["/home", "/mnt"]);
        assert!(storage_dirs_under(&dirs, "/home/u/Music").is_empty());
    }

    #[test]
    fn password() {
        let auth = PasswordAuthenticator::new("secret");
        assert!(auth.authenticate(USER, "secret"));
        assert!(!auth.authenticate(USER, "Secret"));
        assert!(!auth.authenticate("other", "secret"));
    }
}
