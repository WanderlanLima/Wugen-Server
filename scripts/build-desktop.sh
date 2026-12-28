#!/usr/bin/env bash
# Builds Wugen Server for the system it runs on (Linux or Windows, x86_64;
# on Windows in Git Bash) and leaves the file to download in dist/.
#   scripts/build-desktop.sh [64|32]
# 32: for 32-bit computers (i686), made and tested on the 64-bit one. Linux
# needs gcc-multilib.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
source scripts/versions.env

[ "$(uname -m)" = x86_64 ] || { echo "x86_64 only" >&2; exit 1; }
bits=${1:-64}
case $(uname -s)-$bits in
  Linux-64) exe= target=x86_64-unknown-linux-gnu tunnel=cloudflared-linux-amd64 sum=$CLOUDFLARED_LINUX_SHA256 ;;
  Linux-32) exe= target=i686-unknown-linux-gnu tunnel=cloudflared-linux-386 sum=$CLOUDFLARED_LINUX32_SHA256 ;;
  MINGW*-64 | MSYS*-64) exe=.exe target=x86_64-pc-windows-msvc tunnel=cloudflared-windows-amd64.exe sum=$CLOUDFLARED_WINDOWS_SHA256 ;;
  MINGW*-32 | MSYS*-32) exe=.exe target=i686-pc-windows-msvc tunnel=cloudflared-windows-386.exe sum=$CLOUDFLARED_WINDOWS32_SHA256 ;;
  *) echo "Linux or Windows, 64 or 32" >&2; exit 1 ;;
esac
name=; [ "$bits" = 64 ] || name=-32bits
rustup target add "$target"

src=$root/.work/rugen-server
out=$root/dist/Wugen-Server
rm -rf "$root/dist"
mkdir -p "$root/.work" "$out/licenses"

[ -d "$src" ] || git clone https://github.com/rugen-dev/rugen-server "$src"
# back to the pinned source first: a cached copy already carries the patches
git -C "$src" checkout -qf "$RUGEN_SERVER_REV"
git -C "$src" clean -fdq src
git -C "$src" apply "$root"/patches/*.patch
(cd "$src" && cargo build --release --locked --target "$target" --bin rugen-server)
cp "$src/target/$target/release/rugen-server$exe" "$out/"

curl -sSfL --retry 3 -o "$out/cloudflared$exe" \
  "https://github.com/cloudflare/cloudflared/releases/download/$CLOUDFLARED_TAG/$tunnel"
echo "$sum *$out/cloudflared$exe" | sha256sum -c -
chmod +x "$out/cloudflared$exe"

(
  cd desktop
  cargo build --release --locked --target "$target"
  # with the programs that ship: starts a server, talks to it, backs it up
  WUGEN_SERVER_BIN=$out cargo test --release --locked --target "$target"
  WUGEN_SERVER_BIN=$out cargo test --release --locked --target "$target" -- --ignored a_server_on_the_network
)
cp "desktop/target/$target/release/wugen-server$exe" "$out/"
cp app/src/main/assets/licenses/* "$out/licenses/"
cp "$src"/LICENSE-* "$out/licenses/"
curl -sSfL --retry 3 -o "$out/licenses/LICENSE-cloudflared" \
  "https://raw.githubusercontent.com/cloudflare/cloudflared/$CLOUDFLARED_TAG/LICENSE"

cd dist
if [ -n "$exe" ]; then
  7z a -bso0 "Wugen-Server-Windows$name.zip" Wugen-Server
else
  tar -czf "Wugen-Server-Linux$name.tar.gz" Wugen-Server
fi
ls -l . Wugen-Server
