#!/bin/bash
# End-to-end run of the ways to connect without a shared Wi-Fi broadcast (ADR-019), with two
# copies of kdeconnect-rs and a relay on this machine. UDP broadcasts are switched off
# (KDECONNECT_DISABLE_UDP_BROADCAST), so each way is tested on its own:
#   1. relay: pairing, ping and a 2 MB file each way through kdeconnect-relay
#   2. connect <host:port>: a direct link by address, as to a device on another network
#   3. a paired device found again at its remembered address after a restart
#   4. mDNS discovery
# Needs the release build (cargo build --release).
set -euo pipefail
DIR=$(cd "$(dirname "$0")/.." && pwd)
BIN=$DIR/target/release/kdeconnect-rs
RELAY=$DIR/target/release/kdeconnect-relay
WORK=$(mktemp -d)
export KDECONNECT_DISABLE_UDP_BROADCAST=1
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
  "$BIN" --config "$WORK/$name.cfg" --name "$name" --downloads "$WORK/$name.dl" --no-bluetooth "$@" \
    <&$fd >"$WORK/$name.out" 2>"$WORK/$name.err" &
  PIDS+=($!)
  for _ in $(seq 50); do grep -q '^ready' "$WORK/$name.out" 2>/dev/null && break; sleep 0.1; done
}
stop() { # stop <fd> <name>
  echo quit >&"$1"; sleep 1
}
send() { echo "${@:2}" >&"$1"; sleep 1; }
expect() { # expect <name> <regex> [seconds]
  for _ in $(seq $((${3:-10} * 10))); do grep -q -- "$2" "$WORK/$1.out" && { echo "ok: $1 $2"; return; }; sleep 0.1; done
  echo "FAIL: $1 has no '$2'"; for f in "$WORK"/*.out "$WORK"/*.err; do echo "== $f"; cat "$f"; done; exit 1
}
id_of() { awk '/^ready/{print $2}' "$WORK/$1.out"; }
port_of() { awk '/^ready/{sub("tcp=","",$3); print $3}' "$WORK/$1.out"; }

echo "--- 1. relay"
"$RELAY" --listen 127.0.0.1:17800 --key e2e >"$WORK/relay.out" 2>&1 & PIDS+=($!)
sleep 0.5
start 3 a --no-mdns --relay 127.0.0.1:17800 --relay-group "e2e phrase" --relay-key e2e
start 4 b --no-mdns --relay 127.0.0.1:17800 --relay-group "e2e phrase" --relay-key e2e
A=$(id_of a); B=$(id_of b)
expect a "^connected $B v8 relay:.* via=relay"
expect b "^connected $A v8 relay:.* via=relay"
send 3 pair "$B"
expect b "^pair-request $A key="
send 4 accept "$A"
expect a "^paired $B"
send 3 ping "$B" "through the relay"
expect b "^ping $A \"through the relay\""
head -c 2000000 /dev/urandom > "$WORK/a-to-b.bin"
head -c 2000000 /dev/urandom > "$WORK/b-to-a.bin"
send 3 share "$B" "$WORK/a-to-b.bin"
send 4 share "$A" "$WORK/b-to-a.bin"
expect b "^file-received $A 2000000" 20
expect a "^file-received $B 2000000" 20
cmp "$WORK/a-to-b.bin" "$WORK/b.dl/a-to-b.bin" && cmp "$WORK/b-to-a.bin" "$WORK/a.dl/b-to-a.bin" \
  && echo "ok: relayed files are intact"
stop 4 b

echo "--- 2. connect by address"
start 4 b --no-mdns
APORT=$(port_of a)
send 4 connect "127.0.0.1:$APORT"
expect b "^connected $A v8 127.0.0.1:$APORT .* via=lan"
expect a "^connected $B v8 127.0.0.1:.* via=lan"
send 4 ping "$A" "direct"
expect a "^ping $B \"direct\""
grep -q "\"$A\"" "$WORK/b.cfg/addresses.json" && echo "ok: b remembers where a is"
stop 4 b

echo "--- 3. found again at the remembered address"
: > "$WORK/a.out.mark"
start 4 b --no-mdns
expect b "^connected $A v8 127.0.0.1:$APORT .* via=lan" 15
send 4 ping "$A" "again"
expect a "^ping $B \"again\""
stop 4 b
stop 3 a

echo "--- 4. mDNS"
start 3 c
start 4 d
C=$(id_of c); D=$(id_of d)
expect c "^connected $D " 20
expect d "^connected $C " 20
echo "all remote connectivity checks passed"
