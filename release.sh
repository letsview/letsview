#!/bin/bash
# 배포 — ./release.sh 0.6   (또는 0.6.1)
#   확인(브랜치·깨끗함·태그) → 단위 시험 → 바뀐 점 고치기 → 버전 커밋·태그 → push.
#   그다음은 GitHub Actions(release.yml)가 설치 파일을 만들어 릴리스에 붙인다.
#   물음에 답하기 전에는 아무것도 바꾸지 않는다.  --dry-run: 바꾸지 않고 바뀐 점 초안까지만 보인다
set -euo pipefail
cd "$(dirname "$0")"
die() { echo "멈춤: $*" >&2; exit 1; }

DRY=; NEW=
for a in "$@"; do
  case "$a" in
    --dry-run) DRY=1 ;;
    -*) die "모르는 옵션 $a" ;;
    *) [ -z "$NEW" ] || die "버전은 하나만"; NEW=${a#v} ;;
  esac
done
[[ $NEW =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*))?$ ]] || die "쓰는 법: ./release.sh 0.6  (또는 0.6.1, 시험 삼아: --dry-run)"
# 태그는 v0.6, 버전은 0.6.0. 0.6.0 으로 불러도 태그는 v0.6
[[ $NEW == *.*.* ]] || NEW=$NEW.0
TAG=v${NEW%.0}; [[ $NEW == *.*.0 ]] || TAG=v$NEW

TOML=src-tauri/Cargo.toml
CUR=$(sed -n 's/^version = "\(.*\)"/\1/p' $TOML | head -1)
[ "$CUR" != "$NEW" ] && [ "$(printf '%s\n%s\n' "$CUR" "$NEW" | sort -V | tail -1)" = "$NEW" ] || die "새 버전 $NEW 은(는) 지금 버전 $CUR 보다 높아야 합니다"

[ "$(git branch --show-current)" = master ] || die "master 브랜치에서 실행하세요"
[ -z "$(git status --porcelain)" ] || die "커밋하지 않은 변경이 있습니다 (git status)"
git fetch -q origin master || die "GitHub 에서 읽어 오지 못했습니다"
git merge-base --is-ancestor origin/master HEAD || die "GitHub 의 master 에 받아 오지 않은 커밋이 있습니다 (git pull)"
if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then die "태그 $TAG 이(가) 이미 있습니다"; fi
REMOTE_TAG=$(git ls-remote --tags origin "refs/tags/$TAG") || die "GitHub 의 태그를 확인하지 못했습니다"
[ -z "$REMOTE_TAG" ] || die "GitHub 에 태그 $TAG 이(가) 이미 있습니다"
LAST=$(git describe --tags --abbrev=0 --match 'v*' 2>/dev/null || true)
LOG=$(git log --no-merges --format='- %s' ${LAST:+"$LAST"..}HEAD)
[ -n "$LOG" ] || die "$LAST 뒤로 바뀐 것이 없습니다"

echo "LetsView $CUR → $NEW (태그 $TAG), $LAST 뒤로 커밋 $(wc -l <<<"$LOG")개"
if [ -n "$DRY" ]; then echo; echo "$LOG"; echo; echo "--dry-run: 여기까지. 바꾼 것은 없습니다."; exit 0; fi

# 물어볼 것이 있으므로 터미널에서만
[ -t 0 ] || die "터미널에서 실행하세요"

echo "단위 시험…"
TESTLOG=$(mktemp); NOTES=$(mktemp --suffix=.md); trap 'rm -f "$TESTLOG" "$NOTES"' EXIT
./tests/run.sh >"$TESTLOG" 2>&1 || { tail -40 "$TESTLOG"; die "단위 시험 실패"; }

MARK='<!-- 이 줄 아래는 릴리스에 들어가지 않습니다 -->'
cat > "$NOTES" <<N
$LOG

$MARK
위에 바뀐 점을 다듬고 저장한 뒤 닫으세요. 모두 지우면 배포를 그만둡니다.
첫 제목(LetsView $TAG)과 설치 안내는 자동으로 붙습니다.
N
${VISUAL:-${EDITOR:-nano}} "$NOTES"
BODY=$(awk -v m="$MARK" '$0 == m { exit } { print }' "$NOTES")
[ -n "${BODY//[[:space:]]/}" ] || die "바뀐 점이 비어 있어 그만둡니다 — 바꾼 것은 없습니다"

echo; echo "── LetsView $TAG"; echo "$BODY"; echo "──"
read -r -p "버전을 $NEW 으로 올려 커밋하고, master 와 태그 $TAG 을(를) GitHub 에 push 할까요? [y/N] " yes
[[ $yes == [yY] ]] || die "그만둡니다 — 바꾼 것은 없습니다"

# 앱 버전은 Cargo.toml 한 곳(tauri 는 tauri.conf.json 에 버전이 없으면 이것을 쓴다). Cargo.lock 의 제 이름 줄도 맞춘다
BEFORE=$(git rev-parse HEAD)
undo() { git tag -d "$TAG" >/dev/null 2>&1 || true; git reset -q --hard "$BEFORE"; die "$1 — 버전 커밋과 태그를 되돌렸습니다"; }
sed -i "0,/^version = \".*\"/s//version = \"$NEW\"/" $TOML
cargo update --quiet --offline --manifest-path $TOML -p letsview || undo "Cargo.lock 을 맞추지 못함"
[ "$(git diff --name-only | sort | tr '\n' ' ')" = "src-tauri/Cargo.lock $TOML " ] || undo "버전 말고 다른 파일이 바뀜"
git commit -q -m "v$NEW" -- $TOML src-tauri/Cargo.lock || undo "커밋하지 못함"
printf 'LetsView %s\n\n%s\n' "$TAG" "$BODY" | git tag -a "$TAG" --cleanup=whitespace -F - || undo "태그를 만들지 못함"
# 둘 다 올라가거나 둘 다 안 올라가게
if ! git push --atomic origin master "$TAG"; then
  # 답을 못 받았을 뿐 올라갔을 수도 있다 — 되돌리지 않고 다시 할 명령을 알린다
  die "push 실패. 커밋과 태그는 이 PC 에 있습니다. 다시: git push --atomic origin master $TAG   그만두기: git tag -d $TAG && git reset --hard $BEFORE"
fi
WEB=$(git remote get-url origin | sed -E 's#^(https://github.com/|[^:]*:)##; s#\.git$##')
echo; echo "올렸습니다. 설치 파일을 만드는 중: https://github.com/$WEB/actions"
echo "끝나면 여기에: https://github.com/$WEB/releases/tag/$TAG"
