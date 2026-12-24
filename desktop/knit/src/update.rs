//! Looks on GitHub for a newer Knit. Only the button in the window starts it; Knit never looks by itself.

use serde_json::Value;
use std::process::Command;

const RELEASES: &str = "https://api.github.com/repos/l41n-pr0t0/Knit/releases";
/// The commit a published Windows build is made from (windows-preview.yml); previews share a version number.
const COMMIT: Option<&str> = option_env!("KNIT_COMMIT");

#[derive(Debug, PartialEq)]
pub struct Update {
    pub name: String,
    pub url: String,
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
    Some(Update { name: name.into(), url: release["html_url"].as_str()?.into() })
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
    }

    #[test]
    fn a_preview_from_another_commit_is_an_update() {
        let found = |body: &str| newer_preview(&json!({"body": body, "html_url": "page"}), "abc").is_some();
        assert!(found("Built from def."));
        assert!(!found("Built from abc."));
        assert!(!found("no commit"));
    }
}
