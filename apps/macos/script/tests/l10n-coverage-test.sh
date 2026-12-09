#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
python3 - "$ROOT_DIR" <<'PY'
from pathlib import Path
import re
import sys

root = Path(sys.argv[1]) / "Sources/MarkLeaf"
source = (root / "Services/L10n.swift").read_text(encoding="utf-8")

# Values that are intentionally identical in every language.
SAME_IN_ALL_LANGUAGES = {"50%", "75%", "90%", "100%", "Mermaid"}


def table(name: str) -> dict[str, str]:
    match = re.search(r"private static let %s: \[String: String\] = \[" % name, source)
    if match is None:
        raise SystemExit(f"FAIL: missing L10n table {name}")
    start = match.end()
    following = re.search(r"\n    private static let ", source[start:])
    body = source[start:start + following.start()] if following else source[start:]
    return dict(re.findall(r'"((?:[^"\\]|\\.)*)":\s*"((?:[^"\\]|\\.)*)"', body))


tables = {
    "zh-Hant": table("zhHantTable"),
    "en": table("englishTable"),
    "ja": table("japaneseTable"),
}

# Keys that reach L10n through a variable cannot be seen by the call-site pattern above:
#   - ("标题", "command") tuples iterated with commandItem(L10n.t(title), command)
#   - titleKey: "…" / messageKey: "…" (UnsafeEmphasisPolicy, ShortcutCatalog)
# Both are collected here; the call sites must stay in one of these shapes.
STRING = r'"((?:[^"\\]|\\.)*)"'
COMMAND = r'"[A-Za-z][A-Za-z0-9]*"'

keys: set[str] = set()
for path in root.rglob("*.swift"):
    if path.name == "L10n.swift":
        continue
    text = path.read_text(encoding="utf-8")
    keys |= set(re.findall(r'L10n\.(?:t|f|translate)\(' + STRING, text))
    for title in re.findall(r'\(\s*' + STRING + r'\s*,\s*' + COMMAND + r'\s*\)', text):
        # Only natural-language titles count: format strings such as ("%@ 张图片", "x") included.
        if re.search(r"[^\x00-\x7f]", title):
            keys.add(title)
    keys |= set(re.findall(r'\b(?:titleKey|messageKey)\s*:\s*' + STRING, text))

failures = []
for language, translations in tables.items():
    missing = sorted(k for k in keys if k not in translations and k not in SAME_IN_ALL_LANGUAGES)
    if missing:
        failures.append(f"{language} missing {len(missing)} translation(s): " + ", ".join(missing))

if failures:
    raise SystemExit("FAIL: " + "\nFAIL: ".join(failures))

print(f"localization coverage passed ({len(keys)} keys, 3 languages)")
PY
