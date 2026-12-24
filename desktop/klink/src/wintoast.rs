//! Windows notifications, where Linux has `notify-send`.

use std::sync::Once;

use sha2::Digest;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::{HSTRING, Result};

/// Who the notifications are from. Windows shows none from a program it does not know, so the name
/// is registered for this user first; the corner of the screen also takes a Start menu entry
/// (ADR-056).
const APP: &str = "io.github.l41n_pr0t0.klink";
const GROUP: &str = "knit";

/// Done at the start of the service: Windows takes a few seconds to notice a new Start menu entry.
pub fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let key = format!(r"HKCU\Software\Classes\AppUserModelId\{APP}");
        let _ = std::process::Command::new("reg")
            .args(["add", &key, "/v", "DisplayName", "/d", "Knit", "/f"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        // Only for a Knit with its window beside it: that is what the entry opens.
        let window = std::env::current_exe().ok().map(|e| e.with_file_name("knit.exe")).filter(|w| w.is_file());
        if let (Some(window), Some(menu)) = (window, klink_win::shortcut::programs())
            && let Err(e) = klink_win::shortcut::ensure(&menu.join("Knit.lnk"), &window, APP)
        {
            eprintln!("Start menu entry: {e}");
        }
    });
}

/// Text for XML; control characters are not allowed in it, not even escaped.
fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\t' => out.push(c),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

fn xml(app: &str, title: &str, text: &str) -> String {
    let app = if app.is_empty() { String::new() } else { format!("<text placement=\"attribution\">{}</text>", escape(app)) };
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text>{app}</binding></visual></toast>",
        escape(title),
        escape(text)
    )
}

/// Windows allows a tag 64 characters; a phone's notification ids are longer.
fn tag(id: &str) -> HSTRING {
    let hash: String = sha2::Sha256::digest(id).iter().take(16).map(|b| format!("{b:02x}")).collect();
    HSTRING::from(hash)
}

fn try_show(app: &str, title: &str, text: &str, id: &str) -> Result<()> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml(app, title, text)))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    toast.SetTag(&tag(id))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP))?.Show(&toast)
}

/// Shows a notification from the phone's `app` (or none); one with the same `id` is replaced.
pub fn show(app: &str, title: &str, text: &str, id: &str) {
    register();
    if let Err(e) = try_show(app, title, text, id) {
        eprintln!("notification: {e}");
    }
}

/// Takes back the notification shown as `id`.
pub fn remove(id: &str) {
    let _ = ToastNotificationManager::History()
        .and_then(|h| h.RemoveGroupedTagWithId(&tag(id), &HSTRING::from(GROUP), &HSTRING::from(APP)));
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_phones_text_cannot_break_the_xml() {
        let x = super::xml("A&B", "<b>\u{1}", "say \"hi\"\nthere");
        assert!(x.contains("<text>&lt;b&gt;</text><text>say &quot;hi&quot;\nthere</text>"), "{x}");
        assert!(x.contains("attribution\">A&amp;B<"));
    }
}
