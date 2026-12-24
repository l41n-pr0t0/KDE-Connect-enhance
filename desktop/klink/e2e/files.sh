#!/bin/bash
# End-to-end run of the computer's files on the phone (ADR-067) with two copies of klink on this
# machine: a is the computer, b stands in for the phone.
# Needs a build: cargo build --release, or BIN=path/to/klink.
set -euo pipefail
DIR=$(cd "$(dirname "$0")/.." && pwd)
BIN=${BIN:-$DIR/target/release/klink}
WORK=$(mktemp -d)
export KLINK_DISABLE_UDP_BROADCAST=1 HOME=$WORK/home
unset WAYLAND_DISPLAY DISPLAY INVOCATION_ID
PIDS=()
cleanup() {
  for fd in 3 4; do echo quit >&$fd 2>/dev/null || true; done
  for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
  wait 2>/dev/null || true
  [ -n "${KEEP:-}" ] || rm -rf "$WORK"
}
trap cleanup EXIT
mkdir -p "$HOME/Pictures" "$HOME/.ssh"
echo key > "$HOME/.ssh/id"
head -c 300000 /dev/urandom > "$HOME/Pictures/a b.jpg"

start() { # start <fd> <name> <args...>: runs a client reading commands from fd 3 or 4.
  local fd=$1 name=$2; shift 2
  mkfifo "$WORK/$name.in"
  eval "exec $fd<>\"$WORK/$name.in\""
  "$BIN" --config "$WORK/$name.cfg" --name "$name" --downloads "$WORK/$name.dl" --sync-dir "$WORK/$name.sync" \
    --no-bluetooth --no-mdns --mirror off "$@" <&$fd >"$WORK/$name.out" 2>"$WORK/$name.err" &
  PIDS+=($!)
  for _ in $(seq 50); do grep -q '^ready' "$WORK/$name.out" 2>/dev/null && break; sleep 0.1; done
}
send() { echo "${@:2}" >&"$1"; sleep 0.3; }
fail() { echo "FAIL: $*"; for f in "$WORK"/*.out "$WORK"/*.err; do echo "== $f"; tail -12 "$f" | cut -c1-300; done; exit 1; }
expect() { # expect <name> <regex>
  for _ in $(seq 100); do grep -q -- "$2" "$WORK/$1.out" && { echo "ok: $1 $2"; return; }; sleep 0.1; done
  fail "$1 has no '$2'"
}
id_of() { awk '/^ready/{print $2}' "$WORK/$1.out"; }

start 3 a
PORT=$(awk '/^ready/{sub("tcp=","",$3); print $3}' "$WORK/a.out")
KLINK_FILES_PHONE=1 start 4 b --peer "127.0.0.1:$PORT"
A=$(id_of a); B=$(id_of b)
expect a "^connected $B "
send 4 files "$A" '""'
sleep 1; ! grep -q '^files ' "$WORK/b.out" || fail "an unpaired phone saw the files"
send 3 pair "$B"; expect b "^pair-request $A"
send 4 accept "$A"; expect a "^paired $B"

send 4 files "$A" '""'
expect b "^files $A .*\"name\":\"Pictures\""
! grep -q 'ssh' "$WORK/b.out" || fail "a hidden folder is in the list"
send 4 files "$A" '"Pictures"'
expect b "^files $A .*\"name\":\"a b.jpg\".*\"size\":300000"
send 4 file-get "$A" '"Pictures/a b.jpg"'
for _ in $(seq 100); do cmp -s "$HOME/Pictures/a b.jpg" "$WORK/b.dl/a b.jpg" && break; sleep 0.1; done
cmp "$HOME/Pictures/a b.jpg" "$WORK/b.dl/a b.jpg" || fail "the file did not arrive whole"
echo "ok: the file arrived whole"
send 4 file-get "$A" '".ssh/id"'
expect b "^files $A .*\"error\":\"unreadable\""
[ ! -e "$WORK/b.dl/id" ] || fail "a hidden file was sent"

N=$(grep -c '^files ' "$WORK/b.out")
send 3 feature "$B" computer-files off
send 4 files "$A" '""'; sleep 1
[ "$(grep -c '^files ' "$WORK/b.out")" = "$N" ] || fail "turned off, and still an answer"
echo "ok: turned off"
echo "all ok"
