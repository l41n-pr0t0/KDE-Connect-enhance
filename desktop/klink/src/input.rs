//! Remote input on this computer: what KDE Connect desktop's `MousepadPlugin` does with a
//! `kdeconnect.mousepad.request` (and Android's `MouseReceiverPlugin`), on one of two backends:
//!
//! - `uinput`: a virtual keyboard and mouse in the kernel. Works on X11, Wayland and the console;
//!   needs write access to `/dev/uinput` (the `input` group or a udev rule).
//! - `x11`: the XTEST extension, as KDE Connect's X11 backend does. Types any character by
//!   mapping a spare keycode to it, like libfakekey.
//!
//! - `wtype`: Wayland's virtual-keyboard protocol through the `wtype` program, for wlroots
//!   compositors (sway, Hyprland, river...). Keys and text only.
//!
//! `auto` picks uinput when it can open it, then wtype in a Wayland session that supports it,
//! then X11 when `DISPLAY` is set.

use std::sync::Mutex;

use klink_protocol::NetworkPacket;

/// The `specialKey` numbers of `KeyListenerView.SpecialKeysMap`, as (X keysym, Linux key code).
const SPECIAL_KEYS: [(u32, u16); 33] = [
    (0, 0),
    (0xff08, 14),  // 1 BackSpace
    (0xff09, 15),  // 2 Tab
    (0xff0a, 28),  // 3 Linefeed
    (0xff51, 105), // 4 Left
    (0xff52, 103), // 5 Up
    (0xff53, 106), // 6 Right
    (0xff54, 108), // 7 Down
    (0xff55, 104), // 8 Page_Up
    (0xff56, 109), // 9 Page_Down
    (0xff50, 102), // 10 Home
    (0xff57, 107), // 11 End
    (0xff0d, 28),  // 12 Return
    (0xffff, 111), // 13 Delete
    (0xff1b, 1),   // 14 Escape
    (0xff15, 99),  // 15 Sys_Req
    (0xff14, 70),  // 16 Scroll_Lock
    (0xffe3, 29),  // 17 Control_L
    (0xffe9, 56),  // 18 Alt_L
    (0xffe1, 42),  // 19 Shift_L
    (0xffeb, 125), // 20 Super_L
    (0xffbe, 59),  // 21 F1
    (0xffbf, 60),
    (0xffc0, 61),
    (0xffc1, 62),
    (0xffc2, 63), // 25 F5
    (0xffc3, 64),
    (0xffc4, 65),
    (0xffc5, 66),
    (0xffc6, 67),
    (0xffc7, 68),
    (0xffc8, 87),
    (0xffc9, 88), // 32 F12
];

const MOD_CTRL: (u32, u16) = (0xffe3, 29);
const MOD_ALT: (u32, u16) = (0xffe9, 56);
const MOD_SHIFT: (u32, u16) = (0xffe1, 42);
const MOD_SUPER: (u32, u16) = (0xffeb, 125);

/// What one `kdeconnect.mousepad.request` asks for (`X11RemoteInput::handlePacket`'s reading).
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Click(Button),
    DoubleClick,
    Hold,
    Release,
    Scroll(f64),
    Keys { mods: Vec<(u32, u16)>, key: KeyPress },
    MoveBy(f64, f64),
    MoveTo(f64, f64),
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Main,
    Middle,
    Secondary,
}

#[derive(Debug, Clone, PartialEq)]
pub enum KeyPress {
    /// An X keysym and a Linux key code.
    Special(u32, u16),
    Text(String),
}

pub fn action(np: &NetworkPacket) -> Action {
    let flag = |k: &str| np.get_boolean(k, false);
    let dx = np.get_double("dx", 0.0);
    let dy = np.get_double("dy", 0.0);
    let key = np.get_string("key", "");
    let special = np.get_int("specialKey", 0);
    let valid_special = special > 0 && (special as usize) < SPECIAL_KEYS.len();
    if flag("singleclick") {
        Action::Click(Button::Main)
    } else if flag("doubleclick") {
        Action::DoubleClick
    } else if flag("middleclick") {
        Action::Click(Button::Middle)
    } else if flag("rightclick") {
        Action::Click(Button::Secondary)
    } else if flag("singlehold") {
        Action::Hold
    } else if flag("singlerelease") {
        Action::Release
    } else if flag("scroll") {
        Action::Scroll(dy)
    } else if !key.is_empty() || special != 0 {
        if !valid_special && key.is_empty() {
            return Action::Nothing;
        }
        let mods = [("ctrl", MOD_CTRL), ("alt", MOD_ALT), ("shift", MOD_SHIFT), ("super", MOD_SUPER)]
            .into_iter()
            .filter(|(k, _)| flag(k))
            .map(|(_, m)| m)
            .collect();
        let key = if valid_special {
            let (sym, code) = SPECIAL_KEYS[special as usize];
            KeyPress::Special(sym, code)
        } else {
            KeyPress::Text(key)
        };
        Action::Keys { mods, key }
    } else if dx != 0.0 || dy != 0.0 {
        Action::MoveBy(dx, dy)
    } else if np.has("x") || np.has("y") {
        Action::MoveTo(np.get_double("x", 0.0), np.get_double("y", 0.0))
    } else {
        Action::Nothing
    }
}

pub trait Backend: Send {
    fn name(&self) -> &'static str;
    fn perform(&mut self, action: &Action) -> Result<(), String>;
}

/// The backend chosen with `--input`, opened on first use.
pub struct RemoteInput {
    choice: String,
    backend: Option<Box<dyn Backend>>,
    tried: bool,
}

static INPUT: Mutex<Option<RemoteInput>> = Mutex::new(None);

/// Sets the `--input` choice: auto, uinput, x11 or none.
pub fn configure(choice: &str) {
    *INPUT.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(RemoteInput { choice: choice.to_string(), backend: None, tried: false });
}

/// Performs [action]; returns the backend's name, or why nothing happened.
pub fn perform(action: &Action) -> Result<&'static str, String> {
    let mut guard = INPUT.lock().unwrap_or_else(|e| e.into_inner());
    let input =
        guard.get_or_insert_with(|| RemoteInput { choice: "auto".into(), backend: None, tried: false });
    if !input.tried {
        input.tried = true;
        input.backend = open(&input.choice);
    }
    match input.backend.as_mut() {
        Some(b) => b.perform(action).map(|()| b.name()),
        None => Err(format!("no input backend ({})", input.choice)),
    }
}

/// `hasKeyboardSupport` for `kdeconnect.mousepad.keyboardstate`.
pub fn has_keyboard() -> bool {
    let guard = INPUT.lock().unwrap_or_else(|e| e.into_inner());
    let choice = guard.as_ref().map_or("auto", |i| i.choice.as_str());
    choice != "none"
}

fn open(choice: &str) -> Option<Box<dyn Backend>> {
    #[cfg(unix)]
    let uinput = || uinput::Uinput::open().map(|b| Box::new(b) as Box<dyn Backend>);
    // Windows has one backend, SendInput; "auto" and "uinput" both open it.
    #[cfg(windows)]
    let uinput = || win::SendInput::open().map(|b| Box::new(b) as Box<dyn Backend>);
    let x11 = || x11::X11Input::open().map(|b| Box::new(b) as Box<dyn Backend>);
    let wtype = || wtype::Wtype::open().map(|b| Box::new(b) as Box<dyn Backend>);
    let result = match choice {
        "none" => return None,
        "uinput" => uinput(),
        "x11" => x11(),
        "wtype" => wtype(),
        _ => uinput()
            .or_else(|e| {
                if std::env::var_os("WAYLAND_DISPLAY").is_some() { wtype().map_err(|_| e) } else { Err(e) }
            })
            .or_else(|e| if std::env::var_os("DISPLAY").is_some() { x11() } else { Err(e) }),
    };
    match result {
        Ok(b) => Some(b),
        Err(e) => {
            eprintln!("remote input unavailable: {e}");
            None
        }
    }
}

/// US-layout Linux key codes for ASCII, with whether Shift is needed.
#[cfg(unix)]
fn ascii_key(c: char) -> Option<(u16, bool)> {
    const ROW: &[(char, char, u16)] = &[
        ('1', '!', 2),
        ('2', '@', 3),
        ('3', '#', 4),
        ('4', '$', 5),
        ('5', '%', 6),
        ('6', '^', 7),
        ('7', '&', 8),
        ('8', '*', 9),
        ('9', '(', 10),
        ('0', ')', 11),
        ('-', '_', 12),
        ('=', '+', 13),
        ('[', '{', 26),
        (']', '}', 27),
        (';', ':', 39),
        ('\'', '"', 40),
        ('`', '~', 41),
        ('\\', '|', 43),
        (',', '<', 51),
        ('.', '>', 52),
        ('/', '?', 53),
        (' ', ' ', 57),
        ('\t', '\t', 15),
        ('\n', '\n', 28),
    ];
    const LETTERS: &str = "qwertyuiopasdfghjklzxcvbnm";
    const CODES: [u16; 26] = [
        16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 30, 31, 32, 33, 34, 35, 36, 37, 38, 44, 45, 46, 47, 48, 49,
        50,
    ];
    if c.is_ascii_alphabetic() {
        let i = LETTERS.find(c.to_ascii_lowercase())?;
        return Some((CODES[i], c.is_ascii_uppercase()));
    }
    ROW.iter().find_map(|&(plain, shifted, code)| {
        if c == plain {
            Some((code, false))
        } else if c == shifted {
            Some((code, true))
        } else {
            None
        }
    })
}

/// Windows: SendInput through enigo.
#[cfg(windows)]
mod win {
    use super::*;
    use enigo::{Axis, Button as B, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};

    pub struct SendInput {
        enigo: Enigo,
        rest: (f64, f64),
    }

    /// An X keysym from [SPECIAL_KEYS] or the modifiers as a Windows key.
    pub(super) fn key(sym: u32) -> Option<Key> {
        Some(match sym {
            0xff08 => Key::Backspace,
            0xff09 => Key::Tab,
            0xff0a | 0xff0d => Key::Return,
            0xff51 => Key::LeftArrow,
            0xff52 => Key::UpArrow,
            0xff53 => Key::RightArrow,
            0xff54 => Key::DownArrow,
            0xff55 => Key::PageUp,
            0xff56 => Key::PageDown,
            0xff50 => Key::Home,
            0xff57 => Key::End,
            0xffff => Key::Delete,
            0xff1b => Key::Escape,
            0xff15 => Key::PrintScr,
            0xff14 => Key::Other(0x91), // VK_SCROLL
            0xffe3 => Key::Control,
            0xffe9 => Key::Alt,
            0xffe1 => Key::Shift,
            0xffeb => Key::Meta,
            // F1..F12: VK_F1 is 0x70.
            0xffbe..=0xffc9 => Key::Other(0x70 + (sym - 0xffbe)),
            _ => return None,
        })
    }

    impl SendInput {
        pub fn open() -> Result<Self, String> {
            let enigo = Enigo::new(&Settings::default()).map_err(|e| format!("SendInput: {e}"))?;
            Ok(SendInput { enigo, rest: (0.0, 0.0) })
        }
    }

    impl Backend for SendInput {
        fn name(&self) -> &'static str {
            "sendinput"
        }

        fn perform(&mut self, action: &Action) -> Result<(), String> {
            let e = &mut self.enigo;
            let r = match action {
                Action::Click(b) => {
                    let b = match b {
                        Button::Main => B::Left,
                        Button::Middle => B::Middle,
                        Button::Secondary => B::Right,
                    };
                    e.button(b, Direction::Click)
                }
                Action::DoubleClick => e.button(B::Left, Direction::Click).and_then(|()| {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    e.button(B::Left, Direction::Click)
                }),
                Action::Hold => e.button(B::Left, Direction::Press),
                Action::Release => e.button(B::Left, Direction::Release),
                // enigo: positive scrolls down; the phone's negative dy is down too (as uinput).
                Action::Scroll(dy) if *dy < 0.0 => e.scroll(1, Axis::Vertical),
                Action::Scroll(dy) if *dy > 0.0 => e.scroll(-1, Axis::Vertical),
                Action::Scroll(_) | Action::Nothing => Ok(()),
                Action::MoveBy(dx, dy) => {
                    let (x, y) = (dx + self.rest.0, dy + self.rest.1);
                    let (ix, iy) = (x.trunc(), y.trunc());
                    self.rest = (x - ix, y - iy);
                    e.move_mouse(ix as i32, iy as i32, Coordinate::Rel)
                }
                Action::MoveTo(x, y) => e.move_mouse(*x as i32, *y as i32, Coordinate::Abs),
                Action::Keys { mods, key: k } => {
                    let mods: Vec<Key> = mods.iter().filter_map(|(sym, _)| key(*sym)).collect();
                    let mut r = mods.iter().try_for_each(|m| e.key(*m, Direction::Press));
                    if r.is_ok() {
                        r = match k {
                            KeyPress::Special(sym, _) => match key(*sym) {
                                Some(k) => e.key(k, Direction::Click),
                                None => Ok(()),
                            },
                            KeyPress::Text(t) => e.text(t),
                        };
                    }
                    // Release the modifiers even when the key failed.
                    for m in mods.iter().rev() {
                        let _ = e.key(*m, Direction::Release);
                    }
                    r
                }
            };
            r.map_err(|e| e.to_string())
        }
    }
}

#[cfg(unix)]
mod uinput {
    use super::*;
    use evdev::uinput::VirtualDevice;
    use evdev::{AttributeSet, InputEvent, KeyCode, RelativeAxisCode};

    const EV_SYN: u16 = 0;
    const EV_KEY: u16 = 1;
    const EV_REL: u16 = 2;
    const BTN_LEFT: u16 = 0x110;
    const BTN_RIGHT: u16 = 0x111;
    const BTN_MIDDLE: u16 = 0x112;

    pub struct Uinput {
        dev: VirtualDevice,
        /// Fractions of a pixel carried to the next move.
        rest: (f64, f64),
    }

    impl Uinput {
        pub fn open() -> Result<Uinput, String> {
            let mut keys = AttributeSet::<KeyCode>::new();
            for code in 1..=248u16 {
                keys.insert(KeyCode::new(code));
            }
            for code in [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE] {
                keys.insert(KeyCode::new(code));
            }
            let mut rel = AttributeSet::<RelativeAxisCode>::new();
            for axis in [RelativeAxisCode::REL_X, RelativeAxisCode::REL_Y, RelativeAxisCode::REL_WHEEL] {
                rel.insert(axis);
            }
            let dev = VirtualDevice::builder()
                .and_then(|b| b.name("Knit remote input").with_keys(&keys))
                .and_then(|b| b.with_relative_axes(&rel))
                .and_then(|b| b.build())
                .map_err(|e| format!("/dev/uinput: {e}"))?;
            // Give the compositor a moment to pick the new device up.
            std::thread::sleep(std::time::Duration::from_millis(200));
            Ok(Uinput { dev, rest: (0.0, 0.0) })
        }

        fn emit(&mut self, events: &[(u16, u16, i32)]) -> Result<(), String> {
            let mut list: Vec<InputEvent> =
                events.iter().map(|&(t, c, v)| InputEvent::new(t, c, v)).collect();
            list.push(InputEvent::new(EV_SYN, 0, 0));
            self.dev.emit(&list).map_err(|e| e.to_string())
        }

        fn tap(&mut self, code: u16) -> Result<(), String> {
            self.emit(&[(EV_KEY, code, 1)])?;
            self.emit(&[(EV_KEY, code, 0)])
        }
    }

    impl Backend for Uinput {
        fn name(&self) -> &'static str {
            "uinput"
        }
        fn perform(&mut self, action: &Action) -> Result<(), String> {
            match action {
                Action::Click(b) => self.tap(match b {
                    Button::Main => BTN_LEFT,
                    Button::Middle => BTN_MIDDLE,
                    Button::Secondary => BTN_RIGHT,
                }),
                Action::DoubleClick => {
                    self.tap(BTN_LEFT)?;
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    self.tap(BTN_LEFT)
                }
                Action::Hold => self.emit(&[(EV_KEY, BTN_LEFT, 1)]),
                Action::Release => self.emit(&[(EV_KEY, BTN_LEFT, 0)]),
                Action::Scroll(dy) if *dy < 0.0 => self.emit(&[(EV_REL, 8, -1)]),
                Action::Scroll(dy) if *dy > 0.0 => self.emit(&[(EV_REL, 8, 1)]),
                Action::Scroll(_) | Action::Nothing => Ok(()),
                Action::MoveBy(dx, dy) => {
                    let (x, y) = (dx + self.rest.0, dy + self.rest.1);
                    let (ix, iy) = (x.trunc(), y.trunc());
                    self.rest = (x - ix, y - iy);
                    self.emit(&[(EV_REL, 0, ix as i32), (EV_REL, 1, iy as i32)])
                }
                // A relative device cannot jump to a point.
                Action::MoveTo(..) => Err("absolute moves need the x11 backend".into()),
                Action::Keys { mods, key } => {
                    for (_, code) in mods {
                        self.emit(&[(EV_KEY, *code, 1)])?;
                    }
                    let result = match key {
                        KeyPress::Special(_, code) => self.tap(*code),
                        KeyPress::Text(text) => {
                            let mut r = Ok(());
                            for c in text.chars() {
                                match ascii_key(c) {
                                    Some((code, shift)) => {
                                        if shift {
                                            self.emit(&[(EV_KEY, 42, 1)])?;
                                        }
                                        self.tap(code)?;
                                        if shift {
                                            self.emit(&[(EV_KEY, 42, 0)])?;
                                        }
                                    }
                                    None => r = Err(format!("uinput cannot type {c:?}")),
                                }
                            }
                            r
                        }
                    };
                    for (_, code) in mods.iter().rev() {
                        self.emit(&[(EV_KEY, *code, 0)])?;
                    }
                    result
                }
            }
        }
    }
}

mod wtype {
    use super::*;
    use std::process::Command;

    pub struct Wtype;

    fn run(args: &[String]) -> Result<(), String> {
        let out = Command::new("wtype").args(args).output().map_err(|e| format!("wtype: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!("wtype: {}", String::from_utf8_lossy(&out.stderr).trim()))
        }
    }

    impl Wtype {
        pub fn open() -> Result<Wtype, String> {
            run(&["-s".into(), "1".into()])?;
            Ok(Wtype)
        }
    }

    /// The X keysym names `wtype -k` takes, for the special keys.
    fn name(sym: u32) -> Option<&'static str> {
        Some(match sym {
            0xff08 => "BackSpace",
            0xff09 => "Tab",
            0xff0a => "Linefeed",
            0xff51 => "Left",
            0xff52 => "Up",
            0xff53 => "Right",
            0xff54 => "Down",
            0xff55 => "Prior",
            0xff56 => "Next",
            0xff50 => "Home",
            0xff57 => "End",
            0xff0d => "Return",
            0xffff => "Delete",
            0xff1b => "Escape",
            0xff15 => "Sys_Req",
            0xff14 => "Scroll_Lock",
            0xffe3 => "Control_L",
            0xffe9 => "Alt_L",
            0xffe1 => "Shift_L",
            0xffeb => "Super_L",
            0xffbe..=0xffc9 => ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"]
                [(sym - 0xffbe) as usize],
            _ => return None,
        })
    }

    impl Backend for Wtype {
        fn name(&self) -> &'static str {
            "wtype"
        }
        fn perform(&mut self, action: &Action) -> Result<(), String> {
            let Action::Keys { mods, key } = action else {
                return match action {
                    Action::Nothing => Ok(()),
                    _ => Err("wtype has no mouse: use uinput for the pointer".into()),
                };
            };
            let mods: Vec<&str> = mods
                .iter()
                .map(|(sym, _)| match sym {
                    0xffe3 => "ctrl",
                    0xffe9 => "alt",
                    0xffe1 => "shift",
                    _ => "logo",
                })
                .collect();
            // A new virtual keyboard per run: let the client take its keymap before the key comes.
            let mut args: Vec<String> = vec!["-s".into(), "60".into()];
            for m in &mods {
                args.extend(["-M".into(), m.to_string()]);
            }
            match key {
                KeyPress::Special(sym, _) => {
                    args.extend(["-k".into(), name(*sym).ok_or("unknown key")?.into()])
                }
                KeyPress::Text(t) => args.extend(["--".into(), t.clone()]),
            }
            for m in mods.iter().rev() {
                if matches!(key, KeyPress::Text(_)) {
                    // Options after `--` would be typed: release with a second call.
                    break;
                }
                args.extend(["-m".into(), m.to_string()]);
            }
            run(&args)
        }
    }
}

mod x11 {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{self, ConnectionExt as _};
    use x11rb::protocol::xtest::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    const KEY_PRESS: u8 = 2;
    const KEY_RELEASE: u8 = 3;
    const BUTTON_PRESS: u8 = 4;
    const BUTTON_RELEASE: u8 = 5;
    const MOTION: u8 = 6;

    pub struct X11Input {
        conn: RustConnection,
        root: u32,
        rest: (f64, f64),
        /// A keycode with no keysyms, borrowed to type characters the keymap lacks.
        spare: Option<u8>,
    }

    impl X11Input {
        pub fn open() -> Result<X11Input, String> {
            let (conn, screen) = x11rb::connect(None).map_err(|e| format!("X11: {e}"))?;
            conn.xtest_get_version(2, 2)
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| format!("XTEST: {e}"))?;
            let root = conn.setup().roots[screen].root;
            Ok(X11Input { conn, root, rest: (0.0, 0.0), spare: None })
        }

        fn fake(&self, kind: u8, detail: u8, x: i16, y: i16, root: u32) -> Result<(), String> {
            self.conn.xtest_fake_input(kind, detail, 0, root, x, y, 0).map_err(|e| e.to_string())?;
            Ok(())
        }

        fn flush(&self) -> Result<(), String> {
            self.conn.flush().map_err(|e| e.to_string())?;
            self.conn.sync().map_err(|e| e.to_string())
        }

        fn mapping(&self) -> Result<(u8, u8, Vec<u32>), String> {
            let setup = self.conn.setup();
            let (min, max) = (setup.min_keycode, setup.max_keycode);
            let reply = self
                .conn
                .get_keyboard_mapping(min, max - min + 1)
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| e.to_string())?;
            Ok((min, reply.keysyms_per_keycode, reply.keysyms))
        }

        /// `XKeysymToKeycode`, and whether the keysym is on the shifted level.
        fn keycode_of(&mut self, keysym: u32) -> Result<Option<(u8, bool)>, String> {
            let (min, per, syms) = self.mapping()?;
            let per = usize::from(per.max(1));
            for (i, chunk) in syms.chunks(per).enumerate() {
                if let Some(level) = chunk.iter().take(2).position(|&s| s == keysym) {
                    return Ok(Some((min + i as u8, level == 1)));
                }
            }
            Ok(None)
        }

        fn borrow_keycode(&mut self, keysym: u32) -> Result<u8, String> {
            let (min, per, syms) = self.mapping()?;
            let per_n = usize::from(per.max(1));
            let spare = match self.spare {
                Some(s) => s,
                None => {
                    let free = syms
                        .chunks(per_n)
                        .enumerate()
                        .rev()
                        .find(|(_, c)| c.iter().all(|&s| s == 0))
                        .map(|(i, _)| min + i as u8)
                        .ok_or("no spare keycode")?;
                    self.spare = Some(free);
                    free
                }
            };
            let row = vec![keysym; per_n];
            self.conn.change_keyboard_mapping(1, spare, per, &row).map_err(|e| e.to_string())?;
            self.flush()?;
            // Clients need the MappingNotify before the key arrives.
            std::thread::sleep(std::time::Duration::from_millis(30));
            Ok(spare)
        }

        fn tap_keysym(&mut self, keysym: u32) -> Result<(), String> {
            let (code, shift) = match self.keycode_of(keysym)? {
                Some(found) => found,
                None => (self.borrow_keycode(keysym)?, false),
            };
            let shift_code = if shift { self.keycode_of(0xffe1)?.map(|(c, _)| c) } else { None };
            if let Some(s) = shift_code {
                self.fake(KEY_PRESS, s, 0, 0, 0)?;
            }
            self.fake(KEY_PRESS, code, 0, 0, 0)?;
            self.fake(KEY_RELEASE, code, 0, 0, 0)?;
            if let Some(s) = shift_code {
                self.fake(KEY_RELEASE, s, 0, 0, 0)?;
            }
            self.flush()
        }

        fn left_handed(&self) -> bool {
            let Ok(Ok(map)) = self.conn.get_pointer_mapping().map(|c| c.reply()) else { return false };
            match map.map.len() {
                1 => false,
                2 => map.map[0] == 2 && map.map[1] == 1,
                _ => map.map[0] == 3 && map.map[2] == 1,
            }
        }

        fn click(&self, button: u8) -> Result<(), String> {
            self.fake(BUTTON_PRESS, button, 0, 0, 0)?;
            self.fake(BUTTON_RELEASE, button, 0, 0, 0)?;
            self.flush()
        }
    }

    /// The keysym for a character: Latin-1 directly, the rest in the Unicode keysym range.
    fn keysym_of(c: char) -> u32 {
        match c {
            '\n' => 0xff0d,
            '\t' => 0xff09,
            c if (c as u32) < 0x100 => c as u32,
            c => 0x0100_0000 | c as u32,
        }
    }

    impl Backend for X11Input {
        fn name(&self) -> &'static str {
            "x11"
        }
        fn perform(&mut self, action: &Action) -> Result<(), String> {
            let (main, secondary) = if self.left_handed() { (3, 1) } else { (1, 3) };
            match action {
                Action::Click(Button::Main) => self.click(main),
                Action::Click(Button::Middle) => self.click(2),
                Action::Click(Button::Secondary) => self.click(secondary),
                Action::DoubleClick => {
                    self.click(main)?;
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    self.click(main)
                }
                Action::Hold => {
                    self.fake(BUTTON_PRESS, main, 0, 0, 0)?;
                    self.flush()
                }
                Action::Release => {
                    self.fake(BUTTON_RELEASE, main, 0, 0, 0)?;
                    self.flush()
                }
                Action::Scroll(dy) if *dy < 0.0 => self.click(5),
                Action::Scroll(dy) if *dy > 0.0 => self.click(4),
                Action::Scroll(_) | Action::Nothing => Ok(()),
                Action::MoveBy(dx, dy) => {
                    // `XWarpPointer` by (int)dx, (int)dy, keeping the fractions for the next move.
                    let (x, y) = (dx + self.rest.0, dy + self.rest.1);
                    let (ix, iy) = (x.trunc(), y.trunc());
                    self.rest = (x - ix, y - iy);
                    self.conn
                        .warp_pointer(x11rb::NONE, x11rb::NONE, 0, 0, 0, 0, ix as i16, iy as i16)
                        .map_err(|e| e.to_string())?;
                    self.flush()
                }
                Action::MoveTo(x, y) => {
                    self.fake(MOTION, 0, *x as i16, *y as i16, self.root)?;
                    self.flush()
                }
                Action::Keys { mods, key } => {
                    let mut mod_codes = Vec::new();
                    for (sym, _) in mods {
                        if let Some((code, _)) = self.keycode_of(*sym)? {
                            self.fake(KEY_PRESS, code, 0, 0, 0)?;
                            mod_codes.push(code);
                        }
                    }
                    let result = match key {
                        KeyPress::Special(sym, _) => self.tap_keysym(*sym),
                        KeyPress::Text(text) => text.chars().try_for_each(|c| self.tap_keysym(keysym_of(c))),
                    };
                    for code in mod_codes.iter().rev() {
                        self.fake(KEY_RELEASE, *code, 0, 0, 0)?;
                    }
                    self.flush()?;
                    result
                }
            }
        }
    }

    #[allow(dead_code)]
    fn _unused(_: xproto::Window) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(body: &str) -> NetworkPacket {
        NetworkPacket::unserialize(&format!(
            "{{\"id\":1,\"type\":\"kdeconnect.mousepad.request\",\"body\":{body}}}"
        ))
        .unwrap()
    }

    #[test]
    fn reads_requests_like_the_desktop() {
        assert_eq!(
            action(&packet(r#"{"specialKey":9}"#)),
            Action::Keys { mods: vec![], key: KeyPress::Special(0xff56, 109) }
        );
        assert_eq!(
            action(&packet(r#"{"key":"+","ctrl":true}"#)),
            Action::Keys { mods: vec![MOD_CTRL], key: KeyPress::Text("+".into()) }
        );
        assert_eq!(action(&packet(r#"{"specialKey":40}"#)), Action::Nothing);
        assert_eq!(action(&packet(r#"{"dx":3.5,"dy":-1}"#)), Action::MoveBy(3.5, -1.0));
        assert_eq!(action(&packet(r#"{"scroll":true,"dy":-2}"#)), Action::Scroll(-2.0));
        assert_eq!(action(&packet(r#"{"singleclick":true,"dx":4}"#)), Action::Click(Button::Main));
        #[cfg(unix)]
        {
            assert_eq!(ascii_key('A'), Some((30, true)));
            assert_eq!(ascii_key('?'), Some((53, true)));
        }
    }

    #[cfg(windows)]
    #[test]
    fn every_special_key_has_a_windows_key() {
        for (sym, _) in &SPECIAL_KEYS[1..] {
            assert!(win::key(*sym).is_some(), "{sym:#x}");
        }
        assert_eq!(win::key(0xffc9), Some(enigo::Key::Other(0x7b))); // F12 is VK_F12
    }
}
