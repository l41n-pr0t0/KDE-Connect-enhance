//! The desktop session this client serves, when it runs as a systemd user service (ADR-032).
//!
//! A user service can start at login before the desktop has shared its display, D-Bus address
//! and PATH with systemd. Then everything it opens on screen fails: scrcpy ("No available video
//! device"), the clipboard, notifications, typing, run commands, the pointer overlay. So it
//! watches for the desktop and, once it is there, exits to be restarted by systemd
//! (`Restart=on-failure`), which starts it again with the desktop's environment.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Exit status asking systemd for the restart; any failure status does.
const RESTART: i32 = 75;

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

/// Puts text on this computer's clipboard: `wl-copy` on Wayland, `xclip` on X11.
pub fn set_clipboard(text: &str) -> Result<(), String> {
    let (program, args): (&str, &[&str]) = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-copy", &[])
    } else if std::env::var_os("DISPLAY").is_some() {
        ("xclip", &["-selection", "clipboard"])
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
        .map(|mut i| i.write_all(text.as_bytes()))
        .transpose()
        .map_err(|e| format!("{program}: {e}"))?;
    // wl-copy and xclip stay to serve the clipboard; reap them when they go.
    std::thread::spawn(move || child.wait());
    Ok(())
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
