#!/usr/bin/env bash
# Builds the static binary for the tablets into dist/: aarch64 (the Paper Pro family, the only pens this knows), musl,
# checked to be statically linked, with SHA256SUMS. CI and the release workflow run it. Needs the rustup target and
# Ubuntu's cross compiler gcc-aarch64-linux-gnu (for any C code a dependency builds, and as the linker); it installs
# nothing.
set -euo pipefail
cd "$(dirname "$0")/.."
name=$(sed -n 's/^name = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
rm -rf dist
mkdir -p dist
build() { # rust target, gcc prefix, file suffix
    local target="$1" gcc="$2-gcc" suffix="$3" var
    var=$(echo "$target" | tr 'a-z-' 'A-Z_')
    # Ubuntu's cross compilers fortify by default against glibc, which a musl binary does not have
    env "CC_${target//-/_}=$gcc" "CFLAGS_${target//-/_}=-U_FORTIFY_SOURCE" "CARGO_TARGET_${var}_LINKER=$gcc" \
        cargo build --locked --release --target "$target"
    local out="dist/$name-$version-$suffix"
    cp "target/$target/release/$name" "$out"
    local kind
    kind=$(file -b "$out")
    echo "$out: $kind"
    case "$kind" in
        *"statically linked"* | *"static-pie linked"*) ;;
        *) echo "FAIL: $out is not statically linked"; exit 1 ;;
    esac
}
build aarch64-unknown-linux-musl aarch64-linux-gnu aarch64
(cd dist && sha256sum -- * > SHA256SUMS && cat SHA256SUMS)
