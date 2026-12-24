//! Noticing copies: Windows counts every change of the clipboard, and password managers mark what
//! no other program should read.

use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::core::{PCWSTR, w};

/// Changes whenever something is copied.
pub fn sequence() -> u32 {
    // SAFETY: no arguments; a plain query.
    unsafe { GetClipboardSequenceNumber() }
}

fn format(name: PCWSTR) -> Option<u32> {
    // SAFETY: called with the static strings below. The same name gives the same number.
    let f = unsafe { RegisterClipboardFormatW(name) };
    // SAFETY: a plain query.
    (f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok()).then_some(f)
}

/// The number a format on the clipboard holds, or `None` when it cannot be read.
fn number(format: u32) -> Option<u32> {
    // SAFETY: the clipboard is closed again on every path; the data stays Windows' own, is read
    // only while locked, and only when it is large enough.
    unsafe {
        OpenClipboard(None).ok()?;
        let value = GetClipboardData(format).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            if GlobalSize(h) < size_of::<u32>() {
                return None;
            }
            let p = GlobalLock(h).cast::<u32>();
            let v = (!p.is_null()).then(|| p.read_unaligned());
            let _ = GlobalUnlock(h);
            v
        });
        let _ = CloseClipboard();
        value
    }
}

/// Whether the program that copied asked that it is not kept or shared (a password, say). A mark
/// that cannot be read counts as a yes.
pub fn is_secret() -> bool {
    format(w!("ExcludeClipboardContentFromMonitorProcessing")).is_some()
        || format(w!("Clipboard Viewer Ignore")).is_some()
        || [w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")]
            .into_iter()
            .filter_map(format)
            .any(|f| number(f).is_none_or(|v| v == 0))
}
