#!/bin/bash
# 동기화 통합 시험용 로컬 WebDAV 서버(Apache httpd + mod_dav) — 127.0.0.1:18080/dav/, 사용자 lvtest / 비밀번호 lvpass
#   ./tests/webdav/run.sh          서버 시작(데이터는 임시 폴더)
#   ./tests/webdav/run.sh stop     서버 정지·삭제
# 시험: cd src-tauri && LETSVIEW_WEBDAV_TEST="http://127.0.0.1:18080/dav|lvtest|lvpass" cargo test sync::
set -euo pipefail
NAME=lv-webdav
if [ "${1:-}" = stop ]; then
  # 데이터 폴더는 컨테이너 사용자 소유라 컨테이너로 지운다
  W=$(docker inspect -f '{{index .Config.Labels "lv.data"}}' $NAME 2>/dev/null || true)
  docker rm -f $NAME >/dev/null 2>&1 || true
  if [ -n "$W" ] && [ -d "$W" ]; then docker run --rm -v "$W:/w" httpd:2.4 sh -c 'rm -rf /w/*' && rmdir "$W"; fi
  echo "정지"; exit 0
fi
HERE="$(cd "$(dirname "$0")" && pwd)"
W="$(mktemp -d -t lv-webdav-XXXX)"
mkdir -p "$W/data" "$W/lock"
docker run --rm httpd:2.4 htpasswd -nbB lvtest lvpass > "$W/htpasswd"
cat > "$W/start.sh" <<'SH'
#!/bin/sh
chown -R www-data:www-data /usr/local/apache2/dav /usr/local/apache2/var
grep -q "extra/dav.conf" conf/httpd.conf || echo "Include conf/extra/dav.conf" >> conf/httpd.conf
exec httpd-foreground
SH
chmod +x "$W/start.sh"
docker rm -f $NAME >/dev/null 2>&1 || true
docker run -d --name $NAME --label "lv.data=$W" -p 127.0.0.1:18080:80 \
  -v "$W/data:/usr/local/apache2/dav" -v "$W/lock:/usr/local/apache2/var" \
  -v "$W/htpasswd:/usr/local/apache2/conf/htpasswd:ro" -v "$HERE/dav.conf:/usr/local/apache2/conf/extra/dav.conf:ro" \
  -v "$W/start.sh:/start.sh:ro" httpd:2.4 /start.sh >/dev/null
sleep 1
curl -s -o /dev/null -w "WebDAV 시험 서버: http://127.0.0.1:18080/dav/ (응답 %{http_code}, 데이터 $W)\n" -u lvtest:lvpass -X PROPFIND -H "Depth: 0" http://127.0.0.1:18080/dav/
