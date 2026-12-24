#!/bin/sh
# Installs or updates klink for this user (ADR-026):
#   curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/install.sh | sh
# Fedora (dnf), Debian and Ubuntu (apt-get), Arch (pacman). Run it again to update.
# On x86_64 it downloads the latest release's prebuilt binaries (ADR-043); it builds from source
# when there is no release, on other CPUs, or when asked to.
# Environment: KLINK_FROM_SOURCE=1 (always build), KLINK_REPO (git URL or path to clone, default
# the GitHub repo), KLINK_BRANCH (default main); either of the last two also means a source build.
set -eu

RELEASES=${KLINK_RELEASES:-https://github.com/l41n-pr0t0/Knit/releases/latest/download}
MODE=release
if [ -n "${KLINK_REPO:-}${KLINK_BRANCH:-}" ] || [ "${KLINK_FROM_SOURCE:-}" = 1 ] || [ "$(uname -m)" != x86_64 ]; then
    MODE=source
fi
REPO=${KLINK_REPO:-https://github.com/l41n-pr0t0/Knit.git}
BRANCH=${KLINK_BRANCH:-main}
DATA=${XDG_DATA_HOME:-$HOME/.local/share}/klink
SRC=$DATA/src
BIN=$HOME/.local/bin
UNIT_DIR=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
UNIT=klink.service

say() { printf '==> %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
have() { command -v "$1" >/dev/null 2>&1; }

if [ -f /etc/NIXOS ]; then
    warn "this is NixOS: install Knit with its flake instead (programs.knit.enable = true; see the README)"
    exit 1
fi

# Prebuilt release: download, check its checksum, and check it runs on this system's C library.
fetch_release() {
    have curl && have sha256sum && have tar || return 1
    f=knit-x86_64-linux.tar.gz
    tmp=$DATA/release.new
    rm -rf "$tmp" && mkdir -p "$tmp" || return 1
    if ! curl -fsSL -o "$tmp/$f" "$RELEASES/$f" || ! curl -fsSL -o "$tmp/$f.sha256" "$RELEASES/$f.sha256"; then
        rm -rf "$tmp"; return 1
    fi
    if ! (cd "$tmp" && sha256sum -c --quiet "$f.sha256" >/dev/null 2>&1); then
        warn "the download does not match its checksum"; rm -rf "$tmp"; return 1
    fi
    tar -xzf "$tmp/$f" -C "$tmp" || { rm -rf "$tmp"; return 1; }
    if ! "$tmp/knit-x86_64-linux/bin/klink" --help 2>&1 | grep -q '^usage:'; then
        warn "the prebuilt binary does not run here (C library too old?)"; rm -rf "$tmp"; return 1
    fi
    rm -rf "$DATA/release" && mv "$tmp/knit-x86_64-linux" "$DATA/release" && rm -rf "$tmp"
}
mkdir -p "$DATA"
if [ "$MODE" = release ]; then
    say "downloading the latest Knit release"
    if fetch_release; then
        say "got Knit $(cat "$DATA/release/VERSION")"
    else
        say "no usable release download: building from source instead"
        MODE=source
    fi
fi

# sudo only when something needs root: none as root; a password prompt only with a terminal.
SUDO=
can_root() {
    [ "$(id -u)" = 0 ] && return 0
    have sudo || return 1
    if sudo -n true 2>/dev/null; then SUDO="sudo -n"; return 0; fi
    if (: </dev/tty) 2>/dev/null; then SUDO="sudo"; return 0; fi
    return 1
}

# Package names: build tools (required), then runtime tools (optional, skipped when the
# distro does not package them).
# Fedora Atomic (Silverblue, Kinoite, Bazzite...): packages come from rpm-ostree and a reboot.
if [ -e /run/ostree-booted ]; then
    PM=
    [ "$MODE" = release ] || warn "building from source needs a toolbox here (toolbox enter), then run this again"
    say "an image-based system: install the tools with"
    say "  sudo rpm-ostree install android-tools wl-clipboard xclip libnotify pulseaudio-utils wtype fuse-sshfs pipewire-gstreamer gstreamer1-plugins-bad-free gstreamer1-plugin-openh264"
    say "  and scrcpy from https://copr.fedorainfracloud.org/coprs/zeno/scrcpy/ (then reboot)"
elif have dnf; then
    PM=dnf
    BUILD="git gcc pkgconf-pkg-config curl ca-certificates"
    RUNTIME="android-tools scrcpy fuse-sshfs wl-clipboard xclip libnotify pulseaudio-utils wtype gstreamer1 pipewire-gstreamer gstreamer1-plugins-base gstreamer1-plugins-bad-free gstreamer1-plugin-openh264"
    installed() { rpm -q "$1" >/dev/null 2>&1; }
    available() { dnf -q list --available "$1" >/dev/null 2>&1; }
    refresh() { :; }
    pm_install() { $SUDO dnf install -y "$@"; }
elif have apt-get; then
    PM=apt-get
    BUILD="git build-essential pkg-config curl ca-certificates"
    RUNTIME="adb scrcpy sshfs wl-clipboard xclip libnotify-bin pulseaudio-utils wtype gstreamer1.0-tools gstreamer1.0-pipewire gstreamer1.0-plugins-base gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly"
    installed() { dpkg-query -W -f '${Status}' "$1" 2>/dev/null | grep -q 'ok installed'; }
    # With no package lists yet (fresh images) everything counts as available until refreshed.
    available() {
        ls /var/lib/apt/lists/*_Packages* >/dev/null 2>&1 || return 0
        [ -n "$(apt-cache policy "$1" 2>/dev/null | sed -n 's/^ *Candidate: //p' | grep -v none)" ]
    }
    refresh() { $SUDO apt-get update -q >/dev/null; }
    pm_install() { $SUDO env DEBIAN_FRONTEND=noninteractive apt-get install -y -q "$@"; }
elif have pacman; then
    PM=pacman
    BUILD="git base-devel pkgconf curl ca-certificates"
    RUNTIME="android-tools scrcpy sshfs wl-clipboard xclip libnotify libpulse wtype gstreamer gst-plugin-pipewire gst-plugins-base gst-plugins-bad gst-plugins-ugly"
    installed() { pacman -Qq "$1" >/dev/null 2>&1 || pacman -Qqg "$1" >/dev/null 2>&1; }
    available() { pacman -Si "$1" >/dev/null 2>&1 || pacman -Sg "$1" >/dev/null 2>&1; }
    refresh() { $SUDO pacman -Sy --noconfirm >/dev/null; }
    pm_install() { $SUDO pacman -S --needed --noconfirm "$@"; }
else
    PM=
    warn "no dnf, apt-get or pacman: install git, a C compiler, pkg-config and curl yourself"
fi


[ "$MODE" = source ] || BUILD=
# Fedora does not package scrcpy (mirror, camera): its usual home is the zeno/scrcpy COPR.
if [ "$PM" = dnf ] && ! installed scrcpy && ! available scrcpy && can_root; then
    say "enabling the zeno/scrcpy COPR repository for scrcpy"
    { $SUDO dnf install -y -q dnf-command\(copr\) >/dev/null 2>&1 || true; }
    $SUDO dnf copr enable -y zeno/scrcpy >/dev/null 2>&1 || warn "could not enable the scrcpy COPR: mirror and camera need scrcpy"
fi
if [ -n "$PM" ]; then
    missing_build=
    for p in $BUILD; do installed "$p" || missing_build="$missing_build $p"; done
    missing_rt=
    for p in $RUNTIME; do
        if installed "$p"; then :
        elif available "$p"; then missing_rt="$missing_rt $p"
        else say "skipping $p: not packaged here"; fi
    done
    if [ -n "$missing_build$missing_rt" ]; then
        if can_root; then
            say "installing packages with $PM:$missing_build$missing_rt"
            refresh || warn "could not refresh the package lists"
            [ -z "$missing_build" ] || pm_install $missing_build
            want=
            for p in $missing_rt; do
                if available "$p"; then want="$want $p"; else say "skipping $p: not packaged here"; fi
            done
            if [ -n "$want" ]; then
                if ! pm_install $want; then
                    for p in $want; do pm_install "$p" || warn "could not install $p"; done
                fi
            fi
        else
            warn "root is needed to install:$missing_build$missing_rt"
            warn "run: sudo $PM install$missing_build$missing_rt   (continuing without them)"
        fi
    else
        say "all packages are installed"
    fi
fi

# Mirror and camera need scrcpy. Where the distro has none (Debian 13, Fedora without the COPR,
# image-based systems), use scrcpy's own Linux build. shortcut: pinned; bump with scrcpy releases.
SCRCPY_VERSION=5.2
SCRCPY_SHA256=b5a13b73dd82d39dd2816b68e28c2f1ef8944d116b29b21b7f0ffd4cda174a9d
if ! have scrcpy && [ "$(uname -m)" = x86_64 ] && have curl && have sha256sum && have tar; then
    f=scrcpy-linux-x86_64-v$SCRCPY_VERSION
    say "no scrcpy package: downloading scrcpy $SCRCPY_VERSION from github.com/Genymobile/scrcpy"
    rm -rf "$DATA/scrcpy.new" && mkdir -p "$DATA/scrcpy.new" "$BIN"
    if curl -fsSL -o "$DATA/scrcpy.new/$f.tar.gz" "https://github.com/Genymobile/scrcpy/releases/download/v$SCRCPY_VERSION/$f.tar.gz" \
        && echo "$SCRCPY_SHA256  $DATA/scrcpy.new/$f.tar.gz" | sha256sum -c --quiet - >/dev/null 2>&1 \
        && tar -xzf "$DATA/scrcpy.new/$f.tar.gz" -C "$DATA/scrcpy.new"; then
        rm -rf "$DATA/scrcpy" && mv "$DATA/scrcpy.new/$f" "$DATA/scrcpy" && rm -rf "$DATA/scrcpy.new"
        ln -sf "$DATA/scrcpy/scrcpy" "$BIN/scrcpy"
        have adb || ln -sf "$DATA/scrcpy/adb" "$BIN/adb"
        say "installed scrcpy into $DATA/scrcpy"
    else
        rm -rf "$DATA/scrcpy.new"
        warn "could not get scrcpy: mirror and camera need it"
    fi
fi

if [ "$MODE" = source ]; then
    # Rust: the crate needs a recent toolchain, so rustup in the home folder unless cargo is new enough.
    export PATH="$HOME/.cargo/bin:$PATH"
    rust_ok() {
        v=$(cargo --version 2>/dev/null | cut -d' ' -f2) || return 1
        [ -n "$v" ] && [ "$(printf '%s\n%s\n' "${1:-0}" "$v" | sort -V | head -n1)" = "${1:-0}" ]
    }
    if have rustup; then
        say "updating Rust (rustup)"
        rustup -q toolchain install stable --profile minimal >/dev/null || warn "could not update Rust; using the installed toolchain"
        rustup -q default stable >/dev/null 2>&1 || true
    elif ! have cargo; then
        say "installing Rust with rustup into $HOME/.cargo"
        curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal --no-modify-path
    fi

    say "getting the source into $SRC"
    mkdir -p "$DATA"
    if [ -d "$SRC/.git" ]; then
        git -C "$SRC" remote set-url origin "$REPO"
        git -C "$SRC" fetch -q origin "$BRANCH"
        git -C "$SRC" reset -q --hard FETCH_HEAD
    else
        rm -rf "$SRC"
        git clone -q --branch "$BRANCH" "$REPO" "$SRC"
    fi

    CRATE=$SRC/desktop/klink
    need_rust=$(sed -n 's/^rust-version *= *"\(.*\)"/\1/p' "$CRATE/Cargo.toml")
    if ! rust_ok "$need_rust"; then
        if have rustup; then
            rustup -q toolchain install stable --profile minimal >/dev/null
        else
            say "cargo is older than $need_rust: installing Rust with rustup into $HOME/.cargo"
            curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal --no-modify-path
        fi
    fi

    say "building (cargo build --release; the first build takes a few minutes)"
    (cd "$CRATE" && cargo build -q --release --locked)
    say "building the Knit window"
    (cd "$SRC/desktop/knit" && cargo build -q --release --locked)
    cp "$SRC/desktop/knit/target/release/knit" "$CRATE/target/release/knit"
    BUILT=$CRATE/target/release
    FILES=$SRC/desktop
else
    rm -rf "$SRC" # an earlier source build
    BUILT=$DATA/release/bin
    FILES=$DATA/release/share
fi

mkdir -p "$BIN"
for b in klink klink-relay knit; do
    if [ "$b" = knit ] && [ ! -f "$BUILT/knit" ]; then
        warn "this release has no Knit window yet: run with KLINK_FROM_SOURCE=1 to build it"
        continue
    fi
    # Copy then rename, so a running service keeps its old binary until it restarts.
    cp "$BUILT/$b" "$BIN/.$b.new"
    chmod 755 "$BIN/.$b.new"
    mv -f "$BIN/.$b.new" "$BIN/$b"
done
say "installed $BIN/klink, $BIN/klink-relay and $BIN/knit"

# The Knit window, in the app menu of any desktop (GNOME, KDE, Hyprland, Sway, XFCE...).
SHARE=${XDG_DATA_HOME:-$HOME/.local/share}
APP=$SHARE/applications/io.github.l41n_pr0t0.klink.desktop
install -Dm644 "$FILES/klink.svg" "$SHARE/icons/hicolor/scalable/apps/klink.svg"
mkdir -p "$SHARE/applications"
if [ -x "$BIN/knit" ]; then
    # The full path: some desktops start apps without ~/.local/bin on PATH.
    sed "s|^Exec=knit$|Exec=$BIN/knit|" "$FILES/io.github.l41n_pr0t0.klink.desktop" >"$APP"
    say "installed the Knit app: open Knit from your app menu"
elif have plasmawindowed; then
    sed "s|^Exec=knit$|Exec=plasmawindowed --statusnotifier io.github.l41n_pr0t0.klink|" \
        "$FILES/io.github.l41n_pr0t0.klink.desktop" >"$APP"
    say "installed the Knit app (the Plasma panel in a window)"
fi
have update-desktop-database && update-desktop-database -q "$SHARE/applications" 2>/dev/null || true
# The tray icon at every login (XDG autostart: GNOME, KDE, XFCE, Cinnamon...; on Hyprland or Sway
# add `exec-once = knit --tray` or `exec knit --tray` to the config), started now too.
if [ -x "$BIN/knit" ]; then
    AUTOSTART=${XDG_CONFIG_HOME:-$HOME/.config}/autostart
    mkdir -p "$AUTOSTART"
    sed -e "s|^Exec=knit$|Exec=$BIN/knit --tray|" -e "s|^Name=Knit$|Name=Knit tray|" -e "/^StartupNotify=/d" \
        "$FILES/io.github.l41n_pr0t0.klink.desktop" >"$AUTOSTART/io.github.l41n_pr0t0.klink-tray.desktop"
    # The old Plasma panel ran as a tray app: Knit's own tray replaces it.
    pkill -f "plasmawindowed --statusnotifier io.github.l41n_pr0t0.klink" 2>/dev/null || true
    pkill -f "$BIN/knit --tray" 2>/dev/null || true
    if [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
        (setsid "$BIN/knit" --tray >/dev/null 2>&1 &) || true
    fi
    say "Knit is in the system tray, and starts there at every login"
fi
# Plasma also gets the panel widget (ADR-033).
if have kpackagetool6; then
    kpackagetool6 -t Plasma/Applet -u "$FILES/widget" >/dev/null 2>&1 \
        || kpackagetool6 -t Plasma/Applet -i "$FILES/widget" >/dev/null
    say "installed the Knit panel widget: add it to a panel if you like"
fi
case ":$PATH:" in *":$BIN:"*) ;; *) warn "$BIN is not on your PATH; add it in your shell's profile" ;; esac

# Upgrade from the old name (kdeconnect-rs, Rust-connect, ADR-042): stop the old service and keep
# its keys and paired devices.
OLD_CONF=${XDG_CONFIG_HOME:-$HOME/.config}/kdeconnect-rs
OLD_DATA=${XDG_DATA_HOME:-$HOME/.local/share}/kdeconnect-rs
if [ -f "$UNIT_DIR/kdeconnect-rs.service" ]; then
    if have systemctl && systemctl --user show-environment >/dev/null 2>&1; then
        systemctl --user disable --now -q kdeconnect-rs.service 2>/dev/null || true
    fi
    rm -f "$UNIT_DIR/kdeconnect-rs.service"
    say "stopped and removed the old kdeconnect-rs service"
fi
NEW_CONF=${XDG_CONFIG_HOME:-$HOME/.config}/klink
if [ -d "$OLD_CONF" ] && [ ! -e "$NEW_CONF" ]; then
    mv "$OLD_CONF" "$NEW_CONF"
    say "moved your keys and paired devices to $NEW_CONF"
fi
if [ -d "$OLD_DATA" ]; then
    [ -f "$OLD_DATA/firewall" ] && [ ! -f "$DATA/firewall" ] && mv "$OLD_DATA/firewall" "$DATA/firewall"
    rm -rf "$OLD_DATA"
fi
rm -f "$BIN/kdeconnect-rs" "$BIN/kdeconnect-relay" \
    "$SHARE/applications/io.github.l41n_pr0t0.rustconnect.desktop" "$SHARE/icons/hicolor/scalable/apps/rust-connect.svg"
if have kpackagetool6 && kpackagetool6 -t Plasma/Applet -s io.github.l41n_pr0t0.rustconnect >/dev/null 2>&1; then
    kpackagetool6 -t Plasma/Applet -r io.github.l41n_pr0t0.rustconnect >/dev/null 2>&1 || true
    say "removed the old Rust-connect widget: add the Knit widget to your panel"
fi

mkdir -p "$UNIT_DIR"
cat >"$UNIT_DIR/$UNIT" <<'EOF'
[Unit]
Description=Knit: phone and computer link
Documentation=https://github.com/l41n-pr0t0/Knit
After=network-online.target graphical-session.target

[Service]
ExecStart=%h/.local/bin/klink --control %t/klink.sock
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
EOF
say "wrote $UNIT_DIR/$UNIT"
if have systemctl && systemctl --user show-environment >/dev/null 2>&1; then
    systemctl --user daemon-reload
    systemctl --user enable -q "$UNIT"
    systemctl --user restart "$UNIT"
    say "service started; it starts at every login (logs: journalctl --user -u klink)"
else
    say "no systemd user session here: not enabling the service (start $BIN/klink by hand)"
fi

# Firewall: the link uses UDP and TCP 1714-1764. Only rules this script adds are recorded,
# so uninstall.sh removes those and nothing else.
FW_MARK=$DATA/firewall
if have firewall-cmd && firewall-cmd --state >/dev/null 2>&1; then
    if ! can_root; then
        warn "firewalld: run: sudo firewall-cmd --permanent --add-port=1714-1764/tcp --add-port=1714-1764/udp && sudo firewall-cmd --reload"
    elif $SUDO firewall-cmd -q --permanent --query-port=1714-1764/tcp && $SUDO firewall-cmd -q --permanent --query-port=1714-1764/udp; then
        say "firewalld already allows ports 1714-1764"
    else
        $SUDO firewall-cmd -q --permanent --add-port=1714-1764/tcp --add-port=1714-1764/udp
        $SUDO firewall-cmd -q --reload
        echo firewalld >"$FW_MARK"
        say "opened UDP and TCP 1714-1764 in firewalld"
    fi
elif have ufw || [ -x /usr/sbin/ufw ]; then
    if can_root && $SUDO ufw status 2>/dev/null | grep -q 'Status: active'; then
        if $SUDO ufw status | grep -q '1714:1764/udp' && $SUDO ufw status | grep -q '1714:1764/tcp'; then
            say "ufw already allows ports 1714-1764"
        else
            $SUDO ufw allow 1714:1764/udp >/dev/null
            $SUDO ufw allow 1714:1764/tcp >/dev/null
            echo ufw >"$FW_MARK"
            say "opened UDP and TCP 1714-1764 in ufw"
        fi
    else
        say "ufw is not active (or needs root): no firewall rules added"
    fi
else
    say "no active firewalld or ufw: no firewall rules added"
fi

# The last release's window has no commands yet.
if grep -q 'knit <command>' "$BIN/knit" 2>/dev/null; then say "done. Try: knit devices"
else say "done. Try: klink ctl devices"; fi
