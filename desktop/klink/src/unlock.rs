//! Unlocking a Windows computer from the phone (ADR-060). Windows opens only for the account's
//! password, so the phone sends it (typed, or kept there behind a fingerprint) and Knit's lock
//! screen add-on signs in with it. The computer keeps no password: it is used once and wiped.
//!
//! `kdeconnect.klink.unlock.request` (phone to computer): `{"password": "..."}`, or `{"ask": true}`
//! for the state. `kdeconnect.klink.unlock` (back): `{"ready": bool, "locked": bool}`, whether the
//! add-on is on and the screen locked, or `{"result": "<code>"}`, one of [RESULTS].
//!
//! Neither the password nor a packet that holds it is ever printed, in an event, an error or
//! `KLINK_LOG_PACKETS`.

// The phone's side is used on Android only, the computer's on Windows only; both are tested anywhere.
#![allow(dead_code)]

use std::time::{Duration, Instant};

use klink_protocol::NetworkPacket;

use crate::more::{Local, LocalMsg, Out, Plugin, Target, word};

pub const PACKET_TYPE_UNLOCK: &str = "kdeconnect.klink.unlock";
pub const PACKET_TYPE_UNLOCK_REQUEST: &str = "kdeconnect.klink.unlock.request";

/// What came of a request. The phone has a sentence for each (`Unlock.kt`).
pub const RESULTS: [&str; 8] =
    ["unlocked", "wrong", "locked-out", "not-locked", "not-ready", "wait", "busy", "failed"];

/// Wrong passwords in a row before the computer stops taking them for [PAUSE]. Windows locks the
/// account itself after 10 by default, and that would shut its owner out too.
const TRIES: u32 = 3;
const PAUSE: Duration = Duration::from_secs(15 * 60);
/// The lock screen add-on answers within 20 s or not at all.
const WITHIN: Duration = Duration::from_secs(35);

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    #[cfg(target_os = "android")]
    return vec![Box::new(Phone)];
    #[cfg(windows)]
    return vec![Box::new(Host::new(windows_unlock, klink_win::unlock::on, || klink_win::unlock::locked() != Some(false)))];
    #[allow(unreachable_code)]
    Vec::new()
}

#[cfg(windows)]
fn windows_unlock(password: String) -> &'static str {
    use klink_win::unlock::Outcome;
    match klink_win::unlock::unlock(password) {
        Outcome::Unlocked => "unlocked",
        Outcome::Wrong => "wrong",
        Outcome::LockedOut => "locked-out",
        Outcome::NotLocked => "not-locked",
        Outcome::NoAddOn => "not-ready",
        Outcome::Failed(status) => {
            // Windows' own number, which says nothing about the password.
            crate::core::emit(format!("error unlock 0x{status:08X}"));
            "failed"
        }
    }
}

/// The phone's side.
struct Phone;

impl Plugin for Phone {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_UNLOCK]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_UNLOCK_REQUEST]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.has("result") {
            let code = np.get_string("result", "");
            let code = RESULTS.iter().find(|r| **r == code).unwrap_or(&"failed");
            Out::event(format!("unlock-result {device} {code}"))
        } else {
            let (ready, locked) = (np.get_boolean("ready", false), np.get_boolean("locked", false));
            Out::event(format!("unlock-state {device} ready={ready} locked={locked}"))
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let (device, arg) = word(rest);
        let mut np = NetworkPacket::new(PACKET_TYPE_UNLOCK_REQUEST);
        match w {
            "unlock-state" if !device.is_empty() => np.set_boolean("ask", true),
            // Quoted, so that spaces at its ends count; the usage never repeats it.
            "unlock" => match serde_json::from_str::<String>(arg.trim()) {
                Ok(password) if !device.is_empty() && !password.is_empty() => np.set_string("password", &password),
                _ => return Some(Err("usage: unlock <device> <password as a JSON string>".into())),
            },
            "unlock-state" => return Some(Err("usage: unlock-state <device>".into())),
            _ => return None,
        }
        Some(Ok((Target::Device(device.to_string()), Out::send(np))))
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "unlock <device> <password as a JSON string>   (a locked Windows computer)",
            "unlock-state <device>   (whether it can be unlocked from here)",
        ]
    }
}

/// The computer's side.
struct Host {
    unlock: fn(String) -> &'static str,
    ready: fn() -> bool,
    locked: fn() -> bool,
    local: Option<Local>,
    busy: bool,
    wrong: u32,
    last_wrong: Option<Instant>,
}

/// From the thread that waits for the lock screen: who asked, and what came of it.
struct Done(String, &'static str);

impl Host {
    fn new(unlock: fn(String) -> &'static str, ready: fn() -> bool, locked: fn() -> bool) -> Host {
        Host { unlock, ready, locked, local: None, busy: false, wrong: 0, last_wrong: None }
    }
    fn state(&self) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_UNLOCK);
        np.set_boolean("ready", (self.ready)());
        np.set_boolean("locked", (self.locked)());
        np
    }
    fn waits(&self) -> bool {
        self.wrong >= TRIES && self.last_wrong.is_some_and(|t| t.elapsed() < PAUSE)
    }
}

fn result(code: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_UNLOCK);
    np.set_string("result", code);
    np
}

impl Plugin for Host {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_UNLOCK_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_UNLOCK]
    }
    fn start(&mut self, local: Local) {
        self.local = Some(local);
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        vec![self.state()]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if !np.has("password") {
            return Out::send(self.state());
        }
        if !(self.ready)() {
            return Out::send(result("not-ready"));
        }
        if self.busy {
            return Out::send(result("busy"));
        }
        if self.waits() {
            return Out::send(result("wait"));
        }
        let Some(local) = self.local.clone() else { return Out::send(result("failed")) };
        let (unlock, password, device) = (self.unlock, np.get_string("password", ""), device.to_string());
        self.busy = true;
        std::thread::spawn(move || {
            // On a thread of its own: a lock screen that never answers must not keep this from ending.
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(unlock(password)));
            local.send(Done(device, rx.recv_timeout(WITHIN).unwrap_or("failed")));
        });
        Out::default()
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        let Ok(done) = msg.downcast::<Done>() else { return Out::default() };
        let Done(device, code) = *done;
        self.busy = false;
        match code {
            "wrong" => {
                // An old streak is over.
                if self.last_wrong.is_none_or(|t| t.elapsed() >= PAUSE) {
                    self.wrong = 0;
                }
                self.wrong += 1;
                self.last_wrong = Some(Instant::now());
            }
            "unlocked" => self.wrong = 0,
            _ => {}
        }
        let event = format!("unlock {device} {code}");
        Out { to: vec![(device, result(code))], events: vec![event], ..Out::default() }
    }
    fn command(&mut self, _: &str, _: &str) -> Option<Result<(Target, Out), String>> {
        None
    }
    fn usage(&self) -> &'static [&'static str] {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn password(p: &str) -> NetworkPacket {
        let line = format!("unlock pc {}", crate::more::json(p));
        let (w, rest) = word(&line);
        let (target, out) = Phone.command(w, rest).unwrap().unwrap();
        assert_eq!(target, Target::Device("pc".into()));
        assert!(out.events.is_empty());
        out.send.into_iter().next().unwrap()
    }

    fn fake(p: String) -> &'static str {
        match p.as_str() {
            " right \"one\" " => "unlocked",
            "away" => "not-locked",
            _ => "wrong",
        }
    }

    type Messages = tokio::sync::mpsc::UnboundedReceiver<(usize, LocalMsg)>;

    fn host() -> (Host, Messages) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut h = Host::new(fake, || true, || true);
        h.start(Local { index: 0, tx });
        (h, rx)
    }

    /// Sends a password to the computer and gives back what the phone hears.
    fn attempt(h: &mut Host, rx: &mut Messages, p: &str) -> String {
        let mut out = h.packet("phone", &password(p));
        if out.send.is_empty() {
            out = h.local(rx.blocking_recv().unwrap().1);
            assert!(!format!("{out:?}").contains(p), "the password is in what is printed or sent back");
            out.send = out.to.into_iter().map(|(id, np)| (id == "phone").then_some(np).unwrap()).collect();
        }
        Phone.packet("pc", &out.send[0]).events.remove(0)
    }

    #[test]
    fn the_password_gets_there_as_typed() {
        let (mut h, mut rx) = host();
        assert_eq!(attempt(&mut h, &mut rx, " right \"one\" "), "unlock-result pc unlocked");
        assert_eq!(attempt(&mut h, &mut rx, "away"), "unlock-result pc not-locked");
    }

    #[test]
    fn three_wrong_ones_and_it_waits() {
        let (mut h, mut rx) = host();
        for _ in 0..2 {
            assert_eq!(attempt(&mut h, &mut rx, "nope"), "unlock-result pc wrong");
        }
        assert_eq!(attempt(&mut h, &mut rx, " right \"one\" "), "unlock-result pc unlocked");
        for _ in 0..3 {
            assert_eq!(attempt(&mut h, &mut rx, "nope"), "unlock-result pc wrong");
        }
        assert_eq!(attempt(&mut h, &mut rx, " right \"one\" "), "unlock-result pc wait");
        h.last_wrong = Instant::now().checked_sub(PAUSE);
        if h.last_wrong.is_some() {
            assert_eq!(attempt(&mut h, &mut rx, "nope"), "unlock-result pc wrong");
            assert_eq!(h.wrong, 1, "the old streak does not count");
        }
    }

    #[test]
    fn one_at_a_time_and_only_when_on() {
        let (mut h, mut rx) = host();
        assert!(h.packet("phone", &password("a")).send.is_empty());
        assert_eq!(h.packet("other", &password("b")).send[0].get_string("result", ""), "busy");
        h.local(rx.blocking_recv().unwrap().1);
        h.ready = || false;
        assert_eq!(attempt(&mut h, &mut rx, "a"), "unlock-result pc not-ready");
        let state = h.packet("phone", &NetworkPacket::new(PACKET_TYPE_UNLOCK_REQUEST));
        assert_eq!(Phone.packet("pc", &state.send[0]).events, ["unlock-state pc ready=false locked=true"]);
    }

    #[test]
    fn a_bad_line_does_not_repeat_the_password() {
        for bad in ["pc hunter2", "pc \"hunter2", "pc", "", "pc \"\""] {
            let e = Phone.command("unlock", bad).unwrap().unwrap_err();
            assert!(!e.contains("hunter2"), "{e}");
        }
    }
}
