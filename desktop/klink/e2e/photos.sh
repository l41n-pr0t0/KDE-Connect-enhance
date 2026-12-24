#!/bin/bash
# End-to-end run of the photos and the wallpaper (ADR-066) with two copies of klink on this machine:
# b stands in for the phone, and this script for the app on it.
# Needs a build: cargo build --release, or BIN=path/to/klink.
set -euo pipefail
DIR=$(cd "$(dirname "$0")/.." && pwd)
BIN=${BIN:-$DIR/target/release/klink}
WORK=$(mktemp -d)
export KLINK_DISABLE_UDP_BROADCAST=1
unset WAYLAND_DISPLAY DISPLAY INVOCATION_ID
PIDS=()
cleanup() {
  for fd in 3 4; do echo quit >&$fd 2>/dev/null || true; done
  for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
  wait 2>/dev/null || true
  [ -n "${KEEP:-}" ] || rm -rf "$WORK"
}
trap cleanup EXIT

# start <fd> <name> <args...>: runs a client reading commands from fd 3 or 4.
start() {
  local fd=$1 name=$2; shift 2
  rm -f "$WORK/$name.in"; mkfifo "$WORK/$name.in"
  eval "exec $fd<>\"$WORK/$name.in\""
  "$BIN" --config "$WORK/$name.cfg" --name "$name" --downloads "$WORK/$name.dl" --sync-dir "$WORK/$name.sync" \
    --no-bluetooth --no-mdns --mirror off "$@" <&$fd >"$WORK/$name.out" 2>"$WORK/$name.err" &
  PIDS+=($!)
  for _ in $(seq 50); do grep -q '^ready' "$WORK/$name.out" 2>/dev/null && break; sleep 0.1; done
}
send() { echo "${@:2}" >&"$1"; sleep 0.3; }
fail() { echo "FAIL: $*"; for f in "$WORK"/*.out "$WORK"/*.err; do echo "== $f"; tail -12 "$f" | cut -c1-300; done; exit 1; }
expect() { # expect <name> <regex> [seconds]
  for _ in $(seq $((${3:-10} * 10))); do grep -q -- "$2" "$WORK/$1.out" && { echo "ok: $1 $2"; return; }; sleep 0.1; done
  fail "$1 has no '$2'"
}
until_ok() { # until_ok <what> <command...>: up to 30 seconds
  for _ in $(seq 300); do "${@:2}" 2>/dev/null && { echo "ok: $1"; return; }; sleep 0.1; done
  fail "$1"
}
test_count() { [ "$(grep -c -- "$3" "$WORK/$2.out")" -eq "$1" ]; }
id_of() { awk '/^ready/{print $2}' "$WORK/$1.out"; }
port_of() { awk '/^ready/{sub("tcp=","",$3); print $3}' "$WORK/$1.out"; }

start 3 a
APORT=$(port_of a)
KLINK_PHOTOS_PHONE=1 start 4 b --peer "127.0.0.1:$APORT"
A=$(id_of a); B=$(id_of b)
expect a "^connected $B "
send 3 pair "$B"
expect b "^pair-request $A"
send 4 accept "$A"
expect a "^paired $B"

echo "--- the wallpaper"
expect b "^photos-want $A {\"want\":\"wallpaper\",\"have\":\"\"}"
printf 'red picture' > "$WORK/wall"
send 4 photos-push "$A" "$WORK/wall" '{"kind":"wallpaper","key":"w1"}'
expect a "^wallpaper $B \".*/a.cfg/photos/$B/wallpaper-w1.jpg\""
cmp "$WORK/wall" "$WORK/a.cfg/photos/$B/wallpaper-w1.jpg" && echo "ok: it arrived whole"
send 4 photos-changed wallpaper
expect b "^photos-want $A {\"want\":\"wallpaper\",\"have\":\"w1\"}"

echo "--- photos"
send 3 photos "$B"
expect b "^photos-want $A {\"want\":\"page\"}"
printf 'onetwo!' > "$WORK/page"
send 4 photos-push "$A" "$WORK/page" '{"kind":"page","more":true,"items":[{"id":9,"at":200,"name":"a b.jpg","len":3},{"id":8,"at":100,"name":"c.mp4","video":true,"len":4}]}'
expect a "^photos $B {\"first\":true,\"more\":true,.*\"name\":\"a b.jpg\""
[ "$(cat "$WORK/a.cfg/photos/$B/9-200.jpg" "$WORK/a.cfg/photos/$B/8-100.jpg")" = "onetwo!" ] || fail "the small pictures"
send 3 photos "$B" 100 8
expect b "^photos-want $A {\"want\":\"page\",\"at\":100,\"id\":8}"
send 4 photos-push "$A" - '{"kind":"page","at":100,"error":"no-access"}'
expect a "^photos $B {.*\"error\":\"no-access\""
send 3 photo-view "$B" 9
expect b "^photos-want $A {\"want\":\"view\",\"id\":9}"
send 4 photos-push "$A" "$WORK/wall" '{"kind":"view","id":9}'
expect a "^photo $B 9 \".*/9-view.jpg\""
send 4 photos-changed photos
expect a "^photos-changed $B"

echo "--- after a restart the wallpaper is there and the photos are not"
send 3 quit; sleep 1
start 3 a --peer "127.0.0.1:$(port_of b)"
expect a "^connected $B "
send 3 wallpaper "$B"
expect a "^wallpaper $B \".*wallpaper-w1.jpg\""
[ ! -e "$WORK/a.cfg/photos/$B/9-200.jpg" ] || fail "an old photo is still here"

echo "--- unpaired: nothing stays"
send 3 unpair "$B"
until_ok "its folder is gone" test ! -e "$WORK/a.cfg/photos/$B"
echo "all ok"
