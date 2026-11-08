#!/bin/bash
# Reports 탐색기 설치(사용자 계정, sudo 불필요): 릴리스 빌드 → ~/.local/bin + GNOME 앱 목록 아이콘.
set -euo pipefail
cd "$(dirname "$0")"
(cd src-tauri && cargo build --release)
install -Dm755 src-tauri/target/release/reports-browser "$HOME/.local/bin/reports-browser"
for s in 128 256 512; do
  python3 -c "from PIL import Image; Image.open('src-tauri/icons/icon.png').resize(($s,$s)).save('/tmp/rb-icon-$s.png')"
  install -Dm644 "/tmp/rb-icon-$s.png" "$HOME/.local/share/icons/hicolor/${s}x${s}/apps/reports-browser.png"
  rm -f "/tmp/rb-icon-$s.png"
done
install -Dm644 /dev/stdin "$HOME/.local/share/applications/reports-browser.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=Reports
Comment=~/reports 의 HTML·Markdown 문서 찾기·보기
Exec=$HOME/.local/bin/reports-browser %f
Icon=reports-browser
Terminal=false
Categories=Office;Viewer;
StartupWMClass=Reports-browser
DESK
update-desktop-database -q "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "설치 완료: $HOME/.local/bin/reports-browser (앱 목록에서 'Reports')"
