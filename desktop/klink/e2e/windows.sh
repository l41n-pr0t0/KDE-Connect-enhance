#!/bin/bash
# End-to-end run of klink.exe under Wine: a Linux klink stands for the phone, pairs with it, draws on
# it, saves the board, takes the screen, asks for the volume and the sound.
#   EXE=<klink.exe> BIN=<Linux klink> WINEPREFIX=<a set-up prefix> e2e/windows.sh
# Needs a display for Wine (a nested one: the overlay covers the screen). Runs both on loopback in a
# network namespace of their own, so real devices never see them. Bluetooth, media sessions and
# gamepads are not in Wine: those need a real Windows PC.
set -euo pipefail
if [ -z "${INSIDE:-}" ]; then INSIDE=1 exec unshare -rn "$0"; fi
ip link set lo up
DIR=$(cd "$(dirname "$0")/.." && pwd)
BIN=${BIN:-$DIR/target/release/klink}
EXE=${EXE:-$DIR/target/x86_64-pc-windows-gnu/release/klink.exe}
WORK=$(mktemp -d)
# UTF-8, or Wine cannot open files with other letters in their names.
export LC_ALL=C.UTF-8 KLINK_DISABLE_UDP_BROADCAST=1 WINEDEBUG=${WINEDEBUG:--all}
cleanup() {
  echo quit >&3 2>/dev/null || true
  echo quit >&4 2>/dev/null || true
  sleep 1; kill $(jobs -p) 2>/dev/null || true
  [ -n "${KEEP:-}" ] || rm -rf "$WORK"
}
trap cleanup EXIT
start() { # start <fd> <name> <program...>
  local fd=$1 name=$2; shift 2
  mkfifo "$WORK/$name.in"; eval "exec $fd<>\"$WORK/$name.in\""
  "$@" <&"$fd" >"$WORK/$name.out" 2>"$WORK/$name.err" &
}
send() { echo "${@:2}" >&"$1"; sleep 0.3; }
expect() { # expect <name> <regex>
  for _ in $(seq 100); do grep -qE -- "$2" "$WORK/$1.out" && { echo "ok: $1 $2"; return; }; sleep 0.1; done
  echo "FAIL: $1 has no '$2'"; tail -n 40 "$WORK"/*.out "$WORK"/*.err; exit 1
}
id_of() { tr -d '\r' < "$WORK/$1.out" | awk '/^ready/{print $2}'; }

start 3 win wine "$EXE" --config "Z:$WORK/win.cfg" --name win --downloads "Z:$WORK/win.dl" --sync-dir "Z:$WORK/win.sync" --no-bluetooth --no-mdns
expect win '^ready'
PORT=$(tr -d '\r' < "$WORK/win.out" | awk '/^ready/{sub("tcp=","",$3); print $3}')
start 4 phone "$BIN" --config "$WORK/phone.cfg" --name phone --downloads "$WORK/phone.dl" --sync-dir "$WORK/phone.sync" --no-bluetooth --no-mdns \
  --peer "127.0.0.1:$PORT"
expect phone '^ready'
W=$(id_of win); P=$(id_of phone)
expect phone "^connected $W "
send 4 pair "$W"
expect win 'pair-request'
send 3 accept "$P"
expect phone 'paired'
send 4 "features $W"
expect phone 'missing=\["gamepad","monitor"\]'

# cmd keeps a command's quotes (Lock's path has them).
send 3 "command-add Quoted | echo \"a b\"> \"Z:$WORK/quoted out.txt\""
send 4 "commands $W"
expect phone '"name":"Quoted"'
KEY=$(grep -o '"key":"[^"]*","name":"Quoted"' "$WORK/phone.out" | tail -1 | cut -d'"' -f4)
send 4 "run $W $KEY"
expect win 'command-run'
sleep 1
grep -q '"a b"' "$WORK/quoted out.txt" || { echo "FAIL: the command did not run"; exit 1; }

send 4 "find $W"
expect win '^ringing yes'
send 3 found
expect win '^ringing no'

send 4 "draw-start $W 1280 720"
expect win 'draw-started .* overlay=windows'
send 4 "draw-board $W background white"
send 4 "draw-board $W style #ff0000 4 free"
for x in 200 400 600 800; do send 4 "draw-pen $W $x 360 1"; done
send 4 "draw-up $W"
send 3 "overlay-save Z:$WORK/overlay.png"
sleep 1
[ -s "$WORK/overlay.png" ] || { echo "FAIL: no overlay picture"; exit 1; }
send 4 "draw-board $W save"
send 4 "draw-board $W capture"
# A desktop klink drops the picture (a phone takes it): sending it is what counts.
expect win '(sent|error) kdeconnect.digitizer.board.state'
send 4 "draw-end $W"
expect win 'draw-ended'

send 4 "volume $W refresh"
send 3 "sound-phone $P"
sleep 1

# Folder sync, begun on each side: new, changed and deleted files both ways.
old() { touch -d "$1 seconds ago" "$2"; }
until_ok() { # until_ok <what> <command...>: up to 40 seconds
  for _ in $(seq 400); do "${@:2}" 2>/dev/null && { echo "ok: $1"; return; }; sleep 0.1; done
  echo "FAIL: $1"; tail -n 20 "$WORK"/*.out "$WORK"/*.err | cut -c1-600; find "$WORK"/*sync* "$WORK/from"* | head -60; exit 1
}
same() { diff -r -x .knit-sync "$X" "$Y" >/dev/null; }
sync_round() {
  until_ok "$1: the folder arrived" same
  echo changed > "$Y/sub/b.txt"; old 20 "$Y/sub/b.txt"
  echo changed > "$X/a ü.txt"; old 20 "$X/a ü.txt"
  echo new > "$X/sub/new here.txt"; old 10 "$X/sub/new here.txt"
  mkdir -p "$Y/other"; echo new > "$Y/other/new there.txt"; old 10 "$Y/other/new there.txt"
  rm "$X/c.txt" "$Y/sub/d.txt"
  changed() { same && [ -e "$X/other/new there.txt" ] && [ -e "$Y/sub/new here.txt" ] && [ ! -e "$Y/c.txt" ] && [ ! -e "$X/sub/d.txt" ] &&
    [ "$(cat "$X/sub/b.txt" "$Y/a ü.txt")" = $'changed\nchanged' ]; }
  until_ok "$1: new, changed and deleted files both ways" changed
}
for side in "from the computer:3:$P:Z:win:phone" "from the phone:4:$W::phone:win"; do
  IFS=: read -r what fd device drive here there <<< "$side"
  X="$WORK/from $here"; Y="$WORK/$there.sync/from $here"
  mkdir -p "$X/sub"
  for f in "a ü" sub/b c sub/d; do echo "$f" > "$X/$f.txt"; done
  head -c 2000000 /dev/urandom > "$X/sub/blob.bin"
  find "$X" -type f -exec touch -d "100 seconds ago" {} +
  send "$fd" "sync-add $device \"${drive:+$drive:}$X\""
  sync_round "$what"
done
echo "ok: windows"
