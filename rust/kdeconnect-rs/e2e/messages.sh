#!/bin/bash
# End-to-end run of the SMS, contacts and remote keyboard plugins against a real KDE Connect
# desktop (kdeconnectd) on the same machine:
# - contacts: the desktop syncs our vCard folder into its address book on pairing, and picks up
#   a contact added later;
# - SMS: the desktop lists our conversations, loads a thread, downloads an attachment, replies,
#   starts a new conversation with an attachment, and sees each change pushed back;
# - remote keyboard: keys typed on the desktop reach a window on a virtual X screen (Xvfb) and
#   are acknowledged.
#
# Needs kdeconnectd on the session bus in $DBUS_SESSION_BUS_ADDRESS, kdeconnect-cli, gdbus,
# dbus-monitor, Xvfb, xev, xdotool and the release build. Usage: e2e/messages.sh <LAN IP>
set -euo pipefail
IP=${1:?usage: $0 <lan-ip>}
BIN=$(cd "$(dirname "$0")/.." && pwd)/target/release/kdeconnect-rs
WORK=$(mktemp -d)
export DISPLAY=:78
Xvfb $DISPLAY -screen 0 800x600x24 >/dev/null 2>&1 & XVFB=$!
sleep 1
xev -geometry 400x300+20+20 >"$WORK/xev.log" 2>&1 & XEV=$!
sleep 1
xdotool windowfocus "$(xdotool search --name "Event Tester" | head -1)"

mkfifo "$WORK/in"
mkdir -p "$WORK/contacts"
printf 'BEGIN:VCARD\r\nVERSION:2.1\r\nN:;Ann Example;;;\r\nFN:Ann Example\r\nTEL;CELL:+15551234567\r\nEND:VCARD\r\n' \
  >"$WORK/contacts/ann.vcf"
echo "attached text" >"$WORK/note-$$.txt"
head -c 50000 /dev/urandom >"$WORK/photo.png"
exec 3<>"$WORK/in"
"$BIN" --config "$WORK/cfg" --name "Rust SMS E2E" --peer "$IP" --downloads "$WORK/dl" \
  --contacts "$WORK/contacts" --input x11 <&3 >"$WORK/out" 2>"$WORK/err" &
PID=$!
trap 'echo quit >&3; wait $PID || true; kill $XEV $XVFB 2>/dev/null || true; rm -rf "$WORK"' EXIT
send() { echo "$*" >&3; sleep 1; }
expect() { grep -q -- "$1" "$WORK/out" || { echo "FAIL: no '$1'"; cat "$WORK/out" "$WORK/err"; exit 1; }; echo "ok: $1"; }
fail() { echo "FAIL: $*"; exit 1; }

sleep 2
ME=$(awk '/^ready/{print $2}' "$WORK/out")
kdeconnect-cli --refresh; sleep 4
expect "^connected "
PEER=$(awk '/^connected/{print $2; exit}' "$WORK/out")
DEV=/modules/kdeconnect/devices/$ME
call() { gdbus call --session --dest org.kde.kdeconnect --object-path "$DEV$1" --method "$2" "${@:3}"; }
monitor() { # monitor FILE INTERFACE: signals for 6 s in the background
  timeout 6 dbus-monitor --session "type='signal',interface='$2'" >"$1" 2>&1 &
  sleep 1
}

# Messages that are already on the "phone" before pairing.
send sms-receive +15551234567 hello from rust "|" "$WORK/note-$$.txt"
send sms-receive +15559990000,+15551234567 group hi
expect "^sms-stored thread=2 id=2"

kdeconnect-cli -d "$ME" --pair; sleep 1
expect "^pair-request $PEER"
send accept "$PEER"
sleep 2
expect "^paired $PEER"

# Contacts: synced into the desktop's address book with our metadata.
BOOK=$HOME/.local/share/kpeoplevcard/kdeconnect-$ME
expect "^contacts-sent $PEER 1"
grep -q "FN:Ann Example" "$BOOK/ann.vcf" && grep -q "X-KDECONNECT-ID-DEV-$PEER:ann" "$BOOK/ann.vcf" \
  || fail "ann.vcf not in $BOOK"
echo "ok: desktop address book has Ann"
send contact-add Bob Builder "|" +15557654321
BOB=$(awk '/^contact-added/{print $2}' "$WORK/out")
call /contacts org.kde.kdeconnect.device.contacts.synchronizeRemoteWithLocal >/dev/null; sleep 2
grep -q "FN:Bob Builder" "$BOOK/$BOB.vcf" || fail "Bob not synced"
echo "ok: desktop picked up a new contact"

# SMS: the desktop lists conversations, newest first.
call "" org.kde.kdeconnect.device.conversations.requestAllConversationThreads >/dev/null; sleep 2
LIST=$(call "" org.kde.kdeconnect.device.conversations.activeConversations)
echo "$LIST" | grep -q "'group hi', \[('+15559990000',), ('+15551234567',)\]" || fail "no group thread: $LIST"
echo "$LIST" | grep -q "'hello from rust'.*'text/plain', '', 'note-$$.txt'" || fail "no attachment: $LIST"
echo "ok: desktop lists both conversations"

monitor "$WORK/mon1" org.kde.kdeconnect.device.conversations
call "" org.kde.kdeconnect.device.conversations.requestConversation 1 0 10 >/dev/null; sleep 3
grep -q "member=conversationLoaded" "$WORK/mon1" && grep -q '"hello from rust"' "$WORK/mon1" || fail "thread not loaded"
echo "ok: desktop loaded a thread"

# The desktop only asks for an attachment it has not cached, hence the unique name.
call /sms org.kde.kdeconnect.device.sms.getAttachment 1 note-$$.txt >/dev/null; sleep 2
expect "^sent kdeconnect.sms.attachment_file 14"
GOT=$(find "$HOME/.cache/kdeconnect.daemon" -name note-$$.txt -newer "$WORK/in" | head -1)
cmp "$GOT" "$WORK/note-$$.txt" || fail "attachment differs"
echo "ok: desktop downloaded the attachment"

monitor "$WORK/mon2" org.kde.kdeconnect.device.conversations
call "" org.kde.kdeconnect.device.conversations.replyToConversation 1 "reply from desktop ✓" "[]" >/dev/null; sleep 2
expect "^sms-send $PEER thread=1 to=\[\"+15551234567\"\] body=\"reply from desktop ✓\" attachments=0"
sleep 2
grep -q '"reply from desktop ✓"' "$WORK/mon2" || fail "the sent reply was not pushed back"
echo "ok: the reply shows in the desktop's conversation"

call "" org.kde.kdeconnect.device.conversations.sendWithoutConversation "[<('+15557770000',)>]" "new thread" \
  "[<'$WORK/photo.png'>]" >/dev/null; sleep 2
expect "^sms-send $PEER thread=3 to=\[\"+15557770000\"\] body=\"new thread\" attachments=1"
cmp "$WORK/cfg/attachments/"*-photo.png "$WORK/photo.png" || fail "sent attachment differs"
grep -q '"mime_type":"image/png"' "$WORK/cfg/messages.json" || fail "attachment type lost"
echo "ok: new conversation with an attachment"

monitor "$WORK/mon3" org.kde.kdeconnect.device.conversations
send sms-receive +15557770000 got it
sleep 2
grep -q '"got it"' "$WORK/mon3" || fail "incoming message not pushed"
echo "ok: an incoming message is pushed to the desktop"

# Remote keyboard: the desktop sees a keyboard, types, and gets acknowledgements.
call /remotekeyboard org.freedesktop.DBus.Properties.Get org.kde.kdeconnect.device.remotekeyboard remoteState \
  | grep -q true || fail "remoteState is not true"
echo "ok: desktop sees our keyboard"
monitor "$WORK/mon4" org.kde.kdeconnect.device.remotekeyboard
call /remotekeyboard org.kde.kdeconnect.device.remotekeyboard.sendKeyPress "q" 0 false false false true >/dev/null
call /remotekeyboard org.kde.kdeconnect.device.remotekeyboard.sendKeyPress "" 12 false false false true >/dev/null
call /remotekeyboard org.kde.kdeconnect.device.remotekeyboard.sendKeyPress "z" 0 false false false false >/dev/null
sleep 3
expect "^input $PEER x11 key \"q\""
expect "^input $PEER x11 key Return"
grep -q '(keysym 0x71, q)' "$WORK/xev.log" || fail "q did not reach the window"
grep -q '(keysym 0xff0d, Return)' "$WORK/xev.log" || fail "Return did not reach the window"
grep -q '(keysym 0x7a, z)' "$WORK/xev.log" || fail "z did not reach the window"
echo "ok: keys reach the focused window"
[ "$(grep -c "member=keyPressReceived" "$WORK/mon4")" = 2 ] || fail "expected 2 acks: $(cat "$WORK/mon4")"
echo "ok: the two keys that asked for it were acknowledged"

send unpair "$PEER"
expect "^unpaired $PEER"
echo "PASS"
