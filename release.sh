#!/bin/sh
# Builds, tests and packs dist/sotto-VERSION-OS-ARCH.tar.gz with its checksum.
set -e
cd "$(dirname "$0")"
cargo build --release --locked
tests/run.sh
name=sotto-$(target/release/sotto --version | cut -d' ' -f2)-$(uname -s | tr A-Z a-z)-$(uname -m)
rm -rf "dist/$name"
mkdir -p "dist/$name"
cp target/release/sotto README.md LICENSE "dist/$name/"
cp -R docs examples "dist/$name/"
cd dist
COPYFILE_DISABLE=1 tar -czf "$name.tar.gz" "$name"
rm -rf "$name"
shasum -a 256 "$name.tar.gz" | tee "$name.tar.gz.sha256"
