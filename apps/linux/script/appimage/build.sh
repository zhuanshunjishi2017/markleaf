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

case "$(uname -m)" in
  x86_64) ;;
  *) echo "This packager currently targets x86_64." >&2; exit 1 ;;
esac
tool="$stage/appimagetool"
runtime="$stage/runtime-x86_64"
curl --fail --silent --show-error --location --retry 3 \
  https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage -o "$tool"
curl --fail --silent --show-error --location --retry 3 \
  https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 -o "$runtime"
(
  cd "$stage"
  sha256sum -c <<'SUMS'
ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  appimagetool
2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime-x86_64
SUMS
)
chmod +x "$tool"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream --runtime-file "$runtime" \
  "$appdir" "$out/MarkLeaf-x86_64.AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 "$out/MarkLeaf-x86_64.AppImage" --version
