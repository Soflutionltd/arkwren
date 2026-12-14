#!/usr/bin/env bash
# Downloads the outside rule sources listed in crates/security/rule-sources.json
# into the folder given, checks each pinned SHA-256 and unpacks it. A source
# without a pin (a rolling feed) has its SHA-256 printed, for the report.
# Development and CI tool only: the product itself never downloads anything
# unless the person asks it to.
set -euo pipefail

target="${1:?usage: fetch-rule-sources.sh <folder>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
list="$root/crates/security/rule-sources.json"
mkdir -p "$target/archives" "$target/unpacked"

checksum() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

count=$(jq '.sources | length' "$list")
for index in $(seq 0 $((count - 1))); do
  name=$(jq -r ".sources[$index].name" "$list")
  url=$(jq -r ".sources[$index].url" "$list")
  pin=$(jq -r ".sources[$index].sha256" "$list")
  case "$url" in
    *.zip) archive="$target/archives/$name.zip" ;;
    *) archive="$target/archives/$name.tar.gz" ;;
  esac
  curl --fail --silent --show-error --location --max-time 300 \
    --user-agent "arkwren-rule-build" --output "$archive" "$url"
  actual=$(checksum "$archive")
  if [ "$pin" = "null" ]; then
    echo "$name: rolling source, sha256 $actual"
  elif [ "$pin" != "$actual" ]; then
    echo "$name: sha256 $actual does not match the pin $pin" >&2
    exit 1
  else
    echo "$name: sha256 matches the pin"
  fi
  case "$archive" in
    *.zip) mkdir -p "$target/unpacked/$name" && unzip -q -o "$archive" -d "$target/unpacked/$name" ;;
    *) tar -xzf "$archive" -C "$target/unpacked" ;;
  esac
done
