#!/bin/bash
# End-to-end run of USB mirroring with stand-ins for adb and scrcpy, so it needs no phone:
# the fake adb reports whatever devices "$WORK/devices" lists, and the fake scrcpy logs its
# arguments and waits to be closed. Checks: an unauthorized phone is reported and not mirrored;
# once authorized, a paired phone is matched by name and mirrored with control; unplugging
# closes the window; closing the window by hand is reported and not reopened; an unknown phone
# is reported as unpaired until `usb-link`; `usb-input` reaches `adb shell input`; quitting
# closes every window.
#
# Needs the release build. Usage: e2e/mirror.sh
set -euo pipefail
BIN=$(cd "$(dirname "$0")/.." && pwd)/target/release/kdeconnect-rs
WORK=$(mktemp -d)
PID=
cleanup() { if [ -n "$PID" ]; then kill "$PID" 2>/dev/null || true; fi; pkill -f "$WORK/window" 2>/dev/null || true; rm -rf "$WORK"; }
trap cleanup EXIT

PIXEL=0123456789abcdef0123456789abcdef
GALAXY=fedcba9876543210fedcba9876543210
mkdir -p "$WORK/cfg/trusted"
cert=$(printf 'not a real certificate' | base64)
for dev in "$PIXEL:Pixel 8" "$GALAXY:Work phone"; do
  cat >"$WORK/cfg/trusted/${dev%%:*}.json" <<EOF
{"device_id": "${dev%%:*}", "device_name": "${dev#*:}", "device_type": "phone", "protocol_version": 8, "certificate": "$cert"}
EOF
done

cat >"$WORK/adb" <<EOF
#!/bin/bash
echo "\$*" >>"$WORK/adb.log"
case "\$1" in
  version) echo "Android Debug Bridge version 1.0.41"; exit 0;;
  devices) echo "List of devices attached"; cat "$WORK/devices"; echo; exit 0;;
  -s) serial=\$2; shift 2;;
esac
if [ "\$1" = shell ] && [[ "\$2" == *device_name* ]]; then cat "$WORK/facts-\$serial" 2>/dev/null; fi
exit 0
EOF
cat >"$WORK/scrcpy" <<EOF
#!/bin/bash
echo "\$*" >>"$WORK/scrcpy.log"
exec -a "$WORK/window" sleep 1000
EOF
chmod +x "$WORK/adb" "$WORK/scrcpy"
: >"$WORK/devices"
SEP=--kdeconnect-rs--
printf 'Pixel 8\n%s\nnull\n%s\nGoogle\n%s\nPixel 8\n%s\n%s\npackage:/data/app/org.kde.kdeconnect_tp/base.apk\n' $SEP $SEP $SEP $SEP $SEP >"$WORK/facts-PX1"
printf 'Moto\n%s\nnull\n%s\nmotorola\n%s\nmoto g\n%s\n%s\n\n' $SEP $SEP $SEP $SEP $SEP >"$WORK/facts-MT1"

mkfifo "$WORK/in"
(exec 3<>"$WORK/in"; exec "$BIN" --mirror auto --config "$WORK/cfg" --name desk --downloads "$WORK/dl" \
  --adb "$WORK/adb" --scrcpy "$WORK/scrcpy" <&3 >"$WORK/out" 2>"$WORK/err") & PID=$!
exec 4>"$WORK/in"
say() { echo "$*" >&4; }
wait_for() { # wait_for PATTERN [FILE]: up to 8 s
  for _ in $(seq 80); do grep -q -- "$1" "${2:-$WORK/out}" 2>/dev/null && { echo "ok: $1"; return; }; sleep 0.1; done
  echo "FAIL: no '$1'"; cat "$WORK/out" "$WORK/err"; exit 1
}
wait_for "^ready "

echo "PX1 unauthorized usb:1-1 transport_id:1" >"$WORK/devices"
wait_for "usb-unauthorized PX1"
sleep 2
[ ! -s "$WORK/scrcpy.log" ] || { echo "FAIL: mirrored an unauthorized phone"; exit 1; }

echo "PX1 device usb:1-1 product:shiba model:Pixel_8 device:shiba transport_id:1" >"$WORK/devices"
wait_for "usb-connected PX1 device=$PIXEL name=\"Pixel 8\" app=yes"
wait_for "mirror-started PX1 device=$PIXEL"
wait_for "--serial PX1 --window-title Pixel 8 (KDE Connect) --stay-awake" "$WORK/scrcpy.log"

say "usb"
wait_for "usb PX1 device Mirroring device=$PIXEL"

say "usb-input pix key home"
wait_for "usb-input PX1 keyevent"
wait_for "\-s PX1 shell input keyevent KEYCODE_HOME" "$WORK/adb.log"
say "usb-input PX1 text hi there"
wait_for "\-s PX1 shell input text 'hi%sthere'" "$WORK/adb.log"
say "phone-set pix dnd on"
wait_for "phone-set PX1 dnd on"
wait_for "\-s PX1 shell cmd notification set_dnd on" "$WORK/adb.log"
# No LAN link in this test, so no address to reach the phone at over Wi-Fi.
say "mirror-wifi pix"
wait_for "its address is unknown"

: >"$WORK/devices"
wait_for "mirror-stopped PX1 unplugged"
wait_for "usb-unplugged PX1"
sleep 0.5
[ "$(pgrep -fc "$WORK/window" || true)" = 0 ] || { echo "FAIL: window left open after unplug"; exit 1; }
echo "ok: window closed on unplug"

# Plugged in again: mirrored again; closed by hand: reported, not reopened.
echo "PX1 device usb:1-1 model:Pixel_8 transport_id:2" >"$WORK/devices"
wait_for "mirror-started PX1.*"
for _ in $(seq 30); do [ "$(grep -c -- --serial "$WORK/scrcpy.log")" = 2 ] && break; sleep 0.1; done
pkill -f "$WORK/window"
wait_for "mirror-stopped PX1 exit="
sleep 3
[ "$(grep -c -- --serial "$WORK/scrcpy.log")" = 2 ] || { echo "FAIL: reopened a window closed by hand"; exit 1; }
echo "ok: not reopened"
say "mirror PX1 --max-size 1024"
wait_for "\-\-stay-awake --max-size 1024" "$WORK/scrcpy.log"
say "mirror-stop"
wait_for "mirror-stopped PX1 closed"
say "mirror-audio PX1"
wait_for "\-\-stay-awake --no-video --no-window" "$WORK/scrcpy.log"
say "mirror-stop"
wait_for "mirror-stopped PX1 closed"

# An unknown phone: reported, mirrored once it is linked to a paired device.
echo "MT1 device usb:1-2 model:moto_g transport_id:3" >"$WORK/devices"
wait_for "usb-unpaired MT1 name=\"Moto\" app=no"
say "usb-link MT1 fedc"
wait_for "usb-linked MT1 device=$GALAXY"
wait_for "mirror-started MT1 device=$GALAXY name=\"Work phone (KDE Connect)\""
grep -q "\"MT1\": \"$GALAXY\"" "$WORK/cfg/usb.json" && echo "ok: link saved"

say "quit"
for _ in $(seq 30); do kill -0 "$PID" 2>/dev/null || break; sleep 0.1; done
sleep 0.3
[ "$(pgrep -fc "$WORK/window" || true)" = 0 ] || { echo "FAIL: window left open after quit"; exit 1; }
echo "ok: windows closed on quit"
echo "PASS"
