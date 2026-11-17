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
for tool in zip unzip; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "需要安装 $tool 才能打包。" >&2
    exit 1
  }
done

mkdir -p dist
output="dist/$module_id-$version.zip"
staging=$(mktemp -d "$PROJECT_DIR/dist/.build.XXXXXX")
archive="$staging/module.zip"
cleanup() {
  if [ -f "$archive" ]; then
    unlink "$archive"
  fi
  rmdir "$staging"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

zip -q -r -X -y "$archive" . -x \
  '.git' '.git/*' '.gitignore' 'AGENTS.md' 'README.md' 'build.sh' \
  'dist/' 'dist/*' 'diagnostics/' 'diagnostics/*' \
  '.DS_Store' '*/.DS_Store' '._*' '*/._*' '__MACOSX/*' \
  '*/oat/' '*/oat/*' '*.odex' '*.vdex'
unzip -tq "$archive"
mv -f "$archive" "$output"
printf '已生成：%s/%s\n' "$PROJECT_DIR" "$output"
