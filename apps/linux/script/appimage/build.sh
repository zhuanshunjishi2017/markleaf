#!/usr/bin/env bash
# Wrap the installation tree. GTK and WebKitGTK are resolved on the host.
set -euo pipefail

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
binary="${1:?usage: appimage/build.sh BINARY OUTPUT_DIR}"
out="${2:?pass an output directory}"
id=com.markleaf.MarkLeaf
mkdir -p "$out"
out="$(cd "$out" && pwd)"
stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
appdir="$stage/AppDir"

"$scripts/install-tree.sh" "$binary" "$appdir/usr"
version="$("$binary" --version)"
"$scripts/check-install-tree.sh" "$appdir/usr" "${version#markleaf }"

ln -s "usr/share/applications/$id.desktop" "$appdir/$id.desktop"
ln -s "usr/share/icons/hicolor/scalable/apps/$id.svg" "$appdir/$id.svg"
ln -s "usr/share/icons/hicolor/256x256/apps/$id.png" "$appdir/.DirIcon"
install -m755 "$scripts/appimage/AppRun" "$appdir/AppRun"

source "$scripts/package-name.sh"
arch=$(uname -m)
tool="$stage/appimagetool"
runtime="$stage/runtime-$arch"
curl --fail --silent --show-error --location --retry 3 \
  https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage -o "$tool"
curl --fail --silent --show-error --location --retry 3 \
  https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch -o "$runtime"
(
  cd "$stage"
  if [[ "$arch" == aarch64 ]]; then
    sha256sum -c <<'SUMS'
f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158  appimagetool
00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444  runtime-aarch64
SUMS
  else
    sha256sum -c <<'SUMS'
ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  appimagetool
2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime-x86_64
SUMS
  fi
)
chmod +x "$tool"
ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream --runtime-file "$runtime" \
  "$appdir" "$out/$basename.AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 "$out/$basename.AppImage" --version
