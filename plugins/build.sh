#!/bin/sh
# 플러그인을 빌드해 배포 모양으로 모은다: plugins/dist/<id>/{plugin.json, bin/<실행 파일>}
#   ./plugins/build.sh            모두(release)
#   ./plugins/build.sh echo       하나만
# 개발 중 앱에서 쓰기: LETSVIEW_PLUGINS="$PWD/plugins/dist" 로 앱을 실행(개발용 출처 — 기본 켬)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
target="$here/target"
dist="$here/dist"
exe_suffix=""
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) exe_suffix=".exe" ;; esac

for manifest in "$here"/*/plugin.json; do
  dir=$(dirname "$manifest")
  id=$(basename "$dir")
  if [ $# -gt 0 ] && [ "$1" != "$id" ]; then continue; fi
  bin=$(sed -n 's/^name = "\(.*\)"/\1/p' "$dir/Cargo.toml" | head -n1)
  echo "== $id ($bin)"
  CARGO_TARGET_DIR="$target" cargo build --release --quiet --manifest-path "$dir/Cargo.toml"
  rm -rf "$dist/$id"
  mkdir -p "$dist/$id/bin"
  cp "$manifest" "$dist/$id/"
  cp "$target/release/$bin$exe_suffix" "$dist/$id/bin/"
  for f in "$dir"/LICENSE* "$dir"/icon.*; do [ -e "$f" ] && cp "$f" "$dist/$id/"; done
done
echo "→ $dist"
