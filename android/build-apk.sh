#!/usr/bin/env bash
# Builds Rust-connect (io.github.l41n_pr0t0.rustconnect): the KDE Connect Android app at a fixed
# tag, with android/kdeconnect-rs.patch applied, its own name and logo (android/branding), and
# rust/api-rs linked through JNI (ADR-027, ADR-029).
# Needs: git, curl, unzip, rustup with aarch64-linux-android and x86_64-linux-android (the emulator), cargo-ndk. Fetches a JDK and the
# Android SDK into user directories if missing; no sudo.
#   android/build-apk.sh [WORK_DIR]   (default: ../apk-build next to the repo)
set -euo pipefail

TAG=v1.37.6
NDK=30.0.16248370
REPO=$(cd "$(dirname "$0")/.." && pwd)
WORK=${1:-$(dirname "$REPO")/apk-build}
APP=$WORK/kdeconnect-android
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
JDK_DIR=$HOME/.local/share/jdk

case "$WORK/" in "$REPO"/*) echo "WORK_DIR must be outside the repository" >&2; exit 1;; esac
mkdir -p "$WORK" "$JDK_DIR"

# JDK 21 (Eclipse Temurin)
if [ -z "${JAVA_HOME:-}" ] || ! "$JAVA_HOME/bin/java" -version 2>&1 | grep -q '"21'; then
    JAVA_HOME=$(ls -d "$JDK_DIR"/jdk-21* 2>/dev/null | head -1 || true)
    if [ -z "$JAVA_HOME" ]; then
        curl -fsSL -o "$JDK_DIR/temurin21.tar.gz" \
            https://api.adoptium.net/v3/binary/latest/21/ga/linux/x64/jdk/hotspot/normal/eclipse
        tar xzf "$JDK_DIR/temurin21.tar.gz" -C "$JDK_DIR"
        JAVA_HOME=$(ls -d "$JDK_DIR"/jdk-21* | head -1)
    fi
fi
export JAVA_HOME

# Android command-line tools, platform, build tools, NDK
SDKM=$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager
if [ ! -x "$SDKM" ]; then
    mkdir -p "$ANDROID_HOME/cmdline-tools"
    curl -fsSL -o "$WORK/clt.zip" https://dl.google.com/android/repository/commandlinetools-linux-17093898_latest.zip
    unzip -q -o "$WORK/clt.zip" -d "$ANDROID_HOME/cmdline-tools"
    mv "$ANDROID_HOME/cmdline-tools/cmdline-tools" "$ANDROID_HOME/cmdline-tools/latest"
fi
yes | "$SDKM" --licenses >/dev/null 2>&1 || true
"$SDKM" --install "platforms;android-37.0" "build-tools;37.0.0" "ndk;$NDK" >/dev/null

# App source at the tag, outside the repository, with our patch
if [ ! -d "$APP/.git" ]; then
    git clone -q https://invent.kde.org/network/kdeconnect-android.git "$APP"
fi
git -C "$APP" fetch -q --tags origin 2>/dev/null || true
git -C "$APP" checkout -q -f "$TAG"
git -C "$APP" clean -q -fdx -e local.properties -e .gradle
git -C "$APP" apply "$REPO/android/kdeconnect-rs.patch"
echo "sdk.dir=$ANDROID_HOME" > "$APP/local.properties"

# Own name and logo. Strings naming KDE Connect on the computer, and KDE's credits, keep the name.
rm -f "$APP"/src/main/res/drawable-*/ic_notification.png
cp -r "$REPO/android/branding/res/." "$APP/src/main/res/"
sed -i -E '/name="(pairing_description|contacts_per_device_confirmation|addcommand_explanation2|everyone_else)"/!s/(Debug )?KDE Connect/Rust-connect/g' \
    "$APP"/src/main/res/values*/strings.xml "$APP"/src/debug/res/values*/strings.xml

# Rust codec: arm64 for the APK, host build for the JVM unit tests; generated JNI bindings
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/$NDK
(cd "$REPO/rust/api-rs" && cargo ndk -t arm64-v8a -t x86_64 -o "$APP/src/main/jniLibs" build --release)
(cd "$REPO/rust/api-rs" && cargo build --release)
mkdir -p "$APP/src/main/java/rustanything"
cp "$REPO"/rust/api-rs/java/rustanything/*.java "$APP/src/main/java/rustanything/"

cd "$APP"
API_RS_HOST_LIB=$REPO/rust/api-rs/target/release/libapi_rs.so \
    ./gradlew --no-daemon testDebugUnitTest --tests org.kde.kdeconnect.NetworkPacketTest
./gradlew --no-daemon assembleDebug
cp build/outputs/apk/debug/*.apk "$WORK/rust-connect.apk"

AAPT2=$(ls -d "$ANDROID_HOME"/build-tools/*/aapt2 | tail -1)
"$AAPT2" dump badging "$WORK/rust-connect.apk" | grep -E "^package:|^application-label:|native-code"
unzip -l "$WORK/rust-connect.apk" | grep 'lib/arm64-v8a/libapi_rs.so' >/dev/null
echo "APK: $WORK/rust-connect.apk"
