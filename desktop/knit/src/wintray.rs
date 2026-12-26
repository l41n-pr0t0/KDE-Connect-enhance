//! `knit --tray` (Windows): Knit in the notification area. A click opens the window; the menu
//! shows the phone and starts or stops what runs, as tray.rs does on Linux.

use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::WindowId;

use crate::state::{Feature, State};
use crate::{Writer, keep_connected, open_ring, send, window_lock};

enum Wake {
    /// Lines from the service wait in the channel.
    Lines,
    /// A menu item, by its id.
    Menu(String),
    Click,
}

/// A menu line: id, label, whether it can be clicked.
type Entry = (String, String, bool);

struct Tray {
    state: State,
    writer: Writer,
    lines: Receiver<Option<String>>,
    window: Option<Child>,
    icon: Option<TrayIcon>,
    shown: Vec<Entry>,
}

/// What the menu offers for the first paired phone.
fn entries(state: &State) -> Vec<Entry> {
    let mut out = vec![("status".into(), state.summary(), false)];
    if let Some((id, key)) = &state.pair_request {
        let name = state
            .device(id)
            .map(|d| d.name.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(&state.pair_request_name);
        let label = if name.is_empty() { format!("Pair request ({key})") } else { format!("Pair with {name} ({key})") };
        out.push(("pair".into(), label, true));
    }
    if state.ringing {
        out.push(("found".into(), "Stop ringing".into(), true));
    }
    if let Some(id) = state.first_device() {
        let reachable = state.device(&id).is_some_and(|d| d.reachable);
        let cable = state.has_cable(&id);
        for f in [Feature::Mirror, Feature::Camera, Feature::WifiMirror, Feature::Presentation, Feature::Drawing] {
            let live = state.is_live(&id, f);
            let ready = match f {
                Feature::Mirror | Feature::Camera => cable,
                Feature::WifiMirror => reachable,
                // These start on the phone.
                Feature::Presentation | Feature::Drawing if !live => continue,
                _ => true,
            };
            let label = if live { format!("Stop {}", f.name().to_lowercase()) } else { f.name().to_string() };
            out.push((f.name().into(), label, live || ready));
        }
    }
    out.push(("open".into(), "Open Knit".into(), true));
    out.push(("quit".into(), "Quit".into(), true));
    out
}

fn menu(entries: &[Entry]) -> Result<Menu, tray_icon::menu::Error> {
    let menu = Menu::new();
    for (id, label, enabled) in entries {
        if id == "open" {
            menu.append(&PredefinedMenuItem::separator())?;
        }
        // "&" marks a shortcut key in a Windows menu; a phone's name may have one.
        menu.append(&MenuItem::with_id(id.as_str(), label.replace('&', "&&"), *enabled, None))?;
        if id == "status" {
            menu.append(&PredefinedMenuItem::separator())?;
        }
    }
    Ok(menu)
}

impl Tray {
    fn open_window(&mut self) {
        // shortcut: an open window is left as it is, not raised.
        if window_lock().is_none() || self.window.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_none()) {
            return;
        }
        self.window = std::env::current_exe().and_then(|exe| Command::new(exe).spawn()).ok();
    }

    fn refresh(&mut self) {
        let now = entries(&self.state);
        let Some(icon) = self.icon.as_ref().filter(|_| now != self.shown) else { return };
        if let Ok(menu) = menu(&now) {
            icon.set_menu(Some(Box::new(menu)));
        }
        let _ = icon.set_tooltip(Some(format!("Knit · {}", self.state.summary())));
        self.shown = now;
    }
}

impl ApplicationHandler<Wake> for Tray {
    fn resumed(&mut self, _: &ActiveEventLoop) {
        if self.icon.is_some() {
            return;
        }
        let png = eframe::icon_data::from_png_bytes(include_bytes!("../assets/tray.png")).expect("the tray icon");
        let icon = Icon::from_rgba(png.rgba, png.width, png.height).expect("the tray icon");
        match TrayIconBuilder::new().with_icon(icon).with_tooltip("Knit").with_menu_on_left_click(false).build() {
            Ok(i) => self.icon = Some(i),
            Err(e) => {
                eprintln!("knit: no notification area here ({e})");
                std::process::exit(1);
            }
        }
        self.refresh();
    }

    fn user_event(&mut self, _: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Lines => {
                let rang = self.state.ringing;
                let mut replies = Vec::new();
                while let Ok(line) = self.lines.try_recv() {
                    match line {
                        None => replies.extend(["devices", "usb", "ringing"].map(String::from)),
                        Some(line) => replies.extend(self.state.apply(&line)),
                    }
                }
                for r in replies {
                    send(&self.writer, &r);
                }
                if self.state.ringing && !rang {
                    open_ring();
                }
                if std::mem::take(&mut self.state.pair_focus) {
                    self.open_window();
                }
            }
            Wake::Click => self.open_window(),
            Wake::Menu(id) => match id.as_str() {
                "open" | "pair" => self.open_window(),
                "found" => send(&self.writer, "found"),
                "quit" => {
                    // Dropped first, or its picture stays until the mouse passes over it.
                    self.icon = None;
                    std::process::exit(0);
                }
                name => {
                    let feature = Feature::ALL.into_iter().find(|f| f.name() == name);
                    if let (Some(f), Some(device)) = (feature, self.state.first_device()) {
                        for line in self.state.toggle(&device, f) {
                            send(&self.writer, &line);
                        }
                    }
                }
            },
        }
        self.refresh();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

pub fn run() -> ! {
    let events = match EventLoop::<Wake>::with_user_event().build() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("knit: {e}");
            std::process::exit(1);
        }
    };
    let proxy = events.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = proxy.send_event(Wake::Menu(e.id.0));
    })));
    let proxy = events.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = proxy.send_event(Wake::Click);
        }
    }));
    let writer: Writer = Arc::new(Mutex::new(None));
    let (tx, lines) = channel();
    // The proxy is not Sync on every version of winit; the connection has one thread anyway.
    let proxy = Mutex::new(events.create_proxy());
    let wake = move || {
        if let Ok(p) = proxy.lock() {
            let _ = p.send_event(Wake::Lines);
        }
    };
    keep_connected(wake, tx, writer.clone());
    let mut tray =
        Tray { state: State::default(), writer, lines, window: None, icon: None, shown: Vec::new() };
    let _ = events.run_app(&mut tray);
    std::process::exit(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_follows_the_phone() {
        let mut s = State::default();
        let ids = |s: &State| entries(s).into_iter().map(|(id, ..)| id).collect::<Vec<_>>();
        assert_eq!(ids(&s), ["status", "open", "quit"]);
        s.apply("ringing yes");
        assert_eq!(ids(&s), ["status", "found", "open", "quit"]);
        s.apply("ringing no");
        s.devices.push(crate::state::Device {
            id: "a".into(),
            name: "Phone".into(),
            paired: true,
            reachable: true,
            ..Default::default()
        });
        let wifi = |s: &State| entries(s).into_iter().find(|(id, ..)| id == "Wi-Fi mirror");
        assert_eq!(wifi(&s), Some(("Wi-Fi mirror".into(), "Wi-Fi mirror".into(), true)));
        assert!(entries(&s).contains(&("Mirror".into(), "Mirror".into(), false)), "no cable");
        s.start("a", Feature::Drawing);
        assert!(entries(&s).contains(&("Drawing tablet".into(), "Stop drawing tablet".into(), true)));
        s.apply("pair-request b key=123456 name=Pixel");
        assert!(s.pair_focus);
        assert!(entries(&s).contains(&("pair".into(), "Pair with Pixel (123456)".into(), true)));
    }
}
