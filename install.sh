#!/bin/bash
# LetsView 설치(사용자 계정, sudo 불필요): 릴리스 빌드 → ~/.local/bin + GNOME 앱 목록 아이콘.
set -euo pipefail
cd "$(dirname "$0")"
(cd src-tauri && cargo build --release)
install -Dm755 src-tauri/target/release/letsview "$HOME/.local/bin/letsview"
# 함께 배포하는 플러그인(docs/plugins.md) — 앱이 실행 파일 기준 ../lib/letsview/plugins 에서 찾는다
SHIP_PLUGINS="folder localsend"
for id in $SHIP_PLUGINS; do
  ./plugins/build.sh "$id"
  rm -rf "$HOME/.local/lib/letsview/plugins/$id"
  mkdir -p "$HOME/.local/lib/letsview/plugins"
  cp -r "plugins/dist/$id" "$HOME/.local/lib/letsview/plugins/$id"
done
for s in 128 256 512; do
  python3 -c "from PIL import Image; Image.open('src-tauri/icons/icon.png').resize(($s,$s)).save('/tmp/lv-icon-$s.png')"
  install -Dm644 "/tmp/lv-icon-$s.png" "$HOME/.local/share/icons/hicolor/${s}x${s}/apps/letsview.png"
  rm -f "/tmp/lv-icon-$s.png"
done
install -Dm644 /dev/stdin "$HOME/.local/share/applications/letsview.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=LetsView
GenericName=Document Viewer
GenericName[ko]=문서 보기
Comment=Find, view and edit the HTML and Markdown documents in your folders (default ~/reports)
Comment[ko]=문서 폴더(기본 ~/reports)의 HTML·Markdown 문서 찾기·보기·편집
Exec=$HOME/.local/bin/letsview %f
Icon=letsview
Terminal=false
Categories=Office;Viewer;
MimeType=text/html;text/markdown;
StartupWMClass=Letsview
DESK
# 옛 이름(reports-browser) 설치본 정리
rm -f "$HOME/.local/bin/reports-browser" "$HOME/.local/share/applications/reports-browser.desktop" \
      "$HOME"/.local/share/icons/hicolor/*/apps/reports-browser.png
update-desktop-database -q "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "설치 완료: $HOME/.local/bin/letsview (앱 목록에서 'LetsView')"
