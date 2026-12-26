#!/usr/bin/env bash
# Builds a .deb with a static binary. Usage: build-deb.sh TARGET_DIR
set -euo pipefail

target_dir=$1
root=$(cd "$(dirname "$0")/.." && pwd)
triple=x86_64-unknown-linux-musl
version=$(awk -F'"' '/^version *=/ { print $2; exit }' "$root/Cargo.toml")
package=qfm_${version}_amd64

# Keep the home folder of the build machine out of the published binary.
RUSTFLAGS="--remap-path-prefix=$HOME=/build -C strip=symbols" \
    cargo build --release --locked --target "$triple" --manifest-path "$root/Cargo.toml"

# The tree is made on the Linux disk, where permissions are kept.
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
chmod 755 "$stage"
umask 022
install -D -m 755 "$target_dir/$triple/release/qfm" "$stage/usr/bin/qfm"
install -D -m 644 "$root/packaging/qfm.sh" "$stage/usr/share/qfm/qfm.sh"
install -D -m 644 "$root/README.md" "$stage/usr/share/doc/qfm/README.md"
mkdir -p "$stage/DEBIAN"
cat > "$stage/DEBIAN/control" <<CONTROL
Package: qfm
Version: $version
Architecture: amd64
Maintainer: romheat <romheat@gmail.com>
Installed-Size: $(du -ks "$stage/usr" | cut -f1)
Section: utils
Priority: optional
Recommends: git, ripgrep, bat
Homepage: https://github.com/csegura/qfm
Description: small terminal file manager
 Fuzzy filter, previews of text, folders and images, git marks,
 content search, and cd on exit through a shell function.
CONTROL

mkdir -p "$target_dir/dist"
dpkg-deb --root-owner-group --build "$stage" "$target_dir/dist/$package.deb"
(cd "$target_dir/dist" && sha256sum "$package.deb" > "$package.deb.sha256")
