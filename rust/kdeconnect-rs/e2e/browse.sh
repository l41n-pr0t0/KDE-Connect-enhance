#!/bin/bash
# End-to-end run of browsing another device's files (ADR-023) with two copies of kdeconnect-rs
# on this machine: b serves a folder with --sftp-dir, a runs `browse b`, and the sshfs mount
# must list and read b's files, follow b's folders, then go away on `unmount`, on disconnect
# and on quit. Needs sshfs with /dev/fuse and the release build (cargo build --release).
set -euo pipefail
DIR=$(cd "$(dirname "$0")/.." && pwd)
BIN=$DIR/target/release/kdeconnect-rs
WORK=$(mktemp -d)
export KDECONNECT_DISABLE_UDP_BROADCAST=1
# The mount point lives under the runtime folder; keep the test's away from a real client's.
export XDG_RUNTIME_DIR=$WORK/run
mkdir -p -m 700 "$XDG_RUNTIME_DIR"
PIDS=()
cleanup() {
  for fd in 3 4; do echo quit >&$fd 2>/dev/null || true; done
  sleep 1
  for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
  wait 2>/dev/null || true
  grep " $WORK/" /proc/self/mountinfo | awk '{print $5}' | xargs -r -n1 fusermount3 -u 2>/dev/null || true
  [ -n "${KEEP:-}" ] || rm -rf "$WORK"
}
trap cleanup EXIT

# start <fd> <name> <args...>: runs a client reading commands from fd 3 or 4.
start() {
  local fd=$1 name=$2; shift 2
  rm -f "$WORK/$name.in"; mkfifo "$WORK/$name.in"
  eval "exec $fd<>\"$WORK/$name.in\""
  "$BIN" --config "$WORK/$name.cfg" --name "$name" --downloads "$WORK/$name.dl" --no-bluetooth --no-mdns --mirror off "$@" \
    <&$fd >"$WORK/$name.out" 2>"$WORK/$name.err" &
  PIDS+=($!)
  for _ in $(seq 50); do grep -q '^ready' "$WORK/$name.out" 2>/dev/null && break; sleep 0.1; done
}
send() { echo "${@:2}" >&"$1"; sleep 1; }
expect() { # expect <name> <regex> [seconds]
  for _ in $(seq $((${3:-10} * 10))); do grep -q -- "$2" "$WORK/$1.out" && { echo "ok: $1 $2"; return; }; sleep 0.1; done
  echo "FAIL: $1 has no '$2'"; for f in "$WORK"/*.out "$WORK"/*.err; do echo "== $f"; cat "$f"; done; exit 1
}
id_of() { awk '/^ready/{print $2}' "$WORK/$1.out"; }
port_of() { awk '/^ready/{sub("tcp=","",$3); print $3}' "$WORK/$1.out"; }
mounted() { awk -v m="$1" '$5 == m && / fuse.sshfs /{f=1} END{exit !f}' /proc/self/mountinfo; }
fail() { echo "FAIL: $*"; for f in "$WORK"/*.out "$WORK"/*.err; do echo "== $f"; cat "$f"; done; exit 1; }

mkdir -p "$WORK/share/sub"
echo "hello from b" > "$WORK/share/hello.txt"
head -c 300000 /dev/urandom > "$WORK/share/sub/blob.bin"

start 3 a
start 4 b --sftp-dir "$WORK/share"
A=$(id_of a); B=$(id_of b)
send 3 connect "127.0.0.1:$(port_of b)"
expect a "^connected $B v8 "
send 3 pair "$B"
expect b "^pair-request $A key="
send 4 accept "$A"
expect a "^paired $B"

echo "--- browse and read"
send 3 browse b
expect b "^sftp-started $A port="
expect a "^browse-folder $B \"share\" "
expect a "^browse-mounted $B " 15
MP=$(awk -v b="$B" '$1=="browse-mounted" && $2==b {gsub("\"","",$3); print $3}' "$WORK/a.out" | tail -1)
[ "$MP" = "$XDG_RUNTIME_DIR/kdeconnect-rs/b" ] || fail "mount point is $MP"
mounted "$MP" || fail "$MP is not an sshfs mount"
S="$MP$WORK/share"
ls "$S" | grep -qx hello.txt || fail "no hello.txt in $(ls "$S")"
[ "$(cat "$S/hello.txt")" = "hello from b" ] && cmp "$S/sub/blob.bin" "$WORK/share/sub/blob.bin" \
  && echo "ok: a lists and reads b's folder"
[ -z "$(ls "$MP${WORK%/*}" | grep -vx "${WORK##*/}")" ] && echo "ok: nothing outside b's folder is shown"

echo "--- unmount"
send 3 unmount "$B"
expect a "^browse-unmounted $B"
mounted "$MP" && fail "still mounted after unmount"
[ ! -e "$MP" ] && echo "ok: unmounted and the mount point removed"

echo "--- unmounted when b goes away"
send 3 browse "$B"
for _ in $(seq 15); do grep -c "^browse-mounted $B" "$WORK/a.out" | grep -qx 2 && break; sleep 1; done
mounted "$MP" || fail "second mount missing"
echo quit >&4; sleep 2
expect a "^disconnected $B"
mounted "$MP" && fail "still mounted after b quit"
echo "ok: unmounted when b disconnected"

echo "--- unmounted on quit"
start 4 b --sftp-dir "$WORK/share"
send 3 connect "127.0.0.1:$(port_of b)"
for _ in $(seq 10); do [ "$(grep -c "^connected $B" "$WORK/a.out")" -ge 2 ] && break; sleep 1; done
send 3 browse "$B"
for _ in $(seq 15); do grep -c "^browse-mounted $B" "$WORK/a.out" | grep -qx 3 && break; sleep 1; done
mounted "$MP" || fail "third mount missing"
echo quit >&3; for _ in $(seq 10); do mounted "$MP" || break; sleep 0.5; done
mounted "$MP" && fail "still mounted after a quit"
echo "ok: unmounted on quit"
echo "PASS: browse"
