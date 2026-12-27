#!/usr/bin/env bash
# Builds Wugen Server for the system it runs on (Linux or Windows, x86_64;
# on Windows in Git Bash) and leaves the file to download in dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
source scripts/versions.env

[ "$(uname -m)" = x86_64 ] || { echo "x86_64 only" >&2; exit 1; }
case $(uname -s) in
  Linux) exe= tunnel=cloudflared-linux-amd64 sum=$CLOUDFLARED_LINUX_SHA256 ;;
  MINGW* | MSYS*) exe=.exe tunnel=cloudflared-windows-amd64.exe sum=$CLOUDFLARED_WINDOWS_SHA256 ;;
  *) echo "Linux or Windows only" >&2; exit 1 ;;
esac

src=$root/.work/rugen-server
out=$root/dist/Wugen-Server
rm -rf "$root/dist"
mkdir -p "$root/.work" "$out/licenses"

[ -d "$src" ] || git clone https://github.com/rugen-dev/rugen-server "$src"
# back to the pinned source first: a cached copy already carries the patches
git -C "$src" checkout -qf "$RUGEN_SERVER_REV"
git -C "$src" clean -fdq src
git -C "$src" apply "$root"/patches/*.patch
(cd "$src" && cargo build --release --locked --bin rugen-server)
cp "$src/target/release/rugen-server$exe" "$out/"

curl -sSfL --retry 3 -o "$out/cloudflared$exe" \
  "https://github.com/cloudflare/cloudflared/releases/download/$CLOUDFLARED_TAG/$tunnel"
echo "$sum *$out/cloudflared$exe" | sha256sum -c -
chmod +x "$out/cloudflared$exe"

(
  cd desktop
  cargo build --release --locked
  # with the programs that ship: starts a server, talks to it, backs it up
  WUGEN_SERVER_BIN=$out cargo test --release --locked
  WUGEN_SERVER_BIN=$out cargo test --release --locked -- --ignored a_server_on_the_network
)
cp "desktop/target/release/wugen-server$exe" "$out/"
cp app/src/main/assets/licenses/* "$out/licenses/"
cp "$src"/LICENSE-* "$out/licenses/"
curl -sSfL --retry 3 -o "$out/licenses/LICENSE-cloudflared" \
  "https://raw.githubusercontent.com/cloudflare/cloudflared/$CLOUDFLARED_TAG/LICENSE"

cd dist
if [ -n "$exe" ]; then
  7z a -bso0 Wugen-Server-Windows.zip Wugen-Server
else
  tar -czf Wugen-Server-Linux.tar.gz Wugen-Server
fi
ls -l . Wugen-Server
