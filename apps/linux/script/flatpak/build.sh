#!/usr/bin/env bash
# Build a bundle from the already compiled Ubuntu 24.04 binary and staged app files.
set -euo pipefail

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
binary="${1:?usage: flatpak/build.sh BINARY OUTPUT_DIR}"
out="${2:?pass an output directory}"
id=com.markleaf.MarkLeaf
mkdir -p "$out"
out="$(cd "$out" && pwd)"
stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT

"$scripts/install-tree.sh" "$binary" "$stage/build/files"
version="$("$binary" --version)"
"$scripts/check-install-tree.sh" "$stage/build/files" "${version#markleaf }"
# The host build already produced the complete tree. No SDK compilation is needed.
source "$scripts/package-name.sh"
arch=$(flatpak --default-arch)
cat >"$stage/build/metadata" <<EOF
[Application]
name=$id
runtime=org.gnome.Platform/$arch/50
sdk=org.gnome.Sdk/$arch/50
EOF
flatpak build-finish --command=markleaf --filesystem=home --share=network \
  --device=dri --share=ipc --socket=wayland --socket=fallback-x11 --socket=pulseaudio \
  "$stage/build"
flatpak build-export "$stage/repo" "$stage/build" stable
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  "$stage/repo" "$out/$basename.flatpak" "$id" stable
