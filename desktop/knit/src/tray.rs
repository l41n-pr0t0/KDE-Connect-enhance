//! `knit --tray` (Linux): Knit in the system tray, through the StatusNotifierItem protocol
//! (KDE, XFCE, Cinnamon, waybar on Hyprland and Sway, GNOME with the AppIndicator extension).
//! A click opens the window; the menu shows the phone and starts or stops what runs.

use crate::state::{Feature, State};
use crate::{Writer, keep_connected, open_ring, send};
use ksni::blocking::TrayMethods;
use ksni::menu::{StandardItem, SubMenu};
use ksni::{MenuItem, ToolTip};
use std::process::{Child, Command};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

struct KnitTray {
    state: State,
    writer: Writer,
    window: Option<Child>,
}

impl KnitTray {
    fn current(&self) -> Option<String> {
        self.state.first_device()
    }

    fn open_window(&mut self) {
        // shortcut: an open window is left as it is (raising it on Wayland needs its own token).
        if self.window.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_none()) {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let mut cmd = Command::new(exe);
        // Lets the compositor give the new window focus (winit reads it at start).
        if let Some(token) = ksni::current_xdg_activation_token() {
            cmd.env("XDG_ACTIVATION_TOKEN", token);
        }
        self.window = cmd.spawn().ok();
    }

    fn toggle(&mut self, f: Feature) {
        if let Some(id) = self.current() {
            for line in self.state.toggle(&id, f) {
                send(&self.writer, &line);
            }
        }
    }
}

impl ksni::Tray for KnitTray {
    fn id(&self) -> String {
        "io.github.l41n_pr0t0.klink".into()
    }
    fn title(&self) -> String {
        "Knit".into()
    }
    fn icon_name(&self) -> String {
        "klink".into()
    }
    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: "Knit".into(), description: self.state.summary(), ..Default::default() }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        self.open_window();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> =
            vec![StandardItem { label: self.state.summary(), enabled: false, ..Default::default() }.into(), MenuItem::Separator];
        if let Some((id, key)) = &self.state.pair_request {
            let name = self
                .state
                .device(id)
                .map(|d| d.name.as_str())
                .filter(|n| !n.is_empty())
                .unwrap_or(&self.state.pair_request_name);
            let label = if name.is_empty() { format!("Pair request ({key})") } else { format!("Pair with {name} ({key})") };
            items.push(StandardItem { label, activate: Box::new(|t: &mut Self| t.open_window()), ..Default::default() }.into());
            items.push(MenuItem::Separator);
        }
        if self.state.ringing {
            items.push(
                StandardItem {
                    label: "Stop ringing".into(),
                    activate: Box::new(|t: &mut Self| send(&t.writer, "found")),
                    ..Default::default()
                }
                .into(),
            );
        }
        if let Some(id) = self.current() {
            let reachable = self.state.device(&id).is_some_and(|d| d.reachable);
            let cable = self.state.has_cable(&id);
            for (f, ready) in [(Feature::Mirror, cable), (Feature::Camera, cable), (Feature::WifiMirror, reachable)] {
                let live = self.state.is_live(&id, f);
                let label = if live { format!("Stop {}", f.name().to_lowercase()) } else { f.name().to_string() };
                items.push(
                    StandardItem {
                        label,
                        enabled: live || ready,
                        activate: Box::new(move |t: &mut Self| t.toggle(f)),
                        ..Default::default()
                    }
                    .into(),
                );
            }
            for f in [Feature::Presentation, Feature::Drawing] {
                if self.state.is_live(&id, f) {
                    let label = format!("Stop {}", f.name().to_lowercase());
                    items.push(StandardItem { label, activate: Box::new(move |t: &mut Self| t.toggle(f)), ..Default::default() }.into());
                }
            }
            let others: Vec<_> = self.state.devices.iter().filter(|d| d.paired && d.id != id).collect();
            if !others.is_empty() {
                let submenu = others
                    .iter()
                    .map(|d| {
                        let state = if d.reachable { "Connected" } else { "Offline" };
                        StandardItem { label: format!("{} · {state}", d.name), enabled: false, ..Default::default() }.into()
                    })
                    .collect();
                items.push(SubMenu { label: "Other devices".into(), submenu, ..Default::default() }.into());
            }
            items.push(MenuItem::Separator);
        }
        items.push(
            StandardItem { label: "Open Knit".into(), activate: Box::new(|t: &mut Self| t.open_window()), ..Default::default() }
                .into(),
        );
        items.push(StandardItem { label: "Quit".into(), activate: Box::new(|_| std::process::exit(0)), ..Default::default() }.into());
        items
    }
}

pub fn run() -> ! {
    let writer: Writer = Arc::new(Mutex::new(None));
    let tray = KnitTray { state: State::default(), writer: writer.clone(), window: None };
    let handle = match tray.spawn() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("knit: no system tray here ({e})");
            std::process::exit(1);
        }
    };
    let (tx, rx) = channel();
    keep_connected(|| {}, tx, writer.clone());
    let mut rang = false;
    for line in rx {
        let replies = match line {
            None => ["devices", "usb", "ringing"].map(String::from).to_vec(),
            Some(line) => handle.update(|t: &mut KnitTray| t.state.apply(&line)).unwrap_or_default(),
        };
        for r in replies {
            send(&writer, &r);
        }
        let ringing = handle.update(|t: &mut KnitTray| t.state.ringing).unwrap_or(false);
        if ringing && !rang {
            open_ring();
        }
        rang = ringing;
        if handle.update(|t: &mut KnitTray| std::mem::take(&mut t.state.pair_focus)).unwrap_or(false) {
            let _ = handle.update(|t: &mut KnitTray| t.open_window());
        }
    }
    std::process::exit(0)
}
