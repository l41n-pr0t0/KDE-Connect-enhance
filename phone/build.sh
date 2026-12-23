#!/usr/bin/env bash
# Builds the KLINK phone app (ADR-044): the Rust core for arm64 and x86_64 (the emulator),
# then the APK with Gradle. Output: phone/build/outputs/apk/debug/klink-phone-debug.apk
# Needs: curl, unzip, rustup with aarch64-linux-android and x86_64-linux-android, cargo-ndk.
# Fetches a JDK 21 and the Android SDK and NDK into user directories if missing; no sudo.
set -euo pipefail
cd "$(dirname "$0")"
NDK=30.0.16248370
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/$NDK
JDK_DIR=$HOME/.local/share/jdk

# JDK 21 (Eclipse Temurin)
if [ -z "${JAVA_HOME:-}" ] || ! "$JAVA_HOME/bin/java" -version 2>&1 | grep -q '"21'; then
    JAVA_HOME=$(ls -d "$JDK_DIR"/jdk-21* 2>/dev/null | head -1 || true)
    if [ -z "$JAVA_HOME" ]; then
        mkdir -p "$JDK_DIR"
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
    curl -fsSL -o "$ANDROID_HOME/clt.zip" https://dl.google.com/android/repository/commandlinetools-linux-17093898_latest.zip
    unzip -q -o "$ANDROID_HOME/clt.zip" -d "$ANDROID_HOME/cmdline-tools"
    mv "$ANDROID_HOME/cmdline-tools/cmdline-tools" "$ANDROID_HOME/cmdline-tools/latest"
fi
if [ ! -d "$ANDROID_NDK_HOME" ]; then
    yes | "$SDKM" --licenses >/dev/null 2>&1 || true
    "$SDKM" --install "platforms;android-37.0" "build-tools;37.0.0" "ndk;$NDK" >/dev/null
fi
echo "sdk.dir=$ANDROID_HOME" > local.properties
rm -rf src/main/jniLibs
(cd core && cargo ndk -t arm64-v8a -t x86_64 -o ../src/main/jniLibs build --release)
if [ "${1:-}" = release ]; then
    # Signed with ../klink-release.jks when ../keystore.properties exists.
    ./gradlew --no-daemon -q testDebugUnitTest assembleRelease
    ls build/outputs/apk/release/*.apk
else
    ./gradlew --no-daemon -q testDebugUnitTest assembleDebug
    ls build/outputs/apk/debug/*.apk
fi
