//! A transparent, click-through window over the whole screen that shows the presenter's laser
//! pointer and what is drawn on the phone. It runs on its own thread, fed by messages, and
//! appears only while it has something to show.
//!
//! On X11 (and XWayland) the window is override-redirect, so it never takes focus from the
//! presentation, and its input region is empty, so clicks go through. With a compositor it uses
//! a 32-bit visual and real transparency; without one it shapes the window to the drawn pixels.
//! On Windows it is a layered window (klink-win).

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint,
    Stroke, Transform,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Rubber,
}

/// What a pen stroke becomes: free ink or a shape dragged from where it went down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Free,
    Line,
    Rect,
    Circle,
    Arrow,
}

/// What is under the ink: the screen itself, a plain board, or a screenshot frozen to draw on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Background {
    #[default]
    None,
    White,
    Black,
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAction {
    New,
    Next,
    Previous,
    Delete,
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
    /// The pen's colour, size (1 is normal) and shape, for what is drawn next.
    Style {
        color: [u8; 3],
        size: f32,
        shape: Shape,
    },
    Undo,
    Redo,
    /// What is under the ink, and whether a grid is drawn on a white or black board.
    Background(Background, bool),
    Page(PageAction),
    /// A PNG (text written on the phone) placed at pad units, `w` wide.
    Image {
        x: f32,
        y: f32,
        w: f32,
        png: Vec<u8>,
    },
    /// Saves the board as a picture in ~/Pictures/Knit.
    Save,
    /// Takes the colour under pad point (x, y) on the screen.
    Pick {
        x: f32,
        y: f32,
    },
    /// Sends a screenshot to the phone (the screen shown under its pad).
    Capture,
}

/// What the board tells the phone.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// The page shown, of how many, and what is under its ink.
    Page {
        page: usize,
        pages: usize,
        background: Background,
        grid: bool,
    },
    Picked([u8; 3]),
    Saved(String),
    Screen(std::path::PathBuf),
    Failed(String),
}

type ReplyFn = Box<dyn Fn(Reply) + Send>;
static REPLY: Mutex<Option<ReplyFn>> = Mutex::new(None);

/// Where the board's replies go (the digitizer plugin, which sends them to the phone).
pub fn on_reply(f: impl Fn(Reply) + Send + 'static) {
    if let Ok(mut r) = REPLY.lock() {
        *r = Some(Box::new(f));
    }
}

fn reply(r: Reply) {
    if let Ok(f) = REPLY.lock()
        && let Some(f) = f.as_ref()
    {
        f(r);
    }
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
                .spawn(move || match native::Screen::open() {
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

/// Something that can show a frame: the X11 or Windows window.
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

/// One thing drawn on a page, in screen pixels, kept so it can be undone and drawn again.
#[derive(Clone)]
enum Item {
    /// Points with the width there; erasing clears the ink under it.
    Stroke {
        color: [u8; 3],
        erase: bool,
        points: Vec<(f32, f32, f32)>,
    },
    Shape {
        shape: Shape,
        color: [u8; 3],
        width: f32,
        from: (f32, f32),
        to: (f32, f32),
    },
    Image {
        x: f32,
        y: f32,
        pix: Pixmap,
    },
    /// Clear wipes what came before it; undoing it brings that back.
    Clear,
}

#[derive(Default)]
struct Page {
    items: Vec<Item>,
    undone: Vec<Item>,
    background: Background,
    /// A grid on a white or black board.
    grid: bool,
    /// The frozen screen under a Screen background, at the overlay's size.
    shot: Option<Pixmap>,
}

/// What the overlay shows, drawn in pixels.
struct Scene {
    w: u32,
    h: u32,
    /// Ink that stays: the strokes.
    ink: Pixmap,
    /// The page's background, drawn; none when the screen shows through.
    base: Option<Pixmap>,
    /// The frame sent to the window: background, ink, then pointer and hover marks.
    frame: Pixmap,
    pointer: Option<(f32, f32)>,
    hover: Option<(f32, f32, Tool)>,
    /// Pad units to screen pixels: scale, then offset.
    map: Option<(f32, f32, f32)>,
    last_pen: Option<(f32, f32, f32)>,
    ink_shown: bool,
    pages: Vec<Page>,
    page: usize,
    color: [u8; 3],
    size: f32,
    shape: Shape,
    /// The stroke or shape the pen is drawing now.
    current: Option<Item>,
}

const POINTER_RADIUS: f32 = 0.012;
const YELLOW: [u8; 3] = [255, 214, 10];

fn paint(color: [u8; 3], erase: bool) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Paint::default() };
    p.set_color_rgba8(color[0], color[1], color[2], 255);
    if erase {
        p.blend_mode = BlendMode::Clear;
    }
    p
}

fn round(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

/// One piece of a stroke, from [a] to [b], each with its width.
fn segment(p: &mut Pixmap, color: [u8; 3], erase: bool, a: (f32, f32, f32), b: (f32, f32, f32)) -> Rect {
    let mut pb = PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(b.0 + 0.01, b.1);
    if let Some(path) = pb.finish() {
        p.stroke_path(&path, &paint(color, erase), &round((a.2 + b.2) / 2.0), Transform::identity(), None);
    }
    let r = a.2.max(b.2);
    Rect::around(a.0, a.1, r).union(Rect::around(b.0, b.1, r))
}

fn shape_path(shape: Shape, from: (f32, f32), to: (f32, f32), width: f32) -> Option<tiny_skia::Path> {
    let (l, t, r, b) = (from.0.min(to.0), from.1.min(to.1), from.0.max(to.0), from.1.max(to.1));
    match shape {
        Shape::Rect => {
            Some(PathBuilder::from_rect(tiny_skia::Rect::from_ltrb(l, t, r.max(l + 1.0), b.max(t + 1.0))?))
        }
        Shape::Circle => {
            PathBuilder::from_oval(tiny_skia::Rect::from_ltrb(l, t, r.max(l + 1.0), b.max(t + 1.0))?)
        }
        Shape::Free | Shape::Line | Shape::Arrow => {
            let mut pb = PathBuilder::new();
            pb.move_to(from.0, from.1);
            pb.line_to(to.0 + 0.01, to.1);
            if shape == Shape::Arrow {
                let angle = (to.1 - from.1).atan2(to.0 - from.0);
                let head = (width * 4.0).max(16.0);
                for side in [-0.45f32, 0.45] {
                    pb.move_to(to.0, to.1);
                    pb.line_to(to.0 - head * (angle + side).cos(), to.1 - head * (angle + side).sin());
                }
            }
            pb.finish()
        }
    }
}

fn shape_rect(from: (f32, f32), to: (f32, f32), width: f32) -> Rect {
    let m = (width * 4.0).max(16.0) + width;
    Rect::around(from.0, from.1, m).union(Rect::around(to.0, to.1, m))
}

/// Draws an item onto [p]; returns the area it covers.
fn render(p: &mut Pixmap, item: &Item) -> Option<Rect> {
    match item {
        Item::Stroke { color, erase, points } => {
            let first = *points.first()?;
            let mut r = Rect::around(first.0, first.1, first.2);
            let mut last = first;
            for &pt in points.iter().skip(usize::from(points.len() > 1)) {
                r = r.union(segment(p, *color, *erase, last, pt));
                last = pt;
            }
            Some(r)
        }
        Item::Shape { shape, color, width, from, to } => {
            let path = shape_path(*shape, *from, *to, *width)?;
            p.stroke_path(&path, &paint(*color, false), &round(*width), Transform::identity(), None);
            Some(shape_rect(*from, *to, *width))
        }
        Item::Image { x, y, pix } => {
            p.draw_pixmap(
                *x as i32,
                *y as i32,
                pix.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            Some(Rect {
                x0: *x as i32,
                y0: *y as i32,
                x1: *x as i32 + pix.width() as i32,
                y1: *y as i32 + pix.height() as i32,
            })
        }
        Item::Clear => None,
    }
}

/// [src] stretched to w x h.
fn scaled(src: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w.max(1), h.max(1))?;
    let t = Transform::from_scale(w as f32 / src.width() as f32, h as f32 / src.height() as f32);
    out.draw_pixmap(
        0,
        0,
        src.as_ref(),
        &PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() },
        t,
        None,
    );
    Some(out)
}

impl Scene {
    fn new(w: u32, h: u32) -> Scene {
        let p = || Pixmap::new(w.max(1), h.max(1)).unwrap_or_else(|| unreachable!("non-zero size"));
        Scene {
            w,
            h,
            ink: p(),
            base: None,
            frame: p(),
            pointer: None,
            hover: None,
            map: None,
            last_pen: None,
            ink_shown: false,
            pages: vec![Page::default()],
            page: 0,
            color: YELLOW,
            size: 1.0,
            shape: Shape::Free,
            current: None,
        }
    }

    fn all(&self) -> Rect {
        Rect { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 }
    }

    fn pointer_radius(&self) -> f32 {
        (self.w.min(self.h) as f32 * POINTER_RADIUS).max(6.0)
    }

    fn mark_rect(&self) -> Option<Rect> {
        let r = self.pointer_radius() * 2.2;
        let a = self.pointer.map(|(x, y)| Rect::around(x, y, r));
        let b = self.hover.map(|(x, y, _)| Rect::around(x, y, 24.0));
        let c = match &self.current {
            Some(Item::Shape { from, to, width, .. }) => Some(shape_rect(*from, *to, *width)),
            _ => None,
        };
        [a, b, c].into_iter().flatten().reduce(Rect::union)
    }

    fn visible(&self) -> bool {
        self.pointer.is_some() || self.hover.is_some() || self.ink_shown
    }

    fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let (s, ox, oy) = self.map.unwrap_or((1.0, 0.0, 0.0));
        (ox + x * s, oy + y * s)
    }

    fn scale(&self) -> f32 {
        self.map.map_or(1.0, |m| m.0).clamp(0.5, 4.0)
    }

    /// The pad point (x, y) in screen pixels, clamped to the screen.
    pub fn screen_point(&self, x: f32, y: f32) -> (u32, u32) {
        let (sx, sy) = self.to_screen(x, y);
        (
            (sx.max(0.0) as u32).min(self.w.saturating_sub(1)),
            (sy.max(0.0) as u32).min(self.h.saturating_sub(1)),
        )
    }

    fn page_reply(&self) {
        let Page { background, grid, .. } = self.pages[self.page];
        reply(Reply::Page { page: self.page + 1, pages: self.pages.len(), background, grid });
    }

    /// Draws the page again from its items: after undo, redo, or a page change.
    fn rebuild(&mut self) -> Option<Rect> {
        self.ink.fill(Color::TRANSPARENT);
        let page = &self.pages[self.page];
        let from = page.items.iter().rposition(|i| matches!(i, Item::Clear)).map_or(0, |i| i + 1);
        for item in &page.items[from..] {
            render(&mut self.ink, item);
        }
        self.base = match page.background {
            Background::None => None,
            Background::White | Background::Black => {
                let mut b = Pixmap::new(self.w.max(1), self.h.max(1))?;
                let (fill, line) = if page.background == Background::Black {
                    ([17, 17, 17], [58, 64, 74])
                } else {
                    ([255, 255, 255], [205, 215, 230])
                };
                b.fill(Color::from_rgba8(fill[0], fill[1], fill[2], 255));
                if page.grid {
                    let step = (self.w.min(self.h) as f32 / 24.0).max(16.0);
                    let mut pb = PathBuilder::new();
                    let mut x = step;
                    while x < self.w as f32 {
                        pb.move_to(x, 0.0);
                        pb.line_to(x, self.h as f32);
                        x += step;
                    }
                    let mut y = step;
                    while y < self.h as f32 {
                        pb.move_to(0.0, y);
                        pb.line_to(self.w as f32, y);
                        y += step;
                    }
                    if let Some(path) = pb.finish() {
                        let mut p = Paint::default();
                        p.set_color_rgba8(line[0], line[1], line[2], 255);
                        b.stroke_path(
                            &path,
                            &p,
                            &Stroke { width: 1.0, ..Stroke::default() },
                            Transform::identity(),
                            None,
                        );
                    }
                }
                Some(b)
            }
            Background::Screen => page.shot.clone(),
        };
        Some(self.all())
    }

    /// The pen went up: what it drew becomes part of the page.
    fn finish(&mut self) -> Option<Rect> {
        self.last_pen = None;
        let item = self.current.take()?;
        let dirty = match &item {
            Item::Shape { .. } => render(&mut self.ink, &item),
            _ => None,
        };
        let page = &mut self.pages[self.page];
        page.items.push(item);
        page.undone.clear();
        dirty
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
                // A new pad size (the phone turned, or went full screen) keeps the board.
                self.ink_shown = true;
                dirty = self.finish();
                dirty = [dirty, Some(self.all())].into_iter().flatten().reduce(Rect::union);
            }
            Msg::Ink { x, y, pressure, tool, touching, active } => {
                let (sx, sy) = self.to_screen(x, y);
                self.ink_shown = true;
                self.hover = active.then_some((sx, sy, tool));
                if touching && active {
                    dirty = self.stroke(sx, sy, pressure, tool);
                } else {
                    dirty = self.finish();
                }
            }
            Msg::InkClear => {
                self.finish();
                let page = &mut self.pages[self.page];
                if !page.items.is_empty() && !matches!(page.items.last(), Some(Item::Clear)) {
                    page.items.push(Item::Clear);
                    page.undone.clear();
                }
                self.ink.fill(Color::TRANSPARENT);
                dirty = Some(self.all());
            }
            Msg::InkEnd => {
                *self = Scene { pointer: self.pointer, ..Scene::new(self.w, self.h) };
                dirty = Some(self.all());
            }
            Msg::Style { color, size, shape } => {
                self.finish();
                (self.color, self.size, self.shape) = (color, size.clamp(0.25, 8.0), shape);
            }
            Msg::Undo => {
                self.finish();
                let page = &mut self.pages[self.page];
                if let Some(item) = page.items.pop() {
                    page.undone.push(item);
                    dirty = self.rebuild();
                }
            }
            Msg::Redo => {
                self.finish();
                let page = &mut self.pages[self.page];
                if let Some(item) = page.undone.pop() {
                    page.items.push(item);
                    dirty = self.rebuild();
                }
            }
            Msg::Background(b, grid) => {
                let page = &mut self.pages[self.page];
                (page.background, page.grid) = (b, grid);
                self.ink_shown = true;
                dirty = self.rebuild();
            }
            Msg::Page(action) => {
                self.finish();
                match action {
                    PageAction::New => {
                        let Page { background: bg, grid, .. } = self.pages[self.page];
                        self.pages.push(Page {
                            background: if bg == Background::Screen { Background::None } else { bg },
                            grid,
                            ..Page::default()
                        });
                        self.page = self.pages.len() - 1;
                    }
                    PageAction::Next => self.page = (self.page + 1).min(self.pages.len() - 1),
                    PageAction::Previous => self.page = self.page.saturating_sub(1),
                    PageAction::Delete => {
                        if self.pages.len() > 1 {
                            self.pages.remove(self.page);
                        } else {
                            self.pages[0] = Page::default();
                        }
                        self.page = self.page.min(self.pages.len() - 1);
                    }
                }
                self.page_reply();
                dirty = self.rebuild();
            }
            Msg::Image { x, y, w, png } => {
                self.finish();
                let (sx, sy) = self.to_screen(x, y);
                let s = self.map.map_or(1.0, |m| m.0);
                if let Ok(img) = Pixmap::decode_png(&png)
                    && let Some(pix) = scaled(
                        &img,
                        (w * s).max(1.0) as u32,
                        (w * s * img.height() as f32 / img.width() as f32).max(1.0) as u32,
                    )
                {
                    let item = Item::Image { x: sx, y: sy, pix };
                    dirty = render(&mut self.ink, &item);
                    let page = &mut self.pages[self.page];
                    page.items.push(item);
                    page.undone.clear();
                    self.ink_shown = true;
                }
            }
            // Handled by `run`, which can hide the window and take screenshots.
            Msg::Save | Msg::Pick { .. } | Msg::Capture => {}
        }
        [before, self.mark_rect(), dirty].into_iter().flatten().reduce(Rect::union)
    }

    fn stroke(&mut self, x: f32, y: f32, pressure: f32, tool: Tool) -> Option<Rect> {
        let scale = self.scale();
        let erase = tool == Tool::Rubber;
        let width = if erase {
            28.0 * scale * self.size.max(1.0)
        } else {
            (1.5 + 5.0 * pressure.clamp(0.0, 1.0)) * scale * self.size
        };
        if !erase && self.shape != Shape::Free {
            match &mut self.current {
                Some(Item::Shape { to, .. }) => *to = (x, y),
                _ => {
                    self.current = Some(Item::Shape {
                        shape: self.shape,
                        color: self.color,
                        width: 3.0 * scale * self.size,
                        from: (x, y),
                        to: (x, y),
                    });
                }
            }
            return None; // mark_rect covers the preview
        }
        let pt = (x, y, width);
        let prev = self.last_pen.unwrap_or(pt);
        match &mut self.current {
            Some(Item::Stroke { points, erase: e, .. }) if *e == erase => points.push(pt),
            _ => {
                self.finish();
                self.current = Some(Item::Stroke { color: self.color, erase, points: vec![pt] });
            }
        }
        self.last_pen = Some(pt);
        Some(segment(&mut self.ink, self.color, erase, prev, pt))
    }

    /// The frozen screen for a Screen background, taken by `run`.
    fn set_shot(&mut self, shot: &Pixmap) {
        self.pages[self.page].shot = scaled(shot, self.w, self.h);
    }

    /// Rebuilds the frame inside [r]: the background, the ink, then the marks.
    fn compose(&mut self, r: Rect) {
        let stride = self.w as usize * 4;
        let (x0, x1) = (r.x0 as usize * 4, r.x1 as usize * 4);
        {
            let ink = self.ink.data();
            let frame = self.frame.data_mut();
            match &self.base {
                None => {
                    for y in r.y0 as usize..r.y1 as usize {
                        frame[y * stride + x0..y * stride + x1]
                            .copy_from_slice(&ink[y * stride + x0..y * stride + x1]);
                    }
                }
                // Premultiplied ink over the background.
                Some(base) => {
                    let base = base.data();
                    for y in r.y0 as usize..r.y1 as usize {
                        for i in (y * stride + x0..y * stride + x1).step_by(4) {
                            let a = u16::from(ink[i + 3]);
                            for c in 0..4 {
                                frame[i + c] = (u16::from(ink[i + c])
                                    + u16::from(base[i + c]) * (255 - a) / 255)
                                    .min(255) as u8;
                            }
                        }
                    }
                }
            }
        }
        if let Some(item @ Item::Shape { .. }) = &self.current {
            render(&mut self.frame, item);
        }
        if let Some((x, y, tool)) = self.hover {
            let mut paint = Paint { anti_alias: true, ..Paint::default() };
            let (c, rad) = match tool {
                Tool::Pen => ([self.color[0], self.color[1], self.color[2], 200], 4.0),
                Tool::Rubber => ([255, 255, 255, 160], 14.0 * self.size.max(1.0)),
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

/// A screenshot of the primary monitor (what the overlay covers), as PNG whatever the file's name.
#[cfg(windows)]
fn screenshot(path: &std::path::Path) -> Result<(), String> {
    let (w, h, rgba) = klink_win::screen::capture()?;
    let size = tiny_skia::IntSize::from_wh(w, h).ok_or("no screen")?;
    let shot = Pixmap::from_vec(rgba, size).ok_or("the screenshot failed")?;
    shot.save_png(path).map_err(|e| e.to_string())
}

/// A screenshot of the whole desktop (what the overlay covers), with KDE's Spectacle, else grim.
#[cfg(not(windows))]
fn screenshot(path: &std::path::Path) -> Result<(), String> {
    let _ = std::fs::remove_file(path);
    let spectacle = std::process::Command::new("spectacle").args(["-b", "-n", "-f", "-o"]).arg(path).output();
    if !path.exists() {
        let grim = std::process::Command::new("grim").arg(path).output();
        if !path.exists() {
            return Err(match (spectacle, grim) {
                (Err(_), Err(_)) => "no screenshot tool: install Spectacle (KDE) or grim".into(),
                _ => "the screenshot failed".into(),
            });
        }
    }
    Ok(())
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into).join(name)
}

/// Knit\Board <local time>.png in the user's Pictures folder.
#[cfg(windows)]
fn save_path() -> std::path::PathBuf {
    klink_win::pictures().unwrap_or_else(std::env::temp_dir).join("Knit").join(format!("Board {}.png", klink_win::local_stamp()))
}

/// ~/Pictures/Knit/Board <local time>.png
#[cfg(not(windows))]
fn save_path() -> std::path::PathBuf {
    let stamp = std::process::Command::new("date")
        .arg("+%Y-%m-%d %H.%M.%S")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            format!(
                "{}",
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
            )
        });
    let home = std::env::var_os("HOME").map_or_else(std::env::temp_dir, Into::into);
    home.join("Pictures/Knit").join(format!("Board {stamp}.png"))
}

fn run(mut screen: native::Screen, rx: Receiver<Msg>) {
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
            match &m {
                Msg::Pointer { .. } => last_pointer = Instant::now(),
                Msg::Background(Background::Screen, _) => {
                    // The screen without the overlay on it.
                    if shown {
                        let _ = screen.hide();
                        shown = false;
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    let path = temp("knit-board-shot.png");
                    match screenshot(&path).and_then(|()| Pixmap::load_png(&path).map_err(|e| e.to_string()))
                    {
                        Ok(shot) => scene.set_shot(&shot),
                        Err(e) => {
                            reply(Reply::Failed(e));
                            continue;
                        }
                    }
                }
                Msg::Pick { x, y } => {
                    let path = temp("knit-board-pick.png");
                    match screenshot(&path).and_then(|()| Pixmap::load_png(&path).map_err(|e| e.to_string()))
                    {
                        Ok(shot) => {
                            let (sx, sy) = scene.screen_point(*x, *y);
                            let (px, py) = (sx * shot.width() / w.max(1), sy * shot.height() / h.max(1));
                            if let Some(c) = shot.pixel(px, py) {
                                let c = c.demultiply();
                                let color = [c.red(), c.green(), c.blue()];
                                scene.apply(Msg::Style { color, size: scene.size, shape: scene.shape });
                                reply(Reply::Picked(color));
                            }
                        }
                        Err(e) => reply(Reply::Failed(e)),
                    }
                }
                Msg::Capture => {
                    // Small and quick: a JPEG of what the screen shows now, ink included.
                    let path = temp("knit-board-screen.jpg");
                    match screenshot(&path) {
                        Ok(()) => reply(Reply::Screen(path)),
                        Err(e) => reply(Reply::Failed(e)),
                    }
                }
                Msg::Save => {
                    let path = save_path();
                    let _ = path.parent().map(std::fs::create_dir_all);
                    // On the bare screen the ink is saved with what it was drawn over.
                    let r = if scene.base.is_none() {
                        screenshot(&path)
                    } else {
                        // Without the pen's hover ring and the laser pointer.
                        let marks = (scene.hover.take(), scene.pointer.take());
                        scene.compose(scene.all());
                        let saved = scene.frame.save_png(&path).map_err(|e| e.to_string());
                        (scene.hover, scene.pointer) = marks;
                        scene.compose(scene.all());
                        saved
                    };
                    match r {
                        Ok(()) => reply(Reply::Saved(path.display().to_string())),
                        Err(e) => reply(Reply::Failed(e)),
                    }
                }
                _ => {}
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

#[cfg(windows)]
mod native {
    use super::*;

    pub struct Screen(klink_win::screen::Window);

    impl Screen {
        pub fn open() -> Result<Screen, String> {
            klink_win::screen::Window::open().map(Screen)
        }
        pub fn backend(&self) -> &'static str {
            "windows"
        }
    }

    impl Surface for Screen {
        fn size(&self) -> (u32, u32) {
            self.0.size()
        }
        fn show(&mut self, frame: &Pixmap, dirty: Rect) -> Result<(), String> {
            let (w, h) = self.0.size();
            let Some(r) = dirty.clamp(w, h) else { return Ok(()) };
            self.0.show(frame.data(), (r.x0 as u32, r.y0 as u32, r.x1 as u32, r.y1 as u32))
        }
        fn hide(&mut self) -> Result<(), String> {
            self.0.hide();
            Ok(())
        }
        fn poll(&mut self) -> bool {
            self.0.poll();
            false
        }
    }
}

#[cfg(not(windows))]
use x11 as native;

#[cfg(not(windows))]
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
                b"Knit presenter",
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

    #[test]
    fn board_undo_redo_shapes_background_pages() {
        let mut s = Scene::new(200, 200);
        s.apply(Msg::InkBegin { width: 200.0, height: 200.0 });
        let pen = |s: &mut Scene, x: f32, y: f32, touching: bool| {
            s.apply(Msg::Ink { x, y, pressure: 1.0, tool: Tool::Pen, touching, active: true });
        };
        s.apply(Msg::Style { color: [0, 0, 255], size: 1.0, shape: Shape::Free });
        pen(&mut s, 20.0, 20.0, true);
        pen(&mut s, 60.0, 20.0, true);
        pen(&mut s, 60.0, 20.0, false);
        assert_eq!(px(&s.ink, 40, 20)[2], 255, "blue ink");
        s.apply(Msg::Undo);
        assert_eq!(px(&s.ink, 40, 20)[3], 0, "undone");
        s.apply(Msg::Redo);
        assert!(px(&s.ink, 40, 20)[3] > 200, "redone");
        // A rectangle dragged from (100,100) to (150,150): its edge, not its middle.
        s.apply(Msg::Style { color: [255, 0, 0], size: 1.0, shape: Shape::Rect });
        pen(&mut s, 100.0, 100.0, true);
        pen(&mut s, 150.0, 150.0, true);
        assert_eq!(px(&s.ink, 100, 125)[3], 0, "only previewed while dragging");
        pen(&mut s, 150.0, 150.0, false);
        assert!(px(&s.ink, 100, 125)[3] > 100, "edge drawn on release");
        assert_eq!(px(&s.ink, 125, 125)[3], 0, "hollow");
        // A white board under the ink.
        s.apply(Msg::Background(Background::White, false));
        s.compose(s.all());
        assert_eq!(px(&s.frame, 190, 190), [255, 255, 255, 255]);
        assert_eq!(px(&s.frame, 16, 190), [255, 255, 255, 255], "no grid");
        // The grid goes on either board, under the ink. Its first line is at 16.
        for (board, fill) in [(Background::White, 255), (Background::Black, 17)] {
            s.apply(Msg::Background(board, true));
            s.compose(s.all());
            assert_eq!(px(&s.frame, 190, 190), [fill, fill, fill, 255], "{board:?} between the lines");
            assert_ne!(px(&s.frame, 16, 190), [fill, fill, fill, 255], "{board:?} on a line");
            assert_eq!(px(&s.frame, 40, 20)[2], 255, "{board:?} under the ink");
        }
        // Clear, then undo the clear.
        s.apply(Msg::InkClear);
        assert_eq!(px(&s.ink, 40, 20)[3], 0);
        s.apply(Msg::Undo);
        assert!(px(&s.ink, 40, 20)[3] > 200, "clear undone");
        // A new page is empty and keeps the background; going back shows the first.
        s.apply(Msg::Page(PageAction::New));
        assert_eq!((s.page, s.pages.len()), (1, 2));
        assert_eq!(px(&s.ink, 40, 20)[3], 0);
        assert!(s.base.is_some());
        assert_eq!((s.pages[1].background, s.pages[1].grid), (Background::Black, true));
        s.apply(Msg::Page(PageAction::Previous));
        assert!(px(&s.ink, 40, 20)[3] > 200);
    }
}
