#!/bin/bash
# End-to-end run of remote presentation and drawing between two kdeconnect-rs clients on one
# machine: "phone" drives, "desk" shows, on a virtual X screen (Xvfb), first without and then
# with a compositor. Checks that slide keys reach the focused window, that the laser pointer and
# the ink appear where they should and go away, and that clicks pass through the overlay.
#
# Needs Xvfb, xev, xdotool, ImageMagick's import, python3 with Pillow, xcompmgr, and the release
# build. Usage: e2e/presenter.sh
set -euo pipefail
BIN=$(cd "$(dirname "$0")/.." && pwd)/target/release/kdeconnect-rs
WORK=$(mktemp -d)
export DISPLAY=:77
Xvfb $DISPLAY -screen 0 1280x720x24 >/dev/null 2>&1 & XVFB=$!
PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done; kill $XVFB; rm -rf "$WORK"; }
trap cleanup EXIT
sleep 1
start() { # start NAME [args]: a client with a fifo and logs in $WORK/NAME
  mkdir -p "$WORK/$1"; mkfifo "$WORK/$1/in"
  local n=$1; shift
  (exec 3<>"$WORK/$n/in"; exec "$BIN" --config "$WORK/$n/cfg" --name "$n" --downloads "$WORK/$n/dl" "$@" <&3 \
    >"$WORK/$n/out" 2>"$WORK/$n/err") & PIDS+=($!)
}
fail() { echo "FAIL: $*"; exit 1; }
expect() { grep -q -- "$2" "$WORK/$1/out" || { echo "FAIL: $1 has no '$2'"; cat "$WORK/$1/out" "$WORK/$1/err"; exit 1; }; echo "ok: $2"; }
# Both clients share UDP 1716 on this machine, and each rate-limits by source address, so the
# phone is announced from 127.0.0.2 by broadcast; the desk then connects from 127.0.0.1.
announce() {
  python3 - "$WORK/phone/out" <<'PY'
import json, socket, sys
dev, port = open(sys.argv[1]).readline().split()[1:3]
np = {"id": 0, "type": "kdeconnect.identity", "body": {"deviceId": dev, "deviceName": "phone", "deviceType": "phone",
      "protocolVersion": 8, "tcpPort": int(port.split("=")[1]), "incomingCapabilities": [], "outgoingCapabilities": []}}
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
s.bind(("127.0.0.2", 0)); s.sendto((json.dumps(np) + "\n").encode(), ("127.255.255.255", 1716))
PY
}
pixel() { python3 -c "from PIL import Image; print(*Image.open('$1').convert('RGB').getpixel(($2,$3)))"; }
red_at() { [ "$(pixel "$1" "$2" "$3" | awk '{print ($1>200 && $2<120) ? 1 : 0}')" = 1 ]; }
ink_at() { [ "$(pixel "$1" "$2" "$3" | awk '{print ($1>200 && $2>150 && $3<100) ? 1 : 0}')" = 1 ]; }

xev -geometry 500x400+40+40 >"$WORK/xev.log" 2>&1 & PIDS+=($!)
sleep 1
WIN=$(xdotool search --name "Event Tester" | head -1)
xdotool windowfocus "$WIN"

run_round() { # run_round LABEL
  start desk --input x11
  sleep 1
  start phone
  sleep 1
  announce; sleep 3
  expect desk "^connected "
  DESK=$(awk '/^ready/{print $2}' "$WORK/desk/out")
  echo "pair $DESK" > "$WORK/phone/in"; sleep 1
  PHONE=$(awk '/^ready/{print $2}' "$WORK/phone/out")
  echo "accept $PHONE" > "$WORK/desk/in"; sleep 2
  expect desk "^paired $PHONE"
  p() { echo "$*" > "$WORK/phone/in"; sleep 0.4; }

  # Slide keys reach the focused window.
  local before; before=$(grep -c "KeyPress" "$WORK/xev.log" || true)
  p present "$DESK" next; p present "$DESK" previous; p present "$DESK" start; p present "$DESK" stop
  p present "$DESK" zoom-in
  local keys; keys=$(tail -n +1 "$WORK/xev.log" | grep -A2 KeyPress | grep -o "keysym 0x[0-9a-f]*, [A-Za-z_0-9]*" | awk '{print $3}' | tail -n 9 | tr '\n' ' ')
  for k in Next Prior F5 Escape Control_L plus; do
    [[ " $keys " == *" $k "* ]] || { echo "FAIL ($1): key $k missing: $keys"; exit 1; }
  done
  echo "ok ($1): slide keys arrive: $keys"

  # The pointer starts in the middle, moves by the deltas (y scaled by 16:9) and times out.
  # As the gyroscope does: a stream of small moves, five of (0.03, 0.01).
  for i in 1 2 3 4 5; do echo "pointer $DESK 0.03 0.01" > "$WORK/phone/in"; sleep 0.08; done
  import -window root "$WORK/p.png"
  red_at "$WORK/p.png" 838 424 || fail "($1): laser pointer at (832, 424) (its rim, 6 px right)"; echo "ok ($1): laser pointer at (832, 424)"
  ! red_at "$WORK/p.png" 646 360 || fail "($1): and not left in the middle"; echo "ok ($1): and not left in the middle"
  sleep 0.8; import -window root "$WORK/p2.png"
  ! red_at "$WORK/p2.png" 838 424 || fail "($1): pointer gone after 500 ms"; echo "ok ($1): pointer gone after 500 ms"
  echo "pointer $DESK 0 0" > "$WORK/phone/in"; sleep 0.2; p pointer-stop "$DESK"
  import -window root "$WORK/p3.png"
  ! red_at "$WORK/p3.png" 646 360 || fail "($1): pointer-stop hides it"; echo "ok ($1): pointer-stop hides it"

  # Drawing: a 1000x600 pad maps to the screen at 1.2x, centred (offset 40, 0).
  p draw-start "$DESK" 1000 600
  for x in $(seq 100 20 600); do echo "draw-pen $DESK $x 250 0.8" > "$WORK/phone/in"; sleep 0.01; done
  p draw-up "$DESK"
  for x in $(seq 330 10 370); do echo "draw-erase $DESK $x 250 1" > "$WORK/phone/in"; sleep 0.01; done
  p draw-up "$DESK"
  sleep 0.3; import -window root "$WORK/d.png"
  ink_at "$WORK/d.png" 280 300 || fail "($1): ink at pad (200, 250) = screen (280, 300)"; echo "ok ($1): ink at pad (200, 250) = screen (280, 300)"
  ink_at "$WORK/d.png" 700 300 || fail "($1): ink at pad (550, 250) = screen (700, 300)"; echo "ok ($1): ink at pad (550, 250) = screen (700, 300)"
  ! ink_at "$WORK/d.png" 460 300 || fail "($1): rubbed out at pad (350, 250)"; echo "ok ($1): rubbed out at pad (350, 250)"
  ! ink_at "$WORK/d.png" 280 400 || fail "($1): nothing off the stroke"; echo "ok ($1): nothing off the stroke"
  # A click on the ink goes to the window under it.
  local clicks; clicks=$(grep -c ButtonPress "$WORK/xev.log" || true)
  xdotool mousemove 280 300 click 1; sleep 0.3
  [ "$(grep -c ButtonPress "$WORK/xev.log")" -gt "$clicks" ] || fail "($1): click went through the ink"
  echo "ok ($1): click went through the ink"
  p draw-end "$DESK"; sleep 0.3; import -window root "$WORK/e.png"
  ! ink_at "$WORK/e.png" 280 300 || fail "($1): ink gone when the session ends"; echo "ok ($1): ink gone when the session ends"
  expect desk "^draw-ended $PHONE"
  echo quit > "$WORK/phone/in"; echo quit > "$WORK/desk/in"; sleep 1
  rm -rf "$WORK/desk" "$WORK/phone"
}

run_round "no compositor"
xcompmgr >/dev/null 2>&1 & PIDS+=($!)
sleep 0.5
run_round "compositor"
echo PASS
