#!/bin/bash
# End-to-end run of the desktop side of SMS, contacts and calls (ADR-024) with two copies of
# kdeconnect-rs on this machine: "phone" keeps messages in its local store and shares a
# --contacts folder (messages.rs, phone.rs); "desk" lists, reads, pages and sends messages,
# downloads attachments, syncs contacts, sends to a contact by name, and sees calls.
# Each copy runs on a session bus of its own (dbus-daemon) with a fake MPRIS player on desk's,
# and notify-send is a stand-in that logs, so nothing reaches this machine's desktop.
# Needs the release build with examples (cargo build --release --examples), dbus-daemon and gdbus.
set -euo pipefail
DIR=$(cd "$(dirname "$0")/.." && pwd)
BIN=$DIR/target/release/kdeconnect-rs
PLAYER=$DIR/target/release/examples/fake_player
WORK=$(mktemp -d)
export KDECONNECT_DISABLE_UDP_BROADCAST=1
PIDS=()
BUSES=()
cleanup() {
  for fd in 3 4; do echo quit >&$fd 2>/dev/null || true; done
  sleep 0.5
  for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
  for b in "${BUSES[@]}"; do kill "$b" 2>/dev/null || true; done
  wait 2>/dev/null || true
  [ -n "${KEEP:-}" ] || rm -rf "$WORK"
}
trap cleanup EXIT

mkdir -p "$WORK/bin"
printf '#!/bin/sh\necho "$@" >>"%s/notify.log"\n' "$WORK" >"$WORK/bin/notify-send"
chmod +x "$WORK/bin/notify-send"
export PATH=$WORK/bin:$PATH

newbus() { # newbus NAME: a private session bus, its address in $WORK/NAME.bus
  local out; out=$(dbus-daemon --session --fork --print-address=1 --print-pid=1)
  head -1 <<<"$out" >"$WORK/$1.bus"
  BUSES+=("$(tail -1 <<<"$out")")
}
start() { # start <fd> <name> <args...>
  local fd=$1 name=$2; shift 2
  newbus "$name"
  mkfifo "$WORK/$name.in"
  eval "exec $fd<>\"$WORK/$name.in\""
  DBUS_SESSION_BUS_ADDRESS=$(cat "$WORK/$name.bus") "$BIN" --config "$WORK/$name.cfg" --name "$name" \
    --downloads "$WORK/$name.dl" --no-mdns --no-bluetooth "$@" <&$fd >"$WORK/$name.out" 2>"$WORK/$name.err" &
  PIDS+=($!)
  for _ in $(seq 50); do grep -q '^ready' "$WORK/$name.out" 2>/dev/null && break; sleep 0.1; done
}
send() { echo "${@:2}" >&"$1"; sleep "${PAUSE:-1}"; }
dump() { for f in "$WORK"/*.out "$WORK"/*.err "$WORK"/*.log; do [ -f "$f" ] && { echo "== $f"; cat "$f"; }; done; }
expect() { # expect <name|file> <regex> [seconds]
  local f=$WORK/$1.out; [ -f "$f" ] || f=$WORK/$1
  for _ in $(seq $((${3:-10} * 10))); do grep -q -- "$2" "$f" 2>/dev/null && { echo "ok: $1 $2"; return; }; sleep 0.1; done
  echo "FAIL: $1 has no '$2'"; dump; exit 1
}
absent() { # absent <name> <regex>
  if grep -q -- "$2" "$WORK/$1.out"; then echo "FAIL: $1 has '$2'"; dump; exit 1; fi; echo "ok: $1 has no $2"
}
id_of() { awk '/^ready/{print $2}' "$WORK/$1.out"; }
port_of() { awk '/^ready/{sub("tcp=","",$3); print $3}' "$WORK/$1.out"; }

# The phone's data before pairing: contacts, a thread with an image, a group, a long thread.
mkdir -p "$WORK/contacts"
printf 'BEGIN:VCARD\r\nVERSION:2.1\r\nUID:ann\r\nFN:Ann Example\r\nTEL;CELL:+15551234567\r\nEND:VCARD\r\n' >"$WORK/contacts/ann.vcf"
printf 'BEGIN:VCARD\r\nVERSION:2.1\r\nUID:anna\r\nFN:Anna Other\r\nTEL;CELL:+15559876543\r\nEND:VCARD\r\n' >"$WORK/contacts/anna.vcf"
head -c 30000 /dev/urandom >"$WORK/phone-photo.png"
head -c 40000 /dev/urandom >"$WORK/desk-photo.jpg"

start 3 phone --contacts "$WORK/contacts"
PHONE=$(id_of phone)
send 3 sms-receive +15551234567 hello from the phone "|" "$WORK/phone-photo.png"
send 3 sms-receive +15559990000,+15551234567 group hi
PAUSE=0.02
for i in $(seq 1 25); do send 3 sms-receive +15550000025 page $i; done
PAUSE=1
expect phone "^sms-stored thread=3 id=27"

start 4 desk --peer "127.0.0.1:$(port_of phone)"
DESK=$(id_of desk)
DBUS_SESSION_BUS_ADDRESS=$(cat "$WORK/desk.bus") "$PLAYER" e2e "E2E Player" >"$WORK/player.log" 2>&1 & PIDS+=($!)
expect desk "^connected $PHONE "
send 4 pair "$PHONE"
expect phone "^pair-request $DESK"
send 3 accept "$DESK"
expect desk "^paired $PHONE"

echo "--- contacts"
expect desk "^contacts-sync $PHONE fetch=2 removed=0"
expect desk "^contacts-received $PHONE 2"
BOOK=$WORK/desk.cfg/kpeoplevcard/kdeconnect-$PHONE
grep -q "X-KDECONNECT-ID-DEV-$DESK:ann" "$BOOK/ann.vcf" && echo "ok: Ann stored in the per-device folder"
send 4 contacts "$PHONE" ann
expect desk "^contact $PHONE \"Ann Example\" \"+15551234567\""
expect desk "^contact $PHONE \"Anna Other\" \"+15559876543\""
send 3 contact-add Bob Builder "|" +15557654321
send 4 contacts "$PHONE" 765
expect desk "^contacts-sync $PHONE fetch=1 removed=0"
send 4 contacts "$PHONE" 765
expect desk "^contact $PHONE \"Bob Builder\" \"+15557654321\""

echo "--- conversations and threads"
expect desk "^sms-cached $PHONE "
send 4 sms-conversations "$PHONE"
expect desk "^sms-conversation $PHONE thread=3 id=27 .* received \[\"+15550000025\"\] \"page 25\""
expect desk "^sms-conversation $PHONE thread=2 id=2 .* \[\"+15559990000\",\"+15551234567\"\] \"group hi\""
expect desk "^sms-conversation $PHONE thread=1 id=1 .*\"hello from the phone\" attachments=\[1:image/png:\"phone-photo.png\"\]"
send 4 sms-thread "$PHONE" 3
expect desk "^sms-thread-loaded $PHONE 3 2[0-9]"
expect desk "^sms-msg $PHONE thread=3 id=27 .*\"page 25\""
absent desk "\"page 1\"$"
send 4 sms-thread "$PHONE" 3 older
expect desk "^sms-msg $PHONE thread=3 id=3 .*\"page 1\""
echo "ok: an older page loads the start of the thread"

echo "--- attachments, phone to desk"
send 4 sms-attachment "$PHONE" 1
expect desk "^sms-attachment-saved $PHONE "
cmp "$WORK/phone-photo.png" "$WORK/desk.cfg/sms-cache/$PHONE/attachments/phone-photo.png" && echo "ok: attachment intact"

echo "--- sending"
send 4 sms-send "$PHONE" +15557770000 "|" emoji 😀 ✓ 👍🏽
expect phone "^sms-send $DESK thread=4 to=\[\"+15557770000\"\] body=\"emoji 😀 ✓ 👍🏽\" attachments=0"
expect desk "^sms-message $PHONE thread=4 id=28 .* sent \[\"+15557770000\"\] \"emoji 😀 ✓ 👍🏽\""
send 4 sms-send "$PHONE" Ann Example "|" by name
expect phone "^sms-send $DESK thread=1 to=\[\"+15551234567\"\] body=\"by name\""
send 4 sms-send "$PHONE" ann "|" ambiguous
expect desk "^error \"ann\" matches several numbers: Ann Example <+15551234567>, Anna Other <+15559876543>"
send 4 sms-send "$PHONE" Bob,+15559990000 "|" group from desk "|" "$WORK/desk-photo.jpg"
expect phone "^sms-send $DESK thread=5 to=\[\"+15557654321\",\"+15559990000\"\] body=\"group from desk\" attachments=1"
cmp "$WORK/phone.cfg/attachments/"*-desk-photo.jpg "$WORK/desk-photo.jpg" && echo "ok: image sent intact"
expect desk "^sms-message $PHONE thread=5 .*\"group from desk\" attachments=\[[0-9]*:image/jpeg:\"desk-photo.jpg\"\]"
send 4 sms-reply "$PHONE" 2 reply to the group
expect phone "^sms-send $DESK thread=2 to=\[\"+15559990000\",\"+15551234567\"\] body=\"reply to the group\""

echo "--- incoming push"
send 3 sms-receive +15557770000 got it 🎉
expect desk "^sms-message $PHONE thread=4 id=[0-9]* .* received \[\"+15557770000\"\] \"got it 🎉\""

echo "--- calls"
DBUS_SESSION_BUS_ADDRESS=$(cat "$WORK/desk.bus") gdbus call --session --dest org.mpris.MediaPlayer2.e2e \
  --object-path /org/mpris/MediaPlayer2 --method org.mpris.MediaPlayer2.Player.Play >/dev/null
send 3 call ringing +15551234567 Ann Example
expect desk "^telephony $PHONE ringing name=\"Ann Example\" number=\"+15551234567\"$"
expect notify.log "Incoming call from Ann Example"
expect desk "^call-paused \"org.mpris.MediaPlayer2.e2e\""
expect player.log "call Pause"
send 4 mute "$PHONE"
expect phone "^mute-requested $DESK"
send 3 call idle -
expect desk "^telephony $PHONE ringing name=\"Ann Example\" number=\"+15551234567\" cancel"
expect desk "^telephony $PHONE missedCall name=\"Ann Example\""
expect notify.log "Missed call from Ann Example"
expect desk "^call-resumed \"org.mpris.MediaPlayer2.e2e\""
[ "$(grep -c "call Play" "$WORK/player.log")" = 2 ] && echo "ok: the player plays again"

echo "--- offline"
echo quit >&3; sleep 1
expect desk "^disconnected $PHONE"
send 4 sms-thread "$PHONE" 4
expect desk "^sms-thread-loaded $PHONE 4 2 cached"
send 4 sms-conversations "$PHONE"
expect desk "^sms-cached-only $PHONE offline"
send 4 contacts "$PHONE" bob
expect desk "^contacts-cached-only $PHONE offline"
echo "PASS"
