//! This computer's media players on Windows, for the MPRIS receiver plugin: the media sessions
//! behind Windows' own media flyout (Spotify, browsers, most players), read and controlled as
//! [crate::mprisbus] does on Linux, with the same events and controls.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::Digest;
use tokio::sync::mpsc;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::core::Result;

use crate::mprisbus::{Control, Event, Snapshot};

/// How often the players are read. shortcut: polled, so a change shows within a second; use the
/// sessions' change events if that is too slow.
const POLL: Duration = Duration::from_secs(1);
/// How far `FastForward` and `Rewind` jump, in milliseconds.
const SKIP: i64 = 10_000;
/// A position this far (ms) from where playing on would be is a seek.
const SEEKED: i64 = 2_000;
const MAX_ART: u64 = 8 * 1024 * 1024;

/// "Spotify" from `Spotify.exe`, `SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify` and the like.
fn friendly_name(app_id: &str) -> String {
    let name = match app_id.rsplit_once('!') {
        // A packaged app's entry is often just "App": its package says more.
        Some((package, "App")) => {
            let package = package.split('_').next().unwrap_or(package);
            package.rsplit('.').next().unwrap_or(package)
        }
        Some((_, entry)) => entry,
        None => app_id,
    };
    let name = name.rsplit('\\').next().unwrap_or(name);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    if name.is_empty() { "Windows".into() } else { name.into() }
}

/// The sessions with the names the phone sees: a second one of an app is "Spotify (2)".
fn sessions() -> Result<Vec<(String, Session)>> {
    let mut out: Vec<(String, Session)> = Vec::new();
    for s in Manager::RequestAsync()?.join()?.GetSessions()? {
        let base = friendly_name(&s.SourceAppUserModelId()?.to_string());
        let mut name = base.clone();
        let mut n = 1;
        while out.iter().any(|(o, _)| *o == name) {
            n += 1;
            name = format!("{base} ({n})");
        }
        out.push((name, s));
    }
    Ok(out)
}

/// The track's picture as a file, kept in the temporary folder, as a `file://` address.
fn art(p: &Properties, key: &str) -> Option<String> {
    let hash: String = sha2::Sha256::digest(key).iter().take(16).map(|b| format!("{b:02x}")).collect();
    let path: PathBuf = std::env::temp_dir().join("knit-art").join(hash);
    if !path.exists() {
        let stream = p.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
        let size = stream.Size().ok().filter(|s| (1..=MAX_ART).contains(s))? as u32;
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let got = reader.LoadAsync(size).ok()?.join().ok()?;
        let mut bytes = vec![0; got as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    let path = path.to_string_lossy().replace('\\', "/").replace('%', "%25").replace(' ', "%20");
    Some(format!("file:///{path}"))
}

/// 100 ns units to milliseconds.
fn ms(ticks: i64) -> i64 {
    ticks / 10_000
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Windows counts time from 1601.
fn unix_ms(universal: i64) -> i64 {
    ms(universal) - 11_644_473_600_000
}

/// Where a playing track is now, from where it was at `updated`.
fn position(pos: i64, updated: i64, now: i64, playing: bool, rate: f64, length: i64) -> i64 {
    // Players that never say when they updated leave the year 1601.
    let since = if playing && updated > 0 { (now - updated).max(0) } else { 0 };
    let pos = pos + (since as f64 * rate) as i64;
    if length > 0 { pos.clamp(0, length) } else { pos.max(0) }
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|s| s == Status::Playing)
}

fn read(name: &str, s: &Session) -> Result<Snapshot> {
    let p = s.TryGetMediaPropertiesAsync()?.join()?;
    let info = s.GetPlaybackInfo()?;
    let can = info.Controls()?;
    let time = s.GetTimelineProperties()?;
    let playing = info.PlaybackStatus()? == Status::Playing;
    let rate = info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.0);
    let start = ms(time.StartTime()?.Duration);
    let length = (ms(time.EndTime()?.Duration) - start).max(0);
    let updated = unix_ms(time.LastUpdatedTime()?.UniversalTime);
    let pos = ms(time.Position()?.Duration) - start;
    let (title, artist) = (p.Title()?.to_string(), p.Artist()?.to_string());
    let album = p.AlbumTitle()?.to_string();
    let toggle = can.IsPlayPauseToggleEnabled()?;
    Ok(Snapshot {
        art_url: art(&p, &format!("{name}\n{title}\n{artist}\n{album}")).unwrap_or_default(),
        name: name.into(),
        title,
        artist,
        album,
        is_playing: playing,
        pos: position(pos, updated, now_ms(), playing, rate, length),
        length,
        can_play: can.IsPlayEnabled()? || toggle,
        can_pause: can.IsPauseEnabled()? || toggle,
        can_go_previous: can.IsPreviousEnabled()?,
        can_go_next: can.IsNextEnabled()?,
        can_seek: can.IsPlaybackPositionEnabled()?,
        rate,
        volume: -1, // Windows sessions have none; the computer's own volume is LocalSinks'.
    })
}

/// Whether [b], read `after` ms later than [a], is more than the same track playing on.
fn changed(a: &Snapshot, b: &Snapshot, after: i64) -> bool {
    let expected = if a.is_playing { a.pos + (after as f64 * a.rate) as i64 } else { a.pos };
    (b.pos - expected).abs() > SEEKED || Snapshot { pos: 0, ..a.clone() } != Snapshot { pos: 0, ..b.clone() }
}

fn seek_to(s: &Session, to: i64) -> Result<bool> {
    let start = s.GetTimelineProperties()?.StartTime()?.Duration;
    s.TryChangePlaybackPositionAsync(start.saturating_add(to.max(0).saturating_mul(10_000)))?.join()
}

fn action(name: &str, s: &Session, action: &str) -> Result<bool> {
    match action {
        "Play" => s.TryPlayAsync()?.join(),
        "Pause" => s.TryPauseAsync()?.join(),
        "PlayPause" => s.TryTogglePlayPauseAsync()?.join(),
        "Next" => s.TrySkipNextAsync()?.join(),
        "Previous" => s.TrySkipPreviousAsync()?.join(),
        "Stop" => s.TryStopAsync()?.join(),
        "FastForward" => seek_to(s, read(name, s)?.pos + SKIP),
        "Rewind" => seek_to(s, read(name, s)?.pos - SKIP),
        _ => Ok(false),
    }
}

struct Watcher<F> {
    names: Vec<String>,
    /// What was last reported, and when (unix ms).
    seen: Vec<(Snapshot, i64)>,
    events: F,
}

impl<F: Fn(Event)> Watcher<F> {
    fn report(&mut self, s: Snapshot, to: Option<String>) {
        self.seen.retain(|(o, _)| o.name != s.name);
        self.seen.push((s.clone(), now_ms()));
        (self.events)(Event::Changed(s, to));
    }

    fn poll(&mut self) -> Result<()> {
        let list = sessions()?;
        let names: Vec<String> = list.iter().map(|(n, _)| n.clone()).collect();
        if names != self.names {
            self.seen.retain(|(s, _)| names.contains(&s.name));
            self.names = names.clone();
            (self.events)(Event::Players(names));
        }
        for (name, s) in &list {
            // A player may close while it is read.
            let Ok(now) = read(name, s) else { continue };
            let old = self.seen.iter().find(|(o, _)| o.name == *name);
            if old.is_none_or(|(o, at)| changed(o, &now, now_ms() - at)) {
                self.report(now, None);
            }
        }
        Ok(())
    }

    fn control(&mut self, c: Control) -> Result<()> {
        let (Control::Action(name, _)
        | Control::SetPosition(name, _)
        | Control::SetVolume(name, _)
        | Control::Seek(name, _)
        | Control::Refresh(name, _)) = &c;
        let name = name.clone();
        let Some((_, s)) = sessions()?.into_iter().find(|(n, _)| *n == name) else { return Ok(()) };
        match c {
            Control::Action(_, a) => action(&name, &s, &a).map(drop),
            Control::SetPosition(_, to) => seek_to(&s, to).map(drop),
            Control::Seek(_, micros) => seek_to(&s, read(&name, &s)?.pos + micros / 1000).map(drop),
            Control::SetVolume(..) => Ok(()),
            Control::Refresh(_, to) => {
                let now = read(&name, &s)?;
                self.report(now, to);
                Ok(())
            }
        }
    }
}

/// Starts watching the players, on a thread of its own as Windows' calls block.
pub fn spawn(events: impl Fn(Event) + Send + Sync + 'static) -> mpsc::UnboundedSender<Control> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let runtime = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        if let Err(e) = Manager::RequestAsync().and_then(|m| m.join()) {
            events(Event::Unavailable(e.to_string()));
            while rx.blocking_recv().is_some() {}
            return;
        }
        let mut w = Watcher { names: Vec::new(), seen: Vec::new(), events };
        let mut wait = Duration::ZERO;
        loop {
            match runtime.block_on(async { tokio::time::timeout(wait, rx.recv()).await }) {
                Ok(Some(c)) => {
                    if let Err(e) = w.control(c) {
                        eprintln!("media: {e}");
                    }
                    // Show what the press did soon.
                    wait = Duration::from_millis(250);
                }
                Ok(None) => return,
                Err(_) => {
                    if let Err(e) = w.poll() {
                        eprintln!("media: {e}");
                    }
                    wait = POLL;
                }
            }
        }
    });
    tx
}

/// Pauses every playing player except those in [skip], for a call, and returns their names.
pub async fn pause_playing(skip: &[String]) -> std::result::Result<Vec<String>, String> {
    let skip = skip.to_vec();
    let pause = move || -> Result<Vec<String>> {
        let mut paused = Vec::new();
        for (name, s) in sessions()? {
            if !skip.contains(&name) && is_playing(&s) && s.TryPauseAsync()?.join()? {
                paused.push(name);
            }
        }
        Ok(paused)
    };
    tokio::task::spawn_blocking(pause).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// Resumes the players [pause_playing] paused.
pub async fn resume(names: &[String]) -> std::result::Result<(), String> {
    let names = names.to_vec();
    let play = move || -> Result<()> {
        for (name, s) in sessions()? {
            if names.contains(&name) {
                s.TryPlayAsync()?.join()?;
            }
        }
        Ok(())
    };
    tokio::task::spawn_blocking(play).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_have_readable_names() {
        assert_eq!(friendly_name("Spotify.exe"), "Spotify");
        assert_eq!(friendly_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(friendly_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!App"), "ZuneMusic");
        assert_eq!(friendly_name("MSEdge"), "MSEdge");
        assert_eq!(friendly_name(""), "Windows");
    }

    #[test]
    fn position_runs_on_only_while_playing() {
        assert_eq!(position(1_000, 5_000, 8_000, true, 1.0, 60_000), 4_000);
        assert_eq!(position(1_000, 5_000, 8_000, false, 1.0, 60_000), 1_000);
        assert_eq!(position(59_000, 5_000, 8_000, true, 1.0, 60_000), 60_000);
        assert_eq!(position(1_000, unix_ms(0), 8_000, true, 1.0, 0), 1_000, "never updated");
    }

    #[test]
    fn playing_on_is_no_change_but_a_seek_or_a_new_track_is() {
        let a = Snapshot { title: "One".into(), is_playing: true, rate: 1.0, pos: 1_000, ..Default::default() };
        assert!(!changed(&a, &Snapshot { pos: 2_050, ..a.clone() }, 1_000));
        assert!(changed(&a, &Snapshot { pos: 30_000, ..a.clone() }, 1_000));
        assert!(changed(&a, &Snapshot { title: "Two".into(), pos: 2_000, ..a.clone() }, 1_000));
        assert!(changed(&a, &Snapshot { is_playing: false, pos: 2_000, ..a.clone() }, 1_000));
    }
}
