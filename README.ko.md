# LetsView

**Let's view** — 문서 폴더의 HTML·Markdown 문서를 찾고, 보고, 고치는 작은 데스크톱 앱.

[English](README.md)

보고서·노트·생성된 HTML 페이지를 몇몇 폴더에 쌓아 두고 있다면, LetsView 가 한 창에 모아 줍니다. 왼쪽은 검색되는 목록, 오른쪽은 탭으로 연 문서이고, 파일이 바뀌면 목록이 스스로 갱신됩니다.

![LetsView — 목록 본문 검색과 문서 안 찾기(어두운 테마)](docs/screenshot-ko.png)

## 기능

- **목록·검색** — 문서 폴더의 HTML·Markdown·PDF·이미지를 제목·경로·**본문 전체**로 검색(낱말이 모두 들어 있는 문서). 목록은 그냥 목록 또는 접고 펴는 **폴더 구조**로(목록 위 단추).
- **끌어 놓기** — 창에 파일을 떨구면 탭으로 연다(문서 폴더 밖 파일도). 폴더를 떨구면 문서 폴더로 추가, 편집 중에 그림을 떨구면 본문에 넣는다.
- **탭** — 한 번 누르면 미리보기 탭(기울임꼴, 다음 한 번 누름에 내용이 바뀜), 두 번 누르면 계속 열어 두는 탭으로 열고, 탭 오른쪽 클릭으로 닫기·다시 열기·옮기기·경로 복사, Ctrl+Shift+T 로 닫은 탭 다시 열기, 시작할 때 지난 탭 복원.
- **Mermaid 차트·수식** — ` ```mermaid ` 블록은 흐름도·시퀀스·간트·파이 등 그림으로, `$…$`·`$$…$$` 는 KaTeX 수식으로 그림(보기·편집 미리보기, 오프라인). 한 줄에 `$` 가 둘 있는데 수식이 아니면 `\$` 로.
- **코드 색칠** — 언어를 적은 코드 블록(`bash`·`python`·`cpp`·`json` 등 공통 36 개 언어)을 칠하고 복사 버튼을 붙임. 언어 없는 블록의 자동 판별은 설정에서 켬.
- **문서 안 찾기** — Ctrl+F 로 노랗게 표시, 탭마다 검색어를 따로 기억.
- **편집** — Markdown·HTML 을 미리보기와 서식 도구(굵게·제목·목록·링크·표… 되돌리기·다시 하기 포함)와 함께 편집, 새 문서 만들기, 디스크에서 바뀐 파일은 저장 전에 확인.
- **실시간 반영** — 폴더를 감시해 열린 문서가 바뀌면 다시 불러옴.
- **문서 폴더 여러 개**, 제외 패턴, 크기 상한, 목록 정렬 — 바꾸면 바로 적용되는 설정 탭에서.
- **태그** — 문서·PDF·그림에 태그를 달고(Ctrl+Shift+G · 오른쪽 클릭) 검색 칸의 `#태그` 나 목록·문서 머리 아래의 태그를 눌러 거른다. 문서 파일은 고치지 않는다. Markdown 앞머리 `tags:` 와 HTML `<meta name="keywords">` 에 적힌 태그도 함께 보인다. 앱 밖에서 이름을 바꾸거나 옮겨도 내용이 같으면 따라간다. 이 PC 의 데이터 폴더에 두고(`tags.sqlite3`, 사본 `tags.json`), WebDAV 동기화를 켠 문서 폴더의 태그는 다른 PC 와도 맞춘다 — 서버의 `.letsview-tags.json` 으로, 태그마다 더 최근에 달거나 뗀 쪽을 따른다.
- **변경 이력** — Markdown·HTML 문서의 지난 내용을 이 PC 에 남긴다. 앱의 저장뿐 아니라 다른 프로그램·동기화가 바꾼 것도 남고, 줄 단위로 비교해 되돌린다(`history.sqlite3`, 동기화하지 않음, 설정에서 끌 수 있음).
- **다른 앱으로 열기** — 문서 형식에 맞는 설치된 앱을 찾아 보여 주고(리눅스·Windows), 기본 브라우저·파일 관리자로도 연다.
- **PDF 로 내보내기** — Markdown·HTML·그림을 A4 PDF 로(Ctrl+P · 파일 메뉴 · 문서 오른쪽 클릭). 보기와 같은 모양으로 Mermaid·수식·코드 색칠을 담는다. 배치는 내보낼 때 고른다 — **종이에 맞춤**(A4 폭으로 다시 배치, 긴 코드 줄 접기) 또는 **화면 그대로**(지금 화면 폭 그대로 쪽 나눔 없는 긴 한 장, 글자 크기도 화면과 같음 · 마지막 선택 기억). 리눅스 전용(지금).
- **파일 다루기** — 목록에서 문서를 오른쪽 클릭해 열기·편집·경로 복사·이름 바꾸기(F2)·휴지통으로 옮기기(Delete)·같은 폴더에 새 문서.
- **문서 속 링크** — 웹 주소·메일은 기본 브라우저·메일 앱으로, 다른 문서(Markdown·HTML·PDF·그림)는 LetsView 탭으로 연다(`문서.md#절` 은 그 절로). Ctrl+클릭·가운데 클릭은 뒤에 새 탭, 링크에 마우스를 올리면 주소를 왼쪽 아래에 보여 준다.
- **플랫폼 계층** — OS·외부 프로그램에 닿는 일(경로·열기·보조 프로그램·글꼴·메모리·창)은 `src-tauri/src/platform/` 한 곳에 모았다. 구조와 OS 별 구현은 [docs/platform.md](docs/platform.md).
- **어느 OS 에서나 같은 모양** — 제목줄·메뉴·버튼 같은 컨트롤을 앱이 직접 그림, 밝은·어두운 테마.
- **한국어·영어** 화면(또는 시스템 언어 따르기).
- **WebDAV 동기화** — 문서 폴더를 WebDAV 서버(Nextcloud·NAS 등)와 양방향으로 맞춤. 덮어쓰지 않음: 양쪽에서 고친 파일은 서버 판을 `(충돌 …)` 사본으로 함께 남기고, 지운 파일은 휴지통으로, 많이 지울 때는 먼저 물음. 비밀번호는 시스템 키링에.
- **한 번에 하나만 실행** — 파일 관리자 등에서 다시 열면 떠 있는 창에 탭으로 추가.
- 창 크기·위치·최대화 기억, 상태바에 앱 메모리 사용량 표시.

## 필요한 것

[Tauri v2](https://tauri.app)(Rust + 시스템 WebView)로 만들었습니다.
**Linux(Ubuntu 22.04, GNOME X11)** 에서 개발·시험했습니다. Windows·macOS 빌드는 아직 시험하지 않았습니다.

- Rust(stable)·Cargo
- WebKitGTK 4.1 과 Tauri 빌드 의존성 — [Tauri prerequisites](https://tauri.app/start/prerequisites/) 참고
  ```sh
  sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
  ```
- 선택: `poppler-utils`(`pdftotext`) — PDF 본문 검색. PDF 제목·쪽수는 앱이 직접 읽는다
- `install.sh` 용: Python 3 와 Pillow(아이콘 크기 변환)

## 릴리스에서 설치 (Ubuntu / Debian)

[Releases](https://github.com/letsview/letsview/releases) 에서 `LetsView_<버전>_amd64.deb` 를 받아:

```sh
sudo apt install ./LetsView_0.3.0_amd64.deb   # webkit2gtk·gtk3 를 함께 설치, poppler-utils 는 권장(PDF 본문 검색)
```

`/usr/bin/letsview` 와 바탕화면 항목 **LetsView** 가 설치됩니다. 지울 때는 `sudo apt remove lets-view`. Ubuntu 22.04 이상에서 설치됩니다.

## 빌드·설치

```sh
git clone https://github.com/letsview/letsview.git
cd letsview
./install.sh
```

`install.sh` 는 릴리스 빌드를 만들어 지금 사용자 계정에 설치합니다(sudo 불필요).

- `~/.local/bin/letsview`
- 아이콘과 바탕화면 항목 — 앱 목록에 **LetsView** 가 나오고 `.html`·`.md` 파일을 열 수 있음

.deb 를 직접 만들려면: `cargo install tauri-cli --version '^2' --locked` 후 `cargo tauri build --bundles deb` → `src-tauri/target/release/bundle/deb/`.
빌드만: `cd src-tauri && cargo build --release` → `src-tauri/target/release/letsview`.
시험: `cd src-tauri && cargo test`.
WebDAV 동기화 시험은 Docker 로컬 서버로:

```sh
./tests/webdav/run.sh            # Apache + mod_dav, 127.0.0.1:18080 (시험 계정 lvtest / lvpass)
cd src-tauri && LETSVIEW_WEBDAV_TEST="http://127.0.0.1:18080/dav|lvtest|lvpass" cargo test sync::
./tests/webdav/run.sh stop
```

## 사용

```sh
letsview                 # 창 열기
letsview path/to/doc.md  # 문서 열기(이미 떠 있으면 그 창에 탭으로)
```

기본 문서 폴더는 사용자 문서 폴더입니다(리눅스는 XDG 사용자 폴더 — 예: `~/문서`·`~/Documents`, 없으면 만듭니다). 예전 버전의 기본 폴더가 이미 있으면 그것을 그대로 씁니다. **설정**(Ctrl+,)에서 폴더를 더하거나 빼거나 순서를 바꿉니다.

| 키 | 동작 |
|---|---|
| Ctrl+K 또는 `/` | 목록 검색(제목·경로·본문) |
| Ctrl+F · F3 / Shift+F3 | 열린 문서에서 찾기 · 다음 / 이전 |
| Ctrl+W · Ctrl+Shift+W · Ctrl+Shift+T | 탭 닫기 · 모두 닫기 · 닫은 탭 다시 열기 |
| Ctrl+PgDn / Ctrl+PgUp | 다음 / 이전 탭 |
| Ctrl+Shift+A | 열린 탭 목록 |
| Ctrl+E · Ctrl+S | 편집 / 보기 전환 · 저장 |
| Ctrl+N | 새 문서 바로 시작(이름·위치는 나중에 F2, 아무것도 안 쓰고 닫으면 지움) |
| Ctrl+Shift+N | 새 문서 — 이름·위치를 먼저 정하고 만들기 |
| F2 | 이름 바꾸기 · 바로 시작한 문서는 이름·위치 정하기 |
| Ctrl+R · F5 | 문서 다시 불러오기 · 목록 다시 읽기 |
| Ctrl+Shift+H | 변경 이력(임시 탭) |
| Alt+Enter | 파일 정보(크기·수정한 때·글자 수·SHA-256 등) |
| Ctrl+Shift+O / E / B | 폴더 · 최근 쓴 앱 · 브라우저로 열기 |
| Ctrl+= / Ctrl+- / Ctrl+0 | 확대 / 축소 / 원래 크기 |
| Alt 또는 F10 | 메뉴바 |
| F1 | 단축키 전체 |

## 릴리스 만들기

```sh
./release.sh 0.6             # 또는 0.6.1. 먼저 보기만 하려면 --dry-run
```

`master` 에서 실행합니다. 단위 시험을 돌리고, 지난 릴리스 뒤의 커밋 제목으로 만든 "바뀐 점" 초안을 편집기로 엽니다. 다듬고 저장하면 한 번 더 확인한 뒤 버전 커밋과 태그를 만들어 push 합니다. 확인하기 전에는 아무것도 바꾸지 않습니다. 앱 버전은 `src-tauri/Cargo.toml` 한 곳에만 있습니다.

`v*` 태그가 올라가면 GitHub Actions(`release.yml`)가 리눅스 deb 와 Windows 설치 파일을 만들어 릴리스에 `.sha256` 과 함께 붙입니다. Actions 화면의 **Run workflow**(수동 실행)는 릴리스 없이 빌드·시험만 하고 설치 파일을 작업 산출물로 남깁니다.

앱은 최신 릴리스의 `latest.json` 을 보고 새 버전을 알립니다(도움말 › 업데이트 확인…). 설치 파일은 서명이 맞아야만 설치됩니다. 서명 키는 `npx tauri signer generate -w <파일>` 로 만들어 저장소 비밀값 `TAURI_SIGNING_PRIVATE_KEY` 에 넣고, 공개 키는 `src-tauri/tauri.conf.json` 에 있습니다. **비밀 키를 잃으면 이미 설치한 앱에 업데이트를 보낼 수 없으니** 따로 보관하세요.

`master` 에 push 할 때마다 `ci.yml` 이 리눅스와 Windows 에서 단위 시험을 돌립니다. 이 PC 에서 같은 시험: `./tests/run.sh`

## 동기화

**설정 → 문서 폴더** 표에서 폴더의 **동기화…** 를 눌러 서버 폴더 주소·사용자·비밀번호(앱 비밀번호 권장)를 넣고 주기를 고르거나, 상태바·**파일 → 지금 동기화**로 수동 실행합니다. 기본은 문서와 그 HTML 이 쓰는 웹 파일(CSS·JS·글꼴)만 맞추고, 같은 창에서 폴더별로 **문서 + 직접 지정한 형식**(예: `json, csv`)이나 **폴더 전체**(제외 패턴과 파일 하나 크기 상한—기본 50 MB—는 그대로 적용)로 바꿀 수 있습니다. 범위를 좁혀도 아무것도 지우지 않습니다. 폴더마다 마지막으로 맞춘 상태를 `~/.local/share/letsview/sync/` 에 기억합니다.

## 저장 위치

| 무엇 | 위치(Linux) |
|---|---|
| 설정 | `~/.config/letsview/config.json` |
| 창 위치 | `~/.config/letsview/window.json` |
| 창 크기·최대화 | `~/.config/com.makers.letsview/` |
| 열린 탭(WebView 저장소) | `~/.local/share/com.makers.letsview/` |

`LETSVIEW_MULTI=1` 을 주면 따로 도는 두 번째 인스턴스를 띄웁니다(다른 `XDG_CONFIG_HOME` 으로 시험할 때 쓸모).

## 구성

```
ui/              화면(빌드 도구 없는 HTML/CSS/JS, ES 모듈)
  index.html     배치·스타일 — 시작점 app.js 하나만 부른다
  app.js         목록·탭·편집기·설정·상태바, 명령 등록부(메뉴·단축키·팔레트)
  menu.js        메뉴 부품(메뉴바·문맥 메뉴·하위 메뉴)
  keys.js        단축키 표·키 입력 받기
  controls.js    공통 컨트롤(콤보박스·입력 제안·숫자 증감·양식)
  format.js      편집기 서식 도구·되돌리기 기록
  share.js       공유 창 · plugins.js 플러그인 연결 · pluginform.js 플러그인 양식
  path.js        경로·문서 주소 · webview.js 웹뷰 엔진 특성
  util.js        공용 도구($·invoke·esc·toast 등)
  i18n.js        번역(한국어 원문 → 영어)
src-tauri/       Rust 백엔드(폴더 훑기·검색 색인(index/, SQLite — 데이터 폴더의 index.sqlite3, 지워도 다시 만든다)·태그(tags/)·파일 감시·rdoc:// 프로토콜)
install.sh       빌드·사용자 계정 설치
```

## 라이선스

[MIT](LICENSE)

[Mermaid](https://mermaid.js.org) 11.4.1(`ui/vendor/mermaid.min.js`, MIT — `ui/vendor/MERMAID-LICENSE`), [KaTeX](https://katex.org) 0.16.11(`ui/vendor/katex/`, MIT — `ui/vendor/katex/LICENSE`), [highlight.js](https://highlightjs.org) 11.10.0(`ui/vendor/hljs/`, BSD 3-Clause — `ui/vendor/hljs/LICENSE`)을 포함합니다.
