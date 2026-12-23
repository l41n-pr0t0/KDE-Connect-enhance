//! Android phone as a standard Linux virtual gamepad over `/dev/uinput` (ADR-041).
//!
//! Each connected phone gets its own independent virtual evdev gamepad device
//! (`Knit Gamepad (<name>)`), so multiple phones can act as Player 1, 2, 3, ...
//! simultaneously in Steam, SDL2, RetroArch, browsers, `evtest`, and any Linux game.
//!
//! On Windows each phone is a virtual Xbox 360 controller, through the ViGEmBus driver; without the
//! driver the gamepad is not offered ([available]).

use std::collections::{BTreeMap, HashMap};

#[cfg(unix)]
use evdev::uinput::VirtualDevice;
#[cfg(unix)]
use evdev::{AbsInfo, AbsoluteAxisCode, AttributeSet, BusType, InputEvent, InputId, KeyCode, UinputAbsSetup};
use klink_protocol::NetworkPacket;
use serde::Serialize;

use crate::more::{Out, PairedDevice, Plugin, Target, word};

pub const PACKET_TYPE_GAMEPAD: &str = "kdeconnect.klink.gamepad";

#[cfg(unix)]
const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
// The axes, by their evdev codes: ABS_X, _Y, _Z, _RX, _RY, _RZ, _HAT0X, _HAT0Y.
const LX: u16 = 0;
const LY: u16 = 1;
const LT: u16 = 2;
const RX: u16 = 3;
const RY: u16 = 4;
const RT: u16 = 5;
const DX: u16 = 16;
const DY: u16 = 17;

const STICK_MAX: i32 = 32_767;
const TRIGGER_MAX: i32 = 255;
const TRIGGER_PRESS: i32 = 30;

/// Standard Linux evdev gamepad button codes (Xbox physical positions:
/// south=bottom(A), east=right(B), west=left(X), north=top(Y)).
const BUTTON_MAP: &[(&str, u16)] = &[
    ("a", 0x130),      // BTN_SOUTH
    ("b", 0x131),      // BTN_EAST
    ("x", 0x134),      // BTN_WEST
    ("y", 0x133),      // BTN_NORTH
    ("lb", 0x136),     // BTN_TL
    ("rb", 0x137),     // BTN_TR
    ("lt_btn", 0x138), // BTN_TL2
    ("rt_btn", 0x139), // BTN_TR2
    ("select", 0x13a), // BTN_SELECT
    ("start", 0x13b),  // BTN_START
    ("guide", 0x13c),  // BTN_MODE
    ("ls", 0x13d),     // BTN_THUMBL
    ("rs", 0x13e),     // BTN_THUMBR
];

fn button_code(name: &str) -> Option<u16> {
    BUTTON_MAP.iter().find(|(k, _)| *k == name).map(|(_, c)| *c)
}

pub fn clamp_stick(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    (v.clamp(-1.0, 1.0) * f64::from(STICK_MAX)).round() as i32
}

pub fn clamp_trigger(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    (v.clamp(0.0, 1.0) * f64::from(TRIGGER_MAX)).round() as i32
}

pub fn clamp_hat(v: i64) -> i32 {
    v.clamp(-1, 1) as i32
}

#[derive(Debug, Clone, Serialize)]
pub struct GamepadState {
    pub device: String,
    pub name: String,
    pub slot: u32,
    pub node: String,
    pub lx: f64,
    pub ly: f64,
    pub rx: f64,
    pub ry: f64,
    pub lt: f64,
    pub rt: f64,
    pub dx: i32,
    pub dy: i32,
    pub buttons: BTreeMap<String, bool>,
}

impl GamepadState {
    fn new(device: String, name: String, slot: u32, node: String) -> Self {
        Self {
            device,
            name,
            slot,
            node,
            lx: 0.0,
            ly: 0.0,
            rx: 0.0,
            ry: 0.0,
            lt: 0.0,
            rt: 0.0,
            dx: 0,
            dy: 0,
            buttons: BTreeMap::new(),
        }
    }

    /// Takes in what the phone changed and returns it as evdev events (type, code, value).
    fn events(&mut self, np: &NetworkPacket) -> Vec<(u16, u16, i32)> {
        let mut events: Vec<(u16, u16, i32)> = Vec::new();

        for (field, axis, is_x) in [
            ("lx", LX, true),
            ("ly", LY, false),
            ("rx", RX, true),
            ("ry", RY, false),
        ] {
            if np.has(field) {
                let v = np.get_double(field, 0.0).clamp(-1.0, 1.0);
                let val = clamp_stick(v);
                match (field, is_x) {
                    ("lx", _) => self.lx = v,
                    ("ly", _) => self.ly = v,
                    ("rx", _) => self.rx = v,
                    _ => self.ry = v,
                }
                events.push((EV_ABS, axis, val));
            }
        }

        for (field, axis, btn_name) in
            [("lt", LT, "lt_btn"), ("rt", RT, "rt_btn")]
        {
            if np.has(field) {
                let v = np.get_double(field, 0.0).clamp(0.0, 1.0);
                let val = clamp_trigger(v);
                if field == "lt" {
                    self.lt = v;
                } else {
                    self.rt = v;
                }
                events.push((EV_ABS, axis, val));
                // XInput counts a trigger as pressed past 30/255; a phone tap lands at 0.35..0.5.
                let pressed = clamp_trigger(v) > TRIGGER_PRESS;
                if self.buttons.get(btn_name).copied() != Some(pressed)
                    && let Some(code) = button_code(btn_name)
                {
                    self.buttons.insert(btn_name.to_string(), pressed);
                    events.push((EV_KEY, code, i32::from(pressed)));
                }
            }
        }

        for (field, axis) in [("dx", DX), ("dy", DY)] {
            if np.has(field) {
                let v = clamp_hat(np.get_long(field, 0));
                if field == "dx" {
                    self.dx = v;
                } else {
                    self.dy = v;
                }
                events.push((EV_ABS, axis, v));
            }
        }

        if np.has("buttons")
            && let Ok(map) = serde_json::from_str::<BTreeMap<String, bool>>(&np.get_string("buttons", ""))
        {
            for (name, pressed) in map {
                let key = name.to_ascii_lowercase();
                if let Some(code) = button_code(&key) {
                    self.buttons.insert(key, pressed);
                    events.push((EV_KEY, code, i32::from(pressed)));
                }
            }
        }

        for &(name, code) in BUTTON_MAP {
            if np.has(name) {
                let pressed = np.get_boolean(name, false);
                self.buttons.insert(name.to_string(), pressed);
                events.push((EV_KEY, code, i32::from(pressed)));
            }
        }
        events
    }
}

#[cfg(unix)]
struct Controller {
    dev: VirtualDevice,
    state: GamepadState,
}

#[cfg(unix)]
impl Controller {
    fn open(device_id: &str, name: &str, slot: u32) -> Result<Self, String> {
        let mut keys = AttributeSet::<KeyCode>::new();
        for &(_, code) in BUTTON_MAP {
            keys.insert(KeyCode::new(code));
        }

        let stick_info = AbsInfo::new(0, -STICK_MAX, STICK_MAX, 16, 128, 0);
        let trigger_info = AbsInfo::new(0, 0, TRIGGER_MAX, 0, 0, 0);
        let hat_info = AbsInfo::new(0, -1, 1, 0, 0, 0);

        let dev_name = format!("Knit Gamepad ({name})");
        let id = InputId::new(BusType::BUS_USB, 0x1209, 0x0001, 0x0100);

        let mut dev = VirtualDevice::builder()
            .map(|b| b.name(&dev_name).input_id(id))
            .and_then(|b| b.with_keys(&keys))
            .and_then(|b| b.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_X, stick_info)))
            .and_then(|b| b.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_Y, stick_info)))
            .and_then(|b| b.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_RX, stick_info)))
            .and_then(|b| b.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_RY, stick_info)))
            .and_then(|b| b.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_Z, trigger_info)))
            .and_then(|b| b.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_RZ, trigger_info)))
            .and_then(|b| b.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_HAT0X, hat_info)))
            .and_then(|b| b.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_HAT0Y, hat_info)))
            .and_then(|b| b.build())
            .map_err(|e| format!("/dev/uinput gamepad: {e}"))?;

        let node = dev
            .enumerate_dev_nodes_blocking()
            .ok()
            .and_then(|mut it| it.next())
            .and_then(Result::ok)
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        Ok(Self { dev, state: GamepadState::new(device_id.to_string(), name.to_string(), slot, node) })
    }

    fn apply_packet(&mut self, np: &NetworkPacket) -> Result<(), String> {
        let mut events: Vec<InputEvent> =
            self.state.events(np).into_iter().map(|(kind, code, value)| InputEvent::new(kind, code, value)).collect();
        if events.is_empty() {
            return Ok(());
        }
        events.push(InputEvent::new(EV_SYN, 0, 0));
        self.dev.emit(&events).map_err(|e| format!("gamepad emit: {e}"))
    }
}

/// Whether this computer can be given a gamepad: always on Linux, on Windows with ViGEmBus.
pub fn available() -> bool {
    #[cfg(windows)]
    {
        static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *FOUND.get_or_init(|| vigem_client::Client::connect().is_ok())
    }
    #[cfg(not(windows))]
    true
}

#[cfg(windows)]
struct Controller {
    pad: vigem_client::Xbox360Wired<vigem_client::Client>,
    state: GamepadState,
}

#[cfg(windows)]
impl Controller {
    fn open(device_id: &str, name: &str, slot: u32) -> Result<Self, String> {
        let failed = |e: vigem_client::Error| format!("ViGEmBus: {e}");
        let client = vigem_client::Client::connect().map_err(failed)?;
        let mut pad = vigem_client::Xbox360Wired::new(client, vigem_client::TargetId::XBOX360_WIRED);
        pad.plugin().map_err(failed)?;
        pad.wait_ready().map_err(failed)?;
        let state = GamepadState::new(device_id.to_string(), name.to_string(), slot, "Xbox 360".into());
        Ok(Self { pad, state })
    }

    fn apply_packet(&mut self, np: &NetworkPacket) -> Result<(), String> {
        if self.state.events(np).is_empty() {
            return Ok(());
        }
        self.pad.update(&xbox(&self.state)).map_err(|e| format!("gamepad: {e}"))
    }
}

/// The whole state as an Xbox 360 report, whose sticks count up as positive (evdev's: down).
#[cfg(windows)]
fn xbox(s: &GamepadState) -> vigem_client::XGamepad {
    use vigem_client::{XButtons, XGamepad};
    let buttons = [
        ("a", XButtons::A),
        ("b", XButtons::B),
        ("x", XButtons::X),
        ("y", XButtons::Y),
        ("lb", XButtons::LB),
        ("rb", XButtons::RB),
        ("select", XButtons::BACK),
        ("start", XButtons::START),
        ("guide", XButtons::GUIDE),
        ("ls", XButtons::LTHUMB),
        ("rs", XButtons::RTHUMB),
    ];
    let pressed = |name: &str| s.buttons.get(name) == Some(&true);
    let mut raw = buttons.iter().filter(|(n, _)| pressed(n)).fold(0, |raw, (_, bit)| raw | bit);
    for (on, bit) in [
        (s.dx < 0, XButtons::LEFT),
        (s.dx > 0, XButtons::RIGHT),
        (s.dy < 0, XButtons::UP),
        (s.dy > 0, XButtons::DOWN),
    ] {
        if on {
            raw |= bit;
        }
    }
    // clamp_stick stays within ±32767, so neither the cast nor the minus can overflow.
    let stick = |v: f64| clamp_stick(v) as i16;
    // A trigger pressed as a plain button is pressed all the way.
    let trigger = |v: f64, button: &str| if v == 0.0 && pressed(button) { u8::MAX } else { clamp_trigger(v) as u8 };
    XGamepad {
        buttons: XButtons { raw },
        left_trigger: trigger(s.lt, "lt_btn"),
        right_trigger: trigger(s.rt, "rt_btn"),
        thumb_lx: stick(s.lx),
        thumb_ly: -stick(s.ly),
        thumb_rx: stick(s.rx),
        thumb_ry: -stick(s.ry),
    }
}

const GAMEPAD_USAGE: &str = "gamepad <device> close|<field>=<value>...   (lx ly rx ry -1..1, lt rt 0..1, dx dy -1|0|1, a b x y lb rb select start guide ls rs 0|1)";

/// The phone's side: one `gamepad` packet with only the fields that changed.
fn gamepad_packet(args: &str) -> Result<NetworkPacket, String> {
    let mut np = NetworkPacket::new(PACKET_TYPE_GAMEPAD);
    match args.trim() {
        "" => return Err(GAMEPAD_USAGE.into()),
        "close" => {
            np.set_boolean("close", true);
            return Ok(np);
        }
        _ => {}
    }
    for pair in args.split_whitespace() {
        let (k, v) = pair.split_once('=').ok_or(GAMEPAD_USAGE)?;
        match k {
            "lx" | "ly" | "rx" | "ry" | "lt" | "rt" => {
                np.set_double(k, v.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(GAMEPAD_USAGE)?)
            }
            "dx" | "dy" => np.set_long(k, i64::from(clamp_hat(v.parse().map_err(|_| GAMEPAD_USAGE)?))),
            _ if button_code(k).is_some() => np.set_boolean(k, v == "1" || v == "true"),
            _ => return Err(GAMEPAD_USAGE.into()),
        }
    }
    Ok(np)
}

#[derive(Default)]
pub struct GamepadPlugin {
    paired: Vec<PairedDevice>,
    controllers: HashMap<String, Controller>,
}

impl GamepadPlugin {
    fn next_slot(&self) -> u32 {
        let used: std::collections::HashSet<u32> = self.controllers.values().map(|c| c.state.slot).collect();
        (1..).find(|s| !used.contains(s)).unwrap_or(1)
    }

    fn device_name(&self, device_id: &str) -> String {
        self.paired
            .iter()
            .find(|d| d.id == device_id)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| device_id.chars().take(8).collect())
    }

    fn list_line(&self) -> String {
        let mut items: Vec<&GamepadState> = self.controllers.values().map(|c| &c.state).collect();
        items.sort_by_key(|s| s.slot);
        format!("gamepad-list {}", serde_json::to_string(&items).unwrap_or_else(|_| "[]".into()))
    }

    fn disconnect(&mut self, device: &str) -> Option<String> {
        let key = if self.controllers.contains_key(device) {
            Some(device.to_string())
        } else {
            self.controllers.keys().find(|id| id.starts_with(device)).cloned()
        };
        let key = key?;
        self.controllers.remove(&key);
        Some(key)
    }
}

impl Plugin for GamepadPlugin {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_GAMEPAD]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_GAMEPAD]
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        self.paired = paired.to_vec();
    }
    fn unloaded(&mut self, device: &str) {
        if self.controllers.remove(device).is_some() {
            crate::core::emit(self.list_line());
        }
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.get_boolean("close", false) {
            self.controllers.remove(device);
            return Out::event(self.list_line());
        }
        let was_new = !self.controllers.contains_key(device);
        if was_new {
            let slot = self.next_slot();
            let name = self.device_name(device);
            match Controller::open(device, &name, slot) {
                Ok(c) => {
                    self.controllers.insert(device.to_string(), c);
                }
                Err(e) => return Out::event(format!("error gamepad {e}")),
            }
        }
        let Some(ctrl) = self.controllers.get_mut(device) else {
            return Out::default();
        };
        if let Err(e) = ctrl.apply_packet(np) {
            return Out::event(format!("error gamepad {e}"));
        }
        if was_new { Out::event(self.list_line()) } else { Out::default() }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "gamepad-list" => Some(Ok((Target::Local, Out::event(self.list_line())))),
            "gamepad-disconnect" => {
                let (dev, _) = word(rest);
                if dev.is_empty() {
                    return Some(Err("usage: gamepad-disconnect <device>".into()));
                }
                match self.disconnect(dev) {
                    Some(_) => Some(Ok((Target::Local, Out::event(self.list_line())))),
                    None => Some(Err(format!("no active gamepad for {dev}"))),
                }
            }
            "gamepad" => {
                let (dev, args) = word(rest);
                if dev.is_empty() {
                    return Some(Err(GAMEPAD_USAGE.into()));
                }
                Some(gamepad_packet(args).map(|np| (Target::Device(dev.to_string()), Out::send(np))))
            }
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &["gamepad-list", "gamepad-disconnect <device>", GAMEPAD_USAGE]
    }
}

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(GamepadPlugin::default())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_axes_and_hat_correctly() {
        assert_eq!(clamp_stick(0.0), 0);
        assert_eq!(clamp_stick(1.0), STICK_MAX);
        assert_eq!(clamp_stick(-1.5), -STICK_MAX);
        assert_eq!(clamp_stick(f64::NAN), 0);
        assert_eq!(clamp_trigger(0.0), 0);
        assert_eq!(clamp_trigger(0.5), 128);
        assert_eq!(clamp_trigger(2.0), TRIGGER_MAX);
        assert!(clamp_trigger(0.35) > TRIGGER_PRESS, "lightest phone trigger tap must press");
        assert_eq!(clamp_hat(-5), -1);
        assert_eq!(clamp_hat(0), 0);
        assert_eq!(clamp_hat(9), 1);
    }

    #[test]
    fn maps_all_standard_gamepad_buttons() {
        assert_eq!(button_code("a"), Some(0x130));
        assert_eq!(button_code("b"), Some(0x131));
        assert_eq!(button_code("x"), Some(0x134));
        assert_eq!(button_code("y"), Some(0x133));
        assert_eq!(button_code("lb"), Some(0x136));
        assert_eq!(button_code("rb"), Some(0x137));
        assert_eq!(button_code("lt_btn"), Some(0x138));
        assert_eq!(button_code("rt_btn"), Some(0x139));
        assert_eq!(button_code("select"), Some(0x13a));
        assert_eq!(button_code("start"), Some(0x13b));
        assert_eq!(button_code("guide"), Some(0x13c));
        assert_eq!(button_code("ls"), Some(0x13d));
        assert_eq!(button_code("rs"), Some(0x13e));
        assert_eq!(button_code("bogus"), None);
    }

    #[test]
    fn a_packet_becomes_events_and_state() {
        let mut s = GamepadState::new("d".into(), "n".into(), 1, String::new());
        let mut np = NetworkPacket::new(PACKET_TYPE_GAMEPAD);
        np.set_double("ly", -1.0);
        np.set_double("rt", 0.4);
        np.set_long("dy", -1);
        np.set_boolean("a", true);
        let ev = s.events(&np);
        for e in [(EV_ABS, LY, -STICK_MAX), (EV_ABS, RT, 102), (EV_KEY, 0x139, 1), (EV_ABS, DY, -1), (EV_KEY, 0x130, 1)] {
            assert!(ev.contains(&e), "{e:?} in {ev:?}");
        }
        #[cfg(windows)]
        {
            let x = xbox(&s);
            assert_eq!((x.thumb_ly, x.right_trigger), (32_767, 102), "up is positive");
            assert_eq!(x.buttons.raw, vigem_client::XButtons::A | vigem_client::XButtons::UP);
        }
    }

    /// Needs write access to /dev/uinput and read access to the new /dev/input/event node.
    #[cfg(unix)]
    #[test]
    #[ignore = "needs /dev/uinput"]
    fn phone_packet_reaches_a_real_evdev_gamepad() {
        let mut c = Controller::open("dev1", "Test", 1).expect("uinput");
        std::thread::sleep(std::time::Duration::from_millis(300)); // udev creates the node
        let mut d = evdev::Device::open(&c.state.node).expect("open event node");
        assert!(d.supported_keys().is_some_and(|k| k.contains(KeyCode::BTN_SOUTH)));
        let mut np = NetworkPacket::new(PACKET_TYPE_GAMEPAD);
        np.set_double("lx", 1.0);
        np.set_double("rt", 0.4);
        np.set_boolean("a", true);
        c.apply_packet(&np).unwrap();
        let ev: Vec<_> = d.fetch_events().unwrap().map(|e| (e.event_type().0, e.code(), e.value())).collect();
        assert!(ev.contains(&(EV_ABS, AbsoluteAxisCode::ABS_X.0, STICK_MAX)), "{ev:?}");
        assert!(ev.contains(&(EV_KEY, 0x139, 1)), "trigger counts as pressed: {ev:?}");
        assert!(ev.contains(&(EV_KEY, 0x130, 1)), "{ev:?}");
    }

    #[test]
    fn phone_command_makes_the_packet_the_desktop_reads() {
        let np = gamepad_packet("lx=0.5 ly=-1 rt=1 dx=-3 a=1 b=0").unwrap();
        assert_eq!(np.get_double("lx", 0.0), 0.5);
        assert_eq!(np.get_double("ly", 0.0), -1.0);
        assert_eq!(np.get_double("rt", 0.0), 1.0);
        assert_eq!(np.get_long("dx", 0), -1);
        assert!(np.get_boolean("a", false));
        assert!(np.has("b") && !np.get_boolean("b", true));
        assert!(!np.has("ry"));
        assert!(gamepad_packet("close").unwrap().get_boolean("close", false));
        assert!(gamepad_packet("").is_err());
        assert!(gamepad_packet("lx=nan").is_err());
        assert!(gamepad_packet("bogus=1").is_err());
        assert!(gamepad_packet("lx").is_err());
    }

    #[test]
    fn assigns_lowest_free_player_slot() {
        let p = GamepadPlugin::default();
        assert_eq!(p.next_slot(), 1);
    }
}
