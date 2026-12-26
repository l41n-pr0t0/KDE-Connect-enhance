//! Windows clipboard access: change counting, password-manager secret flags, rich HTML
//! (`HTML Format`), copied files (`CF_HDROP`), and atomic plain+HTML writes.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLIPBOARDUPDATE,
    WM_CLOSE, WM_DESTROY, WNDCLASSW,
};
use windows::core::{PCWSTR, w};

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const MAX_HTML_BYTES: usize = 1024 * 1024;
const MAX_FILES: u32 = 20;

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self, String> {
        for attempt in 0..10 {
            // SAFETY: no window owner is required for reading or replacing clipboard data.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            if attempt < 9 {
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        Err("clipboard: could not open".into())
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: only constructed after a matching successful OpenClipboard.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Changes whenever something is copied.
pub fn sequence() -> u32 {
    // SAFETY: no arguments; a plain query.
    unsafe { GetClipboardSequenceNumber() }
}

fn format(name: PCWSTR) -> Option<u32> {
    // SAFETY: called with static strings. The same name always yields the same format id.
    let f = unsafe { RegisterClipboardFormatW(name) };
    // SAFETY: a plain query.
    (f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok()).then_some(f)
}

/// The number a format on the clipboard holds, or `None` when it cannot be read.
fn number(format: u32) -> Option<u32> {
    let _guard = ClipboardGuard::open().ok()?;
    // SAFETY: clipboard is open via `_guard`; data belongs to Windows and is read only while locked.
    unsafe {
        GetClipboardData(format).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            if GlobalSize(h) < size_of::<u32>() {
                return None;
            }
            let p = GlobalLock(h).cast::<u32>();
            let v = (!p.is_null()).then(|| p.read_unaligned());
            let _ = GlobalUnlock(h);
            v
        })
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

/// Raw UTF-8 bytes of the Windows `HTML Format` clipboard representation, if present.
pub fn read_html() -> Option<Vec<u8>> {
    let fmt = format(w!("HTML Format"))?;
    let _guard = ClipboardGuard::open().ok()?;
    // SAFETY: clipboard is open via `_guard`; memory stays Windows-owned and is copied while locked.
    unsafe {
        let h = HGLOBAL(GetClipboardData(fmt).ok()?.0);
        let size = GlobalSize(h);
        if size == 0 || size > MAX_HTML_BYTES {
            return None;
        }
        let p = GlobalLock(h).cast::<u8>();
        if p.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(p, size).to_vec();
        let _ = GlobalUnlock(h);
        Some(out)
    }
}

/// Existing local regular file paths copied in Explorer (`CF_HDROP`), capped at `MAX_FILES`.
pub fn read_files() -> Vec<PathBuf> {
    // SAFETY: plain availability query before contending for OpenClipboard.
    if unsafe { IsClipboardFormatAvailable(CF_HDROP) }.is_err() {
        return Vec::new();
    }
    let Ok(_guard) = ClipboardGuard::open() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // SAFETY: clipboard is open via `_guard`; DragQueryFileW reads from the Windows-owned HDROP.
    unsafe {
        let Ok(handle) = GetClipboardData(CF_HDROP) else {
            return out;
        };
        let hdrop = HDROP(handle.0);
        let count = DragQueryFileW(hdrop, u32::MAX, None).min(MAX_FILES);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None) as usize;
            if len == 0 || len > 4096 {
                continue;
            }
            let mut buf = vec![0u16; len + 1];
            let written = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
            if written == 0 {
                continue;
            }
            let path = PathBuf::from(OsString::from_wide(&buf[..written.min(buf.len())]));
            if path.is_file() {
                out.push(path);
            }
        }
    }
    out
}

fn alloc_global(bytes: &[u8]) -> Result<HGLOBAL, String> {
    // SAFETY: allocates moveable memory sized for `bytes`, copies while locked, frees on lock error.
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| format!("clipboard: {e}"))?;
        let p = GlobalLock(h).cast::<u8>();
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            return Err("clipboard: GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(h);
        Ok(h)
    }
}

/// Atomically writes `CF_UNICODETEXT` and Windows `HTML Format` bytes, returning the resulting
/// clipboard sequence number.
pub fn write_text_and_html(text: &str, cf_html: &[u8]) -> Result<u32, String> {
    let mut utf16: Vec<u16> = std::ffi::OsStr::new(text).encode_wide().collect();
    utf16.push(0);
    let text_bytes: Vec<u8> = utf16.into_iter().flat_map(u16::to_le_bytes).collect();

    let _guard = ClipboardGuard::open()?;
    // SAFETY: clipboard is open via `_guard`; SetClipboardData takes ownership only on Ok.
    unsafe {
        EmptyClipboard().map_err(|e| format!("clipboard: {e}"))?;
        let h_text = alloc_global(&text_bytes)?;
        if let Err(e) = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(h_text.0))) {
            let _ = GlobalFree(Some(h_text));
            return Err(format!("clipboard: {e}"));
        }
        let html_fmt = RegisterClipboardFormatW(w!("HTML Format"));
        if html_fmt != 0 && !cf_html.is_empty() && cf_html.len() <= MAX_HTML_BYTES {
            let h_html = alloc_global(cf_html)?;
            if let Err(e) = SetClipboardData(html_fmt, Some(HANDLE(h_html.0))) {
                let _ = GlobalFree(Some(h_html));
                return Err(format!("clipboard: {e}"));
            }
        }
    }
    drop(_guard);
    Ok(sequence())
}

static LISTENER_HWND: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn listener_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: runs on the listener thread owning `hwnd`; WM_CLOSE triggers clean teardown.
    unsafe {
        match msg {
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Stops the active `listen` message loop, if one is running.
pub fn stop_listener() {
    let raw = LISTENER_HWND.swap(0, Ordering::AcqRel);
    if raw != 0 {
        // SAFETY: `raw` was stored from a live message-only window; WM_CLOSE runs teardown on its thread.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Listens for `WM_CLIPBOARDUPDATE` on a message-only window (zero polling). Calls `on_change`
/// whenever Windows reports a clipboard update; returning `false` exits cleanly.
pub fn listen(mut on_change: impl FnMut() -> bool) -> Result<(), String> {
    // SAFETY: static class name and wndproc; duplicate RegisterClassW is harmless.
    let hwnd = unsafe {
        let module = GetModuleHandleW(None).map_err(|e| format!("clipboard listener: {e}"))?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(listener_wndproc),
            hInstance: module.into(),
            lpszClassName: w!("KnitClipboardListener"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("KnitClipboardListener"),
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module.into()),
            None,
        )
        .map_err(|e| format!("clipboard listener: {e}"))?;
        if let Err(e) = AddClipboardFormatListener(hwnd) {
            let _ = DestroyWindow(hwnd);
            return Err(format!("AddClipboardFormatListener: {e}"));
        }
        hwnd
    };
    LISTENER_HWND.store(hwnd.0 as isize, Ordering::Release);
    let mut msg = MSG::default();
    // SAFETY: `msg` is valid and `hwnd` belongs to this thread; exit on WM_QUIT (0) or error (-1).
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_CLIPBOARDUPDATE && !on_change() {
                break;
            }
            DispatchMessageW(&msg);
        }
        let _ = RemoveClipboardFormatListener(hwnd);
        if LISTENER_HWND.swap(0, Ordering::AcqRel) != 0 {
            let _ = DestroyWindow(hwnd);
        }
    }
    Ok(())
}
