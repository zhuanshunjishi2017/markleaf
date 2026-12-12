#!/usr/bin/env bash
set -euo pipefail

prefix="${1:?usage: check-install-tree.sh PREFIX VERSION}"
version="${2:?pass the expected MarkLeaf version}"
id=com.markleaf.MarkLeaf

python3 - "$prefix" "$id" "$version" <<'PY'
import configparser
import hashlib
import json
from pathlib import Path
import sys
import xml.etree.ElementTree as ET

root, app_id, version = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
share = root / "share"
desktop = configparser.ConfigParser(interpolation=None)
desktop.read(share / "applications" / f"{app_id}.desktop", encoding="utf-8")
entry = desktop["Desktop Entry"]
assert entry["Exec"] == "markleaf %F", "launcher must forward a list of files"
assert entry.get("StartupWMClass") == "markleaf", "launcher must match the GTK X11 window"
assert entry["Icon"] == app_id
assert "text/markdown" in entry["MimeType"].split(";")
assert (root / "bin/markleaf").is_file()

metadata = ET.parse(share / "metainfo" / f"{app_id}.metainfo.xml")
assert metadata.findtext("id") == app_id
assert metadata.findtext("launchable") == f"{app_id}.desktop"
assert metadata.find("releases/release").get("version") == version
icons = share / "icons/hicolor"
for size in (16, 24, 32, 48, 64, 128, 256, 512):
    icon = icons / f"{size}x{size}/apps" / f"{app_id}.png"
    image = icon.read_bytes()
    assert image[:8] == b"\x89PNG\r\n\x1a\n"
    assert int.from_bytes(image[16:20], "big") == int.from_bytes(image[20:24], "big") == size
assert (icons / "scalable/apps" / f"{app_id}.svg").is_file()
mime = ET.parse(share / "mime/packages" / f"{app_id}.xml")
ns = {"mime": "http://www.freedesktop.org/standards/shared-mime-info"}
icon_name = mime.find("mime:mime-type[@type='text/markdown']/mime:icon", ns).get("name")
assert (icons / "256x256/mimetypes" / f"{icon_name}.png").is_file()

resources = share / "markleaf"
editor = resources / "editor"
assert (editor / "index.html").is_file()
assert (editor / "native-shim.js").is_file()
manifest = json.loads((editor / "asset-manifest.json").read_text())
assert {"index.html", "native-shim.js"} <= manifest.keys()
for name, expected in manifest.items():
    assert hashlib.sha256((editor / name).read_bytes()).hexdigest() == expected, name
assert (resources / "styles/base.css").is_file()
for section in ("welcome", "changelog", "samples"):
    assert any((resources / "help" / section).glob("*.md")), section
print(f"PASS: MarkLeaf {version} desktop integration and bundled assets")
PY

desktop-file-validate "$prefix/share/applications/$id.desktop"
appstreamcli validate --no-net "$prefix/share/metainfo/$id.metainfo.xml"
