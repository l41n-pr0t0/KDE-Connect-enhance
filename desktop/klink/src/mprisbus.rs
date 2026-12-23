//! This computer's media players, for the MPRIS receiver plugin: what Android reads from its
//! `MediaSessionManager` (`MprisReceiverPlugin`, `MprisReceiverPlayer`), a computer has on the
//! D-Bus session bus as `org.mpris.MediaPlayer2.*` services.
//!
//! A background task watches the bus (players coming and going, `PropertiesChanged`, `Seeked`),
//! reports each change as an [Event], and carries out [Control]s.

use std::collections::{BTreeMap, HashMap};

use futures_util::StreamExt;
use tokio::sync::mpsc;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
/// A player on this computer, not one KDE Connect shows for another device: forwarding those
/// to a desktop that shows them again makes a loop ("X - dev - dev - …") that floods D-Bus.
fn is_local_player(name: &str) -> bool {
    // playerctld only mirrors whichever player is active: offered too, it lists every player twice.
    name.starts_with(MPRIS_PREFIX)
        && !name.starts_with("org.mpris.MediaPlayer2.kdeconnect.")
        && name != "org.mpris.MediaPlayer2.playerctld"
}

const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
/// How far `FastForward` and `Rewind` jump; MPRIS has no such methods, only `Seek`.
const SKIP_MICROS: i64 = 10_000_000;

/// One player as the receiver plugin sends it (`sendMetadata`'s fields).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    /// Milliseconds.
    pub pos: i64,
    /// Milliseconds; 0 when unknown, as Android's `METADATA_KEY_DURATION`.
    pub length: i64,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_go_previous: bool,
    pub can_go_next: bool,
    pub can_seek: bool,
    pub rate: f64,
    /// 0 to 100, or -1 for a player without a `Volume` property.
    pub volume: i32,
    /// `mpris:artUrl`, or empty.
    pub art_url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    /// `Play`, `Pause`, `PlayPause`, `Next`, `Previous`, `FastForward`, `Rewind`, `Stop`.
    Action(String, String),
    SetPosition(String, i64),
    SetVolume(String, i32),
    /// Microseconds, as MPRIS `Seek`.
    Seek(String, i64),
    /// Read the player again and report it, to one device or (None) to all.
    Refresh(String, Option<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Players(Vec<String>),
    Changed(Snapshot, Option<String>),
    /// The session bus cannot be reached.
    Unavailable(String),
}

/// Starts watching the session bus. `events` is called on the watcher's task.
pub fn spawn(events: impl Fn(Event) + Send + Sync + 'static) -> mpsc::UnboundedSender<Control> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        match Connection::session().await {
            Ok(conn) => {
                let watcher = Watcher { conn, players: BTreeMap::new(), events: Box::new(events) };
                if let Err(e) = watcher.run(rx).await {
                    eprintln!("mpris: {e}");
                }
            }
            Err(e) => {
                events(Event::Unavailable(e.to_string()));
                let mut rx = rx;
                while rx.recv().await.is_some() {}
            }
        }
    });
    tx
}

struct Player {
    unique: String,
    name: String,
    props: HashMap<String, OwnedValue>,
}

struct Watcher {
    conn: Connection,
    /// By bus name.
    players: BTreeMap<String, Player>,
    events: Box<dyn Fn(Event) + Send + Sync>,
}

/// The desktop's `pausemusic` on an incoming call: pauses every playing player on the session bus
/// except those in [skip] and the ones standing for a phone's players, and returns their names.
pub async fn pause_playing(skip: &[String]) -> zbus::Result<Vec<String>> {
    let conn = Connection::session().await?;
    let names: Vec<String> = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .await?
        .body()
        .deserialize()?;
    let mut paused = Vec::new();
    for name in names {
        if !is_local_player(&name) || skip.contains(&name) {
            continue;
        }
        let status: Option<OwnedValue> = match conn
            .call_method(
                Some(name.as_str()),
                MPRIS_PATH,
                Some(PROPS_IFACE),
                "Get",
                &(PLAYER_IFACE, "PlaybackStatus"),
            )
            .await
        {
            Ok(reply) => reply.body().deserialize().ok(),
            Err(_) => None,
        };
        if status.is_some_and(|v| string(&v) == "Playing")
            && conn
                .call_method(Some(name.as_str()), MPRIS_PATH, Some(PLAYER_IFACE), "Pause", &())
                .await
                .is_ok()
        {
            paused.push(name);
        }
    }
    Ok(paused)
}

/// Resumes the players [pause_playing] paused, once the call is over.
pub async fn resume(names: &[String]) -> zbus::Result<()> {
    let conn = Connection::session().await?;
    for name in names {
        let _ = conn.call_method(Some(name.as_str()), MPRIS_PATH, Some(PLAYER_IFACE), "Play", &()).await;
    }
    Ok(())
}

fn rule(iface: &'static str, member: &'static str) -> zbus::Result<MatchRule<'static>> {
    Ok(MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(iface)?.member(member)?.build())
}

impl Watcher {
    async fn run(mut self, mut controls: mpsc::UnboundedReceiver<Control>) -> zbus::Result<()> {
        let mut owners = MessageStream::for_match_rule(
            MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender("org.freedesktop.DBus")?
                .interface("org.freedesktop.DBus")?
                .member("NameOwnerChanged")?
                .arg0ns(ROOT_IFACE)?
                .build(),
            &self.conn,
            None,
        )
        .await?;
        let mut changes = MessageStream::for_match_rule(
            MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface(PROPS_IFACE)?
                .member("PropertiesChanged")?
                .path(MPRIS_PATH)?
                .build(),
            &self.conn,
            None,
        )
        .await?;
        let mut seeks =
            MessageStream::for_match_rule(rule(PLAYER_IFACE, "Seeked")?, &self.conn, None).await?;

        let names: Vec<String> = self
            .conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "ListNames",
                &(),
            )
            .await?
            .body()
            .deserialize()?;
        for name in names.into_iter().filter(|n| is_local_player(n)) {
            self.add(&name, None).await;
        }
        self.send_list();
        for name in self.players.keys().cloned().collect::<Vec<_>>() {
            self.report(&name, None).await;
        }

        loop {
            tokio::select! {
                Some(Ok(msg)) = owners.next() => {
                    let Ok((name, _old, new)) = msg.body().deserialize::<(String, String, String)>() else { continue };
                    if !is_local_player(&name) {
                        continue;
                    }
                    self.players.remove(&name);
                    if !new.is_empty() {
                        self.add(&name, Some(new)).await;
                    }
                    self.send_list();
                    if self.players.contains_key(&name) {
                        self.report(&name, None).await;
                    }
                }
                Some(Ok(msg)) = changes.next() => {
                    let sender = msg.header().sender().map(|s| s.to_string()).unwrap_or_default();
                    let Ok((iface, changed, invalidated)) =
                        msg.body().deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                    else { continue };
                    if iface != PLAYER_IFACE {
                        continue;
                    }
                    let Some(name) = self.by_unique(&sender) else { continue };
                    if let Some(p) = self.players.get_mut(&name) {
                        p.props.extend(changed);
                    }
                    if !invalidated.is_empty() {
                        self.reload(&name).await;
                    }
                    self.report(&name, None).await;
                }
                Some(Ok(msg)) = seeks.next() => {
                    let sender = msg.header().sender().map(|s| s.to_string()).unwrap_or_default();
                    if let Some(name) = self.by_unique(&sender) {
                        self.report(&name, None).await;
                    }
                }
                control = controls.recv() => match control {
                    Some(c) => self.control(c).await,
                    None => return Ok(()),
                },
            }
        }
    }

    fn by_unique(&self, unique: &str) -> Option<String> {
        self.players.iter().find(|(_, p)| p.unique == unique).map(|(n, _)| n.clone())
    }

    fn by_player(&self, player: &str) -> Option<String> {
        self.players.iter().find(|(_, p)| p.name == player).map(|(n, _)| n.clone())
    }

    fn send_list(&self) {
        (self.events)(Event::Players(self.players.values().map(|p| p.name.clone()).collect()));
    }

    async fn get_all(&self, bus: &str, iface: &str) -> zbus::Result<HashMap<String, OwnedValue>> {
        self.conn
            .call_method(Some(bus), MPRIS_PATH, Some(PROPS_IFACE), "GetAll", &(iface,))
            .await?
            .body()
            .deserialize()
    }

    async fn get(&self, bus: &str, iface: &str, prop: &str) -> zbus::Result<OwnedValue> {
        self.conn
            .call_method(Some(bus), MPRIS_PATH, Some(PROPS_IFACE), "Get", &(iface, prop))
            .await?
            .body()
            .deserialize()
    }

    async fn add(&mut self, bus: &str, unique: Option<String>) {
        let unique = match unique {
            Some(u) => u,
            None => match self
                .conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "GetNameOwner",
                    &(bus,),
                )
                .await
                .and_then(|m| m.body().deserialize::<String>())
            {
                Ok(u) => u,
                Err(_) => return,
            },
        };
        let identity = match self.get(bus, ROOT_IFACE, "Identity").await {
            Ok(v) => string(&v),
            Err(_) => String::new(),
        };
        let suffix = bus.trim_start_matches(MPRIS_PREFIX);
        let base = friendly_name(&identity, suffix);
        // Android keys players by app name: a second instance of one app is "Firefox (2)".
        let mut name = base.clone();
        let mut n = 1;
        while self.players.values().any(|p| p.name == name) {
            n += 1;
            name = format!("{base} ({n})");
        }
        let props = self.get_all(bus, PLAYER_IFACE).await.unwrap_or_default();
        self.players.insert(bus.to_string(), Player { unique, name, props });
    }

    async fn reload(&mut self, bus: &str) {
        if let Ok(props) = self.get_all(bus, PLAYER_IFACE).await
            && let Some(p) = self.players.get_mut(bus)
        {
            p.props = props;
        }
    }

    /// `sendMetadata`, with the position read now (it is not signalled).
    async fn report(&mut self, bus: &str, to: Option<String>) {
        let pos = self.get(bus, PLAYER_IFACE, "Position").await.ok().and_then(|v| int(&v));
        let Some(p) = self.players.get_mut(bus) else { return };
        if let Some(pos) = pos {
            p.props.insert("Position".into(), OwnedValue::from(pos));
        }
        (self.events)(Event::Changed(snapshot(&p.name, &p.props), to));
    }

    async fn call(&self, bus: &str, method: &str) {
        let _ = self.conn.call_method(Some(bus), MPRIS_PATH, Some(PLAYER_IFACE), method, &()).await;
    }

    async fn seek(&self, bus: &str, offset_micros: i64) {
        let _ =
            self.conn.call_method(Some(bus), MPRIS_PATH, Some(PLAYER_IFACE), "Seek", &(offset_micros,)).await;
    }

    async fn control(&mut self, control: Control) {
        match control {
            Control::Action(player, action) => {
                let Some(bus) = self.by_player(&player) else { return };
                match action.as_str() {
                    "Play" | "Pause" | "PlayPause" | "Next" | "Previous" | "Stop" => {
                        self.call(&bus, &action).await
                    }
                    "FastForward" => self.seek(&bus, SKIP_MICROS).await,
                    "Rewind" => self.seek(&bus, -SKIP_MICROS).await,
                    _ => {}
                }
            }
            Control::SetPosition(player, ms) => {
                let Some(bus) = self.by_player(&player) else { return };
                let micros = ms.saturating_mul(1000);
                let track = self.players.get(&bus).and_then(|p| metadata(&p.props).remove("mpris:trackid"));
                let path = track.and_then(|v| match &*v {
                    Value::ObjectPath(p) => Some(p.to_owned()),
                    Value::Str(s) => zbus::zvariant::ObjectPath::try_from(s.to_string()).ok(),
                    _ => None,
                });
                match path {
                    Some(path) => {
                        let _ = self
                            .conn
                            .call_method(
                                Some(bus.as_str()),
                                MPRIS_PATH,
                                Some(PLAYER_IFACE),
                                "SetPosition",
                                &(path, micros),
                            )
                            .await;
                    }
                    None => {
                        // No track id: seek by the difference instead.
                        let now = self
                            .get(&bus, PLAYER_IFACE, "Position")
                            .await
                            .ok()
                            .and_then(|v| int(&v))
                            .unwrap_or(0);
                        self.seek(&bus, micros - now).await;
                    }
                }
            }
            Control::SetVolume(player, volume) => {
                let Some(bus) = self.by_player(&player) else { return };
                let value = Value::from(f64::from(volume.clamp(0, 100)) / 100.0);
                let _ = self
                    .conn
                    .call_method(
                        Some(bus.as_str()),
                        MPRIS_PATH,
                        Some(PROPS_IFACE),
                        "Set",
                        &(PLAYER_IFACE, "Volume", value),
                    )
                    .await;
                self.reload(&bus).await;
                self.report(&bus, None).await;
            }
            Control::Seek(player, micros) => {
                if let Some(bus) = self.by_player(&player) {
                    self.seek(&bus, micros).await;
                }
            }
            Control::Refresh(player, to) => {
                if let Some(bus) = self.by_player(&player) {
                    self.report(&bus, to).await;
                }
            }
        }
    }
}

fn unwrap_variant<'a>(v: &'a Value<'a>) -> &'a Value<'a> {
    match v {
        Value::Value(inner) => unwrap_variant(inner),
        v => v,
    }
}

fn string(v: &Value<'_>) -> String {
    match unwrap_variant(v) {
        Value::Str(s) => s.to_string(),
        Value::ObjectPath(p) => p.to_string(),
        Value::Array(a) => {
            // `xesam:artist` is a list; Android takes the first non-empty name.
            a.iter().map(string).find(|s| !s.is_empty()).unwrap_or_default()
        }
        _ => String::new(),
    }
}

fn int(v: &Value<'_>) -> Option<i64> {
    match unwrap_variant(v) {
        Value::I64(n) => Some(*n),
        Value::U64(n) => i64::try_from(*n).ok(),
        Value::I32(n) => Some(i64::from(*n)),
        Value::U32(n) => Some(i64::from(*n)),
        Value::I16(n) => Some(i64::from(*n)),
        Value::U16(n) => Some(i64::from(*n)),
        Value::U8(n) => Some(i64::from(*n)),
        Value::F64(f) => Some(*f as i64),
        _ => None,
    }
}

fn float(v: &Value<'_>) -> Option<f64> {
    match unwrap_variant(v) {
        Value::F64(f) => Some(*f),
        v => int(v).map(|n| n as f64),
    }
}

fn boolean(props: &HashMap<String, OwnedValue>, key: &str) -> bool {
    props.get(key).is_some_and(|v| matches!(unwrap_variant(v), Value::Bool(true)))
}

fn metadata(props: &HashMap<String, OwnedValue>) -> HashMap<String, OwnedValue> {
    props
        .get("Metadata")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok())
        .unwrap_or_default()
}

/// `MprisReceiverPlayer`'s getters over MPRIS properties.
pub fn snapshot(name: &str, props: &HashMap<String, OwnedValue>) -> Snapshot {
    let meta = metadata(props);
    let text = |key: &str| meta.get(key).map(|v| string(v)).unwrap_or_default();
    let status = props.get("PlaybackStatus").map(|v| string(v)).unwrap_or_default();
    let is_playing = status == "Playing";
    let can_control = !props.contains_key("CanControl") || boolean(props, "CanControl");
    let rate = props.get("Rate").and_then(|v| float(v)).filter(|r| *r > 0.0).unwrap_or(1.0);
    Snapshot {
        name: name.to_string(),
        title: text("xesam:title"),
        artist: text("xesam:artist"),
        album: text("xesam:album"),
        is_playing,
        pos: props.get("Position").and_then(|v| int(v)).unwrap_or(0) / 1000,
        length: meta.get("mpris:length").and_then(|v| int(v)).unwrap_or(0) / 1000,
        // `canPlay` is true while playing and `canPause` while paused, as on Android.
        can_play: is_playing || (can_control && boolean(props, "CanPlay")),
        can_pause: status == "Paused" || (can_control && boolean(props, "CanPause")),
        can_go_previous: can_control && boolean(props, "CanGoPrevious"),
        can_go_next: can_control && boolean(props, "CanGoNext"),
        can_seek: can_control && boolean(props, "CanSeek"),
        rate,
        volume: props
            .get("Volume")
            .and_then(|v| float(v))
            .map_or(-1, |v| (v.clamp(0.0, 1.0) * 100.0).round() as i32),
        art_url: text("mpris:artUrl"),
    }
}

/// A player's name as people know it: "Firefox", not "Mozilla org.mozilla.firefox" or
/// "firefox.instance_1_295".
pub fn friendly_name(identity: &str, bus_suffix: &str) -> String {
    let cap = |w: &str| {
        let mut c = w.chars();
        c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
    };
    let identity = identity.trim();
    // An app id (reverse DNS) in the identity: its last part is the app.
    if let Some(id) = identity.split_whitespace().find(|w| w.matches('.').count() >= 2) {
        return cap(id.rsplit('.').next().unwrap_or(id));
    }
    if !identity.is_empty() {
        return identity.to_string();
    }
    cap(bus_suffix.split(".instance").next().unwrap_or(bus_suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_kde_connect_shows_for_other_devices_are_not_forwarded() {
        assert!(is_local_player("org.mpris.MediaPlayer2.vlc"));
        assert!(!is_local_player("org.mpris.MediaPlayer2.kdeconnect.mpris_7d23_Phone_calls"));
        assert!(!is_local_player("org.mpris.MediaPlayer2.playerctld"), "a mirror of the others");
        assert_eq!(friendly_name("Mozilla org.mozilla.firefox", "firefox.instance_1_295"), "Firefox");
        assert_eq!(friendly_name("", "chromium.instance1234"), "Chromium");
        assert_eq!(friendly_name("Spotify", "spotify"), "Spotify");
        assert_eq!(friendly_name("mpv Media Player", "mpv"), "mpv Media Player");
        assert!(!is_local_player("org.freedesktop.Notifications"));
    }
    use zbus::zvariant::{Array, Dict, Signature};

    fn ov(v: Value<'_>) -> OwnedValue {
        v.try_to_owned().unwrap()
    }

    #[test]
    fn snapshot_reads_mpris_properties() {
        let mut meta = Dict::new(&Signature::Str, &Signature::Variant);
        meta.append(Value::from("xesam:title"), Value::new(Value::from("Song"))).unwrap();
        let artists = Array::from(vec!["", "Band", "Other"]);
        meta.append(Value::from("xesam:artist"), Value::new(Value::Array(artists))).unwrap();
        meta.append(Value::from("mpris:length"), Value::new(Value::I64(185_000_000))).unwrap();
        meta.append(Value::from("mpris:artUrl"), Value::new(Value::from("file:///tmp/a.png"))).unwrap();
        let mut props = HashMap::new();
        props.insert("Metadata".to_string(), ov(Value::Dict(meta)));
        props.insert("PlaybackStatus".to_string(), ov(Value::from("Paused")));
        props.insert("Position".to_string(), ov(Value::I64(42_500_000)));
        props.insert("CanPlay".to_string(), ov(Value::Bool(true)));
        props.insert("CanPause".to_string(), ov(Value::Bool(false)));
        props.insert("CanGoNext".to_string(), ov(Value::Bool(true)));
        props.insert("Volume".to_string(), ov(Value::F64(0.456)));
        props.insert("Rate".to_string(), ov(Value::F64(0.0)));
        let s = snapshot("VLC", &props);
        assert_eq!(s.title, "Song");
        assert_eq!(s.artist, "Band");
        assert_eq!(s.album, "");
        assert_eq!(s.length, 185_000);
        assert_eq!(s.pos, 42_500);
        assert!(!s.is_playing);
        assert!(s.can_play);
        assert!(s.can_pause, "paused players can always pause, as on Android");
        assert!(s.can_go_next && !s.can_go_previous && !s.can_seek);
        assert_eq!(s.volume, 46);
        assert_eq!(s.rate, 1.0);
        assert_eq!(s.art_url, "file:///tmp/a.png");
    }

    #[test]
    fn snapshot_without_properties() {
        let s = snapshot("x", &HashMap::new());
        assert_eq!(s.volume, -1);
        assert!(!s.can_play && !s.can_pause && !s.is_playing);
        assert_eq!(s.rate, 1.0);
    }
}
