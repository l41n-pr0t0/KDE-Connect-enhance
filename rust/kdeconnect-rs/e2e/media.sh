#!/bin/bash
# End-to-end run of media control and system volume:
# - against a real KDE Connect desktop (kdeconnectd): we control its media player and its
#   PulseAudio sinks, it controls ours, and a video paused after playing gives a "continue
#   watching" link at the right time;
# - between two kdeconnect-rs clients: album art is sent as a payload and lands in the cache.
#
# Media players are examples/fake_player.rs on separate session buses: one on the desktop's,
# one on each client's own.
#
# Needs kdeconnectd and PulseAudio with sinks "speakers" and "hdmi" on the session bus in
# $DBUS_SESSION_BUS_ADDRESS, kdeconnect-cli, gdbus, pactl, dbus-launch, python3, and
# `cargo build --release --examples` done. Start kdeconnectd afresh before each run: desktop
# 23.08 stops answering sink-list requests once a device that had its volume plugin loaded goes
# away. Usage: e2e/media.sh <this machine's LAN IP>
set -euo pipefail
IP=${1:?usage: $0 <lan-ip>}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN=$ROOT/target/release/kdeconnect-rs
PLAYER=$ROOT/target/release/examples/fake_player
WORK=$(mktemp -d)
PIDS=()
BUSES=()
cleanup() {
  for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
  for b in "${BUSES[@]}"; do kill "$b" 2>/dev/null || true; done
  rm -rf "$WORK"
}
trap cleanup EXIT
fail() { echo "FAIL: $*"; for f in "$WORK"/*/out "$WORK"/*/err "$WORK"/*.out; do echo "== $f"; cat "$f"; done; exit 1; }
expect() { grep -q -- "$2" "$WORK/$1/out" || fail "$1 has no '$2'"; echo "ok: $2"; }
expect_player() { grep -q -- "$2" "$WORK/$1.out" || fail "player $1 got no '$2'"; echo "ok: $1 got $2"; }

# start NAME [args]: a client on a session bus of its own, with a fifo and logs in $WORK/NAME
start() {
  local n=$1; shift
  mkdir -p "$WORK/$n"; mkfifo "$WORK/$n/in"
  local env; env=$(dbus-launch --sh-syntax)
  BUSES+=("$(sed -n "s/^DBUS_SESSION_BUS_PID=\([0-9]*\);/\1/p" <<<"$env")")
  sed -n "s/^DBUS_SESSION_BUS_ADDRESS='\(.*\)';/\1/p" <<<"$env" >"$WORK/$n/bus"
  (export DBUS_SESSION_BUS_ADDRESS XDG_CACHE_HOME=$WORK/$n/cache; DBUS_SESSION_BUS_ADDRESS=$(cat "$WORK/$n/bus")
   exec 3<>"$WORK/$n/in"; exec "$BIN" --config "$WORK/$n/cfg" --name "$n" --downloads "$WORK/$n/dl" "$@" <&3 \
     >"$WORK/$n/out" 2>"$WORK/$n/err") & PIDS+=($!)
}
# player NAME IDENTITY BUSFILE|- [art]: a fake player on a client's bus (- for the desktop's)
player() {
  local n=$1 id=$2 bus=$3; shift 3
  (if [ "$bus" != - ]; then export DBUS_SESSION_BUS_ADDRESS; DBUS_SESSION_BUS_ADDRESS=$(cat "$bus"); fi
   exec "$PLAYER" "$n" "$id" "$@" >"$WORK/$n.out" 2>&1) & PIDS+=($!)
  sleep 1
}
say() { echo "$2" >"$WORK/$1/in"; sleep 1; }

# --- Against the desktop --------------------------------------------------------------------
FAKE_URL="https://www.youtube.com/watch?v=ovX5G0O5ZvA" player desk "Desk Player" -
head -c 70000 /dev/urandom >"$WORK/cover art.jpg"
start rust --peer "$IP"
sleep 1
player rust "Rust Player" "$WORK/rust/bus" "$WORK/cover art.jpg"
expect rust '^media-players \["Rust Player"\]'
ME=$(awk '/^ready/{print $2}' "$WORK/rust/out")
kdeconnect-cli --refresh; sleep 4
expect rust "^connected "
PEER=$(awk '/^connected/{print $2; exit}' "$WORK/rust/out")
kdeconnect-cli -d "$ME" --pair; sleep 1
say rust "accept $PEER"; sleep 2
expect rust "^paired $PEER"

# We control the desktop's player (MprisPlugin).
expect rust "^mpris-players $PEER \[\"Desk Player\"\]"
expect rust "^mpris $PEER \"Desk Player\" playing=false title=\"Track 1\" artist=\"Fake Band\""
say rust "mpris $PEER play"
expect_player desk "call Play"
expect rust "^mpris $PEER \"Desk Player\" playing=true"
say rust "mpris $PEER next Desk Player"
expect_player desk "call Next"
expect rust "title=\"Track 2\""
say rust "mpris $PEER volume 30"
expect_player desk "set Volume 0.3"
say rust "mpris $PEER seek -"
expect_player desk "call Seek -10000000"
say rust "mpris $PEER shuffle on"
expect_player desk "set Shuffle true"
say rust "mpris $PEER loop Playlist"
expect_player desk "set LoopStatus Playlist"
# Continue watching: played for over 5 seconds, then paused, gives the link at the position.
sleep 5
say rust "mpris $PEER pause"
expect_player desk "call Pause"
sleep 1
expect rust "^mpris-continue-watching $PEER \"Desk Player\" title=\"Track 2\" \"https://www.youtube.com/watch?v=ovX5G0O5ZvA&t="
say rust "mpris $PEER play-pause Nobody"
expect rust '^error no player "Nobody"'

# We control the desktop's volume (SystemVolumePlugin).
expect rust "^volume-sinks $PEER \[\"speakers\",\"hdmi\"\]"
expect rust "^volume-sink $PEER \"speakers\" volume=.* default=true description=\"Speakers\""
say rust "volume $PEER set 32768 hdmi"
pactl get-sink-volume hdmi | grep -q "32768 /  50%" || fail "hdmi volume not 50%"
echo "ok: desktop's hdmi sink at 50%"
say rust "volume $PEER mute"
pactl get-sink-mute speakers | grep -q yes || fail "speakers not muted"
echo "ok: desktop's default sink muted"
say rust "volume $PEER unmute Speakers"
pactl get-sink-mute speakers | grep -q no || fail "speakers still muted"
say rust "volume $PEER default hdmi"
[ "$(pactl get-default-sink)" = hdmi ] || fail "default sink not hdmi"
echo "ok: desktop's default sink is hdmi"
expect rust "^volume-sink $PEER \"hdmi\" volume=32768 max=65536 muted=false default=true"
say rust "volume $PEER default speakers"

# The desktop controls our player (MprisReceiverPlugin).
D=/modules/kdeconnect/devices/$ME/mprisremote
I=org.kde.kdeconnect.device.mprisremote
remote() { gdbus call --session --dest org.kde.kdeconnect --object-path "$D" "$@"; sleep 1; }
remote --method org.freedesktop.DBus.Properties.Get $I playerList | grep -q "Rust Player" || fail "desktop has no Rust Player"
echo "ok: desktop lists Rust Player"
remote --method org.freedesktop.DBus.Properties.Get $I title | grep -q "Track 1" || fail "desktop has no title"
remote --method $I.sendAction PlayPause >/dev/null
expect_player rust "call PlayPause"
remote --method org.freedesktop.DBus.Properties.Get $I isPlaying | grep -q true || fail "desktop does not see it playing"
echo "ok: desktop sees Rust Player playing"
remote --method $I.sendAction Next >/dev/null
expect_player rust "call Next"
remote --method org.freedesktop.DBus.Properties.Get $I title | grep -q "Track 2" || fail "desktop has no new title"
echo "ok: desktop sees the next track"
remote --method $I.seek 5000000 >/dev/null
expect_player rust "call Seek 5000000"
remote --method org.freedesktop.DBus.Properties.Set $I volume "<70>" >/dev/null
expect_player rust "set Volume 0.7"
remote --method org.freedesktop.DBus.Properties.Get $I volume | grep -q 70 || fail "desktop volume not 70"
remote --method org.freedesktop.DBus.Properties.Set $I position "<90000>" >/dev/null
expect_player rust "call SetPosition /fake/track2 90000000"
# A player that goes away leaves the desktop's list.
player late "Late Player" "$WORK/rust/bus"
sleep 1
remote --method org.freedesktop.DBus.Properties.Get $I playerList | grep -q "Late Player" || fail "no Late Player"
echo "ok: desktop sees a new player"
pkill -f "fake_player late" || true
sleep 2
remote --method org.freedesktop.DBus.Properties.Get $I playerList | grep -q "Late Player" && fail "Late Player stays"
echo "ok: desktop drops a player that quit"

# --- Between two clients: album art ---------------------------------------------------------
start phone
sleep 1
python3 - "$WORK/phone/out" <<'PY'
import json, socket, sys
dev, port = open(sys.argv[1]).readline().split()[1:3]
np = {"id": 0, "type": "kdeconnect.identity", "body": {"deviceId": dev, "deviceName": "phone", "deviceType": "phone",
      "protocolVersion": 8, "tcpPort": int(port.split("=")[1]), "incomingCapabilities": [], "outgoingCapabilities": []}}
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
s.bind(("127.0.0.2", 0)); s.sendto((json.dumps(np) + "\n").encode(), ("127.255.255.255", 1716))
PY
sleep 3
PHONE=$(awk '/^ready/{print $2}' "$WORK/phone/out")
grep -q "^connected $PHONE" "$WORK/rust/out" || fail "rust did not reach phone"
say phone "pair $ME"
say rust "accept $PHONE"
sleep 2
expect phone "^paired $ME"
expect phone "^mpris-players $ME \[\"Rust Player\"\]"
expect phone "^mpris $ME \"Rust Player\" .* art=\"file://.*cover%20art.jpg\""
say phone "mpris $ME art"
sleep 1
expect phone "^mpris-art \"Rust Player\" \"file://"
ART=$(awk -F'"' '/^mpris-art /{print $6}' "$WORK/phone/out")
cmp "$ART" "$WORK/cover art.jpg" || fail "album art differs"
echo "ok: album art arrived intact"
rm -f "$ART"
say phone "mpris $ME pause"
expect_player rust "call Pause"
echo "all media checks passed"
