#!/usr/bin/env bash
# Shared release basename. Distribution-specific CPU names stay inside the packages.
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
version=$(cd "$repo_root" && node -p "require('./package.json').version")
case "$(uname -m)" in
  x86_64) cpu=x86_64; deb_arch=amd64; machine=x86-64 ;;
  aarch64) cpu=arm64; deb_arch=arm64; machine=aarch64 ;;
  *) echo "Unsupported Linux architecture" >&2; exit 1 ;;
esac
file "$binary" | grep -q "ELF 64-bit.*$machine"
basename="MarkLeaf-$version-linux-$cpu"
