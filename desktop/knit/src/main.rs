// On Windows the window opens without a console beside it.
#![cfg_attr(windows, windows_subsystem = "windows")]
//! Knit's window (Linux and Windows): the current phone, the features it lends this computer,
//! what ran lately, and a side panel with the other devices. It talks to the klink service over
//! its control socket, the way `klink ctl` does, but stays connected to get its events.

mod state;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(windows)]
mod wintray;

use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use state::{Feature, State};
use std::io::{BufRead, Write};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    panel_open: bool,
    /// Phone settings this window turned on (the service cannot read them back).
    dnd: bool,
    bluetooth: bool,
    /// The command a folder picked in the system's dialog goes to.
    picked: (Sender<String>, Receiver<String>),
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
        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = BG;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT;
        ctx.set_visuals(v);
        let (tx, rx) = channel();
        let writer = Arc::new(Mutex::new(None));
        let ctx2 = ctx.clone();
        keep_connected(move || ctx2.request_repaint(), tx, writer.clone());
        let mut state = State::default();
        if let Some(text) = data_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            state.recent = State::recent_from_text(&text);
        }
        App { state, lines: rx, writer, current: None, panel_open: false, dnd: false, bluetooth: false, picked: channel() }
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
                None => replies.extend(["devices", "usb", "sync-folders", "clips", "ringing"].map(String::from)),
                Some(line) => replies.extend(self.state.apply(&line)),
            }
        }
        if self.state.ringing && !rang {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        replies.extend(self.picked.1.try_iter());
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

/// A rounded pill: text with an optional dot or icon on the left.
fn pill(ui: &mut Ui, text: &str, on: bool, icon: Option<Icon>) {
    let font = if on { semibold(13.0) } else { regular(13.0) };
    let color = if on { ACCENT_TEXT } else { SOFT };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let lead = if on || icon.is_some() { 20.0 } else { 0.0 };
    let size = vec2(galley.size().x + 24.0 + lead, 30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect(rect, 15, if on { ACCENT_BG } else { Color32::TRANSPARENT }, Stroke::new(1.0, if on { ACCENT } else { CHIP }), StrokeKind::Inside);
    let mid = rect.left_center() + vec2(12.0, 0.0);
    if on {
        p.circle_filled(mid + vec2(4.0, 0.0), 4.0, ACCENT);
    } else if let Some(i) = icon {
        paint_icon(p, i, Rect::from_center_size(mid + vec2(6.0, 0.0), Vec2::splat(14.0)), color);
    }
    p.galley(pos2(mid.x + lead, rect.center().y - galley.size().y / 2.0), galley, color);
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
    Panel,
    Chevron,
    Folder,
    Clip,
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
        Icon::Panel => {
            rect(3.0, 4.0, 21.0, 20.0, 2.5);
            line(&[(15.0, 4.0), (15.0, 20.0)]);
        }
        Icon::Folder => {
            line(&[(3.0, 19.0), (3.0, 5.0), (9.0, 5.0), (11.0, 8.0), (21.0, 8.0), (21.0, 19.0), (3.0, 19.0)]);
        }
        Icon::Clip => {
            rect(5.0, 5.0, 19.0, 21.0, 1.5);
            rect(9.0, 3.0, 15.0, 7.0, 1.0);
        }
        Icon::Chevron => {
            line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]);
        }
    }
}

fn feature_icon(f: Feature) -> Icon {
    match f {
        Feature::Presentation => Icon::Present,
        Feature::Mirror => Icon::Mirror,
        Feature::Camera => Icon::Camera,
        Feature::WifiMirror => Icon::Wifi,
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
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_lines(&ctx);
        ui.painter().rect_filled(ctx.content_rect(), 0, BG);

        // Top bar: the side panel toggle, right-aligned.
        egui::Panel::top("bar")
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 32, right: 16, top: 12, bottom: 0 }))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if !self.connected() {
                        ui.label(egui::RichText::new("Not connected to the Knit service").font(regular(13.0)).color(MUTED));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.panel_open { "Hide side panel" } else { "Show side panel" };
                        let fill = if self.panel_open { RAISED } else { Color32::TRANSPARENT };
                        if round_button(ui, Icon::Panel, 36.0, fill, label).clicked() {
                            self.panel_open = !self.panel_open;
                        }
                    });
                });
            });

        let mut open = self.panel_open;
        egui::Panel::right("side")
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 24, top: 12, bottom: 24 }))
            .show_separator_line(false)
            .resizable(false)
            .exact_size(300.0)
            .show_collapsible(ui, &mut open, |ui| self.side_panel(ui));
        self.panel_open = open;

        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 32, right: 24, top: 12, bottom: 32 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 20.0);
                    self.device_card(ui);
                    self.tiles(ui);
                    self.folders(ui);
                    self.clips(ui);
                    self.recent(ui);
                });
            });
        });

        self.pair_dialog(&ctx);
        self.ring_dialog(&ctx);
        if let Some(msg) = self.state.notice.clone() {
            egui::Area::new(egui::Id::unique("notice")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0)).show(&ctx, |ui| {
                card().fill(RAISED).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(msg).font(regular(13.0)));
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
    fn device_card(&mut self, ui: &mut Ui) {
        let dev = self.current.as_ref().and_then(|c| self.state.device(c)).cloned();
        card().inner_margin(egui::Margin::symmetric(24, 22)).corner_radius(18).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let Some(dev) = dev else {
                ui.label(egui::RichText::new("No paired phone").font(bold(28.0)));
                ui.label(egui::RichText::new("Open Knit on the phone and pair it with this computer").font(regular(13.0)).color(MUTED));
                return;
            };
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    // The name is the device switcher.
                    let name = ui.add(
                        egui::Button::new(egui::RichText::new(format!("{}    ", dev.name)).font(bold(28.0)).color(TEXT))
                            .frame(false),
                    );
                    paint_icon(
                        ui.painter(),
                        Icon::Chevron,
                        Rect::from_center_size(name.rect.right_center() - vec2(4.0, -2.0), Vec2::splat(18.0)),
                        MUTED,
                    );
                    egui::Popup::menu(&name).width(260.0).show(|ui| {
                        for d in self.state.devices.iter().filter(|d| d.paired) {
                            let state = if d.reachable { "Connected" } else { "Offline" };
                            if ui.selectable_label(Some(&d.id) == self.current.as_ref(), format!("{}   {state}", d.name)).clicked() {
                                self.current = Some(d.id.clone());
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        pill(ui, if dev.reachable { "Connected" } else { "Offline" }, dev.reachable, None);
                        if dev.reachable {
                            pill(ui, "Wi-Fi", false, Some(Icon::Wifi));
                        }
                        if self.state.has_cable(&dev.id) {
                            pill(ui, "USB", false, Some(Icon::Usb));
                        }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let more = round_button(ui, Icon::Dots, 40.0, Color32::TRANSPARENT, "Device options");
                    egui::Popup::menu(&more).show(|ui| {
                        if ui.button("Unpair").clicked() {
                            self.send(&format!("unpair {}", dev.id));
                        }
                    });
                    if let Some((charge, charging)) = dev.battery {
                        let text = if charging { format!("{charge}% ⚡") } else { format!("{charge}%") };
                        ui.label(egui::RichText::new(text).font(semibold(22.0)));
                    }
                });
            });
        });
    }

    fn tiles(&mut self, ui: &mut Ui) {
        let Some(id) = self.current.clone() else { return };
        let reachable = self.state.device(&id).is_some_and(|d| d.reachable);
        let cable = self.state.has_cable(&id);
        let gap = 12.0;
        let cols = ((ui.available_width() + gap) / (150.0 + gap)).floor().clamp(1.0, 6.0) as usize;
        let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        for row in Feature::here().chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &f in row {
                    let live = self.state.is_live(&id, f);
                    let (sub, tag, ready) = match f {
                        Feature::Presentation if live => {
                            (if self.state.laser.get(&id) == Some(&true) { "Laser on" } else { "Slideshow" }, "LIVE", true)
                        }
                        Feature::Presentation => ("Slides from the phone", "", reachable),
                        Feature::Mirror => ("Phone screen here", "USB", cable),
                        Feature::Camera => ("Phone's camera here", if cable { "USB" } else { "WI-FI" }, cable || reachable),
                        Feature::WifiMirror => ("No cable", "WI-FI", reachable),
                        Feature::Drawing | Feature::Monitor => ("Start on the phone", "", false),
                    };
                    let tag = if live { "LIVE" } else { tag };
                    if tile(ui, w, f, sub, tag, live, ready || live) {
                        self.toggle(&id, f);
                    }
                }
            });
        }
    }

    fn toggle(&mut self, id: &str, f: Feature) {
        for line in self.state.toggle(id, f) {
            self.send(&line);
        }
    }

    /// Asks for a folder and sends `command` with it.
    fn pick_folder(&self, ctx: &egui::Context, command: String) {
        let (tx, ctx) = (self.picked.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(path) = ask_folder() {
                let _ = tx.send(format!("{command} {}", serde_json::Value::from(path)));
                ctx.request_repaint();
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
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("clips").max_height(260.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for c in list {
                    let text = c.text.as_deref().map_or("Image".into(), |t| {
                        t.split_whitespace().take(40).collect::<Vec<_>>().join(" ").chars().take(80).collect::<String>()
                    });
                    row(ui, Icon::Clip, &text, "", |ui| {
                        if ui.button("✕").on_hover_text("Delete").clicked() {
                            self.send(&format!("clip-delete {}", c.key));
                        }
                        if ui.button("Copy").clicked() {
                            self.send(&format!("clip-use {}", c.key));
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

    fn side_panel(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 14.0;
        card().inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| caption(ui, "DEVICES"));
            let devices = self.state.devices.clone();
            for d in devices.iter().filter(|d| d.paired) {
                let picked = Some(&d.id) == self.current.as_ref();
                if device_row(ui, &d.name, if d.reachable { "Connected" } else { "Offline" }, picked, d.reachable, None) {
                    self.current = Some(d.id.clone());
                }
            }
            let nearby: Vec<_> = devices.iter().filter(|d| !d.paired && d.reachable).collect();
            if !nearby.is_empty() {
                egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 12, bottom: 4 }).show(ui, |ui| caption(ui, "NEARBY"));
            }
            for d in nearby {
                if device_row(ui, &d.name, "Not paired", false, false, Some("Pair")) {
                    self.send(&format!("pair {}", d.id));
                }
            }
        });

        let Some(id) = self.current.clone() else { return };
        let dev = self.state.device(&id).cloned().unwrap_or_default();
        let cable = self.state.has_cable(&id);
        card().inner_margin(16).show(ui, |ui| {
            ui.set_width(ui.available_width());
            caption(ui, "QUICK ACTIONS");
            ui.columns(3, |cols| {
                if quick(&mut cols[0], Icon::Bell, "Ring", false, dev.reachable) {
                    self.send(&format!("find {id}"));
                }
                if quick(&mut cols[1], Icon::Moon, "Do not disturb", self.dnd, cable) {
                    self.dnd = !self.dnd;
                    self.send(&format!("phone-set {id} dnd {}", if self.dnd { "on" } else { "off" }));
                }
                if quick(&mut cols[2], Icon::Bluetooth, "Bluetooth", self.bluetooth, cable) {
                    self.bluetooth = !self.bluetooth;
                    self.send(&format!("phone-set {id} bluetooth {}", if self.bluetooth { "on" } else { "off" }));
                }
            });
        });

        if dev.battery.is_some() || dev.signal.is_some() {
            card().inner_margin(16).show(ui, |ui| {
                ui.set_width(ui.available_width());
                caption(ui, "PHONE");
                if let Some((charge, charging)) = dev.battery {
                    ui.horizontal(|ui| {
                        let label = if charging { "Battery · charging" } else { "Battery" };
                        ui.label(egui::RichText::new(label).font(regular(13.0)).color(SOFT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("{charge}%")).font(regular(13.0)));
                        });
                    });
                    ui.add_space(-6.0);
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                    ui.painter().rect_filled(r, 3, Color32::from_rgb(0x22, 0x22, 0x22));
                    let full = Rect::from_min_size(r.min, vec2(r.width() * f32::from(charge.min(100)) / 100.0, 6.0));
                    ui.painter().rect_filled(full, 3, TEXT);
                }
                if let Some((kind, bars)) = &dev.signal {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Signal").font(regular(13.0)).color(SOFT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let bars: String = (0..4).map(|i| if i < *bars { '▮' } else { '▯' }).collect();
                            ui.label(egui::RichText::new(format!("{kind} {bars}")).font(regular(13.0)));
                        });
                    });
                }
            });
        }
    }

    fn ring_dialog(&mut self, ctx: &egui::Context) {
        if !self.state.ringing {
            return;
        }
        let name = self.state.ringing_for.as_ref().and_then(|id| self.state.device(id)).map_or("Your phone", |d| &d.name);
        let text = format!("{name} is looking for this computer");
        let modal = egui::Modal::new(egui::Id::unique("ring"))
            .backdrop_color(Color32::from_black_alpha(180))
            .frame(card().fill(CARD).corner_radius(20).inner_margin(egui::Margin::symmetric(40, 32)))
            .show(ctx, |ui| {
                ui.set_width(340.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new(text).font(semibold(16.0)).color(SOFT));
                    ui.add_space(24.0);
                    let label = egui::RichText::new("Stop ringing").font(bold(16.0)).color(Color32::BLACK);
                    ui.add(egui::Button::new(label).fill(ACCENT).corner_radius(24).min_size(vec2(200.0, 48.0))).clicked()
                })
                .inner
            });
        if modal.inner || modal.should_close() {
            self.send("found");
            self.state.ringing = false;
        }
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

/// The system's own folder dialog; `None` when cancelled or when there is none.
fn ask_folder() -> Option<String> {
    let tries: &[&[&str]] = if cfg!(windows) {
        &[&[
            "powershell",
            "-NoProfile",
            "-STA",
            "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; \
             $d=New-Object System.Windows.Forms.FolderBrowserDialog; if($d.ShowDialog() -eq 'OK'){$d.SelectedPath}",
        ]]
    } else {
        &[&["kdialog", "--getexistingdirectory"], &["zenity", "--file-selection", "--directory"]]
    };
    let out = tries.iter().find_map(|c| std::process::Command::new(c[0]).args(&c[1..]).output().ok())?;
    let path = String::from_utf8(out.stdout).ok()?.trim_end_matches(['\r', '\n']).to_string();
    (!path.is_empty()).then_some(path)
}

/// A small text button beside a section's title.
fn link(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(text).font(semibold(12.0)).color(ACCENT_TEXT)).frame(false)).clicked()
}

/// A line of a list: an icon, a name, what is up with it, and buttons on the right.
fn row(ui: &mut Ui, icon: Icon, name: &str, sub: &str, buttons: impl FnOnce(&mut Ui)) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
            ui.painter().rect_filled(r, 10, RAISED);
            paint_icon(ui.painter(), icon, Rect::from_center_size(r.center(), Vec2::splat(16.0)), SOFT);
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
fn tile(ui: &mut Ui, w: f32, f: Feature, sub: &str, tag: &str, live: bool, enabled: bool) -> bool {
    let h = if live { 140.0 } else { 118.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fill = if resp.hovered() && enabled { Color32::from_rgb(0x12, 0x12, 0x12) } else { CARD };
    let stroke = if live { Stroke::new(1.5, ACCENT) } else { Stroke::new(1.0, LINE) };
    p.rect(rect, 16, fill, stroke, StrokeKind::Inside);
    let ink = if enabled { TEXT } else { MUTED };
    let inner = rect.shrink(16.0);
    paint_icon(p, feature_icon(f), Rect::from_min_size(inner.min, Vec2::splat(24.0)), ink);
    if !tag.is_empty() {
        p.text(inner.right_top() + vec2(0.0, 12.0), Align2::RIGHT_CENTER, tag, mono(10.0), if live { ACCENT } else { MUTED });
    }
    p.text(inner.min + vec2(0.0, 40.0), Align2::LEFT_TOP, f.name(), semibold(16.0), ink);
    p.text(inner.min + vec2(0.0, 62.0), Align2::LEFT_TOP, sub, regular(12.0), MUTED);
    if live {
        let stop = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 30.0), inner.right_bottom());
        p.rect(stop, 15, Color32::TRANSPARENT, Stroke::new(1.0, Color32::from_rgb(0x44, 0x44, 0x44)), StrokeKind::Inside);
        p.text(stop.center(), Align2::CENTER_CENTER, "Stop", regular(12.0), TEXT);
    }
    resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }).clicked()
}

/// A device in the side panel. Returns true when clicked.
fn device_row(ui: &mut Ui, name: &str, state: &str, picked: bool, dot: bool, action: Option<&str>) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let p = ui.painter();
    if picked || resp.hovered() {
        p.rect_filled(rect, 10, RAISED);
    }
    let x = rect.left() + 10.0;
    p.text(pos2(x, rect.top() + 10.0), Align2::LEFT_TOP, name, if picked { semibold(14.0) } else { regular(14.0) }, TEXT);
    p.text(pos2(x, rect.top() + 30.0), Align2::LEFT_TOP, state, regular(12.0), MUTED);
    if let Some(a) = action {
        p.text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, a, semibold(13.0), ACCENT_TEXT);
    } else if dot {
        p.circle_filled(rect.right_center() - vec2(14.0, 0.0), 4.0, ACCENT);
    }
    resp.clicked()
}

/// A quick action: an outlined square with a label under it. Returns true when clicked.
fn quick(ui: &mut Ui, icon: Icon, label: &str, on: bool, enabled: bool) -> bool {
    ui.vertical_centered(|ui| {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(48.0), if enabled { Sense::click() } else { Sense::hover() });
        let (stroke, ink) = match (on, enabled) {
            (true, _) => (ACCENT, ACCENT_TEXT),
            (false, true) => (CHIP, TEXT),
            (false, false) => (LINE, MUTED),
        };
        let fill = if on { ACCENT_BG } else if resp.hovered() && enabled { RAISED } else { Color32::TRANSPARENT };
        ui.painter().rect(r, 14, fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
        paint_icon(ui.painter(), icon, Rect::from_center_size(r.center(), Vec2::splat(20.0)), ink);
        ui.label(egui::RichText::new(label).font(regular(12.0)).color(if enabled { SOFT } else { MUTED }));
        let tip = if enabled { label } else { "Needs the USB cable" };
        resp.on_hover_text(tip).clicked()
    })
    .inner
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
