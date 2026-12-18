#!/bin/bash
# End-to-end run of kdeconnect-rs against a real KDE Connect desktop (kdeconnectd) on the same
# machine: discovery, TLS, pairing both ways, ping, clipboard both ways, battery, and sharing
# files, text and URLs both ways.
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
"$BIN" --config "$WORK/cfg" --name "Rust E2E" --peer "$IP" --downloads "$WORK/dl" <&3 >"$WORK/out" 2>"$WORK/err" &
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

# Sharing: a 2 MB file and a small one each way, then text and a URL.
head -c 2000000 /dev/urandom > "$WORK/from desktop.bin"
echo "small" > "$WORK/from-rust-$$.txt"
head -c 2000000 /dev/urandom > "$WORK/from-rust-$$.bin"
kdeconnect-cli -d "$ME" --share "$WORK/from desktop.bin" >/dev/null; sleep 3
expect "^file-received $PEER 2000000"
cmp "$WORK/from desktop.bin" "$WORK/dl/from desktop.bin" && echo "ok: file from desktop is intact"
send share "$PEER" "$WORK/from-rust-$$.bin"
send share "$PEER" "$WORK/from-rust-$$.txt"
sleep 3
expect "^sent file $PEER \"from-rust-$$.txt\""
DL=$(xdg-user-dir DOWNLOAD 2>/dev/null || echo "$HOME/Downloads")
cmp "$WORK/from-rust-$$.bin" "$DL/from-rust-$$.bin" && cmp "$WORK/from-rust-$$.txt" "$DL/from-rust-$$.txt" \
  && echo "ok: files from Rust are intact"
rm -f "$DL/from-rust-$$.bin" "$DL/from-rust-$$.txt"
kdeconnect-cli -d "$ME" --share-text "text ✓" >/dev/null; sleep 1
expect "^share-text $PEER \"text ✓\""
kdeconnect-cli -d "$ME" --share "https://kde.org/" >/dev/null; sleep 1
expect "^share-url $PEER \"https://kde.org/\""
send share-url "$PEER" "https://invent.kde.org/"
expect "^sent url $PEER"

send unpair "$PEER"
expect "^unpaired $PEER"
send pair "$PEER"
expect "^pair-requested $PEER"
call "" org.kde.kdeconnect.device.acceptPairing
[ "$(grep -c "^paired $PEER" "$WORK/out")" = 2 ] && echo "ok: paired again, requested from Rust"
send unpair "$PEER"
echo PASS
