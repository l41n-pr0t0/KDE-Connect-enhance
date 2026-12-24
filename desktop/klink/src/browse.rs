//! Browse the other device's files from here (ADR-023): the desktop side of the SFTP plugin
//! (`plugins/sftp/sftpplugin.cpp` and `mounter.cpp`), ported by reading. `browse <device>` asks
//! the device to start its SFTP server and mounts what it answers with sshfs, using the
//! desktop's options, in `$XDG_RUNTIME_DIR/klink/<device name>`. On Windows SSHFS-Win mounts them as a
//! drive.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use klink_protocol::NetworkPacket;
use klink_protocol::sftp::{PACKET_TYPE_SFTP, PACKET_TYPE_SFTP_REQUEST};

use crate::more::{Local, LocalMsg, Out, PairedDevice, Plugin, Target, json};

static KEY: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// This device's private key, offered to the SFTP server as the desktop does.
pub fn set_key_file(path: &Path) {
    *KEY.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.to_path_buf());
}

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(Browse::default())]
}

#[derive(Default)]
struct Browse {
    paired: Vec<PairedDevice>,
    /// Devices asked to start their server, whose answer is awaited.
    asked: HashSet<String>,
    mounts: HashMap<String, (PathBuf, Child)>,
    local: Option<Local>,
}

/// The mount watcher's answer: (device, mounted in time).
struct Mounted(String, bool);

#[cfg(not(windows))]
fn sshfs() -> Command {
    Command::new("sshfs")
}

/// SSHFS-Win's sshfs, which needs the ssh beside it.
#[cfg(windows)]
fn sshfs() -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let bin = std::env::var_os("ProgramFiles")
        .map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from)
        .join(r"SSHFS-Win\bin");
    let mut cmd = Command::new(bin.join("sshfs.exe"));
    cmd.env("PATH", &bin).creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// The last unused drive letter, as `X:\`; the first ones are for disks and USB sticks.
#[cfg(windows)]
fn free_drive() -> Option<PathBuf> {
    ('G'..='Z').rev().map(|c| PathBuf::from(format!(r"{c}:\"))).find(|d| !d.exists())
}

/// Where a device's files are mounted: its name, unless another paired device has the same one.
#[cfg_attr(windows, allow(dead_code))]
fn mount_point(base: &Path, paired: &[PairedDevice], id: &str) -> PathBuf {
    let name = paired.iter().find(|p| p.id == id).map_or("", |p| p.name.as_str());
    let clash = paired.iter().filter(|p| p.name == name).count() > 1;
    let name: String = if name.is_empty() || clash { id } else { name }
        .chars()
        .map(|c| if c == '/' || c.is_control() { '_' } else { c })
        .collect();
    base.join(if name == "." || name == ".." { id.to_string() } else { name })
}

#[cfg(not(windows))]
fn base_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from).join("klink")
}

/// `Mounter::onPacketReceived`'s sshfs arguments, for a reply with `user`, `port` and `path`.
fn sshfs_args(np: &NetworkPacket, ip: IpAddr, mount: &Path, key: Option<&Path>) -> Option<Vec<String>> {
    let user = np.get_string_or_null("user")?;
    let port = np.get_int_or_null("port").map(|p| p.to_string()).or_else(|| np.get_string_or_null("port"))?;
    let path = if np.has("multiPaths") { "/".to_string() } else { np.get_string_or_null("path")? };
    let host = if ip.is_ipv6() { format!("[{ip}]") } else { ip.to_string() };
    let at = mount.to_string_lossy().into_owned();
    // WinFsp takes `X:`, not `X:\`.
    #[cfg(windows)]
    let at = at.trim_end_matches('\\').to_string();
    let mut args = vec![format!("{user}@{host}:{path}"), at];
    args.extend(["-p", &port, "-s", "-f", "-F", "/dev/null"].map(String::from));
    let mut opt = |o: String| args.extend(["-o".to_string(), o]);
    if let Some(key) = key {
        opt(format!("IdentityFile={}", key.display()));
    }
    opt("StrictHostKeyChecking=no".into());
    opt("UserKnownHostsFile=/dev/null".into());
    // On Windows -1 is whoever mounts it.
    let (uid, gid) = ids();
    opt(format!("uid={uid}"));
    opt(format!("gid={gid}"));
    for o in ["reconnect", "ServerAliveInterval=30", "password_stdin"] {
        opt(o.into());
    }
    Some(args)
}

/// This process's uid and gid, from the owner of its /proc entry (unsafe code is forbidden).
#[cfg(unix)]
fn ids() -> (i64, i64) {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map_or((0, 0), |m| (m.uid().into(), m.gid().into()))
}

#[cfg(not(unix))]
fn ids() -> (i64, i64) {
    (-1, -1)
}

/// The device's folders as (name, path under the mount), from `multiPaths` and `pathNames`.
fn folders(np: &NetworkPacket, mount: &Path) -> Vec<(String, PathBuf)> {
    let at = |p: &str| mount.join(p.trim_start_matches('/'));
    match (np.get_string_list("multiPaths"), np.get_string_list("pathNames")) {
        (Some(paths), names) => {
            let names = names.unwrap_or_default();
            paths.iter().zip(names).map(|(p, n)| (n, at(p))).collect()
        }
        _ => vec![("All files".into(), mount.to_path_buf()), ("Camera pictures".into(), at("DCIM/Camera"))],
    }
}

#[cfg(windows)]
fn is_mounted(mount: &Path) -> bool {
    mount.is_dir()
}

#[cfg(not(windows))]
fn is_mounted(mount: &Path) -> bool {
    let want = mount.to_string_lossy().replace('\\', "\\134").replace(' ', "\\040").replace('\t', "\\011");
    std::fs::read_to_string("/proc/self/mountinfo")
        .is_ok_and(|s| s.lines().any(|l| l.split(' ').nth(4) == Some(want.as_str())))
}

/// The drive goes with the sshfs that made it.
#[cfg(windows)]
fn unmount(_mount: &Path, mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// `Mounter::unmount`: frees the mount point, then stops sshfs.
#[cfg(not(windows))]
fn unmount(mount: &Path, mut child: Child) {
    let run = |p: &str, flag: &str| {
        Command::new(p).arg(flag).arg(mount).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    // Lazy as a last resort: whatever just opened a new mount (a file indexer, say) keeps it busy.
    let _ = ["-u", "-uz"].iter().any(|flag| ["fusermount3", "fusermount"].iter().any(|p| run(p, flag)));
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir(mount);
}

fn request() -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SFTP_REQUEST);
    np.set_boolean("startBrowsing", true);
    np
}

impl Browse {
    fn stop(&mut self, id: &str) -> bool {
        self.asked.remove(id);
        let Some((mount, child)) = self.mounts.remove(id) else { return false };
        unmount(&mount, child);
        true
    }

    fn mount(&mut self, id: &str, np: &NetworkPacket) -> Out {
        let failed = |why: &str| Out::event(format!("browse-failed {id} {}", json(why)));
        let Some(ip) = self.paired.iter().find(|p| p.id == id).and_then(|p| p.address).or_else(|| {
            // shortcut: the `ip` field only when the link has no address (relay, Bluetooth); the desktop never uses it.
            np.get_string_or_null("ip")?.parse().ok()
        }) else {
            return failed("no address for the device");
        };
        #[cfg(not(windows))]
        let mount = mount_point(&base_dir(), &self.paired, id);
        #[cfg(windows)]
        let Some(mount) = free_drive() else { return failed("no free drive letter") };
        let key = KEY.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // SSHFS-Win's ssh refuses a key whose Windows permissions it cannot read as private: the
        // password in the phone's answer does there.
        let key = key.filter(|_| cfg!(not(windows)));
        let Some(args) = sshfs_args(np, ip, &mount, key.as_deref()) else {
            return failed("invalid sftp packet");
        };
        #[cfg(not(windows))]
        if let Err(e) = std::fs::create_dir_all(&mount) {
            return failed(&format!("{}: {e}", mount.display()));
        }
        let child = sshfs().args(&args).stdin(Stdio::piped()).stdout(Stdio::null()).spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) if cfg!(windows) => {
                return failed(&format!("cannot start sshfs: {e} (winget install SSHFS-Win.SSHFS-Win)"));
            }
            Err(e) => return failed(&format!("cannot start sshfs: {e}")),
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(stdin, "{}", np.get_string("password", ""));
        }
        self.mounts.insert(id.to_string(), (mount.clone(), child));
        if let Some(local) = self.local.clone() {
            let id = id.to_string();
            std::thread::spawn(move || {
                // `Mounter`'s 10 s timeout.
                let ok = (0..100).any(|_| {
                    let ok = is_mounted(&mount);
                    if !ok {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    ok
                });
                local.send(Mounted(id, ok));
            });
        }
        let mut out = Out::default();
        for (name, path) in folders(np, &self.mounts[id].0) {
            out.events.push(format!("browse-folder {id} {} {}", json(&name), json(&path.to_string_lossy())));
        }
        out
    }
}

impl Drop for Browse {
    fn drop(&mut self) {
        let ids: Vec<String> = self.mounts.keys().cloned().collect();
        for id in ids {
            self.stop(&id);
        }
    }
}

impl Plugin for Browse {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SFTP]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_SFTP_REQUEST]
    }
    fn start(&mut self, local: Local) {
        self.local = Some(local);
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        self.paired = paired.to_vec();
        let gone: Vec<String> =
            self.mounts.keys().filter(|id| !paired.iter().any(|p| &p.id == *id)).cloned().collect();
        for id in gone {
            self.stop(&id);
        }
    }
    fn unloaded(&mut self, device: &str) {
        self.stop(device);
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.has("serverRunning") {
            // `Mounter::restart`: the server stopped under a mount, so ask for a new one.
            if !np.get_boolean("serverRunning", true) && self.stop(device) {
                self.asked.insert(device.to_string());
                return Out::send(request());
            }
            return Out::default();
        }
        if let Some(e) = np.get_string_or_null("errorMessage") {
            self.stop(device);
            return Out::event(format!("browse-failed {device} {}", json(&e)));
        }
        // A reply nobody asked for, or after the mount timed out, is ignored, as on the desktop.
        if !self.asked.remove(device) {
            return Out::default();
        }
        self.stop(device);
        self.mount(device, np)
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        let Ok(m) = msg.downcast::<Mounted>() else { return Out::default() };
        let Mounted(id, ok) = *m;
        let Some((mount, child)) = self.mounts.get_mut(&id) else { return Out::default() };
        if ok {
            return Out::event(format!("browse-mounted {id} {}", json(&mount.to_string_lossy())));
        }
        let why = match child.try_wait() {
            Ok(Some(status)) => format!("sshfs finished with {status}"),
            _ => "device not responding".into(),
        };
        self.stop(&id);
        Out::event(format!("browse-failed {id} {}", json(&why)))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w == "mounted" {
            let mut ids: Vec<&String> = self.mounts.keys().collect();
            ids.sort();
            let ids: Vec<&str> = ids.into_iter().map(String::as_str).collect();
            return Some(Ok((Target::Local, Out::event(format!("mounted {}", ids.join(" ")).trim_end().to_string()))));
        }
        if w != "browse" && w != "unmount" {
            return None;
        }
        let q = rest.trim();
        let found: Vec<&PairedDevice> =
            self.paired.iter().filter(|p| p.id == q || p.name == q || p.id.starts_with(q)).collect();
        let id = match found.as_slice() {
            _ if q.is_empty() => return Some(Err(format!("usage: {w} <device>"))),
            [p] => p.id.clone(),
            [] => return Some(Err(format!("no paired device {q}"))),
            _ => return Some(Err(format!("ambiguous device {q}"))),
        };
        if w == "unmount" {
            let line = if self.stop(&id) {
                format!("browse-unmounted {id}")
            } else {
                format!("error not mounted {id}")
            };
            return Some(Ok((Target::Local, Out::event(line))));
        }
        self.stop(&id);
        self.asked.insert(id.clone());
        Some(Ok((Target::Device(id), Out::send(request()))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["browse <device> (mount its files with sshfs)", "unmount <device>", "mounted (devices whose files are mounted)"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, name: &str) -> PairedDevice {
        PairedDevice { id: id.into(), name: name.into(), address: None }
    }

    #[test]
    fn mount_points() {
        let base = Path::new("/run/k");
        let p = [dev("aa", "Pixel/8"), dev("bb", "Twin"), dev("cc", "Twin"), dev("dd", "..")];
        assert_eq!(mount_point(base, &p, "aa"), base.join("Pixel_8"));
        assert_eq!(mount_point(base, &p, "bb"), base.join("bb"));
        assert_eq!(mount_point(base, &p, "dd"), base.join("dd"));
        assert_eq!(mount_point(base, &p, "zz"), base.join("zz"));
    }

    #[test]
    fn sshfs_arguments() {
        let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
        np.set_string("user", "kdeconnect");
        np.set_int("port", 1739);
        np.set_string("path", "/storage/emulated/0");
        let ip: IpAddr = "fe80::1".parse().unwrap();
        let a = sshfs_args(&np, ip, Path::new("/m"), Some(Path::new("/k.pem"))).unwrap();
        assert_eq!(a[0], "kdeconnect@[fe80::1]:/storage/emulated/0");
        assert_eq!(a[1..5], ["/m", "-p", "1739", "-s"]);
        for o in ["IdentityFile=/k.pem", "StrictHostKeyChecking=no", "reconnect", "password_stdin"] {
            assert!(a.windows(2).any(|w| w[0] == "-o" && w[1] == o), "{o}");
        }
        np.set_string_list("multiPaths", &["/a".into()]);
        assert!(sshfs_args(&np, ip, Path::new("/m"), None).unwrap()[0].ends_with(":/"));
        assert!(sshfs_args(&NetworkPacket::new(PACKET_TYPE_SFTP), ip, Path::new("/m"), None).is_none());
    }

    #[test]
    fn folder_list() {
        let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
        assert_eq!(folders(&np, Path::new("/m"))[1].1, Path::new("/m/DCIM/Camera"));
        np.set_string_list("multiPaths", &["/storage/emulated/0".into(), "/sd".into()]);
        np.set_string_list("pathNames", &["Internal".into()]);
        assert_eq!(
            folders(&np, Path::new("/m")),
            vec![("Internal".into(), PathBuf::from("/m/storage/emulated/0"))]
        );
    }

    #[test]
    fn replies_only_when_asked() {
        let mut b = Browse::default();
        b.devices(&[dev("aa", "Phone")]);
        let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
        np.set_boolean("serverRunning", false);
        assert!(b.packet("aa", &np).events.is_empty());
        let (t, out) = b.command("browse", "Phone").unwrap().unwrap();
        assert_eq!(t, Target::Device("aa".into()));
        assert!(out.send[0].get_boolean("startBrowsing", false));
        let mut err = NetworkPacket::new(PACKET_TYPE_SFTP);
        err.set_string("errorMessage", "No storage");
        assert_eq!(b.packet("aa", &err).events, ["browse-failed aa \"No storage\""]);
        assert!(b.command("unmount", "a").unwrap().unwrap().1.events[0].starts_with("error not mounted"));
        assert_eq!(b.command("mounted", "").unwrap().unwrap().1.events[0], "mounted");
        assert!(b.command("browse", "x").unwrap().is_err());
        b.devices(&[dev("aa", "Galaxy S24"), dev("ab", "Pixel")]);
        assert_eq!(b.command("browse", " Galaxy S24 ").unwrap().unwrap().0, Target::Device("aa".into()));
        assert!(b.command("browse", "a").unwrap().is_err());
    }
}
