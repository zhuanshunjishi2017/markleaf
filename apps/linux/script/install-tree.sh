#!/usr/bin/env bash
# Stage the shared AppImage, DEB, RPM and Flatpak payload under an empty installation prefix.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
binary="${1:?usage: install-tree.sh BINARY PREFIX}"
prefix="${2:?pass an installation prefix}"
data="$repo/apps/linux/markleaf/data"
resources="$repo/apps/linux/markleaf/resources"
id=com.markleaf.MarkLeaf

install -Dm755 "$binary" "$prefix/bin/markleaf"
install -Dm644 "$data/$id.desktop" "$prefix/share/applications/$id.desktop"
install -Dm644 "$data/$id.metainfo.xml" "$prefix/share/metainfo/$id.metainfo.xml"
install -Dm644 "$data/$id.xml" "$prefix/share/mime/packages/$id.xml"

icons="$prefix/share/icons/hicolor"
install -Dm644 "$data/$id.svg" "$icons/scalable/apps/$id.svg"
for size in 16 24 32 48 64 128 256 512; do
  install -Dm644 "$resources/icon/markleaf-$size.png" "$icons/${size}x${size}/apps/$id.png"
done
mkdir -p "$icons/256x256/mimetypes"
convert "$repo/packages/branding/fileicon.png" -resize 256x256 "$icons/256x256/mimetypes/$id-markdown.png"

mkdir -p "$prefix/share/markleaf"
cp -a "$resources/editor" "$resources/styles" "$resources/help" "$prefix/share/markleaf/"
