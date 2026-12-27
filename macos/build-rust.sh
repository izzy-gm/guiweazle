#!/bin/sh
# Run by Xcode: builds the Rust program for each architecture and puts it in the app.
set -eu
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

if ! command -v cargo >/dev/null 2>&1; then
    echo "error: Rust is not installed. Get it from https://rustup.rs and build again."
    exit 1
fi

cd "$SRCROOT"
export CARGO_TARGET_DIR="$SRCROOT/target/xcode"
if [ "$CONFIGURATION" = "Release" ]; then
    dir=release
    set -- --release
else
    dir=debug
    set --
fi

# Rust records source paths for its error messages. Shorten them so the app
# doesn't reveal the home folder of whoever built it.
sep=$(printf '\037')
flags="--remap-path-prefix=$HOME=/build${sep}--remap-path-prefix=$SRCROOT=/build/guiweazle"
CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS:+$CARGO_ENCODED_RUSTFLAGS$sep}$flags"
export CARGO_ENCODED_RUSTFLAGS

bins=""
for arch in $ARCHS; do
    case "$arch" in
        arm64) triple=aarch64-apple-darwin ;;
        x86_64) triple=x86_64-apple-darwin ;;
        *) echo "error: unsupported architecture $arch"; exit 1 ;;
    esac
    if command -v rustup >/dev/null 2>&1; then
        rustup target add "$triple" >/dev/null 2>&1 || true
    fi
    # Rust from Homebrew can only build for the Mac it runs on.
    if [ ! -d "$(rustc --print target-libdir --target "$triple")" ]; then
        echo "warning: skipping $arch because this copy of Rust can't build for it. Install Rust from https://rustup.rs to make an app for both Intel and Apple Silicon."
        continue
    fi
    cargo build --locked --bin guiweazle --target "$triple" "$@"
    # Paths under target/ never contain spaces apart from SRCROOT, so keep them relative.
    bins="$bins target/xcode/$triple/$dir/guiweazle"
done

if [ -z "$bins" ]; then
    echo "error: Rust can't build for any of: $ARCHS"
    exit 1
fi

out="$TARGET_BUILD_DIR/$EXECUTABLE_PATH"
mkdir -p "$(dirname "$out")"
# shellcheck disable=SC2086
lipo -create -output "$out" $bins
chmod 755 "$out"
