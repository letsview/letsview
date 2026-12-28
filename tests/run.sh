#!/bin/bash
# 단위 시험 전부 — 배포 명령(release.sh)과 GitHub Actions(ci.yml · release.yml)가 같은 것을 돌린다.
# Windows 에서는 Git Bash 로 돌린다. WebDAV 통합 시험은 서버가 필요해 따로: tests/webdav/run.sh
set -euo pipefail
cd "$(dirname "$0")/.."

# 화면 스크립트 문법(ES 모듈) — 번들러가 없어 문법 오류가 앱을 켜야 드러난다
if command -v node >/dev/null; then
  for f in ui/*.js; do
    node --check --input-type=module < "$f" || { echo "문법 오류: $f" >&2; exit 1; }
  done
fi

cargo test --locked --manifest-path src-tauri/Cargo.toml
for p in localsend stats; do
  CARGO_TARGET_DIR=plugins/target cargo test --locked --manifest-path "plugins/$p/Cargo.toml"
done
