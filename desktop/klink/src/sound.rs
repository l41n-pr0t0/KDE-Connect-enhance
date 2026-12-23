//! This computer's sound on a Knit phone (issue #5, ADR-038). A "Phone" null sink becomes
//! the default output, so what plays here moves to it; `parec` records its monitor as raw PCM
//! (48 kHz, stereo, s16le) and the pipe goes to the phone as one payload of unknown size, over the
//! paired TLS payload socket. Stopping restores the old default and removes the sink, which moves
//! the streams back. When the phone goes (its app closed, the link lost) the payload ends, parec
//! gets a broken pipe and exits, and the sound comes back here by itself. Needs PipeWire (with pipewire-pulse): PulseAudio alone is refused, untested.
//! "Both" keeps the sound here as well, through a loopback from the Phone sink delayed by the
//! phone's buffering, so the two play together.
//! The other direction: a Knit phone sends its own sound (Android playback capture) the same way,
//! a `kdeconnect.klink.sound` packet with the PCM as payload; it plays here through `pacat`.
//! (Over USB, scrcpy can do it too, in mirror.rs.)

use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use klink_protocol::NetworkPacket;

use crate::more::{Local, LocalMsg, Out, PairedDevice, Plugin, Target};

/// To the phone: `playing` true with the PCM stream as payload, or false (with `error`) when it stops.
pub const SOUND: &str = "kdeconnect.klink.sound";
/// From the phone: `action` phone (play this computer's sound there) or stop; none asks for the state.
pub const SOUND_REQUEST: &str = "kdeconnect.klink.sound.request";

const SINK: &str = "klink_phone";
pub const RATE: i64 = 48_000;
pub const CHANNELS: i64 = 2;

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(Sound::default())]
}

struct Stream {
    id: u64,
    device: String,
    parec: Arc<Mutex<Child>>,
    module: String,
    /// The delayed copy kept here in "both" mode.
    loopback: Option<String>,
    old_default: String,
    /// Streams moved to the phone, with the sink each was on: put back exactly, since a
    /// filter's own output (an equalizer, say) would otherwise land on the filter's input.
    moved: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Sound {
    stream: Option<Stream>,
    streams: u64,
    paired: Vec<PairedDevice>,
    local: Option<Local>,
}

/// From the watcher: stream [0]'s parec has exited.
struct Ended(u64);

/// A paired device by id prefix or name, as typed after a command.
pub fn resolve(paired: &[PairedDevice], q: &str) -> Result<String, String> {
    let q = q.trim().to_lowercase();
    let hits: Vec<&PairedDevice> =
        paired.iter().filter(|p| p.id.starts_with(&q) || p.name.to_lowercase() == q).collect();
    match hits.as_slice() {
        [one] => Ok(one.id.clone()),
        [] => Err(format!("no paired device {q}")),
        _ => Err(format!("ambiguous device {q}")),
    }
}

fn pactl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("pactl")
        .args(args)
        .output()
        .map_err(|e| format!("pactl: {e} (install pulseaudio-utils)"))?;
    if !out.status.success() {
        return Err(format!("pactl {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// `pactl info`'s server name says which sound server runs.
pub fn pipewire_check(server_name: &str) -> Result<(), String> {
    if server_name.contains("PipeWire") {
        Ok(())
    } else {
        Err("Sound on phone needs PipeWire; this computer runs PulseAudio only".into())
    }
}

/// Module ids of "Phone" sinks left by a run that was killed while streaming; removing them puts
/// the sound back on a real output.
pub fn stale_modules(short_modules: &str) -> Vec<&str> {
    short_modules
        .lines()
        .filter(|l| l.contains("module-null-sink") && l.contains(&format!("sink_name={SINK}")))
        .filter_map(|l| l.split_whitespace().next())
        .collect()
}

fn remove_stale() {
    let list = pactl(&["list", "short", "modules"]).unwrap_or_default();
    for id in stale_modules(&list) {
        let _ = pactl(&["unload-module", id]);
    }
}

/// `pactl list short sink-inputs`: each stream's id and the sink it plays on.
pub fn sink_inputs(short: &str) -> Vec<(String, String)> {
    short
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            Some((f.next()?.to_string(), f.next()?.to_string()))
        })
        .collect()
}

/// `pactl list short sinks`: the index of the sink called [name].
pub fn sink_index(short: &str, name: &str) -> Option<String> {
    short.lines().find_map(|l| {
        let mut f = l.split_whitespace();
        let (i, n) = (f.next()?, f.next()?);
        (n == name).then(|| i.to_string())
    })
}

pub fn state_packet(playing: bool, error: Option<&str>) -> NetworkPacket {
    let mut np = NetworkPacket::new(SOUND);
    np.set_boolean("playing", playing);
    if playing {
        np.set_long("rate", RATE);
        np.set_long("channels", CHANNELS);
    }
    if let Some(e) = error {
        np.set_string("error", e);
    }
    np
}

/// A path that opens this pipe again, for the core.
#[cfg(unix)]
fn fd_path(pipe: &std::process::ChildStdout) -> std::path::PathBuf {
    format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(pipe)).into()
}

/// Windows has its own plugin (winsound.rs); this one is only compiled there, not used.
#[cfg(not(unix))]
fn fd_path(_: &std::process::ChildStdout) -> std::path::PathBuf {
    std::path::PathBuf::new()
}

/// Where the phone's sound comes in: a named pipe `pacat` plays from.
fn phone_pipe(device: &str) -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into).join(format!(
        "knit-sound-{}.pcm",
        device.chars().filter(char::is_ascii_alphanumeric).collect::<String>()
    ))
}

/// Plays the phone's PCM stream (`np` gives the format) from a fresh named pipe; returns the pipe.
fn play_phone(device: &str, np: &NetworkPacket) -> Result<std::path::PathBuf, String> {
    let pipe = phone_pipe(device);
    let _ = std::fs::remove_file(&pipe);
    let made = Command::new("mkfifo")
        .arg("-m")
        .arg("600")
        .arg(&pipe)
        .status()
        .map_err(|e| format!("mkfifo: {e}"))?;
    if !made.success() {
        return Err("mkfifo failed".into());
    }
    Command::new("pacat")
        .args([
            "--playback",
            "--raw",
            "--format=s16le",
            &format!("--rate={}", np.get_long("rate", RATE)),
            &format!("--channels={}", np.get_long("channels", CHANNELS)),
            "--latency-msec=60",
            "--client-name=Knit",
            "--stream-name=Phone",
        ])
        .arg(&pipe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("pacat: {e} (install pulseaudio-utils)"))?;
    Ok(pipe)
}

impl Sound {
    fn start(&mut self, device: &str, both: Option<u32>) -> Result<Out, String> {
        // Checked first: otherwise this computer's sound would go to a sink nobody hears.
        if !self.paired.iter().any(|p| p.id == device && p.address.is_some()) {
            return Err("the phone is not connected over Wi-Fi".into());
        }
        self.stop();
        let info = pactl(&["info"])?;
        remove_stale();
        pipewire_check(info.lines().find(|l| l.starts_with("Server Name")).unwrap_or(""))?;
        let old_default = pactl(&["get-default-sink"])?;
        let module = pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={SINK}"),
            "sink_properties=device.description=Phone",
        ])?;
        let undo = |module: &str, moved: &[(String, String)]| {
            for (id, sink) in moved {
                let _ = pactl(&["move-sink-input", id, sink]);
            }
            let _ = pactl(&["set-default-sink", &old_default]);
            let _ = pactl(&["unload-module", module]);
        };
        if let Err(e) = pactl(&["set-default-sink", SINK]) {
            undo(&module, &[]);
            return Err(e);
        }
        // Streams playing on the old default follow it only if nothing pinned them: move those.
        // Not the rest: a filter's own output (an equalizer feeding the speakers) must stay, or
        // "both" would loop back into the phone and leave the speakers silent.
        let old_index = sink_index(&pactl(&["list", "short", "sinks"]).unwrap_or_default(), &old_default);
        let moved: Vec<(String, String)> =
            sink_inputs(&pactl(&["list", "short", "sink-inputs"]).unwrap_or_default())
                .into_iter()
                .filter(|(_, sink)| Some(sink.as_str()) == old_index.as_deref())
                .filter(|(id, _)| pactl(&["move-sink-input", id, SINK]).is_ok())
                .collect();
        let child = Command::new("parec")
            .args([
                &format!("--device={SINK}.monitor"),
                "--raw",
                "--format=s16le",
                &format!("--rate={RATE}"),
                &format!("--channels={CHANNELS}"),
                // Small capture chunks: the phone's buffer, not this one, sets the delay.
                "--latency-msec=20",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut parec = match child {
            Ok(c) => c,
            Err(e) => {
                undo(&module, &moved);
                return Err(format!("parec: {e} (install pulseaudio-utils)"));
            }
        };
        let stdout = parec.stdout.take().expect("piped");
        let path = fd_path(&stdout);
        self.streams += 1;
        let id = self.streams;
        // Both: the sound stays here too, held back by the phone's delay.
        let loopback = both.and_then(|ms| {
            pactl(&[
                "load-module",
                "module-loopback",
                &format!("source={SINK}.monitor"),
                &format!("sink={old_default}"),
                &format!("latency_msec={}", ms.clamp(1, 2000)),
            ])
            .ok()
        });
        let parec = Arc::new(Mutex::new(parec));
        let (watched, local) = (parec.clone(), self.local.clone());
        std::thread::spawn(move || {
            // The core opens its own descriptor for the payload at once; after that ours must go,
            // so that parec sees the pipe break when the payload ends.
            std::thread::sleep(Duration::from_secs(2));
            drop(stdout);
            while matches!(watched.lock().map(|mut c| c.try_wait()), Ok(Ok(None))) {
                std::thread::sleep(Duration::from_millis(500));
            }
            if let Some(l) = local {
                l.send(Ended(id));
            }
        });
        self.stream =
            Some(Stream { id, device: device.to_string(), parec, module, loopback, old_default, moved });
        Ok(Out { files: vec![(state_packet(true, None), path)], ..Out::default() })
    }

    /// Ends the stream (the phone sees the payload end) and puts the sound back here.
    fn stop(&mut self) -> Option<String> {
        let s = self.stream.take()?;
        if let Ok(mut p) = s.parec.lock() {
            let _ = p.kill();
            let _ = p.wait();
        }
        if let Some(l) = &s.loopback {
            let _ = pactl(&["unload-module", l]);
        }
        for (id, sink) in &s.moved {
            let _ = pactl(&["move-sink-input", id, sink]);
        }
        let _ = pactl(&["set-default-sink", &s.old_default]);
        let _ = pactl(&["unload-module", &s.module]);
        Some(s.device)
    }

    fn playing_on(&self, device: &str) -> bool {
        self.stream.as_ref().is_some_and(|s| s.device == device)
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Plugin for Sound {
    fn incoming(&self) -> &'static [&'static str] {
        // On a phone, the computer's sound is klinkphone's to play.
        if cfg!(target_os = "android") { &[SOUND_REQUEST] } else { &[SOUND_REQUEST, SOUND] }
    }
    fn payload_to(&mut self, device: &str, np: &NetworkPacket) -> Option<(std::path::PathBuf, String)> {
        if np.r#type != SOUND || !np.get_boolean("playing", false) {
            return None;
        }
        match play_phone(device, np) {
            Ok(pipe) => Some((pipe, format!("sound-from-phone-ended {device}"))),
            Err(e) => {
                eprintln!("phone sound: {e}");
                None
            }
        }
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[SOUND]
    }
    fn start(&mut self, local: Local) {
        self.local = Some(local);
        remove_stale();
    }
    fn local(&mut self, msg: LocalMsg) -> Out {
        let Ok(ended) = msg.downcast::<Ended>() else { return Out::default() };
        if self.stream.as_ref().is_none_or(|s| s.id != ended.0) {
            return Out::default();
        }
        match self.stop() {
            Some(device) => Out { to: vec![(device, state_packet(false, None))], ..Out::default() },
            None => Out::default(),
        }
    }
    fn devices(&mut self, paired: &[PairedDevice]) {
        self.paired = paired.to_vec();
    }
    fn unloaded(&mut self, device: &str) {
        if self.playing_on(device) {
            self.stop();
        }
    }
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
        if np.r#type == SOUND {
            return Out::event(format!(
                "sound-from-phone {device} playing={}",
                np.get_boolean("playing", false)
            ));
        }
        match np.get_string("action", "").as_str() {
            "phone" => {
                let both = np.get_boolean("both", false).then(|| np.get_long("delay", 250) as u32);
                self.start(device, both).unwrap_or_else(|e| Out::send(state_packet(false, Some(&e))))
            }
            "stop" => {
                self.stop();
                Out::send(state_packet(false, None))
            }
            _ => Out::send(state_packet(self.playing_on(device), None)),
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "sound-phone" => {
                let device = match resolve(&self.paired, rest) {
                    Ok(d) => d,
                    Err(e) => return Some(Err(format!("{e} (usage: sound-phone <device>)"))),
                };
                Some(self.start(&device, None).map(|out| (Target::Device(device), out)))
            }
            "sound-stop" => Some(match self.stop() {
                Some(d) => Ok((Target::Device(d), Out::send(state_packet(false, None)))),
                None => Err("no sound is playing on a phone".into()),
            }),
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "sound-phone <device> (this computer's sound plays on the phone; PipeWire)",
            "sound-stop (sound back on this computer)",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulseaudio_alone_is_refused_with_a_reason() {
        assert!(pipewire_check("Server Name: PulseAudio (on PipeWire 1.6.12)").is_ok());
        let e = pipewire_check("Server Name: pulseaudio").unwrap_err();
        assert!(e.contains("PipeWire"), "{e}");
    }

    #[test]
    fn sink_inputs_keep_their_sink() {
        let list = "48\t84\t-\tPipeWire\tfloat32le 2ch 48000Hz\n51\t47\t12\tPipeWire\ts16le 2ch 44100Hz\n";
        assert_eq!(sink_inputs(list), vec![("48".into(), "84".into()), ("51".into(), "47".into())]);
    }

    #[test]
    fn the_default_sink_is_found_by_name() {
        let sinks = "48\tspk_enh\tPipeWire\tfloat32le 2ch 48000Hz\tRUNNING\n85\talsa_output.pci\tPipeWire\ts32le 2ch 48000Hz\tIDLE\n";
        assert_eq!(sink_index(sinks, "spk_enh").as_deref(), Some("48"));
        assert_eq!(sink_index(sinks, "nope"), None);
    }

    #[test]
    fn only_our_sink_is_stale() {
        let list = "536870913\tmodule-null-sink\tsink_name=klink_phone sink_properties=device.description=Phone\t\n\
                    12\tmodule-null-sink\tsink_name=other\t\n7\tmodule-native-protocol-tcp\t\t";
        assert_eq!(stale_modules(list), vec!["536870913"]);
    }

    #[test]
    fn state_packet_carries_the_format_only_while_playing() {
        let on = state_packet(true, None);
        assert_eq!(on.get_long("rate", 0), RATE);
        let off = state_packet(false, Some("x"));
        assert!(!off.get_boolean("playing", true));
        assert_eq!(off.get_string("error", ""), "x");
        assert_eq!(off.get_long("rate", 0), 0);
    }
}
