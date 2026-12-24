//! What Knit needs from Windows that no safe crate offers, behind safe functions, so that klink
//! and knit can go on forbidding unsafe code. Empty on other systems.

#![cfg(windows)]

pub mod screen;
pub mod sound;

/// The local time as "2026-12-24 16.05.09", for file names.
pub fn local_stamp() -> String {
    // SAFETY: no arguments; returns a plain struct.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
