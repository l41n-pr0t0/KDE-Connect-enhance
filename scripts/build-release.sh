#!/bin/sh
# Builds the prebuilt desktop tarball that install.sh downloads (ADR-043):
#   dist/klink-x86_64-linux.tar.gz and its .sha256
# Run it on an old glibc (CI uses Ubuntu 22.04, glibc 2.35) so the binaries run on older distros too.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$ROOT/desktop/klink/Cargo.toml" | head -1)
ARCH=$(uname -m)
NAME=klink-$ARCH-linux
STAGE=$ROOT/dist/$NAME

(cd "$ROOT/desktop/klink" && cargo build --release --locked)
(cd "$ROOT/desktop/knit" && cargo build --release --locked)
rm -rf "$STAGE" && mkdir -p "$STAGE/bin" "$STAGE/share"
cp "$ROOT/desktop/klink/target/release/klink" "$ROOT/desktop/klink/target/release/klink-relay" "$STAGE/bin/"
cp "$ROOT/desktop/knit/target/release/knit" "$STAGE/bin/"
strip "$STAGE/bin/klink" "$STAGE/bin/klink-relay" "$STAGE/bin/knit"
cp -r "$ROOT/desktop/widget" "$STAGE/share/widget"
cp "$ROOT/desktop/klink.svg" "$ROOT/desktop/io.github.l41n_pr0t0.klink.desktop" "$STAGE/share/"
echo "$VERSION" > "$STAGE/VERSION"
tar -C "$ROOT/dist" -czf "$ROOT/dist/$NAME.tar.gz" "$NAME"
(cd "$ROOT/dist" && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256")
echo "built dist/$NAME.tar.gz ($VERSION)"
