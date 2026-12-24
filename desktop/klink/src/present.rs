//! Remote presentation and drawing, both ends.
//!
//! This computer as the presentation screen (what KDE Connect desktop does):
//! - `kdeconnect.mousepad.request`: slide keys, typing and the mouse, through `input`.
//! - `kdeconnect.presenter`: a laser pointer moved by the phone's gyroscope, on the overlay.
//! - `kdeconnect.digitizer.session` / `kdeconnect.digitizer`: the phone as a drawing pad; the
//!   ink shows on the overlay.
//!
//! This computer as the remote (what the Android app does), for testing and for driving a
//! presentation from a script: `present`, `pointer`, `pointer-stop`, `draw-*`.

use std::time::{Duration, Instant};

use klink_protocol::NetworkPacket;

use crate::input;
use crate::more::{Local, LocalMsg, Out, Plugin, Target, json, word};
use crate::overlay::{self, Background, Msg, PageAction, Reply, Shape, Tool};

pub const PACKET_TYPE_MOUSEPAD_REQUEST: &str = "kdeconnect.mousepad.request";
pub const PACKET_TYPE_MOUSEPAD_KEYBOARDSTATE: &str = "kdeconnect.mousepad.keyboardstate";
pub const PACKET_TYPE_MOUSEPAD_ECHO: &str = "kdeconnect.mousepad.echo";
pub const PACKET_TYPE_PRESENTER: &str = "kdeconnect.presenter";
pub const PACKET_TYPE_DIGITIZER_SESSION: &str = "kdeconnect.digitizer.session";
pub const PACKET_TYPE_DIGITIZER: &str = "kdeconnect.digitizer";
/// Knit's drawing board, phone to computer: `action` style, undo, redo, clear, background,
/// page, image, save, pick, capture (see `board`).
pub const PACKET_TYPE_DIGITIZER_BOARD: &str = "kdeconnect.digitizer.board";
/// The board's answers, computer to phone: `action` page, picked, saved, failed, screen
/// (a screenshot as payload).
pub const PACKET_TYPE_DIGITIZER_BOARD_STATE: &str = "kdeconnect.digitizer.board.state";

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![
        Box::new(RemoteInputReceiver::default()),
        Box::new(PresenterReceiver::default()),
        Box::new(PresenterRemote),
        Box::new(DigitizerReceiver::default()),
        Box::new(DigitizerRemote),
    ]
}

/// The desktop's `MousepadPlugin` (Android: `MouseReceiverPlugin`).
#[derive(Default)]
struct RemoteInputReceiver {
    failed: bool,
}

impl Plugin for RemoteInputReceiver {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MOUSEPAD_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MOUSEPAD_KEYBOARDSTATE, PACKET_TYPE_MOUSEPAD_ECHO]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        // `MousepadPlugin::connected`.
        let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_KEYBOARDSTATE);
        np.set_boolean("state", input::has_keyboard());
        vec![np]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let action = input::action(np);
        if action == input::Action::Nothing {
            return Out::default();
        }
        match input::perform(&action) {
            Ok(backend) => {
                self.failed = false;
                let mut out = match &action {
                    // Moves come many times a second: not worth a line each.
                    input::Action::MoveBy(..) | input::Action::MoveTo(..) => Out::default(),
                    a => Out::event(format!("input {device} {backend} {}", describe(a))),
                };
                if matches!(action, input::Action::Keys { .. }) && np.get_boolean("sendAck", false) {
                    out.send.push(echo_packet(np));
                }
                out
            }
            Err(e) if !self.failed => {
                self.failed = true;
                Out::event(format!("input-failed {device} {}", json(&e)))
            }
            Err(_) => Out::default(),
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if w != "input-backend" {
            return None;
        }
        let choice = rest.trim();
        if !["auto", "uinput", "wtype", "x11", "none"].contains(&choice) {
            return Some(Err("usage: input-backend auto|uinput|wtype|x11|none".into()));
        }
        input::configure(choice);
        Some(Ok((Target::AllPaired, Out::default())))
    }
    fn usage(&self) -> &'static [&'static str] {
        &["input-backend auto|uinput|wtype|x11|none"]
    }
}

/// Android `RemoteKeyboardPlugin.sendAck`: the remote keyboard's echo of a key it typed.
pub fn echo_packet(np: &NetworkPacket) -> NetworkPacket {
    let mut reply = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_ECHO);
    reply.set_string("key", &np.get_string("key", ""));
    if np.has("specialKey") {
        reply.set_int("specialKey", np.get_int("specialKey", 0));
    }
    for m in ["shift", "ctrl", "alt", "super"] {
        if np.has(m) {
            reply.set_boolean(m, np.get_boolean(m, false));
        }
    }
    reply.set_boolean("isAck", true);
    reply
}

fn describe(a: &input::Action) -> String {
    match a {
        input::Action::Keys { mods, key } => {
            let mods: Vec<&str> = mods
                .iter()
                .map(|(sym, _)| match sym {
                    0xffe3 => "ctrl",
                    0xffe9 => "alt",
                    0xffe1 => "shift",
                    _ => "super",
                })
                .collect();
            let key = match key {
                input::KeyPress::Special(sym, _) => special_name(*sym).to_string(),
                input::KeyPress::Text(t) => json(t),
            };
            if mods.is_empty() { format!("key {key}") } else { format!("key {}+{key}", mods.join("+")) }
        }
        other => format!("{other:?}").to_lowercase(),
    }
}

fn special_name(sym: u32) -> &'static str {
    match sym {
        0xff55 => "PageUp",
        0xff56 => "PageDown",
        0xffc2 => "F5",
        0xff1b => "Escape",
        0xff51 => "Left",
        0xff53 => "Right",
        0xff52 => "Up",
        0xff54 => "Down",
        0xff0d => "Return",
        0xff08 => "BackSpace",
        _ => "special",
    }
}

/// The desktop's `PresenterPlugin`: the pointer starts in the middle of the screen, moves by
/// the phone's deltas (vertical ones scaled by the screen's aspect ratio), stays inside the
/// screen, and goes away on `stop` or after 500 ms without news.
#[derive(Default)]
struct PresenterReceiver {
    pos: (f32, f32),
    last: Option<Instant>,
}

const POINTER_IDLE: Duration = Duration::from_millis(500);

impl Plugin for PresenterReceiver {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_PRESENTER]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.get_boolean("stop", false) {
            let was = self.last.take().is_some();
            overlay::send(Msg::PointerHide);
            return if was { Out::event(format!("pointer-hidden {device}")) } else { Out::default() };
        }
        let fresh = self.last.is_none_or(|t| t.elapsed() > POINTER_IDLE);
        if fresh {
            self.pos = (0.5, 0.5);
        }
        let (w, h) = overlay::screen_size().unwrap_or((16, 9));
        let ratio = w as f32 / h.max(1) as f32;
        self.pos.0 = (self.pos.0 + np.get_double("dx", 0.0) as f32).clamp(0.0, 1.0);
        self.pos.1 = (self.pos.1 + np.get_double("dy", 0.0) as f32 * ratio).clamp(0.0, 1.0);
        self.last = Some(Instant::now());
        let shown = overlay::send(Msg::Pointer { x: self.pos.0, y: self.pos.1 });
        if fresh {
            Out::event(format!(
                "pointer-shown {device} overlay={}",
                if shown { overlay::backend() } else { "none" }
            ))
        } else {
            Out::default()
        }
    }
    fn command(&mut self, _: &str, _: &str) -> Option<Result<(Target, Out), String>> {
        None
    }
    fn usage(&self) -> &'static [&'static str] {
        &[]
    }
}

/// The desktop's digitizer plugin, shown as ink on the overlay. The phone sends only what
/// changed, so the last value of each field is kept. A finger reports `touching: false`
/// with pressure 1.0 while the app's draw button is held, and that draws too.
#[derive(Default)]
struct DigitizerReceiver {
    session: bool,
    active: bool,
    touching: bool,
    tool: Option<Tool>,
    x: f32,
    y: f32,
    pressure: f32,
    /// The device drawing now, which the board's answers go to.
    device: String,
}

/// A board request from the phone as an overlay message.
pub fn board_msg(np: &NetworkPacket) -> Option<Msg> {
    let f = |k: &str| np.get_double(k, 0.0) as f32;
    Some(match np.get_string("action", "").as_str() {
        "style" => {
            let hex = np.get_string("color", "#ffd60a");
            let c = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()?;
            Msg::Style {
                color: [(c >> 16) as u8, (c >> 8) as u8, c as u8],
                size: np.get_double("size", 1.0) as f32,
                shape: match np.get_string("shape", "").as_str() {
                    "line" => Shape::Line,
                    "rect" => Shape::Rect,
                    "circle" => Shape::Circle,
                    "arrow" => Shape::Arrow,
                    _ => Shape::Free,
                },
            }
        }
        "undo" => Msg::Undo,
        "redo" => Msg::Redo,
        "clear" => Msg::InkClear,
        "save" => Msg::Save,
        "capture" => Msg::Capture,
        "pick" => Msg::Pick { x: f("x"), y: f("y") },
        "background" => {
            let name = np.get_string("background", "");
            let background = match name.as_str() {
                "white" | "grid" => Background::White,
                "black" => Background::Black,
                "screen" => Background::Screen,
                _ => Background::None,
            };
            Msg::Background(background, name == "grid" || np.get_boolean("grid", false))
        }
        "page" => Msg::Page(match np.get_string("page", "").as_str() {
            "new" => PageAction::New,
            "next" => PageAction::Next,
            "previous" => PageAction::Previous,
            "delete" => PageAction::Delete,
            _ => return None,
        }),
        "image" => {
            use base64::Engine;
            let png = base64::engine::general_purpose::STANDARD.decode(np.get_string("png", "")).ok()?;
            Msg::Image { x: f("x"), y: f("y"), w: f("w"), png }
        }
        _ => return None,
    })
}

fn board_state(action: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_DIGITIZER_BOARD_STATE);
    np.set_string("action", action);
    np
}

impl Plugin for DigitizerReceiver {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_DIGITIZER_SESSION, PACKET_TYPE_DIGITIZER, PACKET_TYPE_DIGITIZER_BOARD]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_DIGITIZER_BOARD_STATE]
    }
    fn start(&mut self, local: Local) {
        overlay::on_reply(move |r| {
            local.send(r);
        });
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        let Ok(r) = msg.downcast::<Reply>() else { return Out::default() };
        if self.device.is_empty() {
            return Out::default();
        }
        let mut out = Out { device: Some(self.device.clone()), ..Out::default() };
        let np = match *r {
            Reply::Page { page, pages, background, grid } => {
                let name = match background {
                    Background::None => "none",
                    Background::White => "white",
                    Background::Black => "black",
                    Background::Screen => "screen",
                };
                let mut np = board_state("page");
                np.set_int("page", page as i32);
                np.set_int("pages", pages as i32);
                np.set_string("background", name);
                np.set_boolean("grid", grid);
                np
            }
            Reply::Picked(c) => {
                let mut np = board_state("picked");
                np.set_string("color", &format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
                np
            }
            Reply::Saved(path) => {
                let mut np = board_state("saved");
                np.set_string("path", &path);
                np
            }
            Reply::Failed(e) => {
                let mut np = board_state("failed");
                np.set_string("error", &e);
                np
            }
            Reply::Screen(path) => {
                out.files.push((board_state("screen"), path));
                return out;
            }
        };
        out.send.push(np);
        out
    }
    fn unloaded(&mut self, _device: &str) {
        if self.session {
            overlay::send(Msg::InkEnd);
            *self = DigitizerReceiver::default();
        }
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        self.device = device.to_string();
        if np.r#type == PACKET_TYPE_DIGITIZER_BOARD {
            return match board_msg(np) {
                Some(m) => {
                    overlay::send(m);
                    Out::default()
                }
                None => {
                    Out::event(format!("draw-ignored {device} board {}", json(&np.get_string("action", ""))))
                }
            };
        }
        if np.r#type == PACKET_TYPE_DIGITIZER_SESSION {
            return match np.get_string("action", "").as_str() {
                "start" => {
                    if !["width", "height", "resolutionX", "resolutionY"].iter().all(|k| np.has(k)) {
                        return Out::event(format!("draw-ignored {device} malformed session"));
                    }
                    let (w, h) = (np.get_int("width", 0), np.get_int("height", 0));
                    *self = DigitizerReceiver {
                        session: true,
                        device: device.to_string(),
                        ..DigitizerReceiver::default()
                    };
                    let shown = overlay::send(Msg::InkBegin { width: w as f32, height: h as f32 });
                    Out::event(format!(
                        "draw-started {device} {w}x{h} overlay={}",
                        if shown { overlay::backend() } else { "none" }
                    ))
                }
                "end" => {
                    overlay::send(Msg::InkEnd);
                    *self = DigitizerReceiver { device: device.to_string(), ..DigitizerReceiver::default() };
                    Out::event(format!("draw-ended {device}"))
                }
                _ => Out::event(format!("draw-ignored {device} malformed session")),
            };
        }
        if !self.session {
            return Out::default();
        }
        if np.has("active") {
            self.active = np.get_boolean("active", false);
        }
        if np.has("touching") {
            self.touching = np.get_boolean("touching", false);
            if !self.touching {
                self.pressure = 0.0;
            }
        }
        if np.has("tool") {
            self.tool = Some(if np.get_string("tool", "") == "Rubber" { Tool::Rubber } else { Tool::Pen });
        }
        if np.has("x") {
            self.x = np.get_int("x", 0) as f32;
        }
        if np.has("y") {
            self.y = np.get_int("y", 0) as f32;
        }
        if np.has("pressure") {
            self.pressure = np.get_double("pressure", 0.0) as f32;
        }
        let drawing = self.active && (self.touching || self.pressure > 0.0);
        overlay::send(Msg::Ink {
            x: self.x,
            y: self.y,
            pressure: if self.touching || self.pressure > 0.0 { self.pressure.max(0.1) } else { 0.0 },
            tool: self.tool.unwrap_or(Tool::Pen),
            touching: drawing,
            active: self.active,
        });
        Out::default()
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "draw-clear" => {
                overlay::send(Msg::InkClear);
                Some(Ok((Target::AllPaired, Out::default())))
            }
            "overlay-save" => Some(save_overlay(rest.trim())),
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &["draw-clear (wipes what was drawn here)", "overlay-save <file.png>"]
    }
}

/// Writes what the overlay shows now to a PNG file.
fn save_overlay(path: &str) -> Result<(Target, Out), String> {
    if path.is_empty() {
        return Err("usage: overlay-save <file.png>".into());
    }
    let frame = overlay::snapshot().ok_or("the overlay has shown nothing yet")?;
    frame.save_png(path).map_err(|e| format!("overlay-save: {e}"))?;
    Ok((Target::AllPaired, Out::event(format!("overlay-saved {}", json(path)))))
}

/// Android's `PresenterPlugin`, driven by commands.
struct PresenterRemote;

fn special_key_packet(n: i32) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_REQUEST);
    np.set_int("specialKey", n);
    np
}

impl Plugin for PresenterRemote {
    fn incoming(&self) -> &'static [&'static str] {
        &[]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MOUSEPAD_REQUEST, PACKET_TYPE_PRESENTER]
    }
    fn packet(&mut self, _: &str, _: &NetworkPacket) -> Out {
        Out::default()
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let (device, args) = word(rest);
        let target = Target::Device(device.to_string());
        let np = match w {
            "present" => {
                let ctrl_key = |k: &str| {
                    let mut np = NetworkPacket::new(PACKET_TYPE_MOUSEPAD_REQUEST);
                    np.set_string("key", k);
                    np.set_boolean("ctrl", true);
                    np
                };
                match args.trim() {
                    "next" => special_key_packet(9),
                    "previous" | "prev" => special_key_packet(8),
                    "start" | "fullscreen" => special_key_packet(25),
                    "stop" | "esc" => special_key_packet(14),
                    "zoom-in" => ctrl_key("+"),
                    "zoom-out" => ctrl_key("-"),
                    _ => {
                        return Some(Err(
                            "usage: present <device> next|previous|start|stop|zoom-in|zoom-out".into(),
                        ));
                    }
                }
            }
            "pointer" => {
                let (dx, dy) = word(args);
                let (Ok(dx), Ok(dy)) = (dx.parse::<f64>(), dy.trim().parse::<f64>()) else {
                    return Some(Err("usage: pointer <device> <dx> <dy>".into()));
                };
                let mut np = NetworkPacket::new(PACKET_TYPE_PRESENTER);
                np.set_double("dx", dx);
                np.set_double("dy", dy);
                np
            }
            "pointer-stop" => {
                let mut np = NetworkPacket::new(PACKET_TYPE_PRESENTER);
                np.set_boolean("stop", true);
                np
            }
            _ => return None,
        };
        if device.is_empty() {
            return Some(Err(format!("usage: {w} <device> ...")));
        }
        Some(Ok((target, Out::send(np))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "present <device> next|previous|start|stop|zoom-in|zoom-out",
            "pointer <device> <dx> <dy>   (fractions of the screen)",
            "pointer-stop <device>",
        ]
    }
}

/// `draw-board <device> ...`'s packet.
fn board_packet(args: &str) -> Result<NetworkPacket, String> {
    let a: Vec<&str> = args.split_whitespace().collect();
    let mut np = NetworkPacket::new(PACKET_TYPE_DIGITIZER_BOARD);
    let num = |i: usize| {
        a.get(i)
            .and_then(|v| v.parse::<f64>().ok())
            .ok_or_else(|| format!("draw-board {}: a number is missing", a[0]))
    };
    np.set_string("action", a.first().copied().unwrap_or(""));
    match a.first().copied().unwrap_or("") {
        "style" => {
            np.set_string("color", a.get(1).copied().unwrap_or("#ffd60a"));
            np.set_double("size", num(2).unwrap_or(1.0));
            np.set_string("shape", a.get(3).copied().unwrap_or("free"));
        }
        "undo" | "redo" | "clear" | "save" | "capture" => {}
        "background" => {
            let name = a.get(1).copied().unwrap_or("none");
            let grid = name == "grid" || a.get(2) == Some(&"grid");
            // Older computers know the grid only as a white board called "grid".
            np.set_string("background", if grid && name == "white" { "grid" } else { name });
            np.set_boolean("grid", grid);
        }
        "page" => np.set_string("page", a.get(1).copied().unwrap_or("next")),
        "pick" => {
            np.set_double("x", num(1)?);
            np.set_double("y", num(2)?);
        }
        "image" => {
            use base64::Engine;
            let path = a.get(4).ok_or("usage: draw-board <device> image <x> <y> <width> <file.png>")?;
            let png = std::fs::read(path).map_err(|e| format!("draw-board image: {e}"))?;
            np.set_double("x", num(1)?);
            np.set_double("y", num(2)?);
            np.set_double("w", num(3)?);
            np.set_string("png", &base64::engine::general_purpose::STANDARD.encode(png));
        }
        other => return Err(format!("draw-board: unknown action {other:?}")),
    }
    Ok(np)
}

/// Android's `DigitizerPlugin`, driven by commands.
struct DigitizerRemote;

impl Plugin for DigitizerRemote {
    fn incoming(&self) -> &'static [&'static str] {
        &[]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_DIGITIZER_SESSION, PACKET_TYPE_DIGITIZER, PACKET_TYPE_DIGITIZER_BOARD]
    }
    fn packet(&mut self, _: &str, _: &NetworkPacket) -> Out {
        Out::default()
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        if !w.starts_with("draw-") || w == "draw-clear" {
            return None;
        }
        let (device, args) = word(rest);
        if device.is_empty() {
            return Some(Err(format!("usage: {w} <device> ...")));
        }
        if w == "draw-board" {
            return Some(board_packet(args).map(|np| (Target::Device(device.to_string()), Out::send(np))));
        }
        let nums: Vec<f64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
        let num = |i: usize| nums.get(i).copied();
        let mut np = NetworkPacket::new(PACKET_TYPE_DIGITIZER);
        match w {
            "draw-start" => {
                let (Some(width), Some(height)) = (num(0), num(1)) else {
                    return Some(Err("usage: draw-start <device> <width> <height> [<dpi x> <dpi y>]".into()));
                };
                np = NetworkPacket::new(PACKET_TYPE_DIGITIZER_SESSION);
                np.set_string("action", "start");
                np.set_int("width", width as i32);
                np.set_int("height", height as i32);
                np.set_int("resolutionX", num(2).unwrap_or(160.0) as i32);
                np.set_int("resolutionY", num(3).unwrap_or(160.0) as i32);
            }
            "draw-end" => {
                np = NetworkPacket::new(PACKET_TYPE_DIGITIZER_SESSION);
                np.set_string("action", "end");
            }
            "draw-pen" | "draw-erase" => {
                let (Some(x), Some(y)) = (num(0), num(1)) else {
                    return Some(Err(format!("usage: {w} <device> <x> <y> [pressure]")));
                };
                np.set_boolean("active", true);
                np.set_boolean("touching", true);
                np.set_string("tool", if w == "draw-pen" { "Pen" } else { "Rubber" });
                np.set_int("x", x.round() as i32);
                np.set_int("y", y.round() as i32);
                np.set_double("pressure", num(2).unwrap_or(1.0));
            }
            "draw-hover" => {
                let (Some(x), Some(y)) = (num(0), num(1)) else {
                    return Some(Err("usage: draw-hover <device> <x> <y>".into()));
                };
                np.set_boolean("active", true);
                np.set_int("x", x.round() as i32);
                np.set_int("y", y.round() as i32);
            }
            "draw-up" => {
                np.set_boolean("active", true);
                np.set_boolean("touching", false);
            }
            _ => return None,
        }
        Some(Ok((Target::Device(device.to_string()), Out::send(np))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "draw-start <device> <width> <height> [<dpi x> <dpi y>]",
            "draw-pen|draw-erase <device> <x> <y> [pressure]",
            "draw-hover <device> <x> <y>",
            "draw-board <device> style <#rrggbb> <size> free|line|rect|circle|arrow | undo | redo | clear | save | capture",
            "draw-board <device> background none|screen|white [grid]|black [grid] | page new|next|previous|delete | pick <x> <y>",
            "draw-board <device> image <x> <y> <width> <file.png>   (all in pad units)",
            "draw-up <device>",
            "draw-end <device>",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_goes_with_white_or_black() {
        let sent = |args: &str| match board_msg(&board_packet(args).unwrap()) {
            Some(Msg::Background(b, grid)) => (b, grid),
            m => panic!("{args}: {m:?}"),
        };
        assert_eq!(sent("background white"), (Background::White, false));
        assert_eq!(sent("background white grid"), (Background::White, true));
        assert_eq!(sent("background black"), (Background::Black, false));
        assert_eq!(sent("background black grid"), (Background::Black, true));
        assert_eq!(sent("background screen"), (Background::Screen, false));
        // An older computer reads only the name, and an older phone sends only "grid".
        assert_eq!(board_packet("background white grid").unwrap().get_string("background", ""), "grid");
        let mut old = NetworkPacket::new(PACKET_TYPE_DIGITIZER_BOARD);
        old.set_string("action", "background");
        old.set_string("background", "grid");
        assert!(matches!(board_msg(&old), Some(Msg::Background(Background::White, true))));
    }
}
