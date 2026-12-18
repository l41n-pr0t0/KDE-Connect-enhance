#!/bin/bash
# End-to-end run of kdeconnect-rs against a real KDE Connect desktop (kdeconnectd) on the same
# machine: discovery, TLS, pairing both ways, ping, clipboard both ways and battery.
#
# Needs kdeconnectd running on a session bus whose address is in $DBUS_SESSION_BUS_ADDRESS,
# kdeconnect-cli and gdbus, and the release build (cargo build --release).
# Usage: e2e/desktop.sh <this machine's LAN IP>
set -euo pipefail
IP=${1:?usage: $0 <lan-ip>}
BIN=$(dirname "$0")/../target/release/kdeconnect-rs
WORK=$(mktemp -d)
mkfifo "$WORK/in"
exec 3<>"$WORK/in"
"$BIN" --config "$WORK/cfg" --name "Rust E2E" --peer "$IP" <&3 >"$WORK/out" 2>"$WORK/err" &
PID=$!
trap 'echo quit >&3; wait $PID || true; rm -rf "$WORK"' EXIT
send() { echo "$*" >&3; sleep 1; }
expect() { grep -q -- "$1" "$WORK/out" || { echo "FAIL: no '$1'"; cat "$WORK/out" "$WORK/err"; exit 1; }; echo "ok: $1"; }

sleep 2
ME=$(awk '/^ready/{print $2}' "$WORK/out")
kdeconnect-cli --refresh; sleep 4
expect "^connected "
PEER=$(awk '/^connected/{print $2; exit}' "$WORK/out")
DEV=/modules/kdeconnect/devices/$ME
call() { gdbus call --session --dest org.kde.kdeconnect --object-path "$DEV$1" --method "$2" "${@:3}" >/dev/null; sleep 1; }

kdeconnect-cli -d "$ME" --pair; sleep 1
expect "^pair-request $PEER key="
send accept "$PEER"
expect "^paired $PEER"

kdeconnect-cli -d "$ME" --ping-msg "hello from the desktop"; sleep 1
expect "^ping $PEER \"hello from the desktop\""
call /clipboard org.kde.kdeconnect.device.clipboard.sendClipboard "desktop clip ✓"
expect "^clipboard $PEER \"desktop clip ✓\""
send clip "rust clip 😀"
call /clipboard org.kde.kdeconnect.device.clipboard.sendClipboard
expect "^clipboard $PEER \"rust clip 😀\""
send battery 77 1
gdbus call --session --dest org.kde.kdeconnect --object-path "$DEV/battery" \
  --method org.freedesktop.DBus.Properties.Get org.kde.kdeconnect.device.battery charge | grep -q 77
echo "ok: desktop sees battery 77"

send unpair "$PEER"
expect "^unpaired $PEER"
send pair "$PEER"
expect "^pair-requested $PEER"
call "" org.kde.kdeconnect.device.acceptPairing
[ "$(grep -c "^paired $PEER" "$WORK/out")" = 2 ] && echo "ok: paired again, requested from Rust"
send unpair "$PEER"
echo PASS
