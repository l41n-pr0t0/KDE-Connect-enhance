//! What Knit needs from Windows that no safe crate offers, behind safe functions, so that klink
//! and knit can go on forbidding unsafe code. Empty on other systems.

#![cfg(windows)]

pub mod clipboard;
pub mod screen;
pub mod shortcut;
pub mod sound;
pub mod unlock;

/// The local time as "2026-12-24 16.05.09", for file names.
pub fn local_stamp() -> String {
    // SAFETY: no arguments; returns a plain struct.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// The user's Pictures and Downloads folders, wherever they are (OneDrive moves Pictures).
pub fn pictures() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Pictures)
}

pub fn downloads() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads)
}

fn known_folder(id: &windows::core::GUID) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: `id` outlives the call; the string is Windows' own, zero-terminated, read before it is
    // freed and freed once.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = std::ffi::OsString::from_wide(p.as_wide());
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        Some(path.into())
    }
}
