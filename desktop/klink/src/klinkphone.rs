//! The phone's side of Knit's own packets (ADR-044, phase 5), loaded only in the Android
//! build: the computer's USB state and the USB actions it offers (mirror.rs), and this
//! computer's sound played on the phone (sound.rs). The sound arrives as one endless payload
//! of raw PCM (48 kHz, stereo, s16le), written into a named pipe the app plays (`sound-pipe`).

use std::path::PathBuf;

use klink_protocol::NetworkPacket;

use crate::mirror::{USB_REQUEST, USB_STATE};
use crate::monitor::{MONITOR, MONITOR_REQUEST};
use crate::more::{Out, Plugin, Target, json, word};
use crate::present::PACKET_TYPE_DIGITIZER_BOARD_STATE as BOARD;
use crate::sound::{SOUND, SOUND_REQUEST};

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(PhoneSide::default())]
}

#[derive(Default)]
pub struct PhoneSide {
    /// The named pipe the app reads the computer's sound from.
    pipe: Option<PathBuf>,
    /// Where the picture of the computer's extra screen goes.
    monitor_pipe: Option<PathBuf>,
}

fn request(kind: &str, action: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(kind);
    if !action.is_empty() {
        np.set_string("action", action);
    }
    np
}

fn error_part(np: &NetworkPacket) -> String {
    let e = np.get_string("error", "");
    if e.is_empty() { String::new() } else { format!(" error={}", json(&e)) }
}

impl Plugin for PhoneSide {
    fn incoming(&self) -> &'static [&'static str] {
        &[USB_STATE, SOUND, BOARD, MONITOR]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[USB_REQUEST, SOUND_REQUEST, MONITOR_REQUEST]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        // No action: each asks for the current state.
        vec![request(USB_REQUEST, ""), request(SOUND_REQUEST, "")]
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        let b = |k: &str| np.get_boolean(k, false);
        if np.r#type == BOARD {
            // The drawing board's answers; a screenshot is announced once saved (payload_to).
            return match np.get_string("action", "").as_str() {
                // An older computer does not say what is under the ink.
                "page" => Out::event(format!(
                    "draw-page {device} {} {}{}{}",
                    np.get_int("page", 1),
                    np.get_int("pages", 1),
                    match np.get_string("background", "").as_str() {
                        b @ ("none" | "white" | "black" | "screen") => format!(" {b}"),
                        _ => String::new(),
                    },
                    if b("grid") { " grid" } else { "" }
                )),
                "picked" => Out::event(format!("draw-picked {device} {}", np.get_string("color", ""))),
                "saved" => Out::event(format!("draw-saved {device} {}", json(&np.get_string("path", "")))),
                "failed" => Out::event(format!("draw-failed {device} {}", json(&np.get_string("error", "")))),
                _ => Out::default(),
            };
        }
        if np.r#type == MONITOR {
            return Out::event(format!(
                "monitor {device} showing={} width={} height={}{}",
                b("showing"),
                np.get_int("width", 0),
                np.get_int("height", 0),
                error_part(np)
            ));
        }
        if np.r#type == USB_STATE {
            return Out::event(format!(
                "usb-state {device} usb={} mirroring={} wifi={}{}{}",
                b("usb"),
                b("mirroring"),
                b("wifi"),
                // The computer asks the phone to turn Wireless debugging back on.
                if b("enableAdbWifi") { " adb-wifi=true" } else { "" },
                error_part(np)
            ));
        }
        Out::event(format!(
            "sound {device} playing={} rate={} channels={}{}",
            b("playing"),
            np.get_long("rate", 48000),
            np.get_long("channels", 2),
            error_part(np)
        ))
    }
    fn payload_to(&mut self, device: &str, np: &NetworkPacket) -> Option<(PathBuf, String)> {
        if np.r#type == MONITOR {
            return np
                .get_boolean("showing", false)
                .then(|| self.monitor_pipe.clone())
                .flatten()
                .map(|p| (p, format!("monitor-ended {device}")));
        }
        if np.r#type == BOARD {
            // Next to the sound pipe, in the app's cache.
            let path = self.pipe.as_ref()?.with_file_name("board-screen.jpg");
            return Some((
                path.clone(),
                format!("draw-screen {device} {}", json(&path.display().to_string())),
            ));
        }
        (np.r#type == SOUND && np.get_boolean("playing", false))
            .then(|| self.pipe.clone())
            .flatten()
            .map(|p| (p, format!("sound-ended {device}")))
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        let (device, action) = word(rest);
        let action = action.trim();
        let send = |kind: &str, allowed: &[&str], usage: &str| -> Result<(Target, Out), String> {
            if device.is_empty() || !allowed.contains(&action) {
                return Err(usage.into());
            }
            let action = if action == "state" { "" } else { action };
            Ok((Target::Device(device.into()), Out::send(request(kind, action))))
        };
        match w {
            "usb-action" => Some(send(
                USB_REQUEST,
                &["mirror", "camera", "audio", "wifi", "stop", "state"],
                "usage: usb-action <device> mirror|camera|audio|wifi|stop|state",
            )),
            "sound-here" if action.starts_with("both") => {
                // Both: the computer keeps playing too, `ms` behind to match this phone.
                let ms = action.trim_start_matches("both").trim().parse::<i64>().unwrap_or(250);
                let mut np = request(SOUND_REQUEST, "phone");
                np.set_boolean("both", true);
                np.set_long("delay", ms);
                Some(Ok((Target::Device(device.into()), Out::send(np))))
            }
            "sound-here" => Some(send(
                SOUND_REQUEST,
                &["phone", "stop", "state"],
                "usage: sound-here <device> phone|both [ms]|stop|state",
            )),
            // This phone's own sound to the computer: the app writes PCM into the pipe.
            "sound-send" => {
                let (pipe, format) = word(action);
                let mut f = format.split_whitespace().filter_map(|v| v.parse::<i64>().ok());
                if device.is_empty() || pipe.is_empty() {
                    return Some(Err("usage: sound-send <device> <named pipe> [rate] [channels]".into()));
                }
                let mut np = NetworkPacket::new(SOUND);
                np.set_boolean("playing", true);
                np.set_long("rate", f.next().unwrap_or(48000));
                np.set_long("channels", f.next().unwrap_or(2));
                Some(Ok((
                    Target::Device(device.into()),
                    Out { files: vec![(np, PathBuf::from(pipe))], ..Out::default() },
                )))
            }
            // `monitor <device> start <named pipe>`: the computer's extra screen, as H.264.
            "monitor" => {
                let (what, pipe) = word(action);
                match what {
                    "start" if !pipe.is_empty() => self.monitor_pipe = Some(PathBuf::from(pipe)),
                    "stop" => {}
                    _ => return Some(Err("usage: monitor <device> start <named pipe>|stop".into())),
                }
                Some(Ok((Target::Device(device.into()), Out::send(request(MONITOR_REQUEST, what)))))
            }
            // x and y from 0 to 1 across the screen; for scroll, how far the fingers moved.
            "monitor-touch" => {
                let f: Vec<&str> = action.split_whitespace().collect();
                let n = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok());
                let (Some(what @ ("down" | "move" | "up" | "scroll")), Some(x), Some(y)) =
                    (f.first().copied(), n(1), n(2))
                else {
                    return Some(Err("usage: monitor-touch <device> down|move|up|scroll <x> <y>".into()));
                };
                let mut np = request(MONITOR_REQUEST, what);
                np.set_double("x", x);
                np.set_double("y", y);
                Some(Ok((Target::Device(device.into()), Out::send(np))))
            }
            "sound-pipe" => {
                let path = rest.trim();
                if path.is_empty() {
                    return Some(Err("usage: sound-pipe <named pipe>".into()));
                }
                self.pipe = Some(PathBuf::from(path));
                Some(Ok((Target::Local, Out::default())))
            }
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "usb-action <device> mirror|camera|audio|wifi|stop|state   (asks the computer)",
            "sound-here <device> phone|both [ms]|stop|state   (the computer's sound on this phone; both: there too)",
            "sound-send <device> <named pipe> [rate] [channels]   (this phone's sound on the computer)",
            "monitor <device> start <named pipe>|stop   (this phone as an extra screen of the computer)",
            "monitor-touch <device> down|move|up|scroll <x> <y>",
            "sound-pipe <named pipe>   (where that sound is written)",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_page_says_what_is_under_the_ink() {
        let mut np = NetworkPacket::new(BOARD);
        np.set_string("action", "page");
        np.set_int("page", 1);
        np.set_int("pages", 2);
        let line = |np: &NetworkPacket| PhoneSide::default().packet("dev", np).events;
        assert_eq!(line(&np), ["draw-page dev 1 2"], "an older computer");
        np.set_string("background", "black");
        np.set_boolean("grid", true);
        assert_eq!(line(&np), ["draw-page dev 1 2 black grid"]);
    }

    #[test]
    fn usb_and_sound() {
        let mut p = PhoneSide::default();
        let mut np = NetworkPacket::new(USB_STATE);
        np.set_boolean("usb", true);
        np.set_boolean("wifi", false);
        assert_eq!(p.packet("dev", &np).events, ["usb-state dev usb=true mirroring=false wifi=false"]);
        let (t, out) = p.command("usb-action", "dev wifi").unwrap().unwrap();
        assert_eq!(t, Target::Device("dev".into()));
        assert_eq!(out.send[0].get_string("action", ""), "wifi");
        assert!(!p.command("usb-action", "dev state").unwrap().unwrap().1.send[0].has("action"));
        assert!(p.command("usb-action", "dev dance").unwrap().is_err());

        p.command("monitor", "dev start /x/m").unwrap().unwrap();
        let mut m = NetworkPacket::new(MONITOR);
        assert!(p.payload_to("dev", &m).is_none());
        m.set_boolean("showing", true);
        assert_eq!(p.payload_to("dev", &m).unwrap().0, PathBuf::from("/x/m"));
        let t = p.command("monitor-touch", "dev scroll 0.10000 -0.20000").unwrap().unwrap().1;
        assert_eq!((t.send[0].get_string("action", ""), t.send[0].get_double("y", 0.0)), ("scroll".into(), -0.2));
        assert!(p.command("monitor-touch", "dev jump 0 0").unwrap().is_err());

        let mut s = NetworkPacket::new(SOUND);
        s.set_boolean("playing", true);
        assert!(p.payload_to("dev", &s).is_none(), "no pipe yet: payload dropped");
        p.command("sound-pipe", "/x/sound").unwrap().unwrap();
        assert_eq!(p.payload_to("dev", &s), Some((PathBuf::from("/x/sound"), "sound-ended dev".into())));
        assert_eq!(p.packet("dev", &s).events, ["sound dev playing=true rate=48000 channels=2"]);
    }
}
