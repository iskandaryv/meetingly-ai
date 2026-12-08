#!/usr/bin/env bash
# Publishes the Rust (Tauri) app from the latest successful "Rust builds" run to https://meetinglyai.com/download/rust/
# with its update manifest (latest.json, signed builds only). A separate path: the Electron app's feeds, installers
# and the website are not touched. Moving Electron users over is its own step.
#   bash scripts/publish-rust.sh [host] [run-id]
set -euo pipefail
HOST="${1:-voyra}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION=$(node -p "require('./package.json').version")
REPO=$(git config --get remote.origin.url | sed -E 's#.*github.com[:/](.+)\.git$#\1#; s#.*github.com[:/](.+)$#\1#')
RUN="${2:-$(gh run list -R "$REPO" --workflow rust-builds.yml --branch "$(git branch --show-current)" --status success --limit 1 --json databaseId --jq '.[0].databaseId')}"
[ -n "$RUN" ] || { echo "no successful Rust builds run"; exit 1; }
STAGE=$(mktemp -d)
gh run download "$RUN" -R "$REPO" -D "$STAGE" >/dev/null
OUT="$STAGE/out"
mkdir -p "$OUT"
BASE="https://meetinglyai.com/download/rust"

pick() { find "$STAGE" -path "$STAGE/out" -prune -o -type f -name "$1" -print | head -1; }
put() { # put <source> <published name>: copies, prints the url
  cp "$1" "$OUT/$2"
  echo "$BASE/$2"
}
sig() { tr -d '\n' < "$1"; }

WIN_EXE=$(pick "*_x64-setup.exe")
MAC_ARM_DMG=$(find "$STAGE/meetingly-rust-mac-arm64" -name "*.dmg" | head -1)
MAC_X64_DMG=$(find "$STAGE/meetingly-rust-mac-x64" -name "*.dmg" | head -1)
MAC_ARM_TGZ=$(find "$STAGE/meetingly-rust-mac-arm64" -name "*.app.tar.gz" | head -1)
MAC_X64_TGZ=$(find "$STAGE/meetingly-rust-mac-x64" -name "*.app.tar.gz" | head -1)
LINUX_APPIMAGE=$(pick "*.AppImage")
LINUX_DEB=$(pick "*.deb")

PLATFORMS="{}"
add() { # add <platform key> <file> <published name>
  local url
  url=$(put "$2" "$3")
  [ -f "$2.sig" ] || { echo "missing signature for $2"; exit 1; }
  PLATFORMS=$(node -e 'const p=JSON.parse(process.argv[1]);p[process.argv[2]]={signature:process.argv[3],url:process.argv[4]};console.log(JSON.stringify(p))' "$PLATFORMS" "$1" "$(sig "$2.sig")" "$url")
}
[ -n "$WIN_EXE" ] && add windows-x86_64 "$WIN_EXE" "Meetingly-Setup-$VERSION.exe" && cp "$WIN_EXE" "$OUT/Meetingly-Setup.exe"
[ -n "$MAC_ARM_TGZ" ] && add darwin-aarch64 "$MAC_ARM_TGZ" "Meetingly-$VERSION-arm64.app.tar.gz"
[ -n "$MAC_X64_TGZ" ] && add darwin-x86_64 "$MAC_X64_TGZ" "Meetingly-$VERSION-x64.app.tar.gz"
[ -n "$LINUX_APPIMAGE" ] && add linux-x86_64 "$LINUX_APPIMAGE" "Meetingly-$VERSION-x86_64.AppImage"
[ -n "$MAC_ARM_DMG" ] && cp "$MAC_ARM_DMG" "$OUT/Meetingly-$VERSION-arm64.dmg" && cp "$MAC_ARM_DMG" "$OUT/Meetingly-mac-arm64.dmg"
[ -n "$MAC_X64_DMG" ] && cp "$MAC_X64_DMG" "$OUT/Meetingly-$VERSION-x64.dmg" && cp "$MAC_X64_DMG" "$OUT/Meetingly-mac-x64.dmg"
[ -n "$LINUX_DEB" ] && cp "$LINUX_DEB" "$OUT/Meetingly-$VERSION-amd64.deb"

node -e 'console.log(JSON.stringify({version:process.argv[1],notes:"Meetingly "+process.argv[1],pub_date:new Date().toISOString(),platforms:JSON.parse(process.argv[2])},null,2))' "$VERSION" "$PLATFORMS" > "$OUT/latest.json"
# bridge.json: what the last Electron version (1.3.5, electron/move-to-rust.ts) installs on Windows, with its sha512.
[ -n "$WIN_EXE" ] && node -e 'const fs=require("fs"),c=require("crypto");const f=process.argv[1];const b=fs.readFileSync(f);console.log(JSON.stringify({version:process.argv[2],windows:{url:"https://meetinglyai.com/download/rust/Meetingly-Setup-"+process.argv[2]+".exe",sha512:c.createHash("sha512").update(b).digest("base64"),size:b.length}},null,2))' "$(cygpath -w "$OUT/Meetingly-Setup-$VERSION.exe" 2>/dev/null || echo "$OUT/Meetingly-Setup-$VERSION.exe")" "$VERSION" > "$OUT/bridge.json"
# Mac zips (made with ditto on macOS): what the Electron app's Mac updater installs.
for z in $(find "$STAGE" -path "$STAGE/out" -prune -o -type f -name "Meetingly-*-arm64.zip" -print -o -type f -name "Meetingly-*-x64.zip" -print); do cp "$z" "$OUT/$(basename "$z")"; done
ls -la "$OUT"
tar czf - -C "$OUT" . | ssh "$HOST" "mkdir -p /var/www/meetingly/download/rust && tar xzf - -C /var/www/meetingly/download/rust && chmod -R a+rX /var/www/meetingly/download/rust"
rm -rf "$STAGE"
echo "published Rust build $VERSION (run $RUN) to $BASE/"
