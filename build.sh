#!/bin/sh
set -eu

PROJECT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cd "$PROJECT_DIR"

module_id=$(sed -n 's/^id=//p' module.prop)
version=$(sed -n 's/^version=//p' module.prop)
version_code=$(sed -n 's/^versionCode=//p' module.prop)
if ! printf '%s\n' "$module_id" | LC_ALL=C grep -Exq '[a-zA-Z][a-zA-Z0-9._-]+' ||
   ! printf '%s\n' "$version" | LC_ALL=C grep -Exq 'v[0-9]+\.[0-9]+\.[0-9]+' ||
   ! printf '%s\n' "$version_code" | LC_ALL=C grep -Exq '[0-9]+'; then
  echo 'module.prop 的 ID 或版本无效。' >&2
  exit 1
fi
for tool in cargo zip unzip npm; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "需要安装 $tool 才能打包。" >&2
    exit 1
  }
done

case "$(uname -s)" in
  Darwin) host=darwin-x86_64 ;;
  Linux) host=linux-x86_64 ;;
  *) echo '需要 macOS 或 Linux 上的 Android NDK。' >&2; exit 1 ;;
esac
ndk=${ANDROID_NDK_HOME:-}
if [ -z "$ndk" ]; then
  sdk=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-"$HOME/Library/Android/sdk"}}
  for candidate in "$sdk"/ndk/*; do
    if [ -x "$candidate/toolchains/llvm/prebuilt/$host/bin/aarch64-linux-android21-clang" ]; then
      ndk=$candidate
    fi
  done
fi
linker="$ndk/toolchains/llvm/prebuilt/$host/bin/aarch64-linux-android21-clang"
if [ ! -x "$linker" ]; then
  echo '找不到 ARM64 Android NDK 编译器，请设置 ANDROID_NDK_HOME。' >&2
  exit 1
fi

target_dir="$PROJECT_DIR/zygisk-module/target"
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$linker" CARGO_TARGET_DIR="$target_dir" \
  cargo build --locked --release --target aarch64-linux-android \
  --manifest-path zygisk-module/Cargo.toml

(cd webui && npm ci --no-fund --no-audit && npm test && npm run build)
mkdir -p dist
output="dist/$module_id-$version.zip"
staging=$(mktemp -d "$PROJECT_DIR/dist/.build.XXXXXX")
archive="$staging/module.zip"
cleanup() {
  rm -rf "$staging/webroot" "$staging/chc-config"
  if [ -d "$staging/zygisk" ]; then
    rm -f "$staging/zygisk/arm64-v8a.so"
    rmdir "$staging/zygisk"
  fi
  if [ -f "$archive" ]; then
    unlink "$archive"
  fi
  rmdir "$staging"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

zip -q -r -X -y "$archive" module.prop customize.sh post-fs-data.sh config.yml system -x \
  '.DS_Store' '*/.DS_Store' '._*' '*/._*' '__MACOSX/*' \
  '*/oat/' '*/oat/*' '*.odex' '*.vdex'
mkdir "$staging/zygisk"
cp "$target_dir/aarch64-linux-android/release/libsamsung_csc.so" "$staging/zygisk/arm64-v8a.so"
cp -R webui/dist "$staging/webroot"
cp "$target_dir/aarch64-linux-android/release/chc-config" "$staging/chc-config"
(cd "$staging" && zip -qr -X "$archive" zygisk/arm64-v8a.so webroot chc-config)
unzip -tq "$archive"
mv -f "$archive" "$output"
printf '已生成：%s/%s\n' "$PROJECT_DIR" "$output"
