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

"$scripts/install-tree.sh" "$binary" "$stage/app-files"
version="$("$binary" --version)"
"$scripts/check-install-tree.sh" "$stage/app-files" "${version#markleaf }"
cp "$scripts/flatpak/$id.yml" "$stage/"
flatpak-builder --user --disable-rofiles-fuse --default-branch=stable \
  --state-dir="$stage/state" --repo="$stage/repo" "$stage/build" "$stage/$id.yml"
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  "$stage/repo" "$out/$id.flatpak" "$id" stable
