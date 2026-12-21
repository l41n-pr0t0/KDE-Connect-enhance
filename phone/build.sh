#!/usr/bin/env bash
# Builds the KLINK phone app (ADR-044): the Rust core for arm64 and x86_64 (the emulator),
# then the APK with Gradle. Output: phone/build/outputs/apk/debug/klink-phone-debug.apk
# Needs the Android SDK and NDK (android/build-apk.sh fetches both) and cargo-ndk.
set -euo pipefail
cd "$(dirname "$0")"
NDK=30.0.16248370
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/$NDK
export JAVA_HOME=${JAVA_HOME:-$(ls -d "$HOME"/.local/share/jdk/jdk-21* | head -1)}
echo "sdk.dir=$ANDROID_HOME" > local.properties
rm -rf src/main/jniLibs
(cd core && cargo ndk -t arm64-v8a -t x86_64 -o ../src/main/jniLibs build --release)
# Only the core: the protocol crates it links in also build their own JNI libraries.
find src/main/jniLibs -name "*.so" ! -name libklinkcore.so -delete
./gradlew --no-daemon -q testDebugUnitTest assembleDebug
ls build/outputs/apk/debug/*.apk
