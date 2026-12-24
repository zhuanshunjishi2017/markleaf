#!/usr/bin/env bash
set -euo pipefail
repo="$(cd "$(dirname "$0")/../../../.." && pwd)"
binary="$(realpath "${1:?pass the release binary}")"
mkdir -p "${2:?pass the output directory}"
out="$(realpath "$2")"
cd "$repo"
source apps/linux/script/package-name.sh
arch=$(uname -m)
release=${MARKLEAF_BUILD_NUMBER:-$(git rev-list --count HEAD)}
[[ "$version" =~ ^[0-9]+(\.[0-9]+){2,3}$ && "$release" =~ ^[0-9]+$ ]]
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
apps/linux/script/install-tree.sh "$binary" "$work/tree/usr"
echo rpm > "$work/tree/usr/share/markleaf/package-format"
install -Dm644 LICENSE "$work/tree/usr/share/licenses/markleaf/LICENSE"
install -Dm644 THIRD-PARTY-NOTICES.md "$work/tree/usr/share/licenses/markleaf/THIRD-PARTY-NOTICES.md"
rpmbuild -bb --define "_topdir $work" --define "ml_version $version" \
  --define "ml_release $release" apps/linux/script/rpm/markleaf.spec
pkg="$work/RPMS/$arch/markleaf-$version-$release.$arch.rpm"
rpm -K "$pkg"
mkdir "$work/unpack"
(cd "$work/unpack" && rpm2cpio "$pkg" | cpio -idm --quiet)
apps/linux/script/check-install-tree.sh "$work/unpack/usr" "$version"
cmp "$binary" "$work/unpack/usr/bin/markleaf"
install -m644 "$pkg" "$out/$basename.rpm"
