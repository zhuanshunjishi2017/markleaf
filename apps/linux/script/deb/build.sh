#!/usr/bin/env bash
set -euo pipefail
scripts="$(cd "$(dirname "$0")/.." && pwd)"
binary="$(realpath "${1:?pass the release binary}")"
out="${2:?pass the output directory}"
source "$scripts/package-name.sh"
build=${MARKLEAF_BUILD_NUMBER:-$(git -C "$repo_root" rev-list --count HEAD)}
[[ "$build" =~ ^[0-9]+$ ]]
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
"$scripts/install-tree.sh" "$binary" "$work/tree/usr"
echo deb > "$work/tree/usr/share/markleaf/package-format"
install -Dm644 "$repo_root/LICENSE" "$work/tree/usr/share/doc/markleaf/copyright"
install -Dm644 "$repo_root/THIRD-PARTY-NOTICES.md" "$work/tree/usr/share/doc/markleaf/THIRD-PARTY-NOTICES.md"
mkdir -p "$work/tree/DEBIAN"
cat > "$work/tree/DEBIAN/control" <<CONTROL
Package: markleaf
Version: $version-$build
Architecture: $deb_arch
Maintainer: MarkLeaf <zhuanshunjishi2017@users.noreply.github.com>
Section: editors
Priority: optional
Depends: libgtk-4-1 (>= 4.14), libadwaita-1-0 (>= 1.5), libwebkitgtk-6.0-4, poppler-utils
Description: Visual Markdown editor with source editing and document export
CONTROL
dpkg-deb --root-owner-group --build "$work/tree" "$out/$basename.deb"
dpkg-deb -x "$out/$basename.deb" "$work/unpacked"
cmp "$binary" "$work/unpacked/usr/bin/markleaf"
apps/linux/script/check-install-tree.sh "$work/unpacked/usr" "$version"
