#!/bin/sh
# Builds the Windows download that install.ps1 fetches: dist/knit-x86_64-windows.zip and its
# .sha256 (knit.exe, the window; bin/knit.exe, the terminal command; klink.exe, the service; klink-relay.exe;
# knit_unlock.dll, the lock screen add-on, unused until it is turned on). Cross-built with MinGW.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$ROOT/desktop/klink/Cargo.toml" | head -1)
T=x86_64-pc-windows-gnu
NAME=knit-x86_64-windows
STAGE=$ROOT/dist/$NAME

# Makes the download about a third of what a plain release build gives.
export CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1

(cd "$ROOT/desktop/klink" && cargo build --release --locked --target $T)
(cd "$ROOT/desktop/klink-unlock" && cargo build --release --locked --target $T)
(cd "$ROOT/desktop/knit" && cargo build --release --locked --target $T)
rm -rf "$STAGE" && mkdir -p "$STAGE/bin"
cp "$ROOT/desktop/klink/target/$T/release/klink.exe" "$ROOT/desktop/klink/target/$T/release/klink-relay.exe" \
    "$ROOT/desktop/knit/target/$T/release/knit.exe" \
    "$ROOT/desktop/klink-unlock/target/$T/release/knit_unlock.dll" "$STAGE/"
cp "$ROOT/desktop/knit/target/$T/release/knit-cli.exe" "$STAGE/bin/knit.exe"
x86_64-w64-mingw32-strip "$STAGE"/*.exe "$STAGE"/bin/*.exe "$STAGE"/*.dll
echo "$VERSION" > "$STAGE/VERSION"
rm -f "$ROOT/dist/$NAME.zip" && (cd "$ROOT/dist" && zip -9qr "$NAME.zip" "$NAME" && sha256sum "$NAME.zip" > "$NAME.zip.sha256")
echo "built dist/$NAME.zip ($VERSION)"
