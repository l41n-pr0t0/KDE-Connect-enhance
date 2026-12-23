//! What went wrong, as a fixed code the apps translate and an English detail for logs. The
//! `pair-failed`, `send-failed` and `file-failed` events carry both.

use std::borrow::Cow;
use std::io;

/// Every code. The phone app's tests check that each has a message (phone/…/Failures.kt).
pub const CODES: &[&str] = &[
    "clocks-differ",
    "timed-out",
    "canceled-by-peer",
    "canceled",
    "not-reachable",
    "connection-lost",
    "unreadable",
    "incomplete",
    "no-space",
    "cannot-save",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub detail: Cow<'static, str>,
}

impl Failure {
    pub const fn fixed(code: &'static str, detail: &'static str) -> Self {
        Failure { code, detail: Cow::Borrowed(detail) }
    }

    pub fn new(code: &'static str, detail: impl ToString) -> Self {
        Failure { code, detail: Cow::Owned(detail.to_string()) }
    }

    /// An error while writing a received file: a full disk says so, a refused write says it
    /// cannot save, anything else is [otherwise].
    pub fn saving(e: &io::Error, otherwise: &'static str) -> Self {
        let code = match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => "no-space",
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => "cannot-save",
            _ => otherwise,
        };
        Failure::new(code, e)
    }

    /// `<event> <device> <code> "<file>" "<detail>"`.
    pub fn file_event(&self, event: &str, device: &str, file: &str) -> String {
        let json = |s: &str| serde_json::to_string(s).unwrap_or_default();
        format!("{event} {device} {} {} {}", self.code, json(file), json(&self.detail))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_and_disk_errors() {
        let f = Failure::saving(&io::ErrorKind::StorageFull.into(), "connection-lost");
        assert_eq!(f.code, "no-space");
        assert_eq!(Failure::saving(&io::ErrorKind::ConnectionReset.into(), "connection-lost").code, "connection-lost");
        assert_eq!(
            Failure::fixed("incomplete", "5 of 9").file_event("file-failed", "a78b", "a \"b\".txt"),
            r#"file-failed a78b incomplete "a \"b\".txt" "5 of 9""#
        );
    }

    /// A code used anywhere in the core is in [`CODES`], so no app can miss it.
    #[test]
    fn every_code_is_listed() {
        let sources = [include_str!("pairing.rs"), include_str!("share.rs"), include_str!("core.rs"), include_str!("failure.rs")];
        let call = regex::Regex::new(r#"Failure::(?:new|fixed|saving)\((?:&\w+, )?"([a-z-]+)""#).unwrap();
        let mut seen = 0;
        for c in sources.iter().flat_map(|s| call.captures_iter(s)) {
            assert!(CODES.contains(&&c[1]), "{} is not in CODES", &c[1]);
            seen += 1;
        }
        assert!(seen >= CODES.len() - 1, "the pattern no longer finds the codes");
    }
}
