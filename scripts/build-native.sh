#!/usr/bin/env bash
# Cross-compiles rugen-server and cloudflared to Android ARM64 and puts them
# in jniLibs. Android only lets an app execute files installed with it, so
# both executables are named lib*.so.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
source scripts/versions.env

ndk=${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-}}
[ -d "$ndk" ] || { echo "set ANDROID_NDK_HOME to an installed NDK" >&2; exit 1; }
bin=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
cc=$bin/aarch64-linux-android$ANDROID_API-clang
[ -x "$cc" ] || { echo "no compiler at $cc" >&2; exit 1; }

work=$root/.work
out=$root/app/src/main/jniLibs/arm64-v8a
mkdir -p "$work" "$out"
# Android 15+ devices may use 16 KB memory pages
page=-Wl,-z,max-page-size=16384

if [ ! -d "$work/rugen-server" ]; then
  git clone https://github.com/rugen-dev/rugen-server "$work/rugen-server"
fi
# back to the pinned source first: a cached copy already carries the patches
git -C "$work/rugen-server" checkout -qf "$RUGEN_SERVER_REV"
git -C "$work/rugen-server" clean -fdq src
git -C "$work/rugen-server" apply "$root"/patches/*.patch
(
  cd "$work/rugen-server"
  export CC_aarch64_linux_android=$cc CXX_aarch64_linux_android=$cc++
  export AR_aarch64_linux_android=$bin/llvm-ar
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$cc
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=$page"
  cargo build --release --locked --bin rugen-server --target aarch64-linux-android
)
"$bin/llvm-strip" -o "$out/librugen_server.so" \
  "$work/rugen-server/target/aarch64-linux-android/release/rugen-server"

if [ ! -d "$work/cloudflared" ]; then
  git clone --depth 1 --branch "$CLOUDFLARED_TAG" https://github.com/cloudflare/cloudflared "$work/cloudflared"
fi
(
  cd "$work/cloudflared"
  # cgo is required: without it Go cannot use Android's DNS resolver
  CGO_ENABLED=1 GOOS=android GOARCH=arm64 CC=$cc CXX=$cc++ \
    go build -mod=readonly -trimpath \
      -ldflags "-s -w -X main.Version=$CLOUDFLARED_TAG -extldflags=$page" \
      -o "$out/libcloudflared.so" ./cmd/cloudflared
)

for f in "$out"/*.so; do
  # read it whole first: `grep -q` closing a pipe early fails under pipefail
  info=$("$bin/llvm-readelf" -hld "$f")
  grep -q AArch64 <<<"$info" || { echo "$f is not ARM64" >&2; exit 1; }
  grep -q 'Type:.*DYN' <<<"$info" || { echo "$f is not position independent" >&2; exit 1; }
  echo "$f"
  grep -E 'LOAD|NEEDED|interpreter' <<<"$info"
done
ls -l "$out"
