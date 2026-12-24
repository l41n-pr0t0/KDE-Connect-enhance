//! The switch for unlocking this computer from the phone (Windows, ADR-060). `klink.exe unlock` does
//! the work, and Windows asks for permission first.

use std::os::windows::process::CommandExt;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Ui};

use crate::{Icon, row, switch};

#[derive(Clone, Default)]
struct State {
    on: bool,
    /// Asking Windows, or being asked for the first time.
    busy: bool,
    problem: Option<String>,
}

pub struct Switch(Arc<Mutex<State>>);

fn klink(word: &str) -> std::io::Result<std::process::Output> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe()?.with_file_name("klink.exe");
    std::process::Command::new(exe).args(["unlock", word]).creation_flags(CREATE_NO_WINDOW).output()
}

impl Switch {
    pub fn new(ctx: &egui::Context) -> Switch {
        let s = Switch(Arc::default());
        s.run(ctx, None);
        s
    }

    /// Turns it on or off (`None`: only looks), off the window's thread: Windows' question waits for
    /// its answer.
    fn run(&self, ctx: &egui::Context, to: Option<bool>) {
        self.0.lock().unwrap().busy = true;
        let (state, ctx) = (self.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            let problem = to.and_then(|on| match klink(if on { "on" } else { "off" }) {
                Ok(o) if o.status.success() => None,
                Ok(o) => Some(String::from_utf8_lossy(&o.stderr).trim().to_string()),
                Err(e) => Some(e.to_string()),
            });
            let on = klink("status").is_ok_and(|o| o.stdout.starts_with(b"on"));
            *state.lock().unwrap() = State { on, busy: false, problem };
            ctx.request_repaint();
        });
    }

    pub fn show(&self, ui: &mut Ui) {
        let State { on, busy, problem } = self.0.lock().unwrap().clone();
        let text = match &problem {
            Some(p) => p.as_str(),
            None if on => "On. A paired phone that sends your Windows password opens the lock screen. It is not kept here.",
            None => "Off. Experimental. Adds a sign-in option to the lock screen; Windows asks for permission.",
        };
        row(ui, Icon::Lock, "Unlock from phone", text, |ui| {
            if switch(ui, "Unlock from phone", on, !busy) {
                self.run(ui.ctx(), Some(!on));
            }
        });
    }
}
