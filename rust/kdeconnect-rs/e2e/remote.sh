#!/bin/bash
# End-to-end run of the phone-side remote controls against a real KDE Connect desktop
# (kdeconnectd) on the same machine: run commands, the touchpad and keyboard (mousepad), the TV
# remote keys, and the desktop's remote keyboard typing here with echoes.
#
# Needs kdeconnectd running on an X display (QT_QPA_PLATFORM=xcb, e.g. Xvfb) with that display in
# $DISPLAY and its session bus in $DBUS_SESSION_BUS_ADDRESS, plus kdeconnect-cli, gdbus, xdotool,
# xev and the release build (cargo build --release).
# Usage: e2e/remote.sh <this machine's LAN IP>
set -euo pipefail
IP=${1:?usage: $0 <lan-ip>}
BIN=$(cd "$(dirname "$0")/.." && pwd)/target/release/kdeconnect-rs
WORK=$(mktemp -d)
mkfifo "$WORK/in"
exec 3<>"$WORK/in"
"$BIN" --config "$WORK/cfg" --name "Rust Remote E2E" --peer "$IP" --downloads "$WORK/dl" --input x11 \
  <&3 >"$WORK/out" 2>"$WORK/err" &
PID=$!
XEV=
cleanup() {
  echo quit >&3; wait $PID || true
  [ -n "$XEV" ] && kill "$XEV" 2>/dev/null
  [ -n "${ME:-}" ] && rm -rf "$HOME/.config/kdeconnect/$ME"
  rm -rf "$WORK"
}
trap cleanup EXIT
send() { echo "$*" >&3; sleep 1; }
expect() { grep -q -- "$1" "$WORK/out" || { echo "FAIL: no '$1'"; cat "$WORK/out" "$WORK/err"; exit 1; }; echo "ok: $1"; }
fail() { echo "FAIL: $*"; cat "$WORK/out" "$WORK/err"; exit 1; }

sleep 2
ME=$(awk '/^ready/{print $2}' "$WORK/out")
# The desktop's commands for this device, before it loads its plugins for us.
CFG="$HOME/.config/kdeconnect/$ME/kdeconnect_runcommand"
mkdir -p "$CFG"
printf '[General]\ncommands="@ByteArray({\\"c1\\":{\\"name\\":\\"Touch marker\\",\\"command\\":\\"touch %s/marker\\"},\\"c0\\":{\\"name\\":\\"another one\\",\\"command\\":\\"true\\"}})"\n' \
  "$WORK" > "$CFG/config"
kdeconnect-cli --refresh; sleep 4
expect "^connected "
PEER=$(awk '/^connected/{print $2; exit}' "$WORK/out")
kdeconnect-cli -d "$ME" --pair; sleep 1
expect "^pair-request $PEER"
send accept "$PEER"
sleep 2
expect "^paired $PEER"

# Run command: the list arrives when the plugin loads, sorted by name; run one by name.
expect "^commands $PEER can-add=true \[{\"key\":\"c0\",\"name\":\"another one\".*{\"key\":\"c1\",\"name\":\"Touch marker\""
send run "$PEER" "touch marker"
sleep 1
[ -e "$WORK/marker" ] && echo "ok: the desktop ran the command" || fail "marker not created"
rm -f "$WORK/marker"
send run "$PEER" c1
sleep 1
[ -e "$WORK/marker" ] && echo "ok: run by key" || fail "marker not created by key"
send commands "$PEER"
[ "$(grep -c "^commands $PEER" "$WORK/out")" -ge 2 ] && echo "ok: list asked again"

# Mousepad: the desktop moves this display's pointer, clicks and types into a window here.
expect "^keyboard-state $PEER on"
xdotool mousemove 100 100; sleep 0.5
send mouse "$PEER" move 50 30
eval "$(xdotool getmouselocation --shell)"
[ "$X" -gt 120 ] && [ "$Y" -gt 110 ] && echo "ok: pointer moved to $X,$Y" || fail "pointer at $X,$Y"
xev -geometry 400x300+300+200 >"$WORK/xev.log" 2>&1 & XEV=$!
sleep 1
WIN=$(xdotool search --name "Event Tester" | head -1)
xdotool windowfocus "$WIN"; xdotool mousemove 500 350; sleep 0.5
send mouse "$PEER" click
grep -q "ButtonPress event.*" "$WORK/xev.log" && grep -A3 "ButtonPress" "$WORK/xev.log" | grep -q "button 1" \
  && echo "ok: left click" || fail "no left click"
send mouse "$PEER" right-click
grep -A3 "ButtonPress" "$WORK/xev.log" | grep -q "button 3" && echo "ok: right click" || fail "no right click"
send mouse "$PEER" scroll 0 -5
grep -A3 "ButtonPress" "$WORK/xev.log" | grep -qE "button (4|5)" && echo "ok: scroll" || fail "no scroll"
send type "$PEER" "hi Z"
for k in "(keysym 0x68, h)" "(keysym 0x69, i)" "(keysym 0x20, space)" "(keysym 0x5a, Z)"; do
  grep -qF "$k" "$WORK/xev.log" || fail "typing: no $k"
done
echo "ok: typed text"
send key "$PEER" ctrl+a
grep -qF "Control_L" "$WORK/xev.log" && echo "ok: ctrl+a" || fail "no ctrl"
send key "$PEER" f5
grep -qF "(keysym 0xffc2, F5)" "$WORK/xev.log" && echo "ok: F5" || fail "no F5"
send tv "$PEER" left
grep -qF "(keysym 0xff51, Left)" "$WORK/xev.log" && echo "ok: TV left" || fail "no Left"
send tv "$PEER" select
grep -qF "(keysym 0xff0d, Return)" "$WORK/xev.log" && echo "ok: TV select" || fail "no Return"

# Remote keyboard: the desktop types here, and we echo each key back.
DEV=/modules/kdeconnect/devices/$ME/remotekeyboard
gdbus call --session --dest org.kde.kdeconnect --object-path "$DEV" \
  --method org.freedesktop.DBus.Properties.Get org.kde.kdeconnect.device.remotekeyboard remoteState | grep -q true \
  && echo "ok: desktop sees our keyboard" || fail "remoteState is not true"
timeout 5 gdbus monitor --session --dest org.kde.kdeconnect --object-path "$DEV" >"$WORK/mon" 2>&1 &
MON=$!
sleep 1
: >"$WORK/xev.log.before"; cp "$WORK/xev.log" "$WORK/xev.log.before"
gdbus call --session --dest org.kde.kdeconnect --object-path "$DEV" \
  --method org.kde.kdeconnect.device.remotekeyboard.sendKeyPress "q" 0 false false false true >/dev/null
sleep 1
gdbus call --session --dest org.kde.kdeconnect --object-path "$DEV" \
  --method org.kde.kdeconnect.device.remotekeyboard.sendKeyPress "" 12 false false false true >/dev/null
sleep 1
wait $MON || true
expect "^input $PEER x11 key \"q\""
NEW=$(diff "$WORK/xev.log.before" "$WORK/xev.log" || true)
grep -qF "(keysym 0x71, q)" <<<"$NEW" && echo "ok: remote keyboard typed q" || fail "q not typed"
grep -q "keyPressReceived ('q', 0" "$WORK/mon" && echo "ok: desktop got the echo of q" || { cat "$WORK/mon"; fail "no echo of q"; }
grep -q "keyPressReceived ('', 12" "$WORK/mon" && echo "ok: desktop got the echo of Return" || { cat "$WORK/mon"; fail "no echo"; }

send run-stop "$PEER"
expect "^ok run-stop $PEER"
echo "all remote checks passed"
