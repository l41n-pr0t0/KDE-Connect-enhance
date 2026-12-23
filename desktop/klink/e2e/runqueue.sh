#!/bin/bash
# End-to-end run of ADR-025 with two copies of klink on this machine:
#   1. run command, desktop side: b offers commands, a runs one, the effect is a file
#   2. notifications are received without turning them on; find this computer and `found`
#   3. offline transfer queue: shares to b while it is stopped survive a restart of a and are
#      delivered in order when b comes back; a file deleted meanwhile is dropped
# Isolated from real devices: no UDP broadcast, no mDNS, no Bluetooth, own config folders.
# Needs the release build (cargo build --release).
set -euo pipefail
DIR=$(cd "$(dirname "$0")/.." && pwd)
BIN=$DIR/target/release/klink
WORK=$(mktemp -d)
export KLINK_DISABLE_UDP_BROADCAST=1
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
  "$BIN" --config "$WORK/$name.cfg" --name "$name" --downloads "$WORK/$name.dl" --no-bluetooth --no-mdns "$@" \
    <&$fd >"$WORK/$name.out" 2>"$WORK/$name.err" &
  PIDS+=($!)
  LAST=$!
  for _ in $(seq 50); do grep -q '^ready' "$WORK/$name.out" 2>/dev/null && break; sleep 0.1; done
}
stop() { echo quit >&"$1"; sleep 1; }
send() { echo "${@:2}" >&"$1"; sleep 0.5; }
fail() { echo "FAIL: $*"; for f in "$WORK"/*.out "$WORK"/*.err; do echo "== $f"; cat "$f"; done; exit 1; }
expect() { # expect <name> <regex> [seconds]
  for _ in $(seq $((${3:-10} * 10))); do grep -q -- "$2" "$WORK/$1.out" && { echo "ok: $1 $2"; return; }; sleep 0.1; done
  fail "$1 has no '$2'"
}
id_of() { awk '/^ready/{print $2}' "$WORK/$1.out"; }
port_of() { awk '/^ready/{sub("tcp=","",$3); print $3}' "$WORK/$1.out"; }

start 3 a
APORT=$(port_of a)
start 4 b --peer "127.0.0.1:$APORT"
BPID=$LAST
A=$(id_of a); B=$(id_of b)
expect a "^connected $B "
send 3 pair "$B"
expect b "^pair-request $A"
send 4 accept "$A"
expect a "^paired $B"

echo "--- 1. run command"
expect a "^commands $B can-add=true \[{\"key\":\"lock\".*\"key\":\"unlock\".*\"key\":\"ping\""
send 4 command-add Touch marker "|" touch "$WORK/marker"
expect a "^commands $B can-add=true .*{\"key\":\"[0-9a-f]*\",\"name\":\"Touch marker\""
grep -q '"name":"Touch marker"' "$WORK/b.cfg/runcommand.json" && echo "ok: saved in the desktop's format"
send 3 run "$B" touch marker
expect b "^command-run $A .*\"Touch marker\""
for _ in $(seq 20); do [ -e "$WORK/marker" ] && break; sleep 0.1; done
[ -e "$WORK/marker" ] && echo "ok: b ran the command for a" || fail "marker not created"
sleep 0.5
ps -o stat= --ppid "$BPID" | grep -q Z && fail "zombie left behind" || echo "ok: no zombie"
grep -q "^marker\|touch" "$WORK/b.out" && fail "command output on stdout" || true
send 4 command-add Second "|" true
send 4 command-list
expect b '^command-list \[.*"Touch marker".*"Second"'
send 4 command-remove Second
[ "$(grep -c "^commands $B" "$WORK/a.out")" -ge 4 ] && echo "ok: list sent after each change"
tail -1 <(grep "^commands $B" "$WORK/a.out") | grep -vq Second && echo "ok: removed" || fail "Second still listed"

echo "--- 2. notifications and ringing"
send 3 notify k1 Mail "|" Hello "|" From a
expect b "^notification $A .*app=\"Mail\""
send 3 find "$B"
expect b "^find-my-phone $A"
send 4 found
expect b "^ok found"
sleep 0.5
[ -z "$(pgrep -P "$BPID" -f 'canberra-gtk-play|pw-play|paplay' || true)" ] && echo "ok: ring stopped" \
  || fail "still ringing"

echo "--- 3. offline queue"
stop 4 b
expect a "^disconnected $B"
echo one > "$WORK/f1.txt"; echo gone > "$WORK/f2.txt"
send 3 share-text "$B" first
send 3 share "$B" "$WORK/f1.txt"
send 3 share-url "$B" https://kde.org/
send 3 share "$B" "$WORK/f2.txt"
send 3 share-text "$B" last
[ "$(grep -c "^queued $B" "$WORK/a.out")" = 5 ] && echo "ok: five queued" || fail "not queued"
# a restarts: the queue is kept.
stop 3 a
start 3 a
APORT=$(port_of a)
send 3 queue
expect a "^end"
[ "$(grep -c "^queue-item [0-9]* $B" "$WORK/a.out")" = 5 ] && echo "ok: queue survived a restart" \
  || fail "queue lost"
rm "$WORK/f2.txt"
start 4 b --peer "127.0.0.1:$APORT"
expect a "^queue-delivered $B .* text \"last\"" 15
expect a "^send-failed $B unreadable .*f2.txt"
grep -o '^queue-delivered [^ ]* [0-9]* [a-z]* .*' "$WORK/a.out" | awk '{print $4}' | tr '\n' ' ' \
  | grep -qx "text file url text " && echo "ok: delivered in order" || fail "wrong order"
expect b "^share-text $A \"first\""
expect b "^share-url $A \"https://kde.org/\""
expect b "^file-received $A"
cmp "$WORK/f1.txt" "$WORK/b.dl/f1.txt" && echo "ok: queued file intact"
FIRST=$(grep -n "^share-text $A \"first\"" "$WORK/b.out" | cut -d: -f1)
LAST_=$(grep -n "^share-text $A \"last\"" "$WORK/b.out" | cut -d: -f1)
[ "$FIRST" -lt "$LAST_" ] && echo "ok: b got them in order"
send 3 queue
[ "$(grep -c "^queue-item" "$WORK/a.out")" = 5 ] && echo "ok: queue empty after delivery"
send 3 share-text "$B" direct
expect b "^share-text $A \"direct\""
echo "all runqueue checks passed"
