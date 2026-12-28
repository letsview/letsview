# 플랫폼 계층

LetsView 가 OS·외부 프로그램에 닿는 곳을 한 계층으로 모은 구조와 규칙이다.

## 계층

```
화면(ui/*.js) ──────────────┐            앱 코드(main.rs · sync.rs)
  경로: ui/path.js(LVPath)  │  invoke     │
  platform_info 로 초기화 ───┴──────────▶ platform::*  ← OS·외부 프로그램은 여기만 부른다
                                          ├─ paths   홈·설정·데이터 폴더, ~ 표기, 문서 주소 ↔ 경로
                                          ├─ launch  기본 앱으로 열기, 파일 관리자에서 보이기, 사용자 명령
                                          ├─ tools   보조 프로그램 찾기·실행(pdftotext)
                                          ├─ fonts   설치된 글꼴 가족 이름
                                          ├─ memory  앱 + 웹뷰 자식 프로세스 메모리
                                          ├─ pdf     문서를 PDF 로(화면 밖 웹뷰에 그려 인쇄)
                                          └─ window  창 앞으로, 입력기 조합 표시
```

- 기능별 파일 하나에 API 를 두고, OS 마다 다른 부분은 그 파일 안의 `#[cfg]` 로 나눈다. 앱 코드에는 `cfg(target_os)` 가 없다.
- 구현이 없는 OS 는 기능을 조용히 줄인다(빈 목록·None). 화면은 그 값을 보고 표시를 숨기거나 직접 입력을 받는다.

## OS 별 구현

| 기능 | 리눅스 | macOS | Windows |
|---|---|---|---|
| 설정 폴더 | `$XDG_CONFIG_HOME/letsview`(기본 `~/.config/letsview`) | `~/Library/Application Support/letsview` | `%APPDATA%\letsview` |
| 데이터 폴더 | `$XDG_DATA_HOME/letsview`(기본 `~/.local/share/letsview`) | 설정 폴더와 같음 | `%LOCALAPPDATA%\letsview` |
| 홈 | `HOME` | `HOME` | `USERPROFILE` → `HOMEDRIVE`+`HOMEPATH` |
| 기본 앱으로 열기 | `open` 크레이트(xdg-open·gio 등) | `open` | ShellExecute |
| 설치된 앱 찾기·골라 열기 | GIO(`.desktop` 등록 정보) | 미지원(시스템 기본 앱만) | `SHAssocEnumHandlers`(탐색기의 '연결 프로그램', 글이면 `.txt` 의 앱도) |
| 파일 관리자에서 보이기 | 담긴 폴더 열기 | `open -R`(파일 선택) | `explorer /select,"…"`(파일 선택) |
| 프로그램 찾기 | PATH | PATH | PATH + PATHEXT(.cmd·.bat 포함) |
| 글꼴 목록 | fontdb(fontconfig 설정의 폴더) | fontdb(시스템·사용자 글꼴 폴더) | fontdb(시스템·사용자 글꼴 폴더) |
| 메모리 | `/proc` PSS(앱 + WebKit 자식) | 빈 목록 | 빈 목록 |
| 창 앞으로 | GTK `present_with_time`(X11 서버 시각) | 일반 API | 일반 API |
| 입력기 조합 표시 | WebKitGTK preedit 다시 켜기 | 할 일 없음 | 할 일 없음 |

## 경로 규칙

- **절대 경로는 OS 고유 형식 그대로**다. 백엔드가 준 `doc.path` 를 화면은 고치지 않고, 나누고 잇는 일은 `LVPath`(`base`·`stem`·`dir`·`join`)가 그 OS 구분자로 한다.
- **문서 폴더 기준 상대 경로(`doc.rel`)는 항상 `/`** 다(`platform::paths::rel_slash`). 새 문서·옮기기의 하위 폴더 입력도 `/` 로 받는다.
- 보이기용 `~` 줄임은 `platform::paths::display`(백엔드)와 `LVPath.tilde`(화면)가 같은 홈 값으로 한다.

## 문서 주소(rdoc)

문서는 앱의 `rdoc` 프로토콜로 내준다(문자셋 보장, 상대 링크 유지). 주소 ↔ 경로 규칙은 `platform::paths::{to_url_path, from_url_path}` 와 `LVPath.{url, fromUrl}` 가 같다.

| OS | 경로 | 주소 |
|---|---|---|
| 리눅스·macOS | `/home/a/b.md` | `rdoc://localhost/home/a/b.md` |
| Windows | `C:\Users\a\b.md` | `http://rdoc.localhost/C:/Users/a/b.md` |
| Windows(UNC) | `\\srv\share\x.md` | `http://rdoc.localhost//srv/share/x.md` |

Tauri 는 Windows 에서 사용자 프로토콜을 `http://<이름>.localhost` 로 연다. 그래서 링크 판정은 주소 형식이 아니라 `LVPath.isDocUrl` 로 하고, 웹 링크(`http`)보다 먼저 본다.

## 사용자 명령

- 설정의 **브라우저·폴더 명령이 비면 OS 기본 동작**(기본값). 옛 설정의 `xdg-open` 은 리눅스가 아니면 기본 동작으로 본다.
- 사용자 지정 명령(`open_cmd`)은 비우면 메뉴에 없다(기본값). 옛 설정의 편집기 명령(`code_cmd`)은 기본값 `code` 가 아니었을 때만 옮긴다.
- 명령 문자열은 공백으로 나누되 `"…"`·`'…'` 안의 공백은 유지한다. `{path}` 자리에 경로, 없으면 맨 뒤. 셸을 거치지 않아 경로의 특수 글자가 명령이 되지 않는다.

## 검증 범위

- 리눅스: 단위 시험(`cargo test`) + 격리 인스턴스로 실제 동작(공백·한글 경로 문서 열기, 열기 명령 3종의 인자, 상대 문서 링크, fontdb 글꼴 155개 중 154개가 fontconfig 와 일치, lopdf 의 PDF 제목·쪽수가 pdfinfo 와 134개 모두 일치).
- Windows·macOS: `platform` 중 Tauri 에 묶이지 않는 모듈(paths·launch·tools·fonts·memory)을 각 대상으로 `cargo check` 만 했다. `window` 와 앱 전체 빌드·실행은 확인하지 않았다. 경로·주소 규칙은 `ui/path.js` 를 Windows 정보로 돌려 확인했다.

## 웹뷰 엔진 차이

Tauri 는 OS 마다 다른 웹뷰를 쓴다(리눅스 WebKitGTK · macOS WKWebView · Windows WebView2). 백엔드 `platform::webview_engine` 이 엔진 이름을 `platform_info.webview` 로 넘기고, 화면은 엔진 이름 대신 **특성**으로 판단한다(`ui/webview.js` 의 `LVWebview.has("특성")`).

**엔진 특성 — 그 엔진에서만 우회를 켠다**

| 특성 | 엔진 | 증상 | 우회 |
|---|---|---|---|
| `imeLosesCompositionOnPointer` | webkitgtk | 한글 조합 중 다른 곳을 누르면 조합 글자가 지워지고 확정 글자가 새로 누른 칸으로 새거나 사라진다(ibus-hangul) | `app.js` IME — 친 자리에 되돌려 넣기 |
| `staleHiddenFrame` | webkitgtk | 숨겼던 문서 틀을 다시 보이면 흰 화면으로 남을 때가 있다 | `repaintFrame` — 1 px 스크롤 왕복·불투명도 한 프레임 |
| `pdfPageFragment` | webview2 | 내장 PDF 뷰어가 `#page=N` 을 따른다(WebKitGTK 는 무시) | 본문 검색으로 연 PDF 를 첫 일치 쪽으로 연다. 없으면 쪽 번호만 알린다 |

- 확인한 엔진만 적는다. 모르는 엔진은 특성이 없는 것으로 본다(우회를 끈 기본 동작).
- 시험용으로 `localStorage["lv.webviewTraits"] = {"특성": true|false}` 로 덮어쓸 수 있다. 지금 켜진 특성은 정보 창(LetsView 정보)에 나온다.

**앱 공통 동작 — 엔진과 무관하게 같게 한다** (특정 엔진 문제로 시작했으나 다른 엔진에서도 해가 없고 동작이 같아지는 편이 낫다)

| 동작 | 위치 | 이유 |
|---|---|---|
| 편집기 되돌리기 기록 | `format.js` `history` | 엔진의 textarea 되돌리기가 제각각(WebKitGTK 는 Ctrl+Z 미연결)이고, 서식 한 번을 한 단계로 묶어야 한다 |
| 직접 그리는 툴팁·선택 목록 | `app.js` 툴팁, `controls.js` | 엔진·OS 기본 팝업은 꾸밀 수 없고 모양·자리가 제각각 |
| 초점 테두리 판정 | `app.js` `data-input` | `:focus-visible` 판정이 엔진마다 다르다 |
| 초점 거두기 | `app.js` `takeFocus` | `iframe.blur()` 만으로는 초점이 문서 안에 남을 때가 있다 |
| 문서 안 링크·`#` 이동·가운데 클릭 | 백엔드 `FIND_JS` | 사용자 프로토콜 틀의 링크 동작이 엔진마다 다르다 |
| 문서 응답에 UTF-8 문자셋 | 백엔드 `serve_rdoc` | 문자셋 없는 HTML 을 엔진이 Latin-1 로 읽는 경우 |
| 입력기 조합 표시 켜기 | `platform::window` | 리눅스(WebKitGTK)만 할 일이 있고, 다른 OS 는 할 일 없음 |
| PDF 로 내보내기 | `platform::pdf` | 엔진마다 PDF 저장 API 가 다르다(WebKitGTK 인쇄 'Print to File' · WKWebView createPDF · WebView2 PrintToPdf). 지금은 리눅스만 — 화면 안 문서 틀만 대화상자 없이 찍는 공개 API 가 없어 화면 밖 웹뷰에 `file://` 로 다시 그린다 |

CSS 의 `-webkit-` 접두 속성(스크롤바·줄 수 제한·spin 버튼)은 WebKit 과 Chromium(WebView2) 모두 지원해 그대로 둔다.

## 외부 프로그램 대신 쓰는 라이브러리

| 하던 일 | 예전 | 지금 | 비고 |
|---|---|---|---|
| PDF 제목·쪽수 | `pdfinfo`(poppler) | **lopdf** `Document::load_metadata`(MIT, 순수 Rust) | 문서 전체가 아니라 트레일러·Info·쪽 트리만 읽는다. 기본 기능(chrono·rayon) 끔 |
| 글꼴 목록 | `fc-list`(fontconfig) | **fontdb**(MIT, 순수 Rust) | OS 별 글꼴 폴더를 안다 |
| PDF 본문(검색 색인) | `pdftotext`(poppler) | 그대로(있으면 쓴다) | 순수 Rust 대안(pdf-extract)은 한글 CID 글꼴 추출이 고르지 않아 비교 시험 뒤 결정 |

## 이 계층 밖에 남은 플랫폼 의존

- 설치·배포: `install.sh`(리눅스 사용자 설치), Tauri 번들 `deb` 만.
- 글꼴: CSS 는 `Noto Sans CJK KR` → `Malgun Gothic` → `system-ui`, 앱 내장 글꼴 없음.

## 새 기능을 넣을 때

1. OS 에 닿는 일이면 `platform/` 의 해당 파일(없으면 새 파일)에 API 를 만들고, OS 별 구현을 `#[cfg]` 로 나눈다.
2. 구현이 없는 OS 는 실패 대신 기능을 줄인 값을 돌려준다.
3. 웹뷰 엔진 차이는 엔진 이름으로 분기하지 말고 `ui/webview.js` 에 특성을 하나 더해 그 특성으로 분기한다.
4. 순수 규칙(경로 변환·명령 나누기 등)은 OS 를 인자로 받는 함수로 떼어 모든 OS 경우를 한 곳에서 시험한다(`paths::from_slash_abs` 참고).
