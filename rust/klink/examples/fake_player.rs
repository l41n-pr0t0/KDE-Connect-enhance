//! A small MPRIS media player for the end-to-end tests: it owns
//! `org.mpris.MediaPlayer2.<name>` on the session bus, keeps a playback state, prints each call
//! it gets (`call Play`, `call SetPosition 5000000`, `set Volume 0.3`) and signals its changes.
//!
//! Usage: fake_player <bus-name-suffix> <Identity> [art-file]; `FAKE_URL` sets `xesam:url`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{connection, interface};

#[derive(Debug)]
struct State {
    status: &'static str,
    position: i64,
    volume: f64,
    loop_status: String,
    shuffle: bool,
    track: u32,
    art: String,
}

struct Root {
    identity: String,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    #[zbus(property)]
    fn identity(&self) -> String {
        self.identity.clone()
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        String::new()
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
    fn raise(&self) {}
    fn quit(&self) {}
}

struct Player {
    state: Arc<Mutex<State>>,
}

fn say(s: String) {
    use std::io::Write;
    println!("{s}");
    let _ = std::io::stdout().flush();
}

impl Player {
    async fn changed(&self, e: &SignalEmitter<'_>) {
        let _ = self.playback_status_changed(e).await;
        let _ = self.metadata_changed(e).await;
        let _ = self.volume_changed(e).await;
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    async fn play(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        say("call Play".into());
        self.state.lock().unwrap().status = "Playing";
        self.changed(&e).await;
    }
    async fn pause(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        say("call Pause".into());
        self.state.lock().unwrap().status = "Paused";
        self.changed(&e).await;
    }
    async fn play_pause(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        say("call PlayPause".into());
        {
            let mut s = self.state.lock().unwrap();
            s.status = if s.status == "Playing" { "Paused" } else { "Playing" };
        }
        self.changed(&e).await;
    }
    async fn stop(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        say("call Stop".into());
        self.state.lock().unwrap().status = "Stopped";
        self.changed(&e).await;
    }
    async fn next(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        say("call Next".into());
        self.state.lock().unwrap().track += 1;
        self.changed(&e).await;
    }
    async fn previous(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        say("call Previous".into());
        {
            let mut s = self.state.lock().unwrap();
            s.track = s.track.saturating_sub(1);
        }
        self.changed(&e).await;
    }
    async fn seek(&self, offset: i64, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        say(format!("call Seek {offset}"));
        let pos = {
            let mut s = self.state.lock().unwrap();
            s.position = (s.position + offset).max(0);
            s.position
        };
        let _ = Self::seeked(&e, pos).await;
    }
    async fn set_position(
        &self,
        track: ObjectPath<'_>,
        position: i64,
        #[zbus(signal_emitter)] e: SignalEmitter<'_>,
    ) {
        say(format!("call SetPosition {track} {position}"));
        self.state.lock().unwrap().position = position;
        let _ = Self::seeked(&e, position).await;
    }
    #[zbus(signal)]
    async fn seeked(e: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.state.lock().unwrap().status.to_string()
    }
    #[zbus(property)]
    fn loop_status(&self) -> String {
        self.state.lock().unwrap().loop_status.clone()
    }
    #[zbus(property)]
    fn set_loop_status(&self, v: String) {
        say(format!("set LoopStatus {v}"));
        self.state.lock().unwrap().loop_status = v;
    }
    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.state.lock().unwrap().shuffle
    }
    #[zbus(property)]
    fn set_shuffle(&self, v: bool) {
        say(format!("set Shuffle {v}"));
        self.state.lock().unwrap().shuffle = v;
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.lock().unwrap().volume
    }
    #[zbus(property)]
    fn set_volume(&self, v: f64) {
        say(format!("set Volume {v}"));
        self.state.lock().unwrap().volume = v;
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.state.lock().unwrap().position
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let s = self.state.lock().unwrap();
        let mut m = HashMap::new();
        let mut put = |k: &str, v: Value<'_>| {
            m.insert(k.to_string(), v.try_to_owned().unwrap());
        };
        put("mpris:trackid", Value::from(ObjectPath::try_from(format!("/fake/track{}", s.track)).unwrap()));
        put("xesam:title", Value::from(format!("Track {}", s.track)));
        put("xesam:artist", Value::from(vec!["Fake Band".to_string()]));
        put("xesam:album", Value::from("Fake Album"));
        put("mpris:length", Value::from(300_000_000i64));
        if let Ok(url) = std::env::var("FAKE_URL") {
            put("xesam:url", Value::from(url));
        }
        if !s.art.is_empty() {
            put("mpris:artUrl", Value::from(s.art.clone()));
        }
        m
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

#[tokio::main]
async fn main() -> zbus::Result<()> {
    let mut args = std::env::args().skip(1);
    let suffix = args.next().unwrap_or_else(|| "fake".into());
    let identity = args.next().unwrap_or_else(|| "Fake Player".into());
    let art = args.next().map(|p| format!("file://{}", p.replace(' ', "%20"))).unwrap_or_default();
    let state = Arc::new(Mutex::new(State {
        status: "Paused",
        position: 12_000_000,
        volume: 0.5,
        loop_status: "None".into(),
        shuffle: false,
        track: 1,
        art,
    }));
    let _conn = connection::Builder::session()?
        .name(format!("org.mpris.MediaPlayer2.{suffix}"))?
        .serve_at("/org/mpris/MediaPlayer2", Root { identity })?
        .serve_at("/org/mpris/MediaPlayer2", Player { state })?
        .build()
        .await?;
    say("ready".into());
    std::future::pending::<()>().await;
    Ok(())
}
