#!/usr/bin/env bash
set -euo pipefail

# Use a shared home path: host and sandbox have different /tmp directories.
work=$(mktemp -d "$HOME/markleaf-export.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
printf '# MarkLeafFlatpakTest\n' >"$work/input.md"
if ! timeout 90 xvfb-run -a dbus-run-session -- flatpak run --user \
    --env=GDK_BACKEND=x11 --env=GSK_RENDERER=cairo \
    --env=WEBKIT_DISABLE_COMPOSITING_MODE=1 --env=WEBKIT_DISABLE_DMABUF_RENDERER=1 \
    com.markleaf.MarkLeaf export "$work/input.md" --format pdf -o "$work/result.pdf" \
    >"$work/export.log" 2>&1 || grep -Fq 'flatpak-spawn --sandbox is not usable' "$work/export.log"; then
  cat "$work/export.log" >&2
  exit 1
fi
pdftotext "$work/result.pdf" - | grep -F 'MarkLeafFlatpakTest'
