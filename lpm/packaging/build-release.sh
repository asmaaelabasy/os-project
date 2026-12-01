#!/bin/sh
# Builds the file to give to other people: target/release-pkg/lpm-<version>-linux-<arch>.tar.gz
# It contains the compiled program, the launchers and install/uninstall scripts. No source code.
# Run from anywhere: lpm/packaging/build-release.sh
set -eu

cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
arch=$(uname -m)
archive=lpm-${version}-linux-${arch}.tar.gz

cargo test --quiet
cargo build --release

out=target/release-pkg
rm -rf "$out"
mkdir -p "$out/lpm"

install -m 755 target/release/lpm "$out/lpm/lpm"
install -m 644 lpm.desktop lpm-admin.desktop "$out/lpm/"
install -m 755 packaging/install.sh packaging/uninstall.sh "$out/lpm/"

tar -czf "$out/$archive" -C "$out" --owner=0 --group=0 lpm
rm -rf "$out/lpm"

echo "Built $out/$archive"
