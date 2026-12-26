//! The desktop session this client serves, when it runs as a systemd user service (ADR-032).
//!
//! A user service can start at login before the desktop has shared its display, D-Bus address
//! and PATH with systemd. Then everything it opens on screen fails: scrcpy ("No available video
//! device"), the clipboard, notifications, typing, run commands, the pointer overlay. So it
//! watches for the desktop and, once it is there, exits to be restarted by systemd
//! (`Restart=on-failure`), which starts it again with the desktop's environment.

#[cfg(unix)]
use std::io::Write;
use std::process::Command;
#[cfg(unix)]
use std::process::Stdio;
use std::time::Duration;

/// Exit status asking systemd for the restart; any failure status does.
pub(crate) const RESTART: i32 = 75;

/// Whether `systemctl --user show-environment` output has a display.
pub fn has_display(env: &str) -> bool {
    env.lines().any(|l| l.starts_with("WAYLAND_DISPLAY=") || l.starts_with("DISPLAY="))
}

fn own_display() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some()
}

/// Under systemd (`INVOCATION_ID` set) and without a display: waits for the desktop, then exits
/// for the restart. Started from `main`.
pub fn watch() {
    if std::env::var_os("INVOCATION_ID").is_none() || own_display() {
        return;
    }
    let _ = std::thread::Builder::new().name("session-watch".into()).spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(3));
            let Ok(out) = Command::new("systemctl").args(["--user", "show-environment"]).output() else {
                return;
            };
            if has_display(&String::from_utf8_lossy(&out.stdout)) {
                crate::core::emit("session-joined restarting with the desktop's display".into());
                crate::mirror::shutdown();
                std::process::exit(RESTART);
            }
        }
    });
}

/// Puts text (with optional `HTML Format` representation) on this computer's clipboard (Windows).
#[cfg(windows)]
pub fn set_clipboard_html(text: &str, html: Option<&str>) -> Result<(), String> {
    if let Some(html) = html.filter(|h| !h.is_empty())
        && crate::clips::own_copy_html(text, html).is_ok()
    {
        return Ok(());
    }
    set_clipboard(text)
}

/// Puts text on this computer's clipboard (Windows).
#[cfg(windows)]
pub fn set_clipboard(text: &str) -> Result<(), String> {
    crate::clips::own_copy(|c| c.set_text(text))
}

/// Puts a PNG file on this computer's clipboard.
#[cfg(windows)]
pub fn set_clipboard_image(png: &std::path::Path) -> Result<(), String> {
    let png = std::fs::read(png).map_err(|e| format!("clipboard: {e}"))?;
    let image = crate::clips::from_png(&png)?;
    crate::clips::own_copy(|c| c.set_image(image))
}

/// Puts a PNG file on this computer's clipboard.
#[cfg(unix)]
pub fn set_clipboard_image(png: &std::path::Path) -> Result<(), String> {
    let png = std::fs::read(png).map_err(|e| format!("clipboard: {e}"))?;
    copy(&png, &["--type", "image/png"], &["-t", "image/png"])
}

/// Puts text (and `text/html` alongside plain text on Wayland) on this computer's clipboard.
#[cfg(unix)]
pub fn set_clipboard_html(text: &str, html: Option<&str>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if let Some(html) = html.filter(|h| !h.is_empty())
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
    {
        use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
        let sources = vec![
            MimeSource { source: Source::Bytes(text.as_bytes().to_vec().into()), mime_type: MimeType::Text },
            MimeSource {
                source: Source::Bytes(html.as_bytes().to_vec().into()),
                mime_type: MimeType::Specific("text/html".into()),
            },
        ];
        let mut opts = Options::new();
        opts.foreground(true);
        if let Ok(prepared) = opts.prepare_copy_multi(sources) {
            std::thread::spawn(move || {
                let _ = prepared.serve();
            });
            return Ok(());
        }
    }
    let _ = html;
    set_clipboard(text)
}

/// Puts text on this computer's clipboard.
#[cfg(unix)]
pub fn set_clipboard(text: &str) -> Result<(), String> {
    copy(text.as_bytes(), &[], &[])
}

/// `wl-copy` on Wayland, `xclip` on X11, with each one's extra arguments.
#[cfg(unix)]
fn copy(data: &[u8], wl: &[&str], x11: &[&str]) -> Result<(), String> {
    let (program, args) = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-copy", wl.to_vec())
    } else if std::env::var_os("DISPLAY").is_some() {
        ("xclip", [&["-selection", "clipboard"], x11].concat())
    } else {
        return Err("no display for the clipboard".into());
    };
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    child
        .stdin
        .take()
        .map(|mut i| i.write_all(data))
        .transpose()
        .map_err(|e| format!("{program}: {e}"))?;
    // wl-copy and xclip stay to serve the clipboard; reap them when they go.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The user's graphical login session (logind, or elogind on distributions without systemd).
#[cfg(unix)]
fn graphical_session() -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let uid = std::fs::metadata("/proc/self").ok()?.uid().to_string();
    let out = Command::new("loginctl").args(["show-user", &uid, "-p", "Display", "--value"]).output().ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !id.is_empty()).then_some(id)
}

#[cfg(unix)]
fn quiet(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(unix)]
/// Lock screens that ignore logind's Unlock but unlock on SIGUSR1.
const SIGNALLED_LOCKERS: [&str; 2] = ["hyprlock", "swaylock"];

#[cfg(unix)]
fn locker_running() -> bool {
    SIGNALLED_LOCKERS.iter().any(|l| quiet("pgrep", &["-x", l]))
}

#[cfg(unix)]
fn locked_hint(session: &str) -> bool {
    Command::new("loginctl")
        .args(["show-session", session, "-p", "LockedHint", "--value"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "yes")
}

#[cfg(unix)]
/// The desktop's own locker, for when nothing answered logind's Lock (no logind, or a Hyprland or
/// Sway without an idle daemon wired to it). Started and left running: it is the lock screen.
fn start_locker(env: &str) -> Option<&'static str> {
    let has = |k: &str| env.lines().any(|l| l.starts_with(k));
    let candidates: &[(&'static str, &[&str])] = if has("HYPRLAND_INSTANCE_SIGNATURE=") {
        &[("hyprlock", &[]), ("swaylock", &["-f"])]
    } else if has("SWAYSOCK=") || has("WAYLAND_DISPLAY=") {
        &[("swaylock", &["-f"]), ("xdg-screensaver", &["lock"])]
    } else {
        &[("xdg-screensaver", &["lock"])]
    };
    candidates.iter().find_map(|(cmd, args)| {
        Command::new(cmd)
            .args(*args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
            .map(|mut c| {
                std::thread::spawn(move || c.wait());
                *cmd
            })
    })
}

/// `klink session lock|unlock`, run on the phone's Lock and Unlock commands (after the
/// phone asked for the owner's fingerprint or PIN). Works on any Linux desktop: logind first
/// (KDE, GNOME, Cinnamon, XFCE, LXQt, ... on any distribution), then the desktop's own locker.
/// Says how it did it, or why it could not.
/// On Windows, unlocking takes the password, one line on stdin, and Knit's lock screen add-on.
#[cfg(windows)]
pub fn lock(unlock: bool) -> Result<String, String> {
    if unlock {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
        let end = line.trim_end_matches(['\r', '\n']).len();
        line.truncate(end);
        return match klink_win::unlock::unlock(line) {
            klink_win::unlock::Outcome::Unlocked => Ok("unlocked".into()),
            other => Err(format!("{other:?}")),
        };
    }
    let ok = Command::new("rundll32.exe").args(["user32.dll,LockWorkStation"]).status().is_ok_and(|s| s.success());
    if ok { Ok("locked (LockWorkStation)".into()) } else { Err("LockWorkStation failed".into()) }
}

#[cfg(unix)]
pub fn lock(unlock: bool) -> Result<String, String> {
    let session = graphical_session();
    let mut how = Vec::new();
    if let Some(id) = &session
        && quiet("loginctl", &[if unlock { "unlock-session" } else { "lock-session" }, id])
    {
        how.push("logind".to_string());
    }
    if unlock {
        for l in SIGNALLED_LOCKERS {
            if quiet("pkill", &["-USR1", "-x", l]) {
                how.push(l.to_string());
            }
        }
        return if how.is_empty() {
            Err("no session or lock screen to unlock".into())
        } else {
            Ok(format!("unlocked ({})", how.join(", ")))
        };
    }
    // Give the desktop a moment to put its lock screen up, then check that one is there.
    std::thread::sleep(Duration::from_millis(1500));
    if session.as_deref().is_some_and(locked_hint) || locker_running() {
        return Ok(format!("locked ({})", how.join(", ")));
    }
    let env = Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    match start_locker(&env) {
        Some(l) => Ok(format!("locked ({l})")),
        None => Err("nothing answered the lock request and no lock screen program was found".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_is_found_in_the_session_environment() {
        assert!(has_display("HOME=/home/a\nWAYLAND_DISPLAY=wayland-1\nPATH=/usr/bin\n"));
        assert!(has_display("DISPLAY=:0\n"));
        assert!(!has_display("HOME=/home/a\nXDG_DISPLAY_X=1\nPATH=/usr/bin\n"));
        assert!(!has_display(""));
    }
}
