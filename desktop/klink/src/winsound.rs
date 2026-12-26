//! Sound between this computer and a Knit phone on Windows: the packets of [crate::sound], with
//! WASAPI (klink-win) for the sound itself. What the default output plays is captured; "phone
//! only" mutes that output meanwhile, which the capture does not hear. The PCM goes through a named
//! pipe, as the core sends and saves payloads by path.

use std::path::PathBuf;

use klink_protocol::NetworkPacket;
use klink_win::sound::{self as wasapi, Capture};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::mpsc;

use crate::more::{Local, LocalMsg, Out, PairedDevice, Plugin, Target};
use crate::sound::{CHANNELS, RATE, SOUND, SOUND_REQUEST, resolve, state_packet};

/// Pieces of sound (about 10 ms each) that may wait for the network; past it they are dropped, so
/// a slow network costs a gap and not a growing delay.
const WAITING: usize = 50;

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(WinSound::default())]
}

struct Stream {
    id: u64,
    device: String,
    /// Dropping it ends the capture and gives this computer its sound back.
    _capture: Capture,
}

#[derive(Default)]
struct WinSound {
    stream: Option<Stream>,
    streams: u64,
    paired: Vec<PairedDevice>,
    local: Option<Local>,
}

/// Stream [0]'s capture has ended.
struct Ended(u64);

/// A fresh pipe under a name nobody can guess, for one client on this computer.
fn pipe(outbound: bool) -> Result<(PathBuf, NamedPipeServer), String> {
    let name = format!(r"\\.\pipe\knit-sound-{}", uuid::Uuid::new_v4().simple());
    let server = ServerOptions::new()
        .first_pipe_instance(true)
        .max_instances(1)
        .access_inbound(!outbound)
        .access_outbound(outbound)
        .create(&name)
        .map_err(|e| format!("pipe: {e}"))?;
    Ok((name.into(), server))
}

/// Plays the phone's PCM stream (`np` gives the format) from a fresh pipe; returns the pipe.
fn play_phone(np: &NetworkPacket) -> Result<PathBuf, String> {
    let rate = u32::try_from(np.get_long("rate", RATE)).map_err(|e| e.to_string())?;
    let channels = u16::try_from(np.get_long("channels", CHANNELS)).map_err(|e| e.to_string())?;
    let (path, mut server) = pipe(false)?;
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    std::thread::spawn(move || {
        if let Err(e) = wasapi::play(rate, channels, &rx) {
            eprintln!("phone sound: {e}");
        }
    });
    tokio::spawn(async move {
        let open = tokio::time::timeout(std::time::Duration::from_secs(10), server.connect()).await;
        if !matches!(open, Ok(Ok(()))) {
            return;
        }
        let mut buf = vec![0; 4096];
        while let Ok(n @ 1..) = server.read(&mut buf).await {
            let piece = buf[..n].to_vec();
            let tx = tx.clone();
            // A full channel waits for the speakers, off the runtime's own threads.
            if !matches!(tokio::task::spawn_blocking(move || tx.send(piece)).await, Ok(Ok(()))) {
                return;
            }
        }
    });
    Ok(path)
}

impl WinSound {
    fn start(&mut self, device: &str, both: bool) -> Result<Out, String> {
        // Checked first: otherwise this computer would go silent for nobody.
        if !self.paired.iter().any(|p| p.id == device && p.address.is_some()) {
            return Err("the phone is not connected over Wi-Fi".into());
        }
        self.stop();
        let (path, mut server) = pipe(true)?;
        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(WAITING);
        self.streams += 1;
        let id = self.streams;
        let local = self.local.clone();
        // shortcut: with "both" this computer is ahead of the phone by the phone's buffering;
        // delaying it here needs a second output to play the delayed copy on.
        let capture = Capture::start(
            RATE as u32,
            CHANNELS as u16,
            !both,
            move |pcm| !matches!(tx.try_send(pcm.to_vec()), Err(mpsc::error::TrySendError::Closed(_))),
            move || {
                if let Some(l) = local {
                    l.send(Ended(id));
                }
            },
        )?;
        tokio::spawn(async move {
            // When the payload ends the write fails, `rx` goes, and so the capture ends too.
            let open = tokio::time::timeout(std::time::Duration::from_secs(10), server.connect()).await;
            if !matches!(open, Ok(Ok(()))) {
                return;
            }
            while let Some(pcm) = rx.recv().await {
                if server.write_all(&pcm).await.is_err() {
                    return;
                }
            }
        });
        self.stream = Some(Stream { id, device: device.to_string(), _capture: capture });
        Ok(Out { files: vec![(state_packet(true, None), path)], ..Out::default() })
    }

    fn stop(&mut self) -> Option<String> {
        self.stream.take().map(|s| s.device)
    }

    fn playing_on(&self, device: &str) -> bool {
        self.stream.as_ref().is_some_and(|s| s.device == device)
    }
}

impl Plugin for WinSound {
    fn incoming(&self) -> &'static [&'static str] {
        &[SOUND_REQUEST, SOUND]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[SOUND]
    }
    fn payload_to(&mut self, device: &str, np: &NetworkPacket) -> Option<(PathBuf, String)> {
        if np.r#type != SOUND || !np.get_boolean("playing", false) {
            return None;
        }
        match play_phone(np) {
            Ok(pipe) => Some((pipe, format!("sound-from-phone-ended {device}"))),
            Err(e) => {
                eprintln!("phone sound: {e}");
                None
            }
        }
    }
    fn start(&mut self, local: Local) {
        self.local = Some(local);
        wasapi::restore();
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
            let playing = np.get_boolean("playing", false);
            return Out::event(format!("sound-from-phone {device} playing={playing}"));
        }
        match np.get_string("action", "").as_str() {
            "phone" => self
                .start(device, np.get_boolean("both", false))
                .unwrap_or_else(|e| Out::send(state_packet(false, Some(&e)))),
            "stop" => {
                self.stop();
                Out::send(state_packet(false, None))
            }
            _ => Out::send(state_packet(self.playing_on(device), None)),
        }
    }
    fn command(&mut self, w: &str, rest: &str) -> Option<Result<(Target, Out), String>> {
        match w {
            "sound-phone" => Some(
                resolve(&self.paired, rest)
                    .map_err(|e| format!("{e} (usage: sound-phone <device>)"))
                    .and_then(|d| self.start(&d, false).map(|out| (Target::Device(d), out))),
            ),
            "sound-stop" => Some(match self.stop() {
                Some(d) => Ok((Target::Device(d), Out::send(state_packet(false, None)))),
                None => Err("no sound is playing on a phone".into()),
            }),
            _ => None,
        }
    }
    fn usage(&self) -> &'static [&'static str] {
        &[
            "sound-phone <device> (this computer's sound plays on the phone)",
            "sound-stop (sound back on this computer)",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The core opens the payload by path, reads it to the end, and must see an end, not an error.
    #[tokio::test]
    async fn a_pipe_is_read_by_path_to_its_end() {
        let (path, mut server) = pipe(true).unwrap();
        let read = tokio::spawn(async move {
            let mut got = Vec::new();
            tokio::fs::File::open(path).await.unwrap().read_to_end(&mut got).await.map(|_| got)
        });
        server.connect().await.unwrap();
        server.write_all(b"pcm").await.unwrap();
        // What the client has not read yet goes with the server.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        drop(server);
        assert_eq!(read.await.unwrap().unwrap(), b"pcm");
    }

    #[tokio::test]
    async fn needs_a_phone_on_the_network() {
        let mut s = WinSound::default();
        let mut ask = NetworkPacket::new(SOUND_REQUEST);
        ask.set_string("action", "phone");
        let out = s.packet("d", &ask);
        assert!(!out.send[0].get_boolean("playing", true));
        assert!(out.send[0].get_string("error", "").contains("Wi-Fi"));
    }
}
