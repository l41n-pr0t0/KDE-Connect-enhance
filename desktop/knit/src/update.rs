//! Looks on GitHub for a newer Knit, and installs it with the installer of its system (ADR-070).
//! Only the buttons in the window start either; Knit never looks by itself.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

const RELEASES: &str = "https://api.github.com/repos/l41n-pr0t0/Knit/releases";
/// The commit a published Windows build is made from (windows-preview.yml); previews share a version number.
const COMMIT: Option<&str> = option_env!("KNIT_COMMIT");

const INSTALLERS: &str = "https://raw.githubusercontent.com/l41n-pr0t0/Knit/main";
const DOWNLOADS: &str = "https://github.com/l41n-pr0t0/Knit/releases/download";

#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub name: String,
    pub url: String,
    tag: String,
}

pub type Checked = Result<Option<Update>, String>;

/// A newer Knit, if there is one. Waits for GitHub: not for the window's own thread.
pub fn check() -> Checked {
    let latest = newer(&get("latest")?, env!("CARGO_PKG_VERSION"));
    match COMMIT {
        Some(commit) if latest.is_none() => Ok(newer_preview(&get("tags/windows-preview")?, commit)),
        _ => Ok(latest),
    }
}

/// curl comes with Windows 10 and 11, and install.sh needs it on Linux.
fn get(what: &str) -> Result<Value, String> {
    let mut c = Command::new("curl");
    c.args(["-fsSL", "--max-time", "15", "-A", "Knit"]).arg(format!("{RELEASES}/{what}"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = c.output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

fn update(release: &Value, name: &str) -> Option<Update> {
    let tag = release["tag_name"].as_str()?;
    // It becomes part of a command line.
    let plain = tag.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
    plain.then_some(Update { name: name.into(), url: release["html_url"].as_str()?.into(), tag: tag.into() })
}

fn newer(release: &Value, installed: &str) -> Option<Update> {
    // By number, so 0.10.0 is after 0.9.0.
    let parts = |v: &str| v.split('.').map(|p| p.parse().unwrap_or(0)).collect::<Vec<u32>>();
    let version = release["tag_name"].as_str()?.trim_start_matches('v');
    (parts(version) > parts(installed)).then(|| update(release, version))?
}

/// The preview's text names the commit it was built from.
fn newer_preview(release: &Value, commit: &str) -> Option<Update> {
    let text = release["body"].as_str()?;
    (text.contains("Built from ") && !text.contains(commit)).then(|| update(release, "A newer preview"))?
}

/// Where this system's installer puts the window.
fn installed() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Programs\Knit\knit.exe"))
    } else {
        std::env::home_dir().map(|h| h.join(".local/bin/knit"))
    }
}

/// Whether the installer put this Knit here: Nix, for one, has its own way to update. There are
/// programs to download only for x86_64.
pub fn can_install() -> bool {
    // On Linux a replaced program's path ends in " (deleted)": that one has been updated already.
    cfg!(target_arch = "x86_64") && std::env::current_exe().ok().is_some_and(|e| Some(e) == installed())
}

/// Runs the installer, which checks what it downloads, and waits for it. Not for the window's own thread.
#[cfg(not(windows))]
pub fn install(new: &Update) -> Result<(), String> {
    // Downloaded whole before it runs. In a session of its own it cannot ask for a password in the
    // terminal the window was started from.
    let script = "f=$(mktemp) && trap 'rm -f \"$f\"' EXIT && curl -fsSL --max-time 60 -o \"$f\" \"$1\" && setsid -w sh \"$f\"";
    let out = Command::new("sh")
        .args(["-c", script, "sh", &format!("{INSTALLERS}/install.sh")])
        .env("KLINK_RELEASES", format!("{DOWNLOADS}/{}", new.tag))
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr);
        return Err(text.trim().lines().last().unwrap_or("the installer failed").to_string());
    }
    // The new window, once this one is closed.
    let window = installed().ok_or("no home folder")?;
    Command::new("sh").args(["-c", "sleep 2; exec \"$1\"", "sh"]).arg(window).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Runs the installer in a window of its own: it closes this one, and opens the new one at the end.
#[cfg(windows)]
pub fn install(new: &Update) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let script = format!(
        "try {{ $env:KNIT_RELEASE = '{DOWNLOADS}/{}'; irm {INSTALLERS}/install.ps1 | iex }} \
         catch {{ Write-Host $_ -ForegroundColor Red; Read-Host 'Knit was not updated. Press Enter to close'; exit 1 }}",
        new.tag
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(0x0000_0010) // CREATE_NEW_CONSOLE
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err("the installer stopped".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_newer_release_is_an_update() {
        let found = |tag: &str, installed| newer(&json!({"tag_name": tag, "html_url": "page"}), installed).map(|u| u.name);
        assert_eq!(found("v0.3.0", "0.2.0").as_deref(), Some("0.3.0"));
        assert_eq!(found("v0.10.0", "0.9.1").as_deref(), Some("0.10.0"));
        assert_eq!(found("v0.2.0", "0.2.0"), None);
        assert_eq!(found("v0.2.0", "0.3.0"), None);
        assert_eq!(found("v0.3.0'; calc", "0.2.0"), None, "not for a command line");
    }

    /// Installs the latest release for real: only for a container (`cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn installs_the_latest_release() {
        assert_eq!(std::env::var("KNIT_TEST_INSTALL").as_deref(), Ok("yes"), "it replaces this user's Knit");
        let new = newer(&get("latest").unwrap(), "0.0.1").unwrap();
        install(&new).unwrap();
        assert!(installed().unwrap().is_file());
    }

    #[test]
    fn a_preview_from_another_commit_is_an_update() {
        let found = |body: &str| newer_preview(&json!({"tag_name": "windows-preview", "body": body, "html_url": "page"}), "abc").is_some();
        assert!(found("Built from def."));
        assert!(!found("Built from abc."));
        assert!(!found("no commit"));
    }
}
