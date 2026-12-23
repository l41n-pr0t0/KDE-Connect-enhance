#!/bin/sh
# Removes what install.sh set up (ADR-026):
#   curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/uninstall.sh | sh
# Add `-s -- --purge` after `sh` to also delete the configuration (keys, paired devices,
# messages) and the source checkout. Packages installed by install.sh are left in place.
set -eu

PURGE=
for a in "$@"; do
    case $a in
        --purge) PURGE=1 ;;
        -h | --help) echo "usage: uninstall.sh [--purge]"; exit 0 ;;
        *) echo "unknown argument $a (usage: uninstall.sh [--purge])" >&2; exit 2 ;;
    esac
done

DATA=${XDG_DATA_HOME:-$HOME/.local/share}/klink
BIN=$HOME/.local/bin
UNIT_DIR=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
UNIT=klink.service

say() { printf '==> %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
have() { command -v "$1" >/dev/null 2>&1; }

SUDO=
can_root() {
    [ "$(id -u)" = 0 ] && return 0
    have sudo || return 1
    if sudo -n true 2>/dev/null; then SUDO="sudo -n"; return 0; fi
    if (: </dev/tty) 2>/dev/null; then SUDO="sudo"; return 0; fi
    return 1
}

if have systemctl && systemctl --user show-environment >/dev/null 2>&1; then
    systemctl --user disable --now -q "$UNIT" 2>/dev/null || true
fi
if [ -f "$UNIT_DIR/$UNIT" ]; then
    rm -f "$UNIT_DIR/$UNIT"
    say "removed the service $UNIT"
    if have systemctl && systemctl --user show-environment >/dev/null 2>&1; then
        systemctl --user daemon-reload
    fi
fi

pkill -f "$BIN/knit" 2>/dev/null || true
rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/io.github.l41n_pr0t0.klink-tray.desktop"
rm -f "$BIN/klink" "$BIN/klink-relay" "$BIN/knit"
# scrcpy that install.sh downloaded (only its own links).
for l in scrcpy adb; do
    if [ "$(readlink "$BIN/$l" 2>/dev/null)" = "$DATA/scrcpy/$l" ]; then rm -f "$BIN/$l"; fi
done
rm -rf "$DATA/scrcpy"
say "removed $BIN/klink, $BIN/klink-relay and $BIN/knit"

SHARE=${XDG_DATA_HOME:-$HOME/.local/share}
if have kpackagetool6; then
    kpackagetool6 -t Plasma/Applet -r io.github.l41n_pr0t0.klink >/dev/null 2>&1 || true
fi
rm -f "$SHARE/applications/io.github.l41n_pr0t0.klink.desktop" "$SHARE/icons/hicolor/scalable/apps/klink.svg"
say "removed the Knit panel"

# Only the firewall rules install.sh added (it records them).
FW_MARK=$DATA/firewall
if [ -f "$FW_MARK" ]; then
    fw=$(cat "$FW_MARK")
    if ! can_root; then
        warn "root is needed to remove the $fw rules for ports 1714-1764; remove them by hand"
    elif [ "$fw" = firewalld ]; then
        $SUDO firewall-cmd -q --permanent --remove-port=1714-1764/tcp --remove-port=1714-1764/udp || true
        $SUDO firewall-cmd -q --reload || true
        rm -f "$FW_MARK"
        say "closed ports 1714-1764 in firewalld"
    elif [ "$fw" = ufw ]; then
        $SUDO ufw delete allow 1714:1764/udp >/dev/null || true
        $SUDO ufw delete allow 1714:1764/tcp >/dev/null || true
        rm -f "$FW_MARK"
        say "closed ports 1714-1764 in ufw"
    fi
fi

if [ -n "$PURGE" ]; then
    rm -rf "$DATA" "$HOME/.config/klink"
    say "removed the source, the configuration and paired devices"
else
    say "kept the configuration (~/.config/klink) and the source ($DATA); --purge removes them"
fi
