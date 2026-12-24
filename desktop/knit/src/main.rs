// On Windows the window opens without a console beside it.
#![cfg_attr(windows, windows_subsystem = "windows")]
//! Knit's window (Linux and Windows): the devices on the left, paired and nearby; for the
//! chosen one what to send, the features it lends this computer, the clipboard and synced folders; a page
//! that helps to pair one; and this computer's settings. It talks
//! to the klink service over its control socket, the way `klink ctl` does, but stays connected to
//! get its events.

#[cfg(unix)]
mod cli;
mod look;
mod photos;
mod ring;
mod state;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(windows)]
mod unlock;
mod update;
#[cfg(windows)]
mod wintray;

use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use look::{Look, pal};
use state::{Feature, State};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};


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
            .with_min_inner_size([760.0, 480.0]),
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

/// Starts `klink.exe` again, as Windows has no service manager to do it.
#[cfg(windows)]
fn restart_service(writer: Writer) {
    send(&writer, "quit");
    std::thread::spawn(|| {
        // The old one lets go of its lock when it is gone; until then a new one does not start.
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            start_service();
        }
    });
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
    page: Page,
    /// The colours, the logo, and the name being typed in the settings.
    look: Look,
    logo: egui::TextureHandle,
    name: String,
    /// Phone settings this window turned on (the service cannot read them back).
    dnd: bool,
    bluetooth: bool,
    /// What was picked in the system's dialogs.
    picked: (Sender<Picked>, Receiver<Picked>),
    /// The answer of the last update check, once the button was pressed.
    update: Option<Receiver<update::Checked>>,
    updates: Option<update::Checked>,
    /// Set up with this window as its owner, so that it opens in front of it.
    dialog: rfd::FileDialog,
    ask: Option<Ask>,
    /// When the service was last asked to look for devices.
    looked: Option<Instant>,
    /// Small pictures of the images in the clipboard list, by file; `None`: not readable.
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    photos: photos::Photos,
    #[cfg(windows)]
    unlock: unlock::Switch,
}

/// What the window shows beside the devices.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    /// The current device; without a paired one, the same as `Add`.
    Device,
    /// All photos of the current device.
    Photos,
    Add,
    Settings,
}

enum Picked {
    /// A command for the service.
    Line(String),
    /// Files and folders for a device, and how many files that is.
    Files(String, Vec<PathBuf>, usize),
}

/// What a tile of the device page does.
#[derive(Clone, Copy)]
enum Use {
    Run(Feature),
    Find,
    Browse,
}

/// A question on top of the page.
enum Ask {
    /// The address of a device that does not show up by itself.
    Address(String),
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
        load_fonts(ctx);
        let look = Look::load();
        look.apply(ctx);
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
            page: Page::Device,
            look,
            logo: picture(ctx, "logo", include_bytes!("../assets/logo.png"), egui::TextureOptions::LINEAR),
            name: String::new(),
            dnd: false,
            bluetooth: false,
            picked: channel(),
            update: None,
            updates: None,
            dialog: rfd::FileDialog::new(),
            ask: None,
            looked: None,
            thumbs: HashMap::new(),
            photos: Default::default(),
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
        if std::mem::take(&mut self.state.restart) {
            #[cfg(windows)]
            restart_service(self.writer.clone());
            #[cfg(not(windows))]
            self.state.say("The new name shows once the klink service is started again");
        }
        if let Some(id) = self.state.just_paired.take()
            && self.shown() == Page::Add
        {
            (self.current, self.page) = (Some(id), Page::Device);
        }
        // The current device: the one picked, else the first paired one, reachable first.
        if self.current.as_ref().is_none_or(|c| self.state.device(c).is_none_or(|d| !d.paired)) {
            self.current = self.state.first_device();
        }
    }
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

/// A section's title.
fn caption(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(semibold(14.0)).color(pal().soft));
}

/// The title of a section that folds up. Returns true when clicked.
fn fold(ui: &mut Ui, text: &str, folded: bool) -> bool {
    let name = ui.painter().layout_no_wrap(text.into(), semibold(14.0), pal().soft);
    let (r, resp) = ui.allocate_exact_size(vec2(name.size().x + 24.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, !folded, text));
    let ink = if resp.hovered() || resp.has_focus() { pal().accent_text } else { pal().soft };
    let c = pos2(r.right() - 8.0, r.center().y);
    let arrow = if folded { [vec2(-2.5, -5.0), vec2(2.5, 0.0), vec2(-2.5, 5.0)] } else { [vec2(-5.0, -2.5), vec2(0.0, 2.5), vec2(5.0, -2.5)] };
    ui.painter().line(arrow.map(|v| c + v).to_vec(), Stroke::new(1.8, ink));
    ui.painter().galley_with_override_text_color(pos2(r.left(), r.center().y - name.size().y / 2.0), name, ink);
    resp.on_hover_text(if folded { "Show" } else { "Hide" }).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn card() -> egui::Frame {
    egui::Frame::new().fill(pal().card).stroke(Stroke::new(1.0, pal().line)).corner_radius(16)
}

/// A rounded pill: text with an optional icon on the left; one that `click`s is a switch.
fn pill(ui: &mut Ui, text: &str, on: bool, icon: Option<Icon>, click: bool) -> egui::Response {
    let font = if on { semibold(13.0) } else { regular(13.0) };
    let color = if on { pal().accent_text } else { pal().soft };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let lead = if icon.is_some() { 20.0 } else { 0.0 };
    let size = vec2(galley.size().x + 24.0 + lead, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, if click { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    let p = ui.painter();
    let fill = if on { pal().accent_bg } else if click && resp.hovered() { pal().chip } else if click { pal().raised } else { Color32::TRANSPARENT };
    p.rect(rect, 15, fill, Stroke::new(1.0, if on { pal().accent } else { pal().chip }), StrokeKind::Inside);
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
    let bg = if resp.hovered() { pal().raised } else { fill };
    ui.painter().rect_filled(rect, size / 2.0 - 4.0, bg);
    paint_icon(ui.painter(), icon, Rect::from_center_size(rect.center(), Vec2::splat(18.0)), pal().soft);
    resp
}

// ---- Icons, drawn in strokes so they need no image files ----

#[derive(Clone, Copy, PartialEq)]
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
    Phone,
    Sliders,
    Refresh,
    /// Not drawn: the Pair button of a [side_row].
    Pair,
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
        Icon::Phone => {
            rect(7.0, 2.5, 17.0, 21.5, 2.0);
            line(&[(11.0, 18.5), (13.0, 18.5)]);
        }
        Icon::Refresh => {
            arc(12.0, 12.0, 8.0, -0.95 * PI, -0.2 * PI);
            line(&[(19.5, 3.5), (19.0, 8.0), (14.5, 7.5)]);
            arc(12.0, 12.0, 8.0, 0.05 * PI, 0.8 * PI);
            line(&[(4.5, 20.5), (5.0, 16.0), (9.5, 16.5)]);
        }
        Icon::Pair => {}
        Icon::Sliders => {
            line(&[(3.0, 7.0), (13.5, 7.0)]);
            line(&[(18.5, 7.0), (21.0, 7.0)]);
            p.circle_stroke(at(16.0, 7.0), 2.5 * r.width() / 24.0, s);
            line(&[(3.0, 17.0), (5.5, 17.0)]);
            line(&[(10.5, 17.0), (21.0, 17.0)]);
            p.circle_stroke(at(8.0, 17.0), 2.5 * r.width() / 24.0, s);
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
        Feature::WifiMirror => Icon::Mirror,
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
        self.look.apply(&ctx);
        self.take_lines(&ctx);
        self.look_for_devices(&ctx);
        self.photos_begin(&ctx);
        ui.painter().rect_filled(ctx.content_rect(), 0, pal().bg);
        if self.state.ringing {
            if ring::screen(ui, &self.state) {
                self.send("found");
                self.state.ringing = false;
            }
            return;
        }

        egui::CentralPanel::no_frame().show(ui, |ui| {
            let all = ui.max_rect();
            let (left, right) = all.split_left_right_at_x(all.left() + SIDE_WIDTH);
            self.side(&mut ui.new_child(egui::UiBuilder::new().max_rect(left)));
            let page = self.shown();
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(right));
            egui::ScrollArea::vertical().id_salt((page as u8, self.current.clone())).auto_shrink(false).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 20, bottom: 32 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 20.0);
                    if !self.connected() {
                        ui.label(egui::RichText::new("Starting Knit's service").font(regular(13.0)).color(pal().muted));
                    }
                    match page {
                        Page::Device => {
                            self.device_card(ui);
                            self.send_row(ui);
                            self.tiles(ui);
                            self.photo_strip(ui);
                            self.clips(ui);
                            self.folders(ui);
                            self.recent(ui);
                        }
                        Page::Photos => self.photos_page(ui),
                        Page::Add => self.add_device(ui, right.height()),
                        Page::Settings => self.settings(ui),
                    }
                });
            });
        });

        self.drops(&ctx);
        self.photo_viewer(&ctx);
        self.ask_dialog(&ctx);
        self.pair_dialog(&ctx);
        if self.state.notice.is_some() && state::now() > self.state.notice_at + NOTICE_SECS {
            self.state.notice = None;
        }
        if let Some(msg) = self.state.notice.clone() {
            ctx.request_repaint_after(Duration::from_secs(1));
            egui::Area::new(egui::Id::unique("notice")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0)).show(&ctx, |ui| {
                card().fill(pal().raised).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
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
    /// Asks the service to look for devices: often while there is none, now and then on the page
    /// that adds one. A phone that joins the Wi-Fi or opens Knit shows up without anyone pressing
    /// anything. With a device in use only the button does it, so that its connection is left alone.
    fn look_for_devices(&mut self, ctx: &egui::Context) {
        let found = self.state.devices.iter().any(|d| d.reachable && !d.here);
        if !self.connected() || found && self.shown() != Page::Add {
            return;
        }
        let in_use = self.state.devices.iter().any(|d| d.paired && d.reachable);
        let every = if in_use { LOOK_EVERY * 3 } else { LOOK_EVERY };
        ctx.request_repaint_after(every);
        if self.looked.is_none_or(|t| t.elapsed() >= every) {
            self.look_now();
        }
    }

    fn look_now(&mut self) {
        self.looked = Some(Instant::now());
        self.send("refresh");
    }

    /// The page to show: without a paired device there is only pairing to do.
    fn shown(&self) -> Page {
        if matches!(self.page, Page::Device | Page::Photos) && self.current.is_none() { Page::Add } else { self.page }
    }

    /// The devices on the left, and this computer under them, over the phone's wallpaper.
    fn side(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0, pal().side);
        if self.wallpaper_behind(ui, area) {
            look::over_picture(|| self.side_list(ui, area));
        } else {
            self.side_list(ui, area);
        }
    }

    fn side_list(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().vline(area.right() - 0.5, area.y_range(), Stroke::new(1.0, pal().line));
        let shown = self.shown();
        ui.spacing_mut().item_spacing.y = 0.0;

        let (top, bottom) = area.split_top_bottom_at_y(area.bottom() - 70.0);
        ui.painter().hline(bottom.shrink(10.0).x_range(), bottom.top(), Stroke::new(1.0, pal().line));
        let me = if self.state.me.is_empty() { "This computer" } else { &self.state.me };
        let foot = &mut ui.new_child(egui::UiBuilder::new().max_rect(bottom.shrink2(vec2(10.0, 8.0))));
        if side_row(foot, Icon::Present, me, "This computer", shown == Page::Settings, Some(Icon::Sliders)).on_hover_text("Settings").clicked() {
            self.name = self.state.me.clone();
            self.page = Page::Settings;
        }

        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(top.shrink2(vec2(10.0, 12.0))));
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Devices").font(semibold(18.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Spins for a moment, as there may be nothing new to show.
                let busy = self.looked.is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
                if busy {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    egui::Spinner::new().color(pal().accent_text).paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(16.0)));
                } else if round_button(ui, Icon::Refresh, 36.0, Color32::TRANSPARENT, "Look for devices").clicked() {
                    self.look_now();
                }
            });
        });
        egui::ScrollArea::vertical().id_salt("side").show(ui, |ui| {
            let heading = |ui: &mut Ui, text: &str| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(text).font(regular(12.0)).color(pal().muted));
                });
                ui.add_space(6.0);
            };
            let kind = |d: &state::Device| if d.computer { Icon::Present } else { Icon::Phone };
            let paired: Vec<_> = self.state.devices.iter().filter(|d| d.paired).cloned().collect();
            if !paired.is_empty() {
                heading(ui, "Paired");
            }
            for d in &paired {
                let sub = match d.battery {
                    _ if !d.reachable => "Offline".into(),
                    Some((charge, _)) => format!("Connected, {charge}%"),
                    None => "Connected".to_string(),
                };
                let on = matches!(shown, Page::Device | Page::Photos) && self.current.as_ref() == Some(&d.id);
                if side_row(ui, kind(d), &d.name, &sub, on, None).clicked() {
                    (self.page, self.current) = (Page::Device, Some(d.id.clone()));
                }
            }
            let nearby: Vec<_> = self.state.devices.iter().filter(|d| d.nearby()).cloned().collect();
            if !nearby.is_empty() || paired.is_empty() {
                heading(ui, "Available");
            }
            for d in &nearby {
                // The whole row pairs, not only the button on it.
                if side_row(ui, kind(d), &d.name, "Not paired", false, Some(Icon::Pair)).clicked() {
                    self.send(&format!("pair {}", d.id));
                }
            }
            if nearby.is_empty() && paired.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.add(egui::Spinner::new().size(14.0).color(pal().accent));
                    ui.label(egui::RichText::new("Looking for devices").font(regular(13.0)).color(pal().soft));
                });
            }
            if !paired.is_empty() {
                ui.add_space(8.0);
                if side_row(ui, Icon::Plus, "Add device", "", shown == Page::Add, None).clicked() {
                    self.page = Page::Add;
                }
            }
        });
    }

    /// The first start, and adding another device: what to do, and the app for the phone.
    fn add_device(&mut self, ui: &mut Ui, height: f32) {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.add_space(((height - 400.0) / 2.0).max(8.0));
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(92.0), Sense::hover());
            egui::Image::new((self.logo.id(), r.size())).paint_at(ui, r);
            ui.painter().rect_stroke(r, 19, Stroke::new(1.0, pal().line), StrokeKind::Outside);
            ui.add_space(6.0);
            let nearby = self.state.devices.iter().any(|d| d.nearby());
            let (title, sub) = if nearby {
                ("Pick a device to pair", "Not in the list? Open Knit on it, on the same Wi-Fi.")
            } else {
                ("Looking for devices", "Open Knit on the other device, on the same Wi-Fi. It shows up by itself.")
            };
            ui.label(egui::RichText::new(title).font(bold(28.0)));
            ui.label(egui::RichText::new(sub).font(regular(14.0)).color(pal().muted));
            ui.add_space(20.0);
            let width = ui.available_width().min(460.0);
            ui.allocate_ui_with_layout(vec2(width, 10.0), egui::Layout::top_down(egui::Align::Min), |ui| self.links(ui));
            ui.add_space(4.0);
            if link(ui, "Add by address") {
                self.ask = Some(Ask::Address(String::new()));
            }
        });
    }

    /// Where to get Knit, and the rest of it on the web.
    fn links(&mut self, ui: &mut Ui) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (icon, name, sub, url) in [
                (Icon::Phone, "Android app", "Releases on GitHub", RELEASES),
                (Icon::Present, "Windows and Linux", "How to install Knit", "https://github.com/l41n-pr0t0/Knit#readme"),
                (Icon::Terminal, "Project page", "github.com/l41n-pr0t0/Knit", "https://github.com/l41n-pr0t0/Knit"),
            ] {
                row(ui, icon, name, sub, |ui| {
                    if ui.button("Open").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    if ui.button("Copy link").clicked() {
                        ui.ctx().copy_text(url.into());
                        self.state.say("Link copied");
                    }
                });
            }
        });
    }

    fn appearance(&mut self, ui: &mut Ui) {
        let mut look = self.look;
        caption(ui, "Appearance");
        ui.add_space(-10.0);
        card().inner_margin(16).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
            ui.horizontal_wrapped(|ui| {
                for (theme, name) in look::THEMES {
                    if pill(ui, name, look.theme == theme, None, true).clicked() {
                        look.theme = theme;
                    }
                }
            });
            ui.horizontal(|ui| {
                for (name, _, shade) in look::PRESETS {
                    let on = look.accent == shade;
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                    ui.painter().circle_filled(r.center(), 12.0, shade);
                    if on || resp.hovered() || resp.has_focus() {
                        ui.painter().circle_stroke(r.center(), 16.0, Stroke::new(2.0, if on { pal().text } else { pal().chip }));
                    }
                    if resp.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        look.accent = shade;
                    }
                }
                ui.add_space(8.0);
                let [r, g, b, _] = look.accent.to_array();
                let mut own = [r, g, b];
                ui.color_edit_button_srgb(&mut own).on_hover_text("Any colour");
                look.accent = Color32::from_rgb(own[0], own[1], own[2]);
                ui.label(egui::RichText::new("Any colour").font(regular(13.0)).color(pal().muted));
            });
            ui.checkbox(&mut look.wallpaper, "The phone's wallpaper behind the devices");
        });
        if look != self.look {
            self.look = look;
            look.save();
            ui.ctx().request_repaint();
        }
    }

    /// What belongs to this computer, not to one device.
    fn settings(&mut self, ui: &mut Ui) {
        caption(ui, "Name of this computer");
        ui.add_space(-10.0);
        ui.horizontal(|ui| {
            ui.allocate_ui(vec2(360.0, 40.0), |ui| field(ui, egui::TextEdit::singleline(&mut self.name)));
            let name = self.name.trim().to_string();
            let new = !name.is_empty() && name != self.state.me;
            if ui.add_enabled(new, egui::Button::new(egui::RichText::new("Save").font(semibold(13.0))).min_size(vec2(72.0, 34.0))).clicked() {
                self.send(&format!("rename {}", serde_json::Value::from(name)));
            }
        });
        self.appearance(ui);
        self.commands(ui);
        #[cfg(windows)]
        self.unlock.show(ui);
        caption(ui, "Links");
        ui.add_space(-10.0);
        self.links(ui);
        caption(ui, "Updates");
        ui.add_space(-10.0);
        self.updates(ui);
    }

    /// The version, and a button that looks for a newer one; nothing else does.
    fn updates(&mut self, ui: &mut Ui) {
        if let Some(checked) = self.update.as_ref().and_then(|u| u.try_recv().ok()) {
            self.update = None;
            self.updates = Some(checked);
        }
        let checking = self.update.is_some();
        let sub = match &self.updates {
            _ if checking => "Checking…".to_string(),
            None => "Knit checks only when you ask".into(),
            Some(Ok(None)) => "Up to date".into(),
            Some(Ok(Some(new))) => format!("{} is available", new.name),
            Some(Err(e)) => format!("Couldn't check: {e}"),
        };
        let page = self.updates.as_ref().and_then(|u| u.as_ref().ok()?.as_ref()).map(|new| new.url.clone());
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            row(ui, Icon::Refresh, concat!("Knit ", env!("CARGO_PKG_VERSION")), &sub, |ui| {
                if let Some(url) = page.filter(|_| !checking) {
                    if ui.button("Open page").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                } else if ui.add_enabled(!checking, egui::Button::new("Check for updates")).clicked() {
                    let (tx, rx) = channel();
                    let ctx = ui.ctx().clone();
                    self.update = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(update::check());
                        ctx.request_repaint();
                    });
                }
            });
        });
    }

    fn device_card(&mut self, ui: &mut Ui) {
        let dev = self.current.as_ref().and_then(|c| self.state.device(c)).cloned();
        let phone = self.has_wallpaper(ui.ctx());
        let margin = egui::Margin { left: if phone { 88 } else { 24 }, right: 24, top: 22, bottom: 22 };
        let shown = card().inner_margin(margin).corner_radius(18).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let Some(dev) = dev else { return };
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
                    ui.add(egui::Label::new(egui::RichText::new(&dev.name).font(bold(28.0)).color(pal().text)).truncate());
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
        if phone {
            let r = shown.response.rect;
            self.wallpaper_phone(ui, Rect::from_center_size(pos2(r.left() + 48.0, r.center().y), vec2(36.0, 76.0)));
        }
    }

    /// What can go to the phone. While it is away, files and texts wait in the service.
    fn send_row(&mut self, ui: &mut Ui) {
        let Some(id) = self.current.clone() else { return };
        let reachable = self.state.device(&id).is_some_and(|d| d.reachable);
        ui.horizontal(|ui| {
            caption(ui, "Send");
            if let Some(s) = self.state.sending.get(&id) {
                ui.label(egui::RichText::new(format!("Sending {} of {}", (s.done + 1).min(s.all), s.all)).font(semibold(12.0)).color(pal().accent_text));
            } else if can_drop() {
                ui.label(egui::RichText::new("or drop files on this window").font(regular(12.0)).color(pal().muted));
            }
        });
        ui.add_space(-10.0);
        let what = [
            (Icon::File, "Files", true),
            (Icon::Folder, "Folder", true),
            (Icon::Media, "Photos", true),
            (Icon::Clip, "Clipboard", reachable),
            (Icon::Text, "Text or link", true),
        ];
        let mut clicked = None;
        grid(ui, &what, 104.0, 5, |ui, w, &(icon, label, on)| {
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
        let Some(id) = self.current.clone().filter(|_| self.shown() == Page::Device) else { return };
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
            p.rect_stroke(r.shrink(16.0), 18, Stroke::new(2.0, pal().accent), StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, format!("Drop to send to {name}"), bold(28.0), Color32::WHITE);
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
        let Some(mut ask) = self.ask.take() else { return };
        let id = self.current.clone().unwrap_or_default();
        let mut line = None;
        let modal = egui::Modal::new(egui::Id::unique("ask"))
            .backdrop_color(Color32::from_black_alpha(180))
            .frame(card().corner_radius(20).inner_margin(24))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.spacing_mut().item_spacing.y = 14.0;
                let title = |ui: &mut Ui, t: &str| ui.label(egui::RichText::new(t).font(semibold(18.0)));
                match &mut ask {
                    Ask::Address(address) => {
                        title(ui, "Add by address");
                        ui.label(egui::RichText::new("For a device on another network, such as a VPN. Knit must be open on it.").font(regular(13.0)).color(pal().muted));
                        field(ui, egui::TextEdit::singleline(address).hint_text("For example 192.168.1.20")).request_focus();
                        let typed = address.trim();
                        if primary(ui, "Connect", !typed.is_empty() && !typed.contains(char::is_whitespace)) {
                            line = Some(format!("connect {typed}"));
                        }
                    }
                    Ask::Clip => {
                        title(ui, "Pick what goes on the phone's clipboard");
                        let list = self.state.clips.clone();
                        if list.is_empty() {
                            ui.label(egui::RichText::new("Nothing copied yet").font(regular(14.0)).color(pal().muted));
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
                        ui.label(egui::RichText::new("It shows as a button on your paired phones and runs on this computer.").font(regular(13.0)).color(pal().muted));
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
        let computer = self.state.device(&id).is_some_and(|d| d.computer);
        let live = |f| self.state.is_live(&id, f);
        // One tile for mirroring: by the cable when there is one, else over Wi-Fi.
        let mirror = if live(Feature::WifiMirror) || !cable && !live(Feature::Mirror) { Feature::WifiMirror } else { Feature::Mirror };
        let anywhere = if cable { "USB" } else { "WI-FI" };
        let ready = cable || reachable;
        let phone = if computer { "" } else { "The phone's storage" };
        // What, name, what it does, a tag, and whether it can start.
        let mut all = vec![
            (Use::Run(mirror), "Mirror screen", "Phone screen here", anywhere, ready),
            (Use::Run(Feature::Camera), "Camera", "Phone's camera here", anywhere, ready),
            (Use::Find, if computer { "Find it" } else { "Find my phone" }, "Ring it, even on silent", "", reachable),
            (Use::Run(Feature::Sound), "Phone sound", "Plays on this computer", anywhere, ready),
            (Use::Browse, "Browse files", phone, "", reachable),
            (Use::Run(Feature::Presentation), "Slides", "Slides from the phone", "", reachable),
        ];
        if computer {
            // It lends no screen, camera or sound.
            all.retain(|(u, ..)| !matches!(u, Use::Run(_)));
        }
        // These start on the phone; here they can only be stopped.
        for f in Feature::here() {
            if matches!(f, Feature::Drawing | Feature::Monitor) && live(f) {
                all.push((Use::Run(f), f.name(), "Started on the phone", "", true));
            }
        }
        caption(ui, "Use");
        ui.add_space(-10.0);
        let mut clicked = None;
        grid(ui, &all, 190.0, 4, |ui, w, &(what, name, sub, tag, ready)| {
            let (icon, on) = match what {
                Use::Run(f) => (feature_icon(f), live(f)),
                Use::Find => (Icon::Bell, false),
                Use::Browse => (Icon::Files, false),
            };
            let sub = if on && self.state.laser.get(&id) == Some(&true) && name == "Slides" { "Laser on" } else { sub };
            if tile(ui, w, icon, name, sub, if on { "LIVE" } else { tag }, on, ready || on) {
                clicked = Some(what);
            }
        });
        match clicked {
            Some(Use::Run(f)) => self.toggle(&id, f),
            Some(Use::Find) => {
                self.send(&format!("find {id}"));
                self.state.say("Ringing. Tap Found it on the phone to stop.");
            }
            Some(Use::Browse) => {
                self.send(&format!("browse {id}"));
                self.state.say("Opening its files");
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
            caption(ui, "Commands paired phones can run here");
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
            caption(ui, "Synced folders");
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
            caption(ui, "Clipboard");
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
        let folded = self.look.recent_folded;
        if fold(ui, "Recent", folded) {
            self.look.recent_folded = !folded;
            self.look.save();
        }
        if folded {
            return;
        }
        ui.add_space(-10.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, s) in self.state.recent.iter().take(6).enumerate() {
                if i > 0 {
                    let r = ui.available_rect_before_wrap();
                    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, pal().line));
                }
                egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                        ui.painter().rect_filled(r, 10, pal().raised);
                        paint_icon(ui.painter(), feature_icon(s.feature), Rect::from_center_size(r.center(), Vec2::splat(16.0)), pal().soft);
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(egui::RichText::new(s.feature.name()).font(regular(14.0)));
                            ui.label(egui::RichText::new(when(s.started)).font(regular(12.0)).color(pal().muted));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(duration(s.secs)).font(regular(12.0)).color(pal().muted));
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
            .frame(card().fill(pal().card).corner_radius(20).inner_margin(egui::Margin::symmetric(40, 32)))
            .show(ctx, |ui| {
                ui.set_width(340.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new(name).font(semibold(16.0)).color(pal().soft));
                    ui.add_space(12.0);
                    let (a, b) = key.split_at(key.len() / 2);
                    ui.label(egui::RichText::new(a).font(mono(96.0)));
                    ui.add_space(-18.0);
                    ui.label(egui::RichText::new(b).font(mono(96.0)).color(pal().accent));
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("Same key on the other device?").font(regular(15.0)).color(pal().soft));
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

/// Where the Android app is.
const RELEASES: &str = "https://github.com/l41n-pr0t0/Knit/releases/latest";

fn picture(ctx: &egui::Context, name: &str, png: &[u8], options: egui::TextureOptions) -> egui::TextureHandle {
    let i = image::load_from_memory(png).expect("a picture of our own").to_rgba8();
    let size = [i.width() as usize, i.height() as usize];
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, i.as_raw()), options)
}

const SIDE_WIDTH: f32 = 264.0;

/// A line of the list on the left: an icon, a name, what is up with it, and what a click does.
fn side_row(ui: &mut Ui, icon: Icon, name: &str, sub: &str, on: bool, end: Option<Icon>) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if sub.is_empty() { 44.0 } else { 54.0 }), Sense::click());
    let label = if end == Some(Icon::Pair) { format!("Pair {name}") } else { name.into() };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &label));
    let p = ui.painter();
    let hot = resp.hovered() || resp.has_focus();
    if on || hot {
        p.rect_filled(r, 11, if on { pal().accent_bg } else { pal().raised });
    }
    paint_icon(p, icon, Rect::from_center_size(r.left_center() + vec2(20.0, 0.0), Vec2::splat(19.0)), if on { pal().accent_text } else { pal().soft });
    let mut right = r.right() - 10.0;
    match end {
        Some(Icon::Pair) => {
            let b = Rect::from_center_size(pos2(right - 26.0, r.center().y), vec2(52.0, 28.0));
            p.rect_filled(b, 14, if hot { pal().accent_text } else { pal().accent });
            p.text(b.center(), Align2::CENTER_CENTER, "Pair", semibold(13.0), pal().on_accent);
            right = b.left() - 8.0;
        }
        Some(i) => {
            paint_icon(p, i, Rect::from_center_size(pos2(right - 10.0, r.center().y), Vec2::splat(20.0)), if on { pal().accent_text } else { pal().soft });
            right -= 28.0;
        }
        None => {}
    }
    let x = r.left() + 40.0;
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), semibold(14.0), pal().text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(right - x);
    let name = p.layout_job(job);
    let y = r.center().y - if sub.is_empty() { name.size().y / 2.0 } else { name.size().y };
    p.galley(pos2(x, y), name, pal().text);
    p.text(pos2(x, r.center().y + 3.0), Align2::LEFT_TOP, sub, regular(12.0), pal().muted);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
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
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 78.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let p = ui.painter();
    p.rect(rect, 16, if resp.hovered() && enabled { pal().raised } else { pal().card }, Stroke::new(1.0, pal().line), StrokeKind::Inside);
    let ink = if enabled { pal().text } else { pal().muted };
    paint_icon(p, icon, Rect::from_center_size(rect.center() - vec2(0.0, 13.0), Vec2::splat(22.0)), if enabled { pal().accent_text } else { pal().muted });
    p.text(rect.center() + vec2(0.0, 17.0), Align2::CENTER_CENTER, label, semibold(13.0), ink);
    resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }).clicked()
}

/// One copied thing to pick: its text or its picture. Returns true when clicked.
fn clip_choice(ui: &mut Ui, c: &state::Clip, thumb: Option<&egui::TextureHandle>) -> bool {
    let h = if thumb.is_some() { 96.0 } else { 48.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 12, if resp.hovered() { pal().chip } else { pal().raised });
    match thumb {
        Some(t) => {
            let size = t.size_vec2() * ((h - 16.0) / t.size_vec2().y).min(1.0);
            let r = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - size.y / 2.0), size);
            p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, clip_line(c), regular(14.0), pal().text);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn field(ui: &mut Ui, edit: egui::TextEdit) -> egui::Response {
    let frame = egui::Frame::new().fill(pal().raised).stroke(Stroke::new(1.0, pal().chip)).corner_radius(12).inner_margin(12);
    frame.show(ui, |ui| ui.add(edit.frame(egui::Frame::NONE).font(regular(14.0)).desired_width(f32::INFINITY))).inner
}

/// The dialog's main button. Returns true when clicked.
fn primary(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let text = egui::RichText::new(label).font(bold(15.0)).color(pal().on_accent);
    let button = egui::Button::new(text).fill(pal().accent).corner_radius(22);
    let size = vec2(ui.available_width(), 44.0);
    ui.add_enabled_ui(enabled, |ui| ui.add_sized(size, button)).inner.clicked()
}

/// A small text button beside a section's title.
fn link(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(text).font(semibold(12.0)).color(pal().accent_text)).frame(false)).clicked()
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
            ui.painter().rect_filled(r, 10, pal().raised);
            if let Some(t) = picture {
                let size = t.size_vec2() * (34.0 / t.size_vec2().max_elem());
                egui::Image::new((t.id(), size)).corner_radius(6).paint_at(ui, Rect::from_center_size(r.center(), size));
            } else {
                paint_icon(ui.painter(), icon, Rect::from_center_size(r.center(), Vec2::splat(16.0)), pal().soft);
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
                        ui.add(egui::Label::new(egui::RichText::new(sub).font(regular(12.0)).color(pal().muted)).truncate());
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
    let fill = if resp.hovered() && enabled { pal().raised } else { pal().card };
    let stroke = if live { Stroke::new(1.5, pal().accent) } else { Stroke::new(1.0, pal().line) };
    p.rect(rect, 16, fill, stroke, StrokeKind::Inside);
    let ink = if enabled { pal().text } else { pal().muted };
    let inner = rect.shrink(16.0);
    paint_icon(p, icon, Rect::from_min_size(inner.min, Vec2::splat(24.0)), if enabled { pal().accent_text } else { pal().muted });
    if !tag.is_empty() {
        p.text(inner.right_top() + vec2(0.0, 12.0), Align2::RIGHT_CENTER, tag, mono(10.0), if live { pal().accent } else { pal().muted });
    }
    p.text(inner.min + vec2(0.0, 40.0), Align2::LEFT_TOP, name, semibold(16.0), ink);
    p.text(inner.min + vec2(0.0, 62.0), Align2::LEFT_TOP, sub, regular(12.0), pal().muted);
    if live {
        let stop = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 30.0), inner.right_bottom());
        p.rect(stop, 15, Color32::TRANSPARENT, Stroke::new(1.0, pal().chip), StrokeKind::Inside);
        p.text(stop.center(), Align2::CENTER_CENTER, "Stop", regular(12.0), pal().text);
    }
    resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }).clicked()
}

/// The pairing dialog's round ✕ and pink ✓.
fn answer(ui: &mut Ui, yes: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::click());
    let p = ui.painter();
    let c = r.center();
    if yes {
        p.circle_filled(c, 32.0, pal().accent);
        let s = Stroke::new(3.0, pal().on_accent);
        p.line(vec![c + vec2(-11.0, 1.0), c + vec2(-3.0, 9.0), c + vec2(12.0, -8.0)], s);
    } else {
        p.circle(c, 31.5, if resp.hovered() { pal().raised } else { Color32::TRANSPARENT }, Stroke::new(1.0, pal().chip));
        let s = Stroke::new(2.4, pal().text);
        p.line_segment([c + vec2(-9.0, -9.0), c + vec2(9.0, 9.0)], s);
        p.line_segment([c + vec2(9.0, -9.0), c + vec2(-9.0, 9.0)], s);
    }
    resp.on_hover_text(if yes { "Pair" } else { "Decline" }).clicked()
}
