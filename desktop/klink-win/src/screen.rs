//! A transparent, click-through, topmost window over the primary monitor, and screenshots of it.

use std::ffi::c_void;
use std::marker::PhantomData;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt, CAPTUREBLT,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GdiFlush, GetDC, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows::core::BOOL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetSystemMetrics, HWND_TOPMOST, MSG,
    PM_REMOVE, PeekMessageW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetCursorPos, SetWindowPos, ShowWindow, ULW_ALPHA,
    UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Error, w};

/// Real pixels, not ones scaled for this thread, whatever the display's zoom.
fn real_pixels() {
    // SAFETY: changes only this thread's DPI awareness; fails harmlessly before Windows 10 1703.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

fn primary_size() -> Result<(u32, u32), String> {
    // SAFETY: plain queries.
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if w <= 0 || h <= 0 { Err("no screen".into()) } else { Ok((w as u32, h as u32)) }
}

/// A top-down 32-bit bitmap (BGRA) selected into its own memory DC.
struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

impl Bitmap {
    fn new(w: u32, h: u32) -> Result<Bitmap, String> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `info` and `bits` outlive the calls; every handle made here is freed in Drop,
        // or right here on failure.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err("CreateCompatibleDC failed".into());
            }
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !bits.is_null() => b,
                r => {
                    let _ = DeleteDC(dc);
                    return Err(format!("CreateDIBSection: {:?}", r.err()));
                }
            };
            let old = SelectObject(dc, bitmap.into());
            Ok(Bitmap { dc, bitmap, old, bits: bits.cast(), len: w as usize * h as usize * 4 })
        }
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the DIB section is `len` bytes and lives as long as `self`; GdiFlush finishes
        // GDI's own writes to it first.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.len)
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: handles made in `new`, freed once.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Position and pixel size of an attached monitor (virtual or physical).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorInfo {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

const MONITORINFOF_PRIMARY: u32 = 1;

unsafe extern "system" fn collect_monitor(hmon: HMONITOR, _hdc: HDC, _rect: *mut RECT, data: LPARAM) -> BOOL {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `data` points to the Vec<MonitorInfo> owned by `monitors()` for the duration of EnumDisplayMonitors.
    unsafe {
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcMonitor;
            let w = (r.right - r.left).max(0) as u32;
            let h = (r.bottom - r.top).max(0) as u32;
            if w > 0 && h > 0 {
                let list = &mut *(data.0 as *mut Vec<MonitorInfo>);
                list.push(MonitorInfo {
                    x: r.left,
                    y: r.top,
                    width: w,
                    height: h,
                    primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
    }
    BOOL(1)
}

/// Lists all active monitors (physical and virtual display drivers).
pub fn monitors() -> Vec<MonitorInfo> {
    real_pixels();
    let mut list: Vec<MonitorInfo> = Vec::new();
    // SAFETY: `list` lives until EnumDisplayMonitors returns.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect_monitor), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// Moves the cursor to virtual-desktop coordinates across all monitors (including secondary/virtual ones).
pub fn move_cursor(x: i32, y: i32) {
    real_pixels();
    // SAFETY: plain cursor move across virtual desktop pixel coordinates.
    unsafe {
        let _ = SetCursorPos(x, y);
    }
}

/// First non-primary monitor (e.g. a Virtual Display Driver or physical second screen).
pub fn secondary_monitor() -> Option<MonitorInfo> {
    monitors().into_iter().find(|m| !m.primary)
}

/// Reusable BGRA capture surface for a specific monitor rectangle.
pub struct RegionCapture {
    bmp: Bitmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

impl RegionCapture {
    pub fn new(x: i32, y: i32, w: u32, h: u32) -> Result<Self, String> {
        real_pixels();
        let (w, h) = (w & !1, h & !1);
        if w < 2 || h < 2 {
            return Err("monitor size too small".into());
        }
        Ok(RegionCapture { bmp: Bitmap::new(w, h)?, x, y, w, h })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }

    /// Captures the monitor into the internal BGRA buffer and returns it.
    pub fn grab(&mut self) -> Result<&[u8], String> {
        // SAFETY: screen DC is released immediately; `bmp` is sized `w x h`.
        unsafe {
            let screen = GetDC(None);
            let r = BitBlt(
                self.bmp.dc,
                0,
                0,
                self.w as i32,
                self.h as i32,
                Some(screen),
                self.x,
                self.y,
                SRCCOPY | CAPTUREBLT,
            );
            ReleaseDC(None, screen);
            r.map_err(|e| format!("screenshot: {e}"))?;
        }
        Ok(self.bmp.bytes())
    }
}

/// The primary monitor as it looks now: width, height and opaque RGBA pixels.
pub fn capture() -> Result<(u32, u32, Vec<u8>), String> {
    real_pixels();
    let (w, h) = primary_size()?;
    let mut bmp = Bitmap::new(w, h)?;
    // SAFETY: the screen's DC is released below; the target bitmap is w x h.
    unsafe {
        let screen = GetDC(None);
        let r = BitBlt(bmp.dc, 0, 0, w as i32, h as i32, Some(screen), 0, 0, SRCCOPY | CAPTUREBLT);
        ReleaseDC(None, screen);
        r.map_err(|e| format!("screenshot: {e}"))?;
    }
    let mut px = bmp.bytes().to_vec();
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 255;
    }
    Ok((w, h, px))
}

/// The overlay window. It belongs to the thread that opened it, which must keep calling [poll].
pub struct Window {
    hwnd: HWND,
    bmp: Bitmap,
    w: u32,
    h: u32,
    shown: bool,
    last_raise: Instant,
    _thread: PhantomData<*const ()>,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: passes Windows' own arguments on.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

impl Window {
    pub fn open() -> Result<Window, String> {
        real_pixels();
        let (w, h) = primary_size()?;
        let bmp = Bitmap::new(w, h)?;
        // SAFETY: the class and window use static strings and a static window procedure.
        // Registering twice only fails the second time, and the class is the same.
        let hwnd = unsafe {
            let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: module.into(),
                lpszClassName: w!("KnitOverlay"),
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("KnitOverlay"),
                w!("Knit presenter"),
                WS_POPUP,
                0,
                0,
                w as i32,
                h as i32,
                None,
                None,
                Some(module.into()),
                None,
            )
            .map_err(|e| format!("overlay window: {e}"))?
        };
        Ok(Window { hwnd, bmp, w, h, shown: false, last_raise: Instant::now(), _thread: PhantomData })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }

    /// Shows the part `x0..x1`, `y0..y1` of a full frame of premultiplied RGBA.
    pub fn show(&mut self, rgba: &[u8], (x0, y0, x1, y1): (u32, u32, u32, u32)) -> Result<(), String> {
        let (w, h) = (self.w as usize, self.h as usize);
        if rgba.len() != self.bmp.len || x0 >= x1 || y0 >= y1 || x1 > self.w || y1 > self.h {
            return Err("frame does not fit the overlay".into());
        }
        debug_assert_eq!(rgba.len(), w * h * 4);
        let bits = self.bmp.bytes();
        for y in y0 as usize..y1 as usize {
            let row = (y * w + x0 as usize) * 4..(y * w + x1 as usize) * 4;
            let (to, from) = (bits[row.clone()].as_chunks_mut::<4>().0, rgba[row].as_chunks::<4>().0);
            for (d, s) in to.iter_mut().zip(from) {
                *d = [s[2], s[1], s[0], s[3]];
            }
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let (origin, size) = (POINT::default(), SIZE { cx: w as i32, cy: h as i32 });
        let dirty = RECT { left: x0 as i32, top: y0 as i32, right: x1 as i32, bottom: y1 as i32 };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC::default(),
            pptDst: &origin,
            psize: &size,
            hdcSrc: self.bmp.dc,
            pptSrc: &origin,
            crKey: COLORREF(0),
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: &dirty,
        };
        // SAFETY: everything `info` points to lives until the call returns.
        unsafe {
            if !UpdateLayeredWindowIndirect(self.hwnd, &info).as_bool() {
                return Err(format!("UpdateLayeredWindow: {}", Error::from_thread()));
            }
            if !self.shown {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        // A slideshow going full screen may stack above us: stay on top.
        if !self.shown || self.last_raise.elapsed() > Duration::from_millis(500) {
            // SAFETY: our own window.
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            self.last_raise = Instant::now();
        }
        self.shown = true;
        Ok(())
    }

    pub fn hide(&mut self) {
        // SAFETY: our own window.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.shown = false;
    }

    /// Answers waiting window messages, so Windows does not take the window for a hung one.
    pub fn poll(&mut self) {
        let mut msg = MSG::default();
        // SAFETY: `msg` is valid for the calls; the window is this thread's.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: our own window, destroyed once, on its thread (the type is not Send).
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_shows_and_screen_is_captured() {
        let mut win = Window::open().unwrap();
        let (w, h) = win.size();
        let frame = [0u8, 0, 128, 128].repeat((w * h) as usize);
        win.show(&frame, (0, 0, w, h)).unwrap();
        win.show(&frame, (3, 4, 20, 21)).unwrap();
        assert_eq!(win.bmp.bytes()[..4], [128, 0, 0, 128], "RGBA became BGRA");
        assert!(win.show(&frame, (0, 0, w + 1, h)).is_err());
        win.poll();
        win.hide();
        let (cw, ch, px) = capture().unwrap();
        assert_eq!((cw, ch, px.len()), (w, h, (w * h * 4) as usize));
        assert!(px.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }
}
