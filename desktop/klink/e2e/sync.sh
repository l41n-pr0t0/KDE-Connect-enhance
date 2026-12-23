#!/bin/bash
# End-to-end run of folder sync (ADR-052) with two copies of klink on this machine. No display: this computer's own clipboard stays as it is.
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
same() { diff -r -x .knit-sync "$X" "$Y" >/dev/null; }
id_of() { awk '/^ready/{print $2}' "$WORK/$1.out"; }
port_of() { awk '/^ready/{sub("tcp=","",$3); print $3}' "$WORK/$1.out"; }
old() { touch -d "$1 seconds ago" "$2"; }

start 3 a
APORT=$(port_of a)
start 4 b --peer "127.0.0.1:$APORT"
A=$(id_of a); B=$(id_of b)
expect a "^connected $B "
send 3 pair "$B"
expect b "^pair-request $A"
send 4 accept "$A"
expect a "^paired $B"

echo "--- 1. a folder goes over, whole"
X="$WORK/My notes"; Y="$WORK/b.sync/My notes"
mkdir -p "$X/sub/deep"
for i in $(seq 60); do echo "note $i" > "$X/sub/n$i.txt"; done
head -c 3000000 /dev/urandom > "$X/sub/deep/blob.bin"; : > "$X/empty"; echo 'ü "quoted"' > "$X/sub/ü 'q'.txt"
find "$X" -type f -exec touch -d "100 seconds ago" {} +
send 3 sync-add "$B" "$X"
until_ok "all files arrived" same
send 4 sync-folders
expect b '^sync-folders \[.*"name":"My notes".*"files":63,"pending":0,"error":null'

echo "--- 2. changes and deletions, both ways"
echo "changed by b" > "$Y/sub/n1.txt"; old 50 "$Y/sub/n1.txt"
rm "$X/sub/n2.txt"; echo new > "$X/new.txt"; old 5 "$X/new.txt"
until_ok "same again" same
[ "$(cat "$X/sub/n1.txt")" = "changed by b" ] && [ ! -e "$Y/sub/n2.txt" ] && echo "ok: both directions" || fail "wrong content"
[ -n "$(find "$Y/.knit-sync/trash" -name n2.txt)" ] && echo "ok: deleted file is in the trash" || fail "no trash"

echo "--- 3. both change while apart"
echo quit >&4; expect a "^disconnected $B"
echo "from a" > "$X/new.txt"; old 40 "$X/new.txt"
echo "from b" > "$Y/new.txt"; old 20 "$Y/new.txt"
rm "$Y/sub/n3.txt"; echo "a kept working" > "$X/sub/n3.txt"; old 30 "$X/sub/n3.txt"; rm "$X/sub/n4.txt"
start 4 b --peer "127.0.0.1:$APORT"
conflict() { ls "$X"/new\ \(conflict*.txt >/dev/null && ls "$Y"/new\ \(conflict*.txt >/dev/null && [ ! -e "$Y/sub/n4.txt" ] && same; }
until_ok "same again, with the conflict kept" conflict
[ "$(cat "$X/new.txt")" = "from b" ] && [ "$(cat "$Y"/new\ \(conflict*.txt)" = "from a" ] && echo "ok: both versions are there" || fail "conflict"
[ "$(cat "$Y/sub/n3.txt")" = "a kept working" ] && echo "ok: a change beats a deletion" || fail "n3"

echo "--- 4. a folder that vanishes deletes nothing"
mv "$X" "$X.away"; send 3 sync-now
expect a '^sync-folders \[.*"error":"unreadable"'
mkdir "$X"; send 3 sync-now; sleep 7
[ -e "$Y/sub/n5.txt" ] && echo "ok: b still has its files" || fail "b lost files"
rmdir "$X"; mv "$X.away" "$X"
echo back > "$X/back.txt"; old 5 "$X/back.txt"
until_ok "goes on when it is back" test -e "$Y/back.txt"

echo "--- 5. a folder of its own on the other side, and a backup"
FOLDER=$(grep -o '"id":"[0-9a-f]*"' "$WORK/b.out" | tail -1 | cut -d'"' -f4)
OLD=$Y; Y="$WORK/picked by b"; mkdir "$Y"
echo "only at b" > "$Y/mine.txt"; echo "b's own n6" > "$Y/new.txt"
find "$Y" -type f -exec touch -d "300 seconds ago" {} +
send 4 sync-place "$FOLDER" "$Y"
placed() { [ -e "$X/mine.txt" ] && same; }
until_ok "merged into the picked folder" placed
[ "$(cat "$X/new.txt")" = "from b" ] && grep -rqs "b's own n6" "$X" && echo "ok: the other file of that name is kept" || fail "merge lost a file"
[ -e "$OLD/sub/n5.txt" ] && [ ! -e "$OLD/.knit-sync/id" ] && echo "ok: the old place keeps its files" || fail "old place"
send 4 sync-place "$FOLDER" "$WORK/nowhere"
expect b "^error sync-place: "
send 4 sync-mode "$FOLDER" backup
rm "$X/mine.txt"; echo "for the backup" > "$X/later.txt"; old 5 "$X/later.txt"
until_ok "a backup gets new files" test -e "$Y/later.txt"
rm "$Y/sub/n7.txt"; sleep 6
[ -e "$Y/mine.txt" ] && [ -e "$X/sub/n7.txt" ] && echo "ok: and deletes nothing, either way" || fail "backup deleted"
send 4 sync-mode "$FOLDER" both
back() { [ -e "$X/mine.txt" ] && [ -e "$Y/sub/n7.txt" ] && same; }
until_ok "both ways again: everything is back" back

echo "--- 6. stopping keeps the files"
FOLDER=$(grep -o '"id":"[0-9a-f]*"' "$WORK/a.out" | tail -1 | cut -d'"' -f4)
send 3 sync-add "$B" "$X/sub"
expect a "^error sync-add: .*pick a folder of its own"
send 3 sync-remove "$FOLDER"
expect b '^sync-folders \[\]'
rm "$X/back.txt"; sleep 6
[ -e "$Y/back.txt" ] && [ "$(ls "$Y/sub" | wc -l)" -gt 50 ] && echo "ok: b's copy stays" || fail "files went"

grep -qiE 'panicked' "$WORK"/*.err && fail "a panic" || true
echo "all sync checks passed"
