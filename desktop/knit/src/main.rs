// On Windows the window opens without a console beside it.
#![cfg_attr(windows, windows_subsystem = "windows")]
//! Knit's window (Linux and Windows): one page with the devices, what to send, the features the
//! phone lends this computer, the clipboard, this computer's commands and synced folders. It talks
//! to the klink service over its control socket, the way `klink ctl` does, but stays connected to
//! get its events.

#[cfg(unix)]
mod cli;
mod ring;
mod state;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(windows)]
mod unlock;
#[cfg(windows)]
mod wintray;

use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use state::{Feature, State};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(0, 0, 0);
const CARD: Color32 = Color32::from_rgb(0x0B, 0x0B, 0x0B);
const RAISED: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
const LINE: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
const CHIP: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
const TEXT: Color32 = Color32::from_rgb(0xF2, 0xF2, 0xF2);
const SOFT: Color32 = Color32::from_rgb(0xD0, 0xD0, 0xD0);
const MUTED: Color32 = Color32::from_rgb(0x8A, 0x8A, 0x8A);
const ACCENT: Color32 = Color32::from_rgb(0xE0, 0x21, 0x8A);
const ACCENT_TEXT: Color32 = Color32::from_rgb(0xFF, 0x8C, 0xC6);
const ACCENT_BG: Color32 = Color32::from_rgb(0x2A, 0x0A, 0x1B);

fn main() -> eframe::Result {
    // `knit devices` and the like; on Windows bin\knit.exe (src/bin/knit-cli.rs) does this.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let exe = std::env::current_exe().unwrap_or_default();
        if let Some(mut c) = cli::command(&[exe.parent().unwrap_or(Path::new("."))]) {
            eprintln!("knit: cannot start klink: {}", c.exec());
            std::process::exit(1);
        }
    }
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--tray") {
        tray::run();
    }
    // Windows has no service manager here: the window starts the service, and so does `--tray`
    // (run at sign-in), which then stays in the notification area.
    #[cfg(windows)]
    {
        start_service();
        if std::env::args().nth(1).as_deref() == Some("--tray") {
            wintray::run();
        }
    }
    if std::env::args().nth(1).as_deref() == Some("--ring") {
        return ring::run();
    }
    // Held while the window is open, so that a tray knows it is.
    let _open = window_lock();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Knit")
            .with_app_id("io.github.l41n_pr0t0.klink") // = the .desktop file name, for its icon in docks and task bars
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([560.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native("Knit", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}

// ---- The connection to the service ----

#[cfg(unix)]
fn connect() -> std::io::Result<(Box<dyn BufRead + Send>, Box<dyn Write + Send>)> {
    // The service's socket (klink's control::default_path).
    let path = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("klink.sock");
    let s = std::os::unix::net::UnixStream::connect(path)?;
    Ok((Box::new(std::io::BufReader::new(s.try_clone()?)), Box::new(s)))
}

#[cfg(windows)]
fn connect() -> std::io::Result<(Box<dyn BufRead + Send>, Box<dyn Write + Send>)> {
    // klink's control::default_path: the service's loopback port and the token it asks for first.
    let path = std::env::var_os("LOCALAPPDATA")
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from)
        .join(r"klink\control");
    let text = std::fs::read_to_string(path)?;
    let (port, token) = text.trim().split_once(' ').ok_or_else(|| std::io::Error::other("bad control file"))?;
    let port: u16 = port.parse().map_err(std::io::Error::other)?;
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port))?;
    s.write_all(format!("{token}\n").as_bytes())?;
    Ok((Box::new(std::io::BufReader::new(s.try_clone()?)), Box::new(s)))
}

/// Starts `klink.exe` from this folder, without a console, unless it is already running.
#[cfg(windows)]
fn start_service() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if connect().is_ok() {
        return;
    }
    if let Some(exe) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("klink.exe"))) {
        let _ = std::process::Command::new(exe).creation_flags(CREATE_NO_WINDOW).spawn();
    }
}

pub type Writer = Arc<Mutex<Option<Box<dyn Write + Send>>>>;

/// Keeps one connection up: lines in go to `lines` (`None`: just connected), `wake` runs after each.
pub fn keep_connected(wake: impl Fn() + Send + 'static, lines: Sender<Option<String>>, writer: Writer) {
    std::thread::spawn(move || {
        loop {
            if let Ok((read, write)) = connect() {
                *writer.lock().unwrap() = Some(write);
                let _ = lines.send(None); // connected: the window asks for the lists
                wake();
                for line in read.lines() {
                    let Ok(line) = line else { break };
                    if lines.send(Some(line)).is_err() {
                        return;
                    }
                    wake();
                }
                *writer.lock().unwrap() = None;
                wake();
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// Writes one command line to the service, if connected.
pub fn send(writer: &Writer, line: &str) {
    let mut w = writer.lock().unwrap();
    if let Some(s) = w.as_mut()
        && s.write_all(format!("{line}\n").as_bytes()).and_then(|()| s.flush()).is_err()
    {
        *w = None;
    }
}

// ---- The app ----

struct App {
    state: State,
    lines: Receiver<Option<String>>,
    writer: Writer,
    current: Option<String>,
    /// Phone settings this window turned on (the service cannot read them back).
    dnd: bool,
    bluetooth: bool,
    /// What was picked in the system's dialogs.
    picked: (Sender<Picked>, Receiver<Picked>),
    /// Set up with this window as its owner, so that it opens in front of it.
    dialog: rfd::FileDialog,
    ask: Option<Ask>,
    /// When the service was last asked to look for devices.
    looked: Option<Instant>,
    /// Small pictures of the images in the clipboard list, by file; `None`: not readable.
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    #[cfg(windows)]
    unlock: unlock::Switch,
}

enum Picked {
    /// A command for the service.
    Line(String),
    /// Files and folders for a device, and how many files that is.
    Files(String, Vec<PathBuf>, usize),
}

/// A question on top of the page.
enum Ask {
    /// Which copied thing goes to the phone.
    Clip,
    /// A text or link to send.
    Text(String),
    /// A new command: its name and its line.
    Command(String, String),
}

/// For a tray: the ringing screen in a window of its own, unless the open window shows it.
pub fn open_ring() {
    let Ok(exe) = std::env::current_exe() else { return };
    if window_lock().is_some()
        && let Ok(mut ring) = std::process::Command::new(exe).arg("--ring").spawn()
    {
        std::thread::spawn(move || ring.wait());
    }
}

/// The lock an open window holds; `None` while another one has it.
fn window_lock() -> Option<std::fs::File> {
    let file = data_file()?.with_file_name("window.lock");
    std::fs::create_dir_all(file.parent()?).ok()?;
    let f = std::fs::File::create(file).ok()?;
    f.try_lock().ok().map(|()| f)
}

fn data_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .or_else(|| std::env::var_os("APPDATA").map(std::path::PathBuf::from))?;
    Some(base.join("knit").join("recent.tsv"))
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        look(ctx);
        let (tx, rx) = channel();
        let writer = Arc::new(Mutex::new(None));
        let ctx2 = ctx.clone();
        keep_connected(move || ctx2.request_repaint(), tx, writer.clone());
        let mut state = State::default();
        if let Some(text) = data_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            state.recent = State::recent_from_text(&text);
        }
        App {
            state,
            lines: rx,
            writer,
            current: None,
            dnd: false,
            bluetooth: false,
            picked: channel(),
            dialog: rfd::FileDialog::new(),
            ask: None,
            looked: None,
            thumbs: HashMap::new(),
            #[cfg(windows)]
            unlock: unlock::Switch::new(ctx),
        }
    }

    fn connected(&self) -> bool {
        self.writer.lock().unwrap().is_some()
    }

    fn send(&mut self, line: &str) {
        send(&self.writer, line);
    }

    fn take_lines(&mut self, ctx: &egui::Context) {
        let before = self.state.recent.len();
        let rang = self.state.ringing;
        let mut replies = Vec::new();
        while let Ok(line) = self.lines.try_recv() {
            match line {
                None => replies.extend(["devices", "usb", "sync-folders", "clips", "command-list", "ringing"].map(String::from)),
                Some(line) => replies.extend(self.state.apply(&line)),
            }
        }
        if self.state.ringing != rang {
            use egui::{ViewportCommand as V, WindowLevel};
            if self.state.ringing {
                ctx.send_viewport_cmd(V::Minimized(false));
                ctx.send_viewport_cmd(V::Focus);
            }
            // Above the others while it rings: a program in the background may not take the focus.
            ctx.send_viewport_cmd(V::WindowLevel(if self.state.ringing { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }));
        }
        for p in self.picked.1.try_iter() {
            match p {
                Picked::Line(line) => replies.push(line),
                Picked::Files(id, paths, n) => {
                    // A line break would start another command.
                    let (good, bad): (Vec<_>, Vec<_>) =
                        paths.iter().partition(|p| p.to_str().is_some_and(|p| !p.contains(['\n', '\r'])));
                    if let Some(p) = bad.first() {
                        self.state.say(format!("{}: this name cannot be sent", p.display()));
                    }
                    if n == 0 {
                        self.state.say("There are no files in it");
                    } else if !good.is_empty() {
                        self.state.send_files(&id, n);
                        replies.extend(good.iter().map(|p| format!("share {id} {}", p.display())));
                    }
                }
            }
        }
        if std::mem::take(&mut self.state.add_command) {
            self.ask = Some(Ask::Command(String::new(), String::new()));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if let Some(path) = self.state.open.take() {
            open_folder(&path, false);
        }
        replies.dedup();
        for r in replies {
            self.send(&r);
        }
        if self.state.recent.len() != before
            && let Some(f) = data_file()
        {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            let _ = std::fs::write(f, self.state.recent_to_text());
        }
        // The current device: the one picked, else the first paired one, reachable first.
        if self.current.as_ref().is_none_or(|c| self.state.device(c).is_none_or(|d| !d.paired)) {
            self.current = self.state.first_device();
        }
    }
}

fn look(ctx: &egui::Context) {
    load_fonts(ctx);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = BG;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT;
    ctx.set_visuals(v);
}

fn load_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        ("inter", &include_bytes!("../assets/Inter-Regular.ttf")[..]),
        ("inter-semibold", include_bytes!("../assets/Inter-SemiBold.ttf")),
        ("inter-bold", include_bytes!("../assets/Inter-Bold.ttf")),
        ("mono", include_bytes!("../assets/JetBrainsMono-Medium.ttf")),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, first) in [
        (FontFamily::Proportional, "inter"),
        (FontFamily::Name("semibold".into()), "inter-semibold"),
        (FontFamily::Name("bold".into()), "inter-bold"),
        (FontFamily::Monospace, "mono"),
    ] {
        let mut list = vec![first.to_string()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
}

fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// A small caps label in mono, like the mock-up's section titles.
fn caption(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(mono(11.0)).color(MUTED).extra_letter_spacing(1.5));
}

fn card() -> egui::Frame {
    egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0, LINE)).corner_radius(16)
}

/// A rounded pill: text with an optional icon on the left; one that `click`s is a switch.
fn pill(ui: &mut Ui, text: &str, on: bool, icon: Option<Icon>, click: bool) -> egui::Response {
    let font = if on { semibold(13.0) } else { regular(13.0) };
    let color = if on { ACCENT_TEXT } else { SOFT };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let lead = if icon.is_some() { 20.0 } else { 0.0 };
    let size = vec2(galley.size().x + 24.0 + lead, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, if click { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    let p = ui.painter();
    let fill = if on { ACCENT_BG } else if click && resp.hovered() { CHIP } else if click { RAISED } else { Color32::TRANSPARENT };
    p.rect(rect, 15, fill, Stroke::new(1.0, if on { ACCENT } else { CHIP }), StrokeKind::Inside);
    let mid = rect.left_center() + vec2(12.0, 0.0);
    if let Some(i) = icon {
        paint_icon(p, i, Rect::from_center_size(mid + vec2(6.0, 0.0), Vec2::splat(14.0)), color);
    }
    p.galley(pos2(mid.x + lead, rect.center().y - galley.size().y / 2.0), galley, color);
    if click { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// A round icon button; returns its response.
fn round_button(ui: &mut Ui, icon: Icon, size: f32, fill: Color32, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let resp = resp.on_hover_text(label);
    let bg = if resp.hovered() { RAISED } else { fill };
    ui.painter().rect_filled(rect, size / 2.0 - 4.0, bg);
    paint_icon(ui.painter(), icon, Rect::from_center_size(rect.center(), Vec2::splat(18.0)), SOFT);
    resp
}

// ---- Icons, drawn in strokes so they need no image files ----

#[derive(Clone, Copy)]
enum Icon {
    Present,
    Mirror,
    Camera,
    Wifi,
    Pen,
    Usb,
    Bell,
    Moon,
    Bluetooth,
    Dots,
    Folder,
    Clip,
    File,
    Media,
    Text,
    Files,
    Sound,
    Terminal,
    Lock,
    Plus,
}

fn paint_icon(p: &egui::Painter, icon: Icon, r: Rect, c: Color32) {
    let s = Stroke::new(1.6, c);
    let at = |x: f32, y: f32| pos2(r.left() + x * r.width() / 24.0, r.top() + y * r.height() / 24.0);
    let line = |pts: &[(f32, f32)]| p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), s));
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, rad: f32| {
        p.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), rad, s, StrokeKind::Middle)
    };
    let arc = |cx: f32, cy: f32, rad: f32, a0: f32, a1: f32| {
        let pts = (0..=16).map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / 16.0;
            at(cx + rad * a.cos(), cy + rad * a.sin())
        });
        p.add(Shape::line(pts.collect(), s))
    };
    use std::f32::consts::PI;
    match icon {
        Icon::Present => {
            rect(3.0, 4.0, 21.0, 16.0, 1.5);
            line(&[(12.0, 16.0), (12.0, 20.0)]);
            line(&[(8.0, 20.0), (16.0, 20.0)]);
        }
        Icon::Mirror => {
            rect(2.5, 4.0, 15.5, 14.0, 1.5);
            rect(16.0, 8.0, 21.5, 19.0, 1.2);
            line(&[(6.0, 18.0), (12.0, 18.0)]);
        }
        Icon::Camera => {
            line(&[(3.0, 8.0), (7.0, 6.0), (8.5, 4.0), (15.5, 4.0), (17.0, 6.0), (21.0, 8.0)]);
            rect(3.0, 7.0, 21.0, 19.0, 2.0);
            p.circle_stroke(at(12.0, 12.5), 3.5 * r.width() / 24.0, s);
        }
        Icon::Wifi => {
            for (rad, w) in [(10.0, 0.75), (6.5, 0.75), (3.0, 0.75)] {
                arc(12.0, 19.0, rad, -PI / 2.0 - w, -PI / 2.0 + w);
            }
            p.circle_filled(at(12.0, 19.0), 1.2, c);
        }
        Icon::Pen => {
            line(&[(4.0, 20.0), (5.0, 16.0), (16.0, 5.0), (19.0, 8.0), (8.0, 19.0), (4.0, 20.0)]);
            line(&[(14.0, 7.0), (17.0, 10.0)]);
        }
        Icon::Usb => {
            line(&[(12.0, 3.0), (12.0, 21.0)]);
            line(&[(8.0, 7.0), (12.0, 3.0), (16.0, 7.0)]);
            line(&[(7.0, 11.0), (7.0, 14.0), (12.0, 17.0), (17.0, 14.0), (17.0, 11.0)]);
        }
        Icon::Bell => {
            line(&[(6.0, 16.0), (6.0, 10.0)]);
            arc(12.0, 10.0, 6.0, PI, 2.0 * PI);
            line(&[(18.0, 10.0), (18.0, 16.0)]);
            line(&[(3.5, 17.0), (20.5, 17.0)]);
            line(&[(10.0, 20.5), (14.0, 20.5)]);
        }
        Icon::Moon => {
            arc(12.0, 12.0, 8.0, 0.2 * PI, 1.8 * PI);
            arc(16.0, 9.0, 6.0, 0.62 * PI, 1.38 * PI + 0.9);
        }
        Icon::Bluetooth => {
            line(&[(7.0, 7.0), (17.0, 17.0), (12.0, 22.0), (12.0, 2.0), (17.0, 7.0), (7.0, 17.0)]);
        }
        Icon::Dots => {
            for y in [5.0, 12.0, 19.0] {
                p.circle_filled(at(12.0, y), 1.8, c);
            }
        }
        Icon::File => {
            line(&[(14.0, 3.0), (6.0, 3.0), (6.0, 21.0), (18.0, 21.0), (18.0, 7.0), (14.0, 3.0), (14.0, 7.0), (18.0, 7.0)]);
        }
        Icon::Media => {
            rect(3.0, 5.0, 21.0, 19.0, 1.5);
            line(&[(3.0, 16.0), (8.0, 11.0), (12.0, 15.0), (15.0, 12.0), (21.0, 17.0)]);
            p.circle_filled(at(15.5, 8.8), 1.4, c);
        }
        Icon::Text => {
            line(&[(4.0, 6.0), (20.0, 6.0)]);
            line(&[(4.0, 12.0), (20.0, 12.0)]);
            line(&[(4.0, 18.0), (13.0, 18.0)]);
        }
        Icon::Files => {
            rect(6.0, 2.5, 18.0, 21.5, 2.0);
            line(&[(9.0, 15.0), (9.0, 8.0), (11.0, 8.0), (12.0, 9.5), (15.0, 9.5), (15.0, 15.0), (9.0, 15.0)]);
        }
        Icon::Sound => {
            line(&[(4.0, 9.0), (8.0, 9.0), (13.0, 5.0), (13.0, 19.0), (8.0, 15.0), (4.0, 15.0), (4.0, 9.0)]);
            arc(13.0, 12.0, 4.0, -0.9, 0.9);
            arc(13.0, 12.0, 8.0, -0.9, 0.9);
        }
        Icon::Terminal => {
            line(&[(4.0, 6.0), (10.0, 12.0), (4.0, 18.0)]);
            line(&[(12.0, 19.0), (20.0, 19.0)]);
        }
        Icon::Plus => {
            line(&[(12.0, 5.0), (12.0, 19.0)]);
            line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Lock => {
            rect(5.0, 11.0, 19.0, 21.0, 1.5);
            line(&[(8.0, 11.0), (8.0, 7.0)]);
            arc(12.0, 7.0, 4.0, PI, 2.0 * PI);
            line(&[(16.0, 7.0), (16.0, 11.0)]);
        }
        Icon::Folder => {
            line(&[(3.0, 19.0), (3.0, 5.0), (9.0, 5.0), (11.0, 8.0), (21.0, 8.0), (21.0, 19.0), (3.0, 19.0)]);
        }
        Icon::Clip => {
            rect(5.0, 5.0, 19.0, 21.0, 1.5);
            rect(9.0, 3.0, 15.0, 7.0, 1.0);
        }
    }
}

fn feature_icon(f: Feature) -> Icon {
    match f {
        Feature::Presentation => Icon::Present,
        Feature::Mirror => Icon::Mirror,
        Feature::Camera => Icon::Camera,
        Feature::WifiMirror => Icon::Wifi,
        Feature::Sound => Icon::Sound,
        Feature::Drawing => Icon::Pen,
        Feature::Monitor => Icon::Present,
    }
}

fn duration(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs / 60),
        _ => format!("{} h {:02} min", secs / 3600, secs / 60 % 60),
    }
}

/// "Today, 16:12" or "21 Dec, 11:05" (UTC offset not applied: std has no time zones).
fn when(started: u64) -> String {
    let days_ago = state::now() / 86400 - started / 86400;
    let hm = format!("{:02}:{:02}", started / 3600 % 24, started / 60 % 60);
    match days_ago {
        0 => format!("Today, {hm} UTC"),
        1 => format!("Yesterday, {hm} UTC"),
        n => format!("{n} days ago"),
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.dialog = rfd::FileDialog::new().set_parent(frame);
        self.take_lines(&ctx);
        self.look_for_devices(&ctx);
        ui.painter().rect_filled(ctx.content_rect(), 0, BG);
        if self.state.ringing {
            if ring::screen(ui, &self.state) {
                self.send("found");
                self.state.ringing = false;
            }
            return;
        }

        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 32, right: 32, top: 24, bottom: 32 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 20.0);
                    if !self.connected() {
                        ui.label(egui::RichText::new("Not connected to the Knit service").font(regular(13.0)).color(MUTED));
                    }
                    self.devices(ui);
                    self.device_card(ui);
                    // The rest is for a paired device; without one there is only pairing to do.
                    if self.current.is_none() {
                        return;
                    }
                    self.send_row(ui);
                    self.tiles(ui);
                    self.clips(ui);
                    self.commands(ui);
                    self.folders(ui);
                    self.recent(ui);
                    #[cfg(windows)]
                    self.unlock.show(ui);
                });
            });
        });

        self.drops(&ctx);
        self.ask_dialog(&ctx);
        self.pair_dialog(&ctx);
        if self.state.notice.is_some() && state::now() > self.state.notice_at + NOTICE_SECS {
            self.state.notice = None;
        }
        if let Some(msg) = self.state.notice.clone() {
            ctx.request_repaint_after(Duration::from_secs(1));
            egui::Area::new(egui::Id::unique("notice")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0)).show(&ctx, |ui| {
                card().fill(RAISED).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(msg).font(regular(13.0)));
                        if let Some(file) = self.state.notice_file.clone()
                            && link(ui, "Show in folder")
                        {
                            open_folder(&file, true);
                        }
                        if ui.small_button("✕").clicked() {
                            self.state.notice = None;
                        }
                    });
                });
            });
        }
    }
}

impl App {
    /// Asks the service to look for devices, again and again until one is there: a phone that
    /// joins the Wi-Fi or opens Knit shows up without anyone pressing anything.
    fn look_for_devices(&mut self, ctx: &egui::Context) {
        if !self.connected() || self.state.devices.iter().any(|d| d.reachable) {
            return;
        }
        ctx.request_repaint_after(LOOK_EVERY);
        if self.looked.is_none_or(|t| t.elapsed() >= LOOK_EVERY) {
            self.looked = Some(Instant::now());
            self.send("refresh");
        }
    }

    /// The devices to choose from, and those nearby to pair. Not shown for a single phone.
    fn devices(&mut self, ui: &mut Ui) {
        let list: Vec<_> = self.state.devices.iter().filter(|d| d.paired || d.reachable).cloned().collect();
        if list.len() < 2 && list.iter().all(|d| d.paired) {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for d in list.iter().filter(|d| d.paired) {
                let name = if d.reachable { d.name.clone() } else { format!("{} · offline", d.name) };
                if pill(ui, &name, Some(&d.id) == self.current.as_ref(), None, true).clicked() {
                    self.current = Some(d.id.clone());
                }
            }
            for d in list.iter().filter(|d| !d.paired) {
                if pill(ui, &format!("Pair {}", d.name), false, Some(Icon::Plus), true).clicked() {
                    self.send(&format!("pair {}", d.id));
                }
            }
        });
    }

    fn device_card(&mut self, ui: &mut Ui) {
        let dev = self.current.as_ref().and_then(|c| self.state.device(c)).cloned();
        card().inner_margin(egui::Margin::symmetric(24, 22)).corner_radius(18).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let Some(dev) = dev else {
                ui.label(egui::RichText::new("No paired device").font(bold(28.0)));
                ui.label(egui::RichText::new("Open Knit on your other device. It shows up above, ready to pair").font(regular(13.0)).color(MUTED));
                return;
            };
            let id = dev.id.clone();
            let cable = self.state.has_cable(&id);
            // The right side first: the name gets what is left.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let more = round_button(ui, Icon::Dots, 40.0, Color32::TRANSPARENT, "Device options");
                egui::Popup::menu(&more).show(|ui| {
                    if ui.button("Unpair").clicked() {
                        self.send(&format!("unpair {id}"));
                    }
                });
                if let Some((charge, charging)) = dev.battery {
                    let text = if charging { format!("{charge}% ⚡") } else { format!("{charge}%") };
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(text).font(semibold(22.0)));
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    ui.add(egui::Label::new(egui::RichText::new(&dev.name).font(bold(28.0)).color(TEXT)).truncate());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        pill(ui, if dev.reachable { "Connected" } else { "Offline" }, dev.reachable, None, false);
                        if dev.reachable {
                            pill(ui, "Wi-Fi", false, Some(Icon::Wifi), false);
                        }
                        if let Some((kind, bars)) = &dev.signal {
                            let bars: String = (0..4).map(|i| if i < *bars { '▮' } else { '▯' }).collect();
                            pill(ui, &format!("{kind} {bars}"), false, None, false);
                        }
                        // Only the cable can switch these.
                        if cable {
                            pill(ui, "USB", false, Some(Icon::Usb), false);
                            if pill(ui, "Do not disturb", self.dnd, Some(Icon::Moon), true).clicked() {
                                self.dnd = !self.dnd;
                                self.send(&format!("phone-set {id} dnd {}", if self.dnd { "on" } else { "off" }));
                            }
                            if pill(ui, "Phone's Bluetooth", self.bluetooth, Some(Icon::Bluetooth), true).clicked() {
                                self.bluetooth = !self.bluetooth;
                                self.send(&format!("phone-set {id} bluetooth {}", if self.bluetooth { "on" } else { "off" }));
                            }
                        }
                    });
                });
            });
        });
    }

    /// What can go to the phone. While it is away, files and texts wait in the service.
    fn send_row(&mut self, ui: &mut Ui) {
        let Some(id) = self.current.clone() else { return };
        let reachable = self.state.device(&id).is_some_and(|d| d.reachable);
        ui.horizontal(|ui| {
            caption(ui, "SEND TO THE PHONE");
            if let Some(s) = self.state.sending.get(&id) {
                ui.label(egui::RichText::new(format!("Sending {} of {}", (s.done + 1).min(s.all), s.all)).font(semibold(12.0)).color(ACCENT_TEXT));
            } else if can_drop() {
                ui.label(egui::RichText::new("or drop files on this window").font(regular(12.0)).color(MUTED));
            }
        });
        ui.add_space(-10.0);
        let what = [
            (Icon::File, "Files", true),
            (Icon::Folder, "Folder", true),
            (Icon::Media, "Photos and videos", true),
            (Icon::Clip, "Clipboard", reachable),
            (Icon::Text, "Text or link", true),
        ];
        let mut clicked = None;
        grid(ui, &what, 170.0, 5, |ui, w, &(icon, label, on)| {
            if send_button(ui, w, icon, label, on) {
                clicked = Some(icon);
            }
        });
        let dialog = self.dialog.clone();
        match clicked {
            Some(Icon::File) => self.pick_files(ui.ctx(), id, move || dialog.pick_files()),
            Some(Icon::Folder) => self.pick_files(ui.ctx(), id, move || dialog.pick_folder().map(|f| vec![f])),
            Some(Icon::Media) => {
                let dialog = dialog.add_filter("Photos and videos", MEDIA).set_title("Photos and videos");
                self.pick_files(ui.ctx(), id, move || dialog.pick_files());
            }
            Some(Icon::Clip) => self.ask = Some(Ask::Clip),
            Some(Icon::Text) => self.ask = Some(Ask::Text(String::new())),
            _ => {}
        }
    }

    /// Sends what `pick` returns to a device; the dialog and the counting stay off the window's thread.
    fn pick_files(&self, ctx: &egui::Context, id: String, pick: impl FnOnce() -> Option<Vec<PathBuf>> + Send + 'static) {
        let (tx, ctx) = (self.picked.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(paths) = pick() {
                let n = paths.iter().map(|p| count_files(p)).sum();
                let _ = tx.send(Picked::Files(id, paths, n));
                ctx.request_repaint();
            }
        });
    }

    /// Files dropped on the window go to the phone.
    fn drops(&mut self, ctx: &egui::Context) {
        let Some(id) = self.current.clone() else { return };
        let (over, dropped) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
        let paths: Vec<PathBuf> = dropped.into_iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect();
        if !paths.is_empty() {
            self.pick_files(ctx, id.clone(), move || Some(paths));
        }
        if over {
            let name = self.state.device(&id).map_or("the phone", |d| &d.name);
            let r = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            p.rect_filled(r, 0, Color32::from_black_alpha(200));
            p.rect_stroke(r.shrink(16.0), 18, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, format!("Drop to send to {name}"), bold(28.0), TEXT);
        }
    }

    fn thumb(&mut self, ctx: &egui::Context, file: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.thumbs.get(file) {
            return t.clone();
        }
        // The list holds 10 images at most; those that left it need no memory.
        self.thumbs.retain(|f, _| self.state.clips.iter().any(|c| c.image.as_ref() == Some(f)));
        let t = image::open(file).ok().map(|i| {
            let i = i.thumbnail(240, 160).to_rgba8();
            let size = [i.width() as usize, i.height() as usize];
            ctx.load_texture(file, egui::ColorImage::from_rgba_unmultiplied(size, i.as_raw()), Default::default())
        });
        self.thumbs.insert(file.into(), t.clone());
        t
    }

    fn ask_dialog(&mut self, ctx: &egui::Context) {
        let (Some(mut ask), Some(id)) = (self.ask.take(), self.current.clone()) else { return };
        let mut line = None;
        let modal = egui::Modal::new(egui::Id::unique("ask"))
            .backdrop_color(Color32::from_black_alpha(180))
            .frame(card().corner_radius(20).inner_margin(24))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.spacing_mut().item_spacing.y = 14.0;
                let title = |ui: &mut Ui, t: &str| ui.label(egui::RichText::new(t).font(semibold(18.0)));
                match &mut ask {
                    Ask::Clip => {
                        title(ui, "Pick what goes on the phone's clipboard");
                        let list = self.state.clips.clone();
                        if list.is_empty() {
                            ui.label(egui::RichText::new("Nothing copied yet").font(regular(14.0)).color(MUTED));
                        }
                        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for c in list {
                                let thumb = c.image.as_ref().and_then(|f| self.thumb(ui.ctx(), f));
                                if clip_choice(ui, &c, thumb.as_ref()) {
                                    line = Some(format!("clip-send {id} {}", c.key));
                                }
                            }
                        });
                    }
                    Ask::Text(text) => {
                        title(ui, "Send a text or link");
                        field(ui, egui::TextEdit::multiline(text).desired_rows(5)).request_focus();
                        let typed = text.trim();
                        if primary(ui, "Send", !typed.is_empty()) {
                            line = Some(if is_link(typed) {
                                format!("share-url {id} {typed}")
                            } else {
                                format!("share-text {id} {}", serde_json::Value::from(text.as_str()))
                            });
                        }
                    }
                    Ask::Command(name, command) => {
                        title(ui, "Add a command");
                        ui.label(egui::RichText::new("It shows as a button on your paired phones and runs on this computer.").font(regular(13.0)).color(MUTED));
                        field(ui, egui::TextEdit::singleline(name).hint_text("Name"));
                        let hint = if cfg!(windows) { "Command, for example: notepad" } else { "Command, for example: systemctl suspend" };
                        field(ui, egui::TextEdit::singleline(command).hint_text(hint));
                        let ok = !name.trim().is_empty() && !command.trim().is_empty() && !name.contains(" | ");
                        if primary(ui, "Add", ok) {
                            line = Some(format!("command-add {} | {}", name.trim(), command.trim()));
                        }
                    }
                }
            });
        if let Some(line) = line {
            self.send(&line);
        } else if !modal.should_close() {
            self.ask = Some(ask);
        }
    }

    fn tiles(&mut self, ui: &mut Ui) {
        let Some(id) = self.current.clone() else { return };
        let reachable = self.state.device(&id).is_some_and(|d| d.reachable);
        let cable = self.state.has_cable(&id);
        let mut all: Vec<Option<Feature>> = vec![None; 2]; // Find my phone and Browse files
        all.extend(Feature::here().into_iter().map(Some));
        let anywhere = if cable { "USB" } else { "WI-FI" };
        let mut clicked = None;
        grid(ui, &all.into_iter().enumerate().collect::<Vec<_>>(), 160.0, 5, |ui, w, &(i, f)| {
            let Some(f) = f else {
                let (icon, name, sub) = [
                    (Icon::Bell, "Find my phone", "Ring it, even on silent"),
                    (Icon::Files, "Browse files", "The phone's storage"),
                ][i];
                if tile(ui, w, icon, name, sub, "", false, reachable) {
                    clicked = Some((i, None));
                }
                return;
            };
            let live = self.state.is_live(&id, f);
            let (sub, tag, ready) = match f {
                Feature::Presentation if live => {
                    (if self.state.laser.get(&id) == Some(&true) { "Laser on" } else { "Slideshow" }, "LIVE", true)
                }
                Feature::Presentation => ("Slides from the phone", "", reachable),
                Feature::Mirror => ("Phone screen here", "USB", cable),
                Feature::Camera => ("Phone's camera here", anywhere, cable || reachable),
                Feature::WifiMirror => ("No cable", "WI-FI", reachable),
                Feature::Sound => ("Plays on this computer", anywhere, cable || reachable),
                Feature::Drawing | Feature::Monitor => ("Start on the phone", "", false),
            };
            let tag = if live { "LIVE" } else { tag };
            if tile(ui, w, feature_icon(f), f.name(), sub, tag, live, ready || live) {
                clicked = Some((i, Some(f)));
            }
        });
        match clicked {
            Some((_, Some(f))) => self.toggle(&id, f),
            Some((0, _)) => {
                self.send(&format!("find {id}"));
                self.state.say("Ringing. Tap Found it on the phone to stop.");
            }
            Some(_) => {
                self.send(&format!("browse {id}"));
                self.state.say("Opening the phone's files");
            }
            None => {}
        }
    }

    fn toggle(&mut self, id: &str, f: Feature) {
        for line in self.state.toggle(id, f) {
            self.send(&line);
        }
    }

    /// Asks for a folder and sends `command` with it.
    fn pick_folder(&self, ctx: &egui::Context, command: String) {
        let (tx, ctx, dialog) = (self.picked.0.clone(), ctx.clone(), self.dialog.clone());
        std::thread::spawn(move || {
            if let Some(path) = dialog.pick_folder() {
                let _ = tx.send(Picked::Line(format!("{command} {}", serde_json::Value::from(path.to_string_lossy()))));
                ctx.request_repaint();
            }
        });
    }

    /// The commands paired phones can run here.
    fn commands(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            caption(ui, "COMMANDS THE PHONE CAN RUN HERE");
            if link(ui, "Add command") {
                self.ask = Some(Ask::Command(String::new(), String::new()));
            }
        });
        let list = self.state.commands.clone();
        if list.is_empty() {
            return;
        }
        ui.add_space(-10.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for c in list {
                row(ui, if c.locked { Icon::Lock } else { Icon::Terminal }, &c.name, &c.command, |ui| {
                    if ui.button("✕").on_hover_text("Delete").clicked() {
                        self.send(&format!("command-remove {}", c.key));
                    }
                });
            }
        });
    }

    fn folders(&mut self, ui: &mut Ui) {
        let Some(id) = self.current.clone() else { return };
        ui.horizontal(|ui| {
            caption(ui, "SYNCED FOLDERS");
            if link(ui, "Add folder") {
                self.pick_folder(ui.ctx(), format!("sync-add {id}"));
            }
        });
        let list: Vec<_> = self.state.folders.iter().filter(|f| f.devices.contains(&id)).cloned().collect();
        if list.is_empty() {
            return;
        }
        ui.add_space(-10.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for f in list {
                let status = match &f.error {
                    Some(e) => e.replace('-', " "),
                    None if f.pending > 0 => format!("Syncing · {}/{}", f.files, f.files + f.pending),
                    None => format!("{} files · {}", f.files, f.path),
                };
                row(ui, Icon::Folder, &f.name, &status, |ui| {
                    if ui.button("✕").on_hover_text("Stop syncing; the files stay").clicked() {
                        self.send(&format!("sync-remove {}", f.id));
                    }
                    if ui.button("Change folder").clicked() {
                        self.pick_folder(ui.ctx(), format!("sync-place {}", f.id));
                    }
                    let name = |m: &str| MODES.iter().find(|(k, _)| *k == m).map_or("Both ways", |(_, n)| *n);
                    egui::ComboBox::from_id_salt(&f.id).selected_text(name(&f.mode)).show_ui(ui, |ui| {
                        for (mode, name) in MODES {
                            if ui.selectable_label(f.mode == *mode, *name).clicked() {
                                self.send(&format!("sync-mode {} {mode}", f.id));
                            }
                        }
                    });
                });
            }
        });
    }

    fn clips(&mut self, ui: &mut Ui) {
        if self.state.clips.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            caption(ui, "CLIPBOARD");
            if link(ui, "Clear") {
                self.send("clip-clear");
            }
        });
        ui.add_space(-10.0);
        let list = self.state.clips.clone();
        let current = self.current.clone().filter(|id| self.state.device(id).is_some_and(|d| d.reachable));
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("clips").max_height(260.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for c in list {
                    let thumb = c.image.as_ref().and_then(|f| self.thumb(ui.ctx(), f));
                    pictured_row(ui, Icon::Clip, thumb.as_ref(), &clip_line(&c), "", |ui| {
                        if ui.button("✕").on_hover_text("Delete").clicked() {
                            self.send(&format!("clip-delete {}", c.key));
                        }
                        if ui.button("Copy").clicked() {
                            self.send(&format!("clip-use {}", c.key));
                        }
                        if let Some(id) = current.as_ref()
                            && ui.button("Send").on_hover_text("Put it on the phone's clipboard").clicked()
                        {
                            self.send(&format!("clip-send {id} {}", c.key));
                        }
                    });
                }
            });
        });
    }

    fn recent(&mut self, ui: &mut Ui) {
        if self.state.recent.is_empty() {
            return;
        }
        ui.add_space(4.0);
        caption(ui, "RECENT");
        ui.add_space(-10.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, s) in self.state.recent.iter().take(6).enumerate() {
                if i > 0 {
                    let r = ui.available_rect_before_wrap();
                    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, Color32::from_rgb(0x1F, 0x1F, 0x1F)));
                }
                egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                        ui.painter().rect_filled(r, 10, RAISED);
                        paint_icon(ui.painter(), feature_icon(s.feature), Rect::from_center_size(r.center(), Vec2::splat(16.0)), SOFT);
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(egui::RichText::new(s.feature.name()).font(regular(14.0)));
                            ui.label(egui::RichText::new(when(s.started)).font(regular(12.0)).color(MUTED));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(duration(s.secs)).font(regular(12.0)).color(MUTED));
                        });
                    });
                });
            }
        });
    }

    fn pair_dialog(&mut self, ctx: &egui::Context) {
        let Some((id, key)) = self.state.pair_request.clone() else { return };
        let name = self.state.device(&id).map(|d| d.name.clone()).unwrap_or_default();
        let modal = egui::Modal::new(egui::Id::unique("pair"))
            .backdrop_color(Color32::from_black_alpha(180))
            .frame(card().fill(CARD).corner_radius(20).inner_margin(egui::Margin::symmetric(40, 32)))
            .show(ctx, |ui| {
                ui.set_width(340.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new(name).font(semibold(16.0)).color(SOFT));
                    ui.add_space(12.0);
                    let (a, b) = key.split_at(key.len() / 2);
                    ui.label(egui::RichText::new(a).font(mono(96.0)));
                    ui.add_space(-18.0);
                    ui.label(egui::RichText::new(b).font(mono(96.0)).color(ACCENT));
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("Same key on the phone?").font(regular(15.0)).color(SOFT));
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 64.0 * 2.0 - 32.0) / 2.0);
                        ui.spacing_mut().item_spacing.x = 32.0;
                        let no = answer(ui, false);
                        let yes = answer(ui, true);
                        (no, yes)
                    })
                    .inner
                })
                .inner
            });
        let (no, yes) = modal.inner;
        if yes {
            self.send(&format!("accept {id}"));
        }
        if no || modal.should_close() {
            self.send(&format!("reject {id}"));
        }
        if yes || no || modal.should_close() {
            self.state.pair_request = None;
        }
    }
}

const MODES: &[(&str, &str)] = &[("both", "Both ways"), ("send", "Send only"), ("backup", "Backup, deletes nothing")];

/// How long a message stays at the bottom of the window.
const NOTICE_SECS: u64 = 12;
/// Between two looks for devices while none is there.
const LOOK_EVERY: Duration = Duration::from_secs(10);

const MEDIA: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "svg", "dng", "mp4", "mov", "mkv", "webm",
    "avi", "m4v", "3gp", "wmv",
];

/// The window library takes dropped files on Windows and X11, not on Wayland.
fn can_drop() -> bool {
    cfg!(windows) || std::env::var_os("WAYLAND_DISPLAY").is_none()
}

fn is_link(text: &str) -> bool {
    (text.starts_with("https://") || text.starts_with("http://")) && !text.contains(char::is_whitespace)
}

/// The files in `path`, or 1 for a file; what the service sends of it.
fn count_files(path: &Path) -> usize {
    if !path.is_dir() {
        return 1;
    }
    let entries = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path());
    entries.map(|p| if p.is_dir() { count_files(&p) } else { usize::from(p.is_file()) }).sum()
}

/// Opens a folder in the file manager, or the one `path` is in.
fn open_folder(path: &str, parent: bool) {
    let path = Path::new(path);
    let path = if parent { path.parent().unwrap_or(path) } else { path };
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    if let Ok(mut child) = std::process::Command::new(program).arg(path).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// A copied thing in one line.
fn clip_line(c: &state::Clip) -> String {
    c.text.as_deref().map_or("Image".into(), |t| {
        t.split_whitespace().take(40).collect::<Vec<_>>().join(" ").chars().take(80).collect()
    })
}

/// Lays `items` out in equal columns at least `min` wide.
fn grid<T>(ui: &mut Ui, items: &[T], min: f32, most: usize, mut add: impl FnMut(&mut Ui, f32, &T)) {
    let gap = 12.0;
    let cols = (((ui.available_width() + gap) / (min + gap)).floor() as usize).clamp(1, most);
    let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for row in items.chunks(cols) {
            ui.horizontal_top(|ui| row.iter().for_each(|i| add(ui, w, i)));
        }
    });
}

/// A wide button with an icon, for the Send row. Returns true when clicked.
fn send_button(ui: &mut Ui, w: f32, icon: Icon, label: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 56.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let p = ui.painter();
    p.rect(rect, 16, if resp.hovered() && enabled { RAISED } else { CARD }, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let ink = if enabled { TEXT } else { MUTED };
    paint_icon(p, icon, Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(20.0)), if enabled { ACCENT_TEXT } else { MUTED });
    p.text(rect.left_center() + vec2(46.0, 0.0), Align2::LEFT_CENTER, label, semibold(14.0), ink);
    resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }).clicked()
}

/// One copied thing to pick: its text or its picture. Returns true when clicked.
fn clip_choice(ui: &mut Ui, c: &state::Clip, thumb: Option<&egui::TextureHandle>) -> bool {
    let h = if thumb.is_some() { 96.0 } else { 48.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 12, if resp.hovered() { CHIP } else { RAISED });
    match thumb {
        Some(t) => {
            let size = t.size_vec2() * ((h - 16.0) / t.size_vec2().y).min(1.0);
            let r = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - size.y / 2.0), size);
            p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, clip_line(c), regular(14.0), TEXT);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn field(ui: &mut Ui, edit: egui::TextEdit) -> egui::Response {
    let frame = egui::Frame::new().fill(RAISED).stroke(Stroke::new(1.0, CHIP)).corner_radius(12).inner_margin(12);
    frame.show(ui, |ui| ui.add(edit.frame(egui::Frame::NONE).font(regular(14.0)).desired_width(f32::INFINITY))).inner
}

/// The dialog's main button. Returns true when clicked.
fn primary(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let text = egui::RichText::new(label).font(bold(15.0)).color(Color32::BLACK);
    let button = egui::Button::new(text).fill(ACCENT).corner_radius(22);
    let size = vec2(ui.available_width(), 44.0);
    ui.add_enabled_ui(enabled, |ui| ui.add_sized(size, button)).inner.clicked()
}

/// A small text button beside a section's title.
fn link(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(text).font(semibold(12.0)).color(ACCENT_TEXT)).frame(false)).clicked()
}

/// A line of a list: an icon, a name, what is up with it, and buttons on the right.
fn row(ui: &mut Ui, icon: Icon, name: &str, sub: &str, buttons: impl FnOnce(&mut Ui)) {
    pictured_row(ui, icon, None, name, sub, buttons);
}

/// [row] with a small picture in the icon's place, when there is one.
fn pictured_row(ui: &mut Ui, icon: Icon, picture: Option<&egui::TextureHandle>, name: &str, sub: &str, buttons: impl FnOnce(&mut Ui)) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
            ui.painter().rect_filled(r, 10, RAISED);
            if let Some(t) = picture {
                let size = t.size_vec2() * (34.0 / t.size_vec2().max_elem());
                egui::Image::new((t.id(), size)).corner_radius(6).paint_at(ui, Rect::from_center_size(r.center(), size));
            } else {
                paint_icon(ui.painter(), icon, Rect::from_center_size(r.center(), Vec2::splat(16.0)), SOFT);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                buttons(ui);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if sub.is_empty() {
                        ui.add_space(8.0); // one line: level with the icon
                    }
                    ui.add(egui::Label::new(egui::RichText::new(name).font(regular(14.0))).truncate());
                    if !sub.is_empty() {
                        ui.add(egui::Label::new(egui::RichText::new(sub).font(regular(12.0)).color(MUTED)).truncate());
                    }
                });
            });
        });
    });
}

/// A feature card. Returns true when clicked.
#[allow(clippy::too_many_arguments)]
fn tile(ui: &mut Ui, w: f32, icon: Icon, name: &str, sub: &str, tag: &str, live: bool, enabled: bool) -> bool {
    let h = if live { 152.0 } else { 118.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fill = if resp.hovered() && enabled { Color32::from_rgb(0x12, 0x12, 0x12) } else { CARD };
    let stroke = if live { Stroke::new(1.5, ACCENT) } else { Stroke::new(1.0, LINE) };
    p.rect(rect, 16, fill, stroke, StrokeKind::Inside);
    let ink = if enabled { TEXT } else { MUTED };
    let inner = rect.shrink(16.0);
    paint_icon(p, icon, Rect::from_min_size(inner.min, Vec2::splat(24.0)), ink);
    if !tag.is_empty() {
        p.text(inner.right_top() + vec2(0.0, 12.0), Align2::RIGHT_CENTER, tag, mono(10.0), if live { ACCENT } else { MUTED });
    }
    p.text(inner.min + vec2(0.0, 40.0), Align2::LEFT_TOP, name, semibold(16.0), ink);
    p.text(inner.min + vec2(0.0, 62.0), Align2::LEFT_TOP, sub, regular(12.0), MUTED);
    if live {
        let stop = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 30.0), inner.right_bottom());
        p.rect(stop, 15, Color32::TRANSPARENT, Stroke::new(1.0, Color32::from_rgb(0x44, 0x44, 0x44)), StrokeKind::Inside);
        p.text(stop.center(), Align2::CENTER_CENTER, "Stop", regular(12.0), TEXT);
    }
    resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }).clicked()
}

/// The pairing dialog's round ✕ and pink ✓.
fn answer(ui: &mut Ui, yes: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::click());
    let p = ui.painter();
    let c = r.center();
    if yes {
        p.circle_filled(c, 32.0, ACCENT);
        let s = Stroke::new(3.0, Color32::BLACK);
        p.line(vec![c + vec2(-11.0, 1.0), c + vec2(-3.0, 9.0), c + vec2(12.0, -8.0)], s);
    } else {
        p.circle(c, 31.5, if resp.hovered() { RAISED } else { Color32::TRANSPARENT }, Stroke::new(1.0, CHIP));
        let s = Stroke::new(2.4, TEXT);
        p.line_segment([c + vec2(-9.0, -9.0), c + vec2(9.0, 9.0)], s);
        p.line_segment([c + vec2(9.0, -9.0), c + vec2(-9.0, 9.0)], s);
    }
    resp.on_hover_text(if yes { "Pair" } else { "Decline" }).clicked()
}
