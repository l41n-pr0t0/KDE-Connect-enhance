//! A transparent, click-through window over the whole screen that shows the presenter's laser
//! pointer and what is drawn on the phone. It runs on its own thread, fed by messages, and
//! appears only while it has something to show.
//!
//! On X11 (and XWayland) the window is override-redirect, so it never takes focus from the
//! presentation, and its input region is empty, so clicks go through. With a compositor it uses
//! a 32-bit visual and real transparency; without one it shapes the window to the drawn pixels.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tiny_skia::{
    BlendMode, Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Rubber,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    /// The laser pointer at a fraction of the screen (0..1 each way).
    Pointer {
        x: f32,
        y: f32,
    },
    PointerHide,
    /// A drawing session on a pad of `width` x `height` units.
    InkBegin {
        width: f32,
        height: f32,
    },
    /// A pen report in pad units. `touching` draws (or erases); otherwise the tool hovers.
    Ink {
        x: f32,
        y: f32,
        pressure: f32,
        tool: Tool,
        touching: bool,
        active: bool,
    },
    InkClear,
    InkEnd,
}

struct Shared {
    tx: Sender<Msg>,
    size: (u32, u32),
    backend: &'static str,
}

static OVERLAY: OnceLock<Option<Shared>> = OnceLock::new();
static SNAPSHOT: Mutex<Option<Pixmap>> = Mutex::new(None);

/// The overlay, started on first use. `None` when no display can show it.
fn get() -> Option<&'static Shared> {
    OVERLAY
        .get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("overlay".into())
                .spawn(move || match x11::Screen::open() {
                    Ok(screen) => {
                        let _ = ready_tx.send(Ok((screen.size(), screen.backend())));
                        run(screen, rx);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                })
                .ok()?;
            match ready_rx.recv() {
                Ok(Ok((size, backend))) => Some(Shared { tx, size, backend }),
                Ok(Err(e)) => {
                    eprintln!("overlay unavailable: {e}");
                    None
                }
                Err(_) => None,
            }
        })
        .as_ref()
}

pub fn send(msg: Msg) -> bool {
    get().is_some_and(|o| o.tx.send(msg).is_ok())
}

/// The screen's size in pixels, if the overlay can show.
pub fn screen_size() -> Option<(u32, u32)> {
    get().map(|o| o.size)
}

pub fn backend() -> &'static str {
    get().map_or("none", |o| o.backend)
}

/// A copy of what the overlay shows now (for tests and `overlay-save`).
pub fn snapshot() -> Option<Pixmap> {
    SNAPSHOT.lock().ok()?.clone()
}

/// Something that can show a frame: the X11 window.
trait Surface {
    fn size(&self) -> (u32, u32);
    fn show(&mut self, frame: &Pixmap, dirty: Rect) -> Result<(), String>;
    fn hide(&mut self) -> Result<(), String>;
    /// Handles pending window-system events; true when everything must be drawn again.
    fn poll(&mut self) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Rect {
    fn around(x: f32, y: f32, r: f32) -> Rect {
        Rect {
            x0: (x - r).floor() as i32,
            y0: (y - r).floor() as i32,
            x1: (x + r).ceil() as i32,
            y1: (y + r).ceil() as i32,
        }
    }
    fn union(self, o: Rect) -> Rect {
        Rect { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
    fn clamp(self, w: u32, h: u32) -> Option<Rect> {
        let r = Rect {
            x0: self.x0.max(0),
            y0: self.y0.max(0),
            x1: self.x1.min(w as i32),
            y1: self.y1.min(h as i32),
        };
        (r.x0 < r.x1 && r.y0 < r.y1).then_some(r)
    }
}

/// What the overlay shows, drawn in pixels.
struct Scene {
    w: u32,
    h: u32,
    /// Ink that stays: the strokes.
    ink: Pixmap,
    /// The frame sent to the window: ink plus pointer and hover marks.
    frame: Pixmap,
    pointer: Option<(f32, f32)>,
    hover: Option<(f32, f32, Tool)>,
    /// Pad units to screen pixels: scale, then offset.
    map: Option<(f32, f32, f32)>,
    last_pen: Option<(f32, f32, f32)>,
    ink_shown: bool,
}

const POINTER_RADIUS: f32 = 0.012;

impl Scene {
    fn new(w: u32, h: u32) -> Scene {
        let p = || Pixmap::new(w.max(1), h.max(1)).unwrap_or_else(|| unreachable!("non-zero size"));
        Scene {
            w,
            h,
            ink: p(),
            frame: p(),
            pointer: None,
            hover: None,
            map: None,
            last_pen: None,
            ink_shown: false,
        }
    }

    fn pointer_radius(&self) -> f32 {
        (self.w.min(self.h) as f32 * POINTER_RADIUS).max(6.0)
    }

    fn mark_rect(&self) -> Option<Rect> {
        let r = self.pointer_radius() * 2.2;
        let a = self.pointer.map(|(x, y)| Rect::around(x, y, r));
        let b = self.hover.map(|(x, y, _)| Rect::around(x, y, 24.0));
        match (a, b) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or(b),
        }
    }

    fn visible(&self) -> bool {
        self.pointer.is_some() || self.hover.is_some() || self.ink_shown
    }

    fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let (s, ox, oy) = self.map.unwrap_or((1.0, 0.0, 0.0));
        (ox + x * s, oy + y * s)
    }

    /// Applies a message; returns the screen area that changed.
    fn apply(&mut self, msg: Msg) -> Option<Rect> {
        let before = self.mark_rect();
        let mut dirty: Option<Rect> = None;
        match msg {
            Msg::Pointer { x, y } => {
                self.pointer = Some((x.clamp(0.0, 1.0) * self.w as f32, y.clamp(0.0, 1.0) * self.h as f32));
            }
            Msg::PointerHide => self.pointer = None,
            Msg::InkBegin { width, height } => {
                let (w, h) = (width.max(1.0), height.max(1.0));
                let s = (self.w as f32 / w).min(self.h as f32 / h);
                self.map = Some((s, (self.w as f32 - w * s) / 2.0, (self.h as f32 - h * s) / 2.0));
                self.ink.fill(Color::TRANSPARENT);
                self.ink_shown = true;
                self.last_pen = None;
                dirty = Some(Rect { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 });
            }
            Msg::Ink { x, y, pressure, tool, touching, active } => {
                let (sx, sy) = self.to_screen(x, y);
                self.ink_shown = true;
                self.hover = active.then_some((sx, sy, tool));
                if touching && active {
                    dirty = self.stroke(sx, sy, pressure, tool);
                } else {
                    self.last_pen = None;
                }
            }
            Msg::InkClear => {
                self.ink.fill(Color::TRANSPARENT);
                self.last_pen = None;
                dirty = Some(Rect { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 });
            }
            Msg::InkEnd => {
                self.ink.fill(Color::TRANSPARENT);
                self.ink_shown = false;
                self.hover = None;
                self.last_pen = None;
                self.map = None;
                dirty = Some(Rect { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 });
            }
        }
        [before, self.mark_rect(), dirty].into_iter().flatten().reduce(Rect::union)
    }

    fn stroke(&mut self, x: f32, y: f32, pressure: f32, tool: Tool) -> Option<Rect> {
        let scale = self.map.map_or(1.0, |m| m.0).clamp(0.5, 4.0);
        let width = match tool {
            Tool::Pen => (1.5 + 5.0 * pressure.clamp(0.0, 1.0)) * scale,
            Tool::Rubber => 28.0 * scale,
        };
        let (px, py, pw) = self.last_pen.unwrap_or((x, y, width));
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        match tool {
            Tool::Pen => paint.set_color_rgba8(255, 214, 10, 255),
            Tool::Rubber => {
                paint.blend_mode = BlendMode::Clear;
                paint.set_color_rgba8(0, 0, 0, 255);
            }
        }
        let mut pb = PathBuilder::new();
        pb.move_to(px, py);
        pb.line_to(x + 0.01, y);
        let path = pb.finish()?;
        let stroke = Stroke {
            width: (width + pw) / 2.0,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.ink.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        self.last_pen = Some((x, y, width));
        let r = width.max(pw);
        Some(Rect::around(px, py, r).union(Rect::around(x, y, r)))
    }

    /// Rebuilds the frame inside [r]: the ink, then the marks.
    fn compose(&mut self, r: Rect) {
        let stride = self.w as usize * 4;
        let (x0, x1) = (r.x0 as usize * 4, r.x1 as usize * 4);
        {
            let ink = self.ink.data();
            let frame = self.frame.data_mut();
            for y in r.y0 as usize..r.y1 as usize {
                frame[y * stride + x0..y * stride + x1]
                    .copy_from_slice(&ink[y * stride + x0..y * stride + x1]);
            }
        }
        if let Some((x, y, tool)) = self.hover {
            let mut paint = Paint { anti_alias: true, ..Paint::default() };
            let (c, rad) = match tool {
                Tool::Pen => ([255, 214, 10, 200], 4.0),
                Tool::Rubber => ([255, 255, 255, 160], 14.0),
            };
            paint.set_color_rgba8(c[0], c[1], c[2], c[3]);
            if let Some(circle) = PathBuilder::from_circle(x, y, rad) {
                let ring = Stroke { width: 2.0, ..Stroke::default() };
                self.frame.stroke_path(&circle, &paint, &ring, Transform::identity(), None);
            }
        }
        if let Some((x, y)) = self.pointer {
            let rad = self.pointer_radius();
            let mut paint = Paint { anti_alias: true, ..Paint::default() };
            for (k, alpha) in [(2.0, 40u8), (1.5, 70), (1.0, 255)] {
                paint.set_color_rgba8(255, 30, 30, alpha);
                if let Some(circle) = PathBuilder::from_circle(x, y, rad * k) {
                    self.frame.fill_path(&circle, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
            paint.set_color_rgba8(255, 220, 220, 255);
            if let Some(core) = PathBuilder::from_circle(x, y, rad * 0.35) {
                self.frame.fill_path(&core, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
    }
}

/// How long the pointer stays without news, as the desktop's 500 ms timer.
const POINTER_TIMEOUT: Duration = Duration::from_millis(500);

fn run(mut screen: x11::Screen, rx: Receiver<Msg>) {
    let (w, h) = screen.size();
    let mut scene = Scene::new(w, h);
    let mut last_pointer = Instant::now();
    let mut shown = false;
    loop {
        let msg = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut dirty = None;
        // Take every waiting message before drawing, so a burst becomes one frame.
        let mut msgs: Vec<Msg> = msg.into_iter().collect();
        msgs.extend(rx.try_iter());
        for m in msgs {
            if matches!(m, Msg::Pointer { .. }) {
                last_pointer = Instant::now();
            }
            dirty = [dirty, scene.apply(m)].into_iter().flatten().reduce(Rect::union);
        }
        if scene.pointer.is_some() && last_pointer.elapsed() > POINTER_TIMEOUT {
            dirty = [dirty, scene.apply(Msg::PointerHide)].into_iter().flatten().reduce(Rect::union);
        }
        if screen.poll() && shown {
            dirty = Some(Rect { x0: 0, y0: 0, x1: w as i32, y1: h as i32 });
        }
        if !scene.visible() {
            if shown {
                let _ = screen.hide();
                shown = false;
            }
            if dirty.is_some() {
                scene.compose(Rect { x0: 0, y0: 0, x1: w as i32, y1: h as i32 });
                publish(&scene.frame);
            }
            continue;
        }
        if !shown {
            dirty = Some(Rect { x0: 0, y0: 0, x1: w as i32, y1: h as i32 });
        }
        if let Some(r) = dirty.and_then(|r| r.clamp(w, h)) {
            scene.compose(r);
            if let Err(e) = screen.show(&scene.frame, r) {
                eprintln!("overlay: {e}");
            }
            shown = true;
            publish(&scene.frame);
        }
    }
}

fn publish(frame: &Pixmap) {
    if let Ok(mut s) = SNAPSHOT.lock() {
        *s = Some(frame.clone());
    }
}

mod x11 {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::shape::{self, ConnectionExt as _};
    use x11rb::protocol::xproto::{self, ConnectionExt as _, ImageFormat, ImageOrder};
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    pub struct Screen {
        conn: RustConnection,
        window: u32,
        gc: u32,
        depth: u8,
        x: i16,
        y: i16,
        w: u16,
        h: u16,
        /// With no compositor: a 1-bit mask of the drawn pixels, the window's shape.
        mask: Option<(u32, u32, Vec<u8>)>,
        mapped: bool,
        last_raise: Instant,
        lsb_first: bool,
    }

    impl Screen {
        pub fn open() -> Result<Screen, String> {
            if std::env::var_os("DISPLAY").is_none() {
                return Err("no DISPLAY (the overlay needs X11 or XWayland)".into());
            }
            let (conn, n) = x11rb::connect(None).map_err(|e| format!("X11: {e}"))?;
            let screen = conn.setup().roots[n].clone();
            let root = screen.root;
            // The primary monitor, else the whole root window.
            let (mut x, mut y, mut w, mut h) = (0i16, 0i16, screen.width_in_pixels, screen.height_in_pixels);
            if let Ok(Ok(primary)) = conn.randr_get_output_primary(root).map(|c| c.reply())
                && primary.output != 0
                && let Ok(Ok(res)) = conn.randr_get_screen_resources_current(root).map(|c| c.reply())
                && let Ok(Ok(out)) =
                    conn.randr_get_output_info(primary.output, res.config_timestamp).map(|c| c.reply())
                && out.crtc != 0
                && let Ok(Ok(crtc)) =
                    conn.randr_get_crtc_info(out.crtc, res.config_timestamp).map(|c| c.reply())
                && crtc.width > 0
            {
                (x, y, w, h) = (crtc.x, crtc.y, crtc.width, crtc.height);
            }
            let cm = conn
                .intern_atom(false, format!("_NET_WM_CM_S{n}").as_bytes())
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| e.to_string())?
                .atom;
            let composited =
                conn.get_selection_owner(cm).ok().and_then(|c| c.reply().ok()).is_some_and(|r| r.owner != 0);
            let argb = composited
                .then(|| {
                    screen.allowed_depths.iter().filter(|d| d.depth == 32).find_map(|d| {
                        d.visuals
                            .iter()
                            .find(|v| v.class == xproto::VisualClass::TRUE_COLOR)
                            .map(|v| v.visual_id)
                    })
                })
                .flatten();
            let window = conn.generate_id().map_err(|e| e.to_string())?;
            let (depth, visual, colormap) = match argb {
                Some(visual) => {
                    let cmap = conn.generate_id().map_err(|e| e.to_string())?;
                    conn.create_colormap(xproto::ColormapAlloc::NONE, cmap, root, visual)
                        .map_err(|e| e.to_string())?;
                    (32, visual, cmap)
                }
                None => (screen.root_depth, screen.root_visual, screen.default_colormap),
            };
            let aux = xproto::CreateWindowAux::new()
                .override_redirect(1)
                .background_pixel(0)
                .border_pixel(0)
                .colormap(colormap)
                .event_mask(xproto::EventMask::EXPOSURE);
            conn.create_window(
                depth,
                window,
                root,
                x,
                y,
                w,
                h,
                0,
                xproto::WindowClass::INPUT_OUTPUT,
                visual,
                &aux,
            )
            .map_err(|e| e.to_string())?;
            conn.change_property8(
                xproto::PropMode::REPLACE,
                window,
                xproto::AtomEnum::WM_NAME,
                xproto::AtomEnum::STRING,
                b"KDE Connect presenter",
            )
            .map_err(|e| e.to_string())?;
            // Clicks go through: an empty input region.
            conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::INPUT,
                xproto::ClipOrdering::UNSORTED,
                window,
                0,
                0,
                &[],
            )
            .map_err(|e| format!("SHAPE: {e}"))?;
            let gc = conn.generate_id().map_err(|e| e.to_string())?;
            conn.create_gc(gc, window, &xproto::CreateGCAux::new()).map_err(|e| e.to_string())?;
            let lsb_first = conn.setup().bitmap_format_bit_order == ImageOrder::LSB_FIRST;
            let mask = if argb.is_none() {
                let pixmap = conn.generate_id().map_err(|e| e.to_string())?;
                conn.create_pixmap(1, pixmap, window, w, h).map_err(|e| e.to_string())?;
                let mgc = conn.generate_id().map_err(|e| e.to_string())?;
                conn.create_gc(mgc, pixmap, &xproto::CreateGCAux::new()).map_err(|e| e.to_string())?;
                let row = (usize::from(w)).div_ceil(32) * 4;
                Some((pixmap, mgc, vec![0u8; row * usize::from(h)]))
            } else {
                None
            };
            conn.flush().map_err(|e| e.to_string())?;
            Ok(Screen {
                conn,
                window,
                gc,
                depth,
                x,
                y,
                w,
                h,
                mask,
                mapped: false,
                last_raise: Instant::now(),
                lsb_first,
            })
        }

        pub fn backend(&self) -> &'static str {
            if self.mask.is_some() { "x11-shaped" } else { "x11-argb" }
        }

        fn raise(&mut self) -> Result<(), String> {
            let aux = xproto::ConfigureWindowAux::new()
                .stack_mode(xproto::StackMode::ABOVE)
                .x(i32::from(self.x))
                .y(i32::from(self.y));
            self.conn.configure_window(self.window, &aux).map_err(|e| e.to_string())?;
            self.last_raise = Instant::now();
            Ok(())
        }
    }

    impl Surface for Screen {
        fn size(&self) -> (u32, u32) {
            (u32::from(self.w), u32::from(self.h))
        }

        fn show(&mut self, frame: &Pixmap, r: Rect) -> Result<(), String> {
            let fw = frame.width() as usize;
            let src = frame.data();
            let (rw, rh) = ((r.x1 - r.x0) as usize, (r.y1 - r.y0) as usize);
            let shaped = self.mask.is_some();
            // BGRA, premultiplied for the 32-bit visual; plain colour where the window is shaped.
            let mut out = Vec::with_capacity(rw * rh * 4);
            for y in r.y0 as usize..r.y1 as usize {
                for x in r.x0 as usize..r.x1 as usize {
                    let i = (y * fw + x) * 4;
                    let (rr, g, b, a) = (src[i], src[i + 1], src[i + 2], src[i + 3]);
                    if shaped && a > 0 {
                        let un =
                            |c: u8| ((u16::from(c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8;
                        out.extend_from_slice(&[un(b), un(g), un(rr), 255]);
                    } else {
                        out.extend_from_slice(&[b, g, rr, a]);
                    }
                }
            }
            // Requests are limited in size: send at most ~1 MB of rows at a time.
            let rows_per = (1_000_000 / (rw * 4)).max(1);
            for (k, chunk) in out.chunks(rows_per * rw * 4).enumerate() {
                let rows = chunk.len() / (rw * 4);
                self.conn
                    .put_image(
                        ImageFormat::Z_PIXMAP,
                        self.window,
                        self.gc,
                        rw as u16,
                        rows as u16,
                        r.x0 as i16,
                        (r.y0 as usize + k * rows_per) as i16,
                        0,
                        self.depth,
                        chunk,
                    )
                    .map_err(|e| e.to_string())?;
            }
            if let Some((pixmap, mgc, bits)) = self.mask.as_mut() {
                let row = usize::from(self.w).div_ceil(32) * 4;
                for y in r.y0 as usize..r.y1 as usize {
                    for x in r.x0 as usize..r.x1 as usize {
                        let on = src[(y * fw + x) * 4 + 3] > 40;
                        let byte = &mut bits[y * row + x / 8];
                        let bit = if self.lsb_first { 1 << (x % 8) } else { 0x80 >> (x % 8) };
                        if on {
                            *byte |= bit;
                        } else {
                            *byte &= !bit;
                        }
                    }
                }
                let rows_per = (1_000_000 / row).max(1);
                let (y0, y1) = (r.y0 as usize, r.y1 as usize);
                let mut y = y0;
                while y < y1 {
                    let n = rows_per.min(y1 - y);
                    self.conn
                        .put_image(
                            ImageFormat::Z_PIXMAP,
                            *pixmap,
                            *mgc,
                            self.w,
                            n as u16,
                            0,
                            y as i16,
                            0,
                            1,
                            &bits[y * row..(y + n) * row],
                        )
                        .map_err(|e| e.to_string())?;
                    y += n;
                }
                self.conn
                    .shape_mask(shape::SO::SET, shape::SK::BOUNDING, self.window, 0, 0, *pixmap)
                    .map_err(|e| e.to_string())?;
            }
            if !self.mapped {
                self.conn.map_window(self.window).map_err(|e| e.to_string())?;
                self.mapped = true;
                self.raise()?;
            } else if self.last_raise.elapsed() > Duration::from_millis(500) {
                // A slideshow going full screen may stack above us: stay on top.
                self.raise()?;
            }
            self.conn.flush().map_err(|e| e.to_string())
        }

        fn hide(&mut self) -> Result<(), String> {
            if self.mapped {
                self.conn.unmap_window(self.window).map_err(|e| e.to_string())?;
                self.mapped = false;
            }
            self.conn.flush().map_err(|e| e.to_string())
        }

        fn poll(&mut self) -> bool {
            let mut redraw = false;
            while let Ok(Some(event)) = self.conn.poll_for_event() {
                if let Event::Expose(_) = event {
                    redraw = true;
                }
            }
            redraw
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    #[test]
    fn pointer_and_ink_land_where_expected() {
        let mut s = Scene::new(400, 200);
        let r = s.apply(Msg::Pointer { x: 0.25, y: 0.5 }).unwrap();
        s.compose(r.clamp(400, 200).unwrap());
        assert_eq!(px(&s.frame, 100, 100)[0], 255);
        assert_eq!(px(&s.frame, 300, 100)[3], 0);
        // A 100x100 pad maps to the centred 200x200 square: pad (50, 50) is screen (200, 100).
        s.apply(Msg::InkBegin { width: 100.0, height: 100.0 });
        for x in [10.0, 50.0, 90.0] {
            let r = s
                .apply(Msg::Ink { x, y: 50.0, pressure: 1.0, tool: Tool::Pen, touching: true, active: true })
                .unwrap();
            s.compose(r.clamp(400, 200).unwrap());
        }
        assert!(px(&s.frame, 200, 100)[3] > 200, "ink at the pad's centre");
        assert_eq!(px(&s.frame, 200, 20)[3], 0);
        let r = s
            .apply(Msg::Ink {
                x: 50.0,
                y: 50.0,
                pressure: 1.0,
                tool: Tool::Rubber,
                touching: true,
                active: true,
            })
            .unwrap();
        s.compose(r.clamp(400, 200).unwrap());
        assert_eq!(px(&s.ink, 200, 100)[3], 0, "rubbed out");
        s.apply(Msg::InkEnd);
        assert!(s.visible(), "the pointer is still up");
        s.apply(Msg::PointerHide);
        assert!(!s.visible());
    }
}
