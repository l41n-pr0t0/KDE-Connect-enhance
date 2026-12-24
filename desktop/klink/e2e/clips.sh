#!/bin/bash
# End-to-end run of clipboard images and history (ADR-051) with two copies of klink on this
# machine. No display: this computer's own clipboard stays as it is.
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
start 4 b --peer "127.0.0.1:$APORT"
A=$(id_of a); B=$(id_of b)
expect a "^connected $B "
send 3 pair "$B"
expect b "^pair-request $A"
send 4 accept "$A"
expect a "^paired $B"

echo "--- clipboard history and images"
send 3 clip hello from a
expect b "^clipboard $A \"hello from a\""
printf 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==' | base64 -d > "$WORK/dot.png"
send 3 clip-image "$WORK/dot.png"
expect b "^clip-image $A \".*/b.cfg/clips/[0-9a-f]*.png\""
cmp "$WORK/dot.png" "$WORK"/b.cfg/clips/*.png && echo "ok: the image arrived whole"
send 3 clip-image "$WORK/a.out"
expect a "^error clip-image: not a PNG"
send 3 clip-send "$B" '"only for b\nagain"'
expect b "^clipboard $A \"only for b.nagain\""
send 3 clips
DOT=$(grep '^clips \[' "$WORK/a.out" | tail -1 | grep -o '"image":"[^"]*"' | head -1 | grep -o '[0-9a-f]\{32\}')
send 3 clip-send "$B" "$DOT"
send 3 clip-send "$B" "$WORK/dot.png"
until_ok "the same image, picked twice, arrived each time" test_count 3 b "^clip-image $A"
send 3 clip-send "$B" 00000000000000000000000000000000
expect a "^error clip-send: no such entry"
echo quit >&4; sleep 1
send 3 clip said while b was away
send 3 clips
KEY=$(grep '^clips \[' "$WORK/a.out" | tail -1 | grep -o '"key":"[0-9a-f]*","at":[0-9]*,"text":"hello from a"' | cut -d'"' -f4)
send 3 clip-delete "$KEY"
start 4 b --peer "127.0.0.1:$APORT"
expect b "^clips-changed"
sleep 1; send 4 clips
expect b '^clips \[.*said while b was away'
grep '^clips \[' "$WORK/b.out" | tail -1 | grep -q '"image"' && echo "ok: the image is in the history" || fail "no image"
grep '^clips \[' "$WORK/b.out" | tail -1 | grep -q 'hello from a' && fail "deleted entry is back" || echo "ok: deleted on both"
grep -qiE 'panicked' "$WORK"/*.err && fail "a panic" || true
echo "all clipboard checks passed"
