//! A Knit phone as an extra screen of this computer (issue #13, ADR-053). The desktop's portal
//! makes a virtual screen, GStreamer sends its picture as H.264 in one endless payload (as
//! sound.rs does with sound), and what the finger does comes back through the same portal
//! session. The user allows it once on the computer; the portal's token skips that later.
//!
//! The phone asks: `kdeconnect.klink.monitor.request` with `action` start, stop, or
//! down/move/up with `x` and `y` (0 to 1), or scroll. Closing it there breaks the pipe, which ends
//! GStreamer and takes the screen away.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use klink_protocol::NetworkPacket;

/// To the phone: `showing` true with the stream as payload, or false (with `error`) when it ends.
pub const MONITOR: &str = "kdeconnect.klink.monitor";
pub const MONITOR_REQUEST: &str = "kdeconnect.klink.monitor.request";

/// Where the portal's token is kept.
static TOKEN: OnceLock<PathBuf> = OnceLock::new();

pub fn configure(dir: &Path) {
    let _ = TOKEN.set(dir.join("monitor.token"));
}

/// What a finger does, as a mouse. Not as a touch screen: Plasma's portal puts touches on the wrong
/// screen (it leaves out where the extra one is), and refuses the position that would make up for it.
#[derive(Debug, Clone, PartialEq)]
pub enum Pointer {
    /// Where it is, from 0 to 1 across the screen; pressed, let go, or neither.
    At { x: f64, y: f64, button: Option<bool> },
    /// Two fingers: how far they moved, in parts of the screen.
    Scroll { x: f64, y: f64 },
}

/// The pointer as the phone sends it; nothing outside the screen.
pub fn pointer(np: &NetworkPacket) -> Option<Pointer> {
    let n = |k: &str, least: f64| Some(np.get_double(k, f64::NAN)).filter(|v| (least..=1.0).contains(v));
    let button = match np.get_string("action", "").as_str() {
        "down" => Some(true),
        "up" => Some(false),
        "move" => None,
        "scroll" => return Some(Pointer::Scroll { x: n("x", -1.0)?, y: n("y", -1.0)? }),
        _ => return None,
    };
    Some(Pointer::At { x: n("x", 0.0)?, y: n("y", 0.0)?, button })
}

#[cfg(target_os = "linux")]
pub use linux::plugins;

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::os::fd::AsRawFd;
    use std::process::Stdio;
    use std::time::Duration;

    use futures_util::StreamExt;
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
    use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue, Value};
    use zbus::{Connection, MatchRule, MessageStream, Proxy};

    use super::*;
    use crate::more::{Local, LocalMsg, Out, Plugin, Target};

    const DESKTOP: &str = "/org/freedesktop/portal/desktop";
    const CAST: &str = "org.freedesktop.portal.ScreenCast";
    const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
    const VIRTUAL_SCREEN: u32 = 4;
    const POINTER: u32 = 2;
    /// BTN_LEFT of the kernel's input codes.
    const LEFT_BUTTON: i32 = 272;

    /// Fastest first; the first that works here is used.
    const ENCODERS: &[&str] = &[
        "vah264enc rate-control=cbr bitrate=12000 key-int-max=120 b-frames=0",
        "vah264lpenc rate-control=cbr bitrate=12000 key-int-max=120",
        "nvh264enc zerolatency=true bitrate=12000 gop-size=120",
        "x264enc tune=zerolatency speed-preset=ultrafast bitrate=12000 key-int-max=120",
        "openh264enc bitrate=12000000 gop-size=120 complexity=low",
    ];
    const RAW: &str = "video/x-raw,format=(string){NV12,I420}";

    type Dict<'a> = HashMap<&'static str, Value<'a>>;

    struct Running {
        id: u64,
        device: String,
        touches: UnboundedSender<Pointer>,
    }

    #[derive(Default)]
    pub struct Monitor {
        running: Option<Running>,
        count: u64,
        local: Option<Local>,
    }

    /// From the task of screen `id`.
    enum Said {
        Ready { id: u64, width: i32, height: i32, picture: std::os::fd::OwnedFd },
        Ended { id: u64, error: Option<String> },
    }

    pub fn plugins() -> Vec<Box<dyn Plugin>> {
        vec![Box::new(Monitor::default())]
    }

    fn state(showing: bool, error: Option<&str>) -> NetworkPacket {
        let mut np = NetworkPacket::new(MONITOR);
        np.set_boolean("showing", showing);
        if let Some(e) = error {
            np.set_string("error", e);
        }
        np
    }

    impl Monitor {
        /// Dropping `touches` ends the task, which takes the screen away.
        fn stop(&mut self) -> Option<String> {
            self.running.take().map(|r| r.device)
        }
    }

    impl Plugin for Monitor {
        fn incoming(&self) -> &'static [&'static str] {
            &[MONITOR_REQUEST]
        }
        fn outgoing(&self) -> &'static [&'static str] {
            &[MONITOR]
        }
        fn start(&mut self, local: Local) {
            self.local = Some(local);
        }
        fn unloaded(&mut self, device: &str) {
            if self.running.as_ref().is_some_and(|r| r.device == device) {
                self.stop();
            }
        }
        fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out {
            let mine = self.running.as_ref().filter(|r| r.device == device);
            match np.get_string("action", "").as_str() {
                "start" => {
                    let Some(local) = self.local.clone() else { return Out::default() };
                    let mut out = Out::default();
                    if let Some(old) = self.stop().filter(|d| d != device) {
                        out.to.push((old, state(false, None)));
                    }
                    self.count += 1;
                    let (id, (touches, rx)) = (self.count, unbounded_channel());
                    self.running = Some(Running { id, device: device.into(), touches });
                    tokio::spawn(async move {
                        let error = show(id, &local, rx).await.err();
                        local.send(Said::Ended { id, error });
                    });
                    out
                }
                "stop" if mine.is_some() => {
                    self.stop();
                    Out::event(format!("monitor-ended {device}"))
                }
                _ => {
                    if let (Some(r), Some(t)) = (mine, pointer(np)) {
                        let _ = r.touches.send(t);
                    }
                    Out::default()
                }
            }
        }
        fn local(&mut self, msg: LocalMsg) -> Out {
            let Ok(said) = msg.downcast::<Said>() else { return Out::default() };
            let current = |id: u64| self.running.as_ref().filter(|r| r.id == id).map(|r| r.device.clone());
            match *said {
                Said::Ready { id, width, height, picture } => {
                    let Some(device) = current(id) else { return Out::default() };
                    let mut np = state(true, None);
                    np.set_int("width", width);
                    np.set_int("height", height);
                    let path = format!("/proc/self/fd/{}", picture.as_raw_fd()).into();
                    tokio::spawn(async move {
                        // The core opens its own descriptor at once; then ours must go, so that
                        // GStreamer sees the pipe break when the payload ends.
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        drop(picture);
                    });
                    Out {
                        files: vec![(np, path)],
                        events: vec![format!("monitor-started {device}")],
                        device: Some(device),
                        ..Out::default()
                    }
                }
                Said::Ended { id, error } => {
                    let Some(device) = current(id) else { return Out::default() };
                    self.stop();
                    let mut events = vec![format!("monitor-ended {device}")];
                    events.extend(error.iter().map(|e| format!("monitor-failed {device} {}", crate::more::json(e))));
                    Out {
                        events,
                        to: vec![(device, state(false, error.as_deref()))],
                        ..Out::default()
                    }
                }
            }
        }
        fn command(&mut self, w: &str, _rest: &str) -> Option<Result<(Target, Out), String>> {
            (w == "monitor-stop").then(|| match self.stop() {
                Some(d) => Ok((Target::Device(d), Out::send(state(false, None)))),
                None => Err("no phone is an extra screen now".into()),
            })
        }
        fn usage(&self) -> &'static [&'static str] {
            &["monitor-stop   (the phone is no longer an extra screen; it starts from the phone)"]
        }
    }

    /// Calls a portal method that answers through a Request, and waits for the answer.
    async fn ask<B>(conn: &Connection, portal: &Proxy<'_>, method: &str, token: &str, body: &B) -> Result<HashMap<String, OwnedValue>, String>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        let sender = conn.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.portal.Request")
            .and_then(|r| r.member("Response"))
            .and_then(|r| r.path(format!("{DESKTOP}/request/{sender}/{token}")))
            .map_err(|e| e.to_string())?
            .build();
        let mut answers = MessageStream::for_match_rule(rule, conn, None).await.map_err(|e| e.to_string())?;
        portal.call_method(method, body).await.map_err(|e| format!("{method}: {e}"))?;
        let answer = answers.next().await.ok_or("the desktop portal went away")?.map_err(|e| e.to_string())?;
        let (code, results): (u32, HashMap<String, OwnedValue>) =
            answer.body().deserialize().map_err(|e| e.to_string())?;
        match code {
            0 => Ok(results),
            1 => Err("Not allowed on the computer".into()),
            _ => Err(format!("{method} failed")),
        }
    }

    /// One frame of a test picture through the encoder tells whether it works on this computer.
    async fn encoder() -> Result<&'static str, String> {
        for e in ENCODERS {
            let line = format!("videotestsrc num-buffers=2 ! {RAW},width=1920,height=1080 ! {e} ! fakesink");
            let mut cmd = gstreamer(&line);
            let run = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            match tokio::time::timeout(Duration::from_secs(10), run).await {
                Ok(Ok(s)) if s.success() => return Ok(e),
                Ok(Err(e)) => return Err(format!("gst-launch-1.0: {e} (install GStreamer)")),
                _ => {}
            }
        }
        Err("GStreamer has no H.264 encoder that works here".into())
    }

    fn gstreamer(line: &str) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new("gst-launch-1.0");
        cmd.arg("-q").args(line.split(' ')).kill_on_drop(true);
        cmd
    }

    async fn show(id: u64, local: &Local, touches: UnboundedReceiver<Pointer>) -> Result<(), String> {
        let encoder = encoder().await?;
        // A connection of its own: closing it ends whatever the portal still holds for it.
        let conn = Connection::session().await.map_err(|e| e.to_string())?;
        let result = cast(id, local, touches, &conn, encoder).await;
        let _ = conn.close().await;
        result
    }

    async fn cast(
        id: u64,
        local: &Local,
        mut touches: UnboundedReceiver<Pointer>,
        conn: &Connection,
        encoder: &str,
    ) -> Result<(), String> {
        let portal = |interface: &'static str| Proxy::new(conn, "org.freedesktop.portal.Desktop", DESKTOP, interface);
        let (cast, remote) = (
            portal(CAST).await.map_err(|e| e.to_string())?,
            portal(REMOTE).await.map_err(|e| e.to_string())?,
        );
        let types: u32 = cast.get_property("AvailableSourceTypes").await.map_err(|e| format!("screen sharing: {e}"))?;
        if types & VIRTUAL_SCREEN == 0 {
            return Err("This desktop cannot make an extra screen".into());
        }

        let mut o: Dict = HashMap::new();
        o.insert("handle_token", "knit1".into());
        o.insert("session_handle_token", "knit".into());
        let made = ask(conn, &remote, "CreateSession", "knit1", &(o,)).await?;
        let session = made.get("session_handle").and_then(|v| v.downcast_ref::<String>().ok());
        let session = OwnedObjectPath::try_from(session.ok_or("the portal gave no session")?).map_err(|e| e.to_string())?;

        let token = TOKEN.get().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let mut o: Dict = HashMap::new();
        o.insert("handle_token", "knit2".into());
        o.insert("types", POINTER.into());
        o.insert("persist_mode", 2u32.into());
        if !token.is_empty() {
            o.insert("restore_token", token.as_str().into());
        }
        ask(conn, &remote, "SelectDevices", "knit2", &(&session, o)).await?;

        let mut o: Dict = HashMap::new();
        o.insert("handle_token", "knit3".into());
        o.insert("types", VIRTUAL_SCREEN.into());
        o.insert("cursor_mode", 2u32.into()); // drawn into the picture
        ask(conn, &cast, "SelectSources", "knit3", &(&session, o)).await?;

        let mut o: Dict = HashMap::new();
        o.insert("handle_token", "knit4".into());
        // The user may be asked now; leaving the page on the phone takes the question away.
        let body = (&session, "", o);
        let started = tokio::select! {
            r = ask(conn, &remote, "Start", "knit4", &body) => r?,
            () = async { while touches.recv().await.is_some() {} } => return Ok(()),
        };
        if let (Some(t), Some(file)) = (started.get("restore_token").and_then(|v| v.downcast_ref::<String>().ok()), TOKEN.get()) {
            let _ = crate::clips::write_private(file, t.as_bytes());
        }
        let streams: Vec<(u32, HashMap<String, OwnedValue>)> = started
            .get("streams")
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| v.try_into().ok())
            .ok_or("the portal gave no picture")?;
        let (node, about) = streams.first().ok_or("the portal gave no picture")?;
        let (width, height) = about
            .get("size")
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| <(i32, i32)>::try_from(v).ok())
            .unwrap_or((1920, 1080));

        let fd: OwnedFd = cast
            .call("OpenPipeWireRemote", &(&session, Dict::new()))
            .await
            .map_err(|e| format!("OpenPipeWireRemote: {e}"))?;
        // One frame may wait before the encoder: on a slow link old ones are dropped there, so the
        // picture gets less smooth, not late. The rate is fixed because the phone knows that a
        // frame is whole when the next one starts.
        let line = format!(
            "pipewiresrc fd=0 path={node} do-timestamp=true keepalive-time=33 ! videorate ! video/x-raw,framerate=60/1 ! \
             queue leaky=downstream max-size-buffers=1 max-size-bytes=0 max-size-time=0 ! videoconvert ! {RAW} ! {encoder} ! \
             h264parse config-interval=-1 ! video/x-h264,stream-format=byte-stream,alignment=au ! fdsink fd=1 sync=false"
        );
        // The PipeWire connection is handed over as standard input.
        let mut gst = gstreamer(&line)
            .stdin(Stdio::from(std::os::fd::OwnedFd::from(fd)))
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("gst-launch-1.0: {e}"))?;
        let picture = gst.stdout.take().ok_or("no picture")?.into_owned_fd().map_err(|e| e.to_string())?;
        local.send(Said::Ready { id, width, height, picture });

        let plasma = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
        loop {
            tokio::select! {
                _ = gst.wait() => return Ok(()),
                t = touches.recv() => {
                    let Some(t) = t else { break };
                    let (w, h) = (f64::from(width), f64::from(height));
                    let sent = match t {
                        Pointer::At { x, y, button } => {
                            // The last row and column are inside, one more is not.
                            let at = ((x * w).min(w - 1.0), (y * h).min(h - 1.0));
                            let moved = remote.call_method("NotifyPointerMotionAbsolute", &(&session, Dict::new(), *node, at.0, at.1)).await;
                            match button {
                                Some(down) => remote.call_method("NotifyPointerButton", &(&session, Dict::new(), LEFT_BUTTON, u32::from(down))).await,
                                None => moved,
                            }
                        }
                        // The page follows the fingers. Ten units are a notch of a wheel, some 50 pixels;
                        // Plasma's portal counts them the other way round.
                        Pointer::Scroll { x, y } => {
                            let by = if plasma { 0.2 } else { -0.2 };
                            remote.call_method("NotifyPointerAxis", &(&session, Dict::new(), by * x * w, by * y * h)).await
                        }
                    };
                    if let Err(e) = sent {
                        eprintln!("extra screen: {e}");
                    }
                }
            }
        }
        let _ = gst.kill().await;
        Ok(())
    }

    /// Needs a desktop with the portal, and somebody to allow it: `cargo test live -- --ignored`.
    /// Shows the extra screen for 5 s and writes its picture to $OUT.
    #[tokio::test]
    #[ignore]
    async fn live() {
        let (tx, mut said) = unbounded_channel();
        let (touches, rx) = unbounded_channel();
        let local = Local { index: 0, tx };
        let task = tokio::spawn(async move { show(1, &local, rx).await });
        let ready = tokio::time::timeout(Duration::from_secs(20), said.recv()).await.ok().flatten();
        let Some((_, msg)) = ready else { panic!("no picture: {:?}", task.await) };
        let Ok(Said::Ready { width, height, picture, .. }) = msg.downcast::<Said>().map(|s| *s) else { panic!() };
        println!("{width}x{height}");
        let out = std::env::var("OUT").unwrap_or("/dev/null".into());
        let copy = std::thread::spawn(move || {
            std::io::copy(&mut std::fs::File::from(picture), &mut std::fs::File::create(out).unwrap()).unwrap()
        });
        for button in [Some(true), None, Some(false)] {
            touches.send(Pointer::At { x: 1.0, y: 0.5, button }).unwrap();
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        drop(touches);
        task.await.unwrap().unwrap();
        assert!(copy.join().unwrap() > 1000);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_stays_on_the_screen() {
        let said = |action: &str, x: f64, y: f64| {
            let mut np = NetworkPacket::new(MONITOR_REQUEST);
            np.set_string("action", action);
            np.set_double("x", x);
            np.set_double("y", y);
            pointer(&np)
        };
        assert_eq!(said("down", 0.25, 1.0), Some(Pointer::At { x: 0.25, y: 1.0, button: Some(true) }));
        assert_eq!(said("move", 0.25, 0.0), Some(Pointer::At { x: 0.25, y: 0.0, button: None }));
        assert_eq!(said("scroll", -0.1, 0.2), Some(Pointer::Scroll { x: -0.1, y: 0.2 }));
        assert_eq!(said("down", -0.1, 0.2), None);
        assert_eq!(said("up", 0.5, 1.5), None);
        assert_eq!(said("up", f64::NAN, 0.5), None);
        assert_eq!(said("stop", 0.5, 0.5), None);
    }
}
