//! Media on Windows: one player, "Windows", whose controls press the media keys, which Spotify,
//! browsers and most players obey. No titles or volume: those need the Windows media API.

use klink_protocol::NetworkPacket;

use crate::media::{PACKET_TYPE_MPRIS, PACKET_TYPE_MPRIS_REQUEST, player_list_packet};
use crate::more::{Out, Plugin, Target};

const PLAYER: &str = "Windows";

/// The virtual key for a phone's media action: VK_MEDIA_PLAY_PAUSE, _NEXT_TRACK, _PREV_TRACK, _STOP.
pub fn media_key(action: &str) -> Option<u32> {
    Some(match action {
        "Play" | "Pause" | "PlayPause" => 0xB3,
        "Next" => 0xB0,
        "Previous" => 0xB1,
        "Stop" => 0xB2,
        _ => return None,
    })
}

/// What the phone needs to show the player's buttons.
fn now_playing() -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_MPRIS);
    np.set_string("player", PLAYER);
    for k in ["canPlay", "canPause", "canGoNext", "canGoPrevious"] {
        np.set_boolean(k, true);
    }
    np
}

#[cfg(windows)]
fn press(vk: u32) -> Result<(), String> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let mut e = Enigo::new(&Settings::default()).map_err(|e| e.to_string())?;
    e.key(Key::Other(vk), Direction::Click).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn press(_vk: u32) -> Result<(), String> {
    Err("media keys are pressed on Windows only".into())
}

#[derive(Default)]
struct MediaKeys;

impl Plugin for MediaKeys {
    fn incoming(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MPRIS_REQUEST]
    }
    fn outgoing(&self) -> &'static [&'static str] {
        &[PACKET_TYPE_MPRIS]
    }
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        vec![player_list_packet(&[PLAYER.to_string()])]
    }
    fn packet(&mut self, _device: &str, np: &NetworkPacket) -> Out {
        if np.get_boolean("requestPlayerList", false) {
            return Out::send(player_list_packet(&[PLAYER.to_string()]));
        }
        if let Some(vk) = media_key(&np.get_string("action", "")) {
            if let Err(e) = press(vk) {
                eprintln!("media key: {e}");
            }
            return Out::default();
        }
        if np.get_boolean("requestNowPlaying", false) {
            return Out::send(now_playing());
        }
        Out::default()
    }
    fn command(&mut self, _w: &str, _rest: &str) -> Option<Result<(Target, Out), String>> {
        None
    }
    fn usage(&self) -> &'static [&'static str] {
        &[]
    }
}

pub fn plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(MediaKeys)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_actions_are_media_keys() {
        assert_eq!(media_key("PlayPause"), Some(0xB3));
        assert_eq!(media_key("Pause"), Some(0xB3));
        assert_eq!(media_key("Next"), Some(0xB0));
        assert_eq!(media_key("Previous"), Some(0xB1));
        assert_eq!(media_key("Seek"), None);
        let mut p = MediaKeys;
        let mut ask = NetworkPacket::new(PACKET_TYPE_MPRIS_REQUEST);
        ask.set_boolean("requestPlayerList", true);
        assert_eq!(p.packet("d", &ask).send[0].get_string_list("playerList"), Some(vec![PLAYER.to_string()]));
        let mut ask = NetworkPacket::new(PACKET_TYPE_MPRIS_REQUEST);
        ask.set_string("player", PLAYER);
        ask.set_boolean("requestNowPlaying", true);
        assert!(p.packet("d", &ask).send[0].get_boolean("canGoNext", false));
    }
}
