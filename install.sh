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

LINE= # the folder of the loading line's files while it is shown
say() { printf '==> %s\n' "$*"; }
warn() {
    printf 'warning: %s\n' "$*" >&2
    [ -z "$LINE" ] || printf 'warning: %s\n' "$*" >>"$LINE/notes"
}
# Something for the user to know or do: also shown when the loading line hides the rest.
note() {
    say "$*"
    [ -z "$LINE" ] || printf '%s\n' "$*" >>"$LINE/notes"
}
have() { command -v "$1" >/dev/null 2>&1; }

if [ -f /etc/NIXOS ]; then
    warn "this is NixOS: install Knit with its flake instead (programs.knit.enable = true; see the README)"
    exit 1
fi

# The loading line (ADR-065): a wire in Knit's pink that lights up as far as the install has come, and
# under it the step and a percentage that glitches. Now and then someone takes the step's text over. Everything else then goes to install.log; warnings are shown at
# the end. Plain lines instead without a terminal, colour or UTF-8, in a narrow window, or with NO_COLOR.
LOG=$DATA/install.log
AT=0
# What someone types over a step's name while it runs. Up to 36 characters; nothing for no takeover.
takeover() {
    case $1 in
        "Downloading Knit") echo "your phone is looking for you" ;;
        "Downloading scrcpy") echo "its screen is on the way" ;;
        "Done") echo "now open knit on your phone" ;;
    esac
}
draw_line() {
    awk -v state="$LINE/state" -v shown="$AT" -v parent=$$ '
    function paint(r, g, b) { return sprintf("\033[38;2;%d;%d;%dm", r * fade, g * fade, b * fade) }
    function dist(a) { return a < 0 ? -a : a }
    # How far a download is: the size of the file so far, out of what the server said.
    function part(file,    l, total, size, cmd) {
        while ((getline l < (file ".head")) > 0) if (tolower(l) ~ /^content-length:/) { sub(/^[^:]*:[ \t]*/, "", l); total = l + 0 }
        close(file ".head")
        cmd = "wc -c <\"" file "\" 2>/dev/null"
        cmd | getline size
        close(cmd)
        return total > 0 ? (size + 0 > total ? 1 : size / total) : 0
    }
    # The takeover: the text is deleted, other words are typed as a person would, and it is put back.
    # 1 deleting, 2 typing, 3 reading time, 4 deleting, 5 putting back; at the end it stays with the words.
    function take() {
        if (t < due) return
        if (phase == 1 || phase == 4) {
            field = substr(field, 1, length(field) - 2)
            if (field == "") { phase = phase == 1 ? 2 : 5; due = t + 0.2 }
        } else if (phase == 2) {
            field = substr(say, 1, length(field) + 1)
            due = t + 0.03 + rand() * 0.07
            if (field == say) { phase = 3; due = t + 0.8 }
        } else if (phase == 3) phase = final ? 5 : 4
        else if (!final) {
            field = substr(label, 1, length(field) + 2)
            if (field == label) phase = 0
        }
    }
    BEGIN {
        srand(); wide = 42; next_tear = 1.2; ended = -1; fade = 1; goal = shown
        printf "\033[?25l\033[?7l\n\033[A\r"
        for (n = 0; ; n++) {
            t = n * 0.045
            if ((getline line < state) <= 0) exit
            close(state)
            split(line, f, "|")
            if (f[3] == "") goal = f[1]; else if (n % 4 == 0) goal = f[1] + (f[2] - f[1]) * part(f[3])
            if (f[4] != label) { label = f[4]; since = t; take_at = t + 1.5 }
            shown += (goal - shown) * 0.27
            if (f[1] >= 1 && !final && shown > 0.995) { final = 1; say = f[5]; if (say != "") { if (!phase) field = label; phase = 1 } }
            if (!phase && !final && f[5] != "" && t > take_at) { say = f[5]; field = label; phase = 1; due = t + 0.3 }
            if (phase) { take(); take_at = t + 11; since = t - 1 }
            if (final && ended < 0 && (say == "" || phase == 5)) ended = t
            if (ended >= 0 && t - ended > 0.5) exit
            fade = ended < 0 ? 1 : 1 - (t - ended) / 0.55
            if (t > next_tear) { tear_until = t + 0.2; next_tear = t + 0.9 + rand() * 1.6 }
            tear = t < tear_until || (ended >= 0 && t - ended < 0.15)
            gap = tear ? int(rand() * (wide - 4)) : -9; gap_end = gap + 1 + int(rand() * 3)
            head = shown * wide
            out = "\r "
            for (x = 0; x < wide; x++) {
                lit = head - x; if (lit < 0) lit = 0; if (lit > 1) lit = 1
                # Light runs along the wire to where it ends, and glows there.
                tail = (t * 30 - x + 2400) % 24
                glow = exp(-tail / 5) * lit * 0.75
                tip = exp(-dist(head - 0.5 - x) / 1.3) * (0.75 + 0.25 * sin(t * 11))
                if (tip > glow) glow = tip
                if (ended >= 0 && fade > glow) glow = fade
                r = 84 + lit * 140; g = 22 + lit * 11; b = 54 + lit * 84 # E0218A
                r += (255 - r) * glow; g += (206 - g) * glow; b += (232 - b) * glow
                c = "━"
                if (x == gap) { r = 90; g = 240; b = 230 } else if (x == gap_end) { r = g = b = 255 } else if (x > gap && x < gap_end) c = " "
                out = out paint(r, g, b) c
            }
            out = out "\033[K\r\n "
            ink = (t - since) / 0.35; if (ink > 1) ink = 1
            shown_text = phase ? field : label
            if (phase == 2 || phase == 3 || (phase == 4 && field != "") || (phase == 5 && final)) out = out paint(90, 240, 230)
            else out = out paint(40 + 150 * ink, 40 + 140 * ink, 40 + 142 * ink)
            out = out shown_text
            room = wide - 4 - length(shown_text)
            if (phase && room > 0) { out = out paint(90, 240, 230) "█"; room-- } # the cursor
            out = out sprintf("%" room "s", "")
            out = out "\033[1m"
            number = sprintf("%4s", int(shown * 100 + 0.5) "%")
            for (k = 1; k <= 4; k++) {
                c = substr(number, k, 1); r = 255; g = 140; b = 198
                if (tear && c != " " && rand() < 0.67) {
                    kind = int(rand() * 4)
                    if (c != "%") c = kind == 0 ? "▒" : int(rand() * 10)
                    if (kind == 1) { r = 90; g = 240; b = 230 } else if (kind == 2) { g = b = 255 } else { r = 224; g = 33; b = 138 }
                }
                out = out paint(r, g, b) c
            }
            out = out "\033[0m\033[K\033[A\r"
            printf "%s", out
            fflush()
            if (system("sleep 0.04 && kill -0 " parent " 2>/dev/null") != 0) exit
        }
    }' >/dev/tty 2>/dev/null &
    echo $! >"$LINE/pid"
}
# The number is in a file, as sudo in a pipe restarts the line from a subshell.
stop_line() {
    [ -f "$LINE/pid" ] || return 0
    anim=$(cat "$LINE/pid")
    [ "${1:-}" = finish ] || kill "$anim" 2>/dev/null || true
    while kill -0 "$anim" 2>/dev/null; do sleep 0.05; done
    rm -f "$LINE/pid"
    printf '\033[0m\r\033[J\033[?7h\033[?25h' >/dev/tty
}
# step <done, 0 to 1> <name> [<done at the end> <file being downloaded>]
step() {
    [ -n "$LINE" ] || return 0
    AT=$1
    printf '%s|%s|%s|%s|%s\n' "$1" "${3:-}" "${4:-}" "$2" "$(takeover "$2")" >"$LINE/state.new" && mv -f "$LINE/state.new" "$LINE/state"
}
end_line() {
    status=$?
    trap - EXIT
    [ -n "$LINE" ] || exit "$status"
    stop_line
    exec >/dev/tty 2>&1
    [ ! -s "$LINE/notes" ] || cat "$LINE/notes"
    rm -rf "$LINE"
    if [ "$status" != 0 ]; then
        tail -n 15 "$LOG"
        echo "Knit was not installed. The whole log: $LOG"
    fi
    exit "$status"
}
# Asked of the system first: some names do not tell (en_IN is UTF-8 on Fedora).
utf8() { [ "$(locale charmap 2>/dev/null)" != UTF-8 ] || return 0; case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in *[Uu][Tt][Ff]-8* | *[Uu][Tt][Ff]8*) ;; *) return 1 ;; esac; }
start_line() {
    [ -t 1 ] && (: </dev/tty >/dev/tty) 2>/dev/null && have awk && have mktemp && have stty && utf8 || return 0
    [ -z "${NO_COLOR:-}" ] || return 0
    case "${TERM:-dumb}" in dumb | linux | vt*) return 0 ;; esac
    columns=$(stty size </dev/tty 2>/dev/null | cut -d' ' -f2)
    [ "${columns:-0}" -ge 60 ] && mkdir -p "$DATA" && : >"$LOG" || return 0
    LINE=$(mktemp -d) || { LINE=; return 0; }
    trap end_line EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM HUP
    exec >>"$LOG" 2>&1
    if [ "$MODE" = release ]; then step 0 "Downloading Knit"; else step 0 "Installing Knit"; fi
    draw_line
}
# download <url> <file> <name> <done now> <done after>
download() {
    rm -f "$2" "$2.head"
    step "$4" "$3" "$5" "$2"
    # A connection that stops is given up, not waited for.
    curl -fsSL --connect-timeout 8 --speed-limit 1 --speed-time 30 -D "$2.head" -o "$2" "$1" || return 1
    step "$5" "$3"
}
# sudo while the line is shown: a password is asked for with the line out of the way.
as_root() {
    [ ! -f "$LINE/denied" ] || return 1
    if [ ! -f "$LINE/asks" ] && ! sudo -n true 2>/dev/null; then
        stop_line
        if ! sudo -v 2>/dev/tty; then
            : >"$LINE/denied"
            draw_line
            return 1
        fi
        # Some systems ask every time: then the line stays away.
        if sudo -n true 2>/dev/null; then draw_line; else : >"$LINE/asks"; fi
    fi
    sudo "$@"
}

# Prebuilt release: download, check its checksum, and check it runs on this system's C library.
fetch_release() {
    have curl && have sha256sum && have tar || return 1
    f=knit-x86_64-linux.tar.gz
    tmp=$DATA/release.new
    rm -rf "$tmp" && mkdir -p "$tmp" || return 1
    if ! download "$RELEASES/$f" "$tmp/$f" "Downloading Knit" 0 0.45 || ! curl -fsSL -o "$tmp/$f.sha256" "$RELEASES/$f.sha256"; then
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
start_line
if [ "$MODE" = release ]; then
    say "downloading the latest Knit release"
    if fetch_release; then
        say "got Knit $(cat "$DATA/release/VERSION")"
        step 0.46 "Checking your system"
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
    if [ -n "$LINE" ]; then SUDO=as_root; [ ! -f "$LINE/denied" ]; return; fi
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
    note "an image-based system: install the tools with"
    note "  sudo rpm-ostree install android-tools wl-clipboard xclip libnotify pulseaudio-utils wtype fuse-sshfs pipewire-gstreamer gstreamer1-plugins-bad-free gstreamer1-plugin-openh264"
    note "  and scrcpy from https://copr.fedorainfracloud.org/coprs/zeno/scrcpy/ (then reboot)"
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
        elif [ "$p" = scrcpy ] && have scrcpy; then : # installed another way
        elif { [ "$p" = adb ] || [ "$p" = android-tools ]; } && have adb; then :
        elif available "$p"; then missing_rt="$missing_rt $p"
        else say "skipping $p: not packaged here"; fi
    done
    if [ -n "$missing_build$missing_rt" ]; then
        if can_root; then
            step 0.5 "Installing packages"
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
    if download "https://github.com/Genymobile/scrcpy/releases/download/v$SCRCPY_VERSION/$f.tar.gz" "$DATA/scrcpy.new/$f.tar.gz" "Downloading scrcpy" 0.75 0.9 \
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
    step 0.55 "Installing Rust"
    if have rustup; then
        say "updating Rust (rustup)"
        rustup -q toolchain install stable --profile minimal >/dev/null || warn "could not update Rust; using the installed toolchain"
        rustup -q default stable >/dev/null 2>&1 || true
    elif ! have cargo; then
        say "installing Rust with rustup into $HOME/.cargo"
        curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal --no-modify-path
    fi

    step 0.58 "Downloading the source"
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

    step 0.6 "Building Knit"
    say "building (cargo build --release; the first build takes a few minutes)"
    (cd "$CRATE" && cargo build -q --release --locked)
    step 0.75 "Building Knit"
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

step 0.9 "Installing Knit"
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
    note "installed the Knit panel widget: add it to a panel if you like"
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
    note "removed the old Rust-connect widget: add the Knit widget to your panel"
fi

step 0.94 "Starting Knit"
mkdir -p "$UNIT_DIR"
cat >"$UNIT_DIR/$UNIT" <<'EOF'
[Unit]
Description=Knit: phone and computer link
Documentation=https://github.com/l41n-pr0t0/Knit
After=network-online.target graphical-session.target

[Service]
ExecStart=%h/.local/bin/klink --control %t/klink.sock
# Events go out on the control socket; printed, they would put copied text and contacts in the system log.
StandardOutput=null
StandardError=journal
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
step 0.97 "Opening the firewall"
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
if grep -q 'knit <command>' "$BIN/knit" 2>/dev/null; then TRY="knit devices"; else TRY="klink ctl devices"; fi
say "done. Try: $TRY"
if [ -n "$LINE" ]; then
    step 1 "Done"
    stop_line finish
    {
        echo "Knit$(sed 's/^/ /' "$DATA/release/VERSION" 2>/dev/null) is installed. Open Knit on your phone and tap this computer to pair."
        echo "In a terminal: $TRY"
    } >/dev/tty
fi
