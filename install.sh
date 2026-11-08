#!/bin/bash
# LetsView 설치(사용자 계정, sudo 불필요): 릴리스 빌드 → ~/.local/bin + GNOME 앱 목록 아이콘.
set -euo pipefail
cd "$(dirname "$0")"
(cd src-tauri && cargo build --release)
install -Dm755 src-tauri/target/release/letsview "$HOME/.local/bin/letsview"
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
