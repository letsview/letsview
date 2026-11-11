# 플랫폼 계층

LetsView 가 OS·외부 프로그램에 닿는 곳을 한 계층으로 모은 구조와 규칙이다.

## 계층

```
화면(ui/*.js) ──────────────┐            앱 코드(main.rs · sync.rs)
  경로: ui/path.js(LVPath)  │  invoke     │
  platform_info 로 초기화 ───┴──────────▶ platform::*  ← OS·외부 프로그램은 여기만 부른다
                                          ├─ paths   홈·설정·데이터 폴더, ~ 표기, 문서 주소 ↔ 경로
                                          ├─ launch  기본 앱으로 열기, 파일 관리자에서 보이기, 사용자 명령
                                          ├─ tools   보조 프로그램 찾기·실행(pdfinfo·pdftotext·fc-list)
                                          ├─ fonts   설치된 글꼴 가족 이름
                                          ├─ memory  앱 + 웹뷰 자식 프로세스 메모리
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
| 파일 관리자에서 보이기 | 담긴 폴더 열기 | `open -R`(파일 선택) | `explorer /select,"…"`(파일 선택) |
| 프로그램 찾기 | PATH | PATH | PATH + PATHEXT(.cmd·.bat 포함) |
| 글꼴 목록 | `fc-list`, 없으면 글꼴 폴더 직접 읽기 | 같음 | 글꼴 폴더 직접 읽기(`name` 표) |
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
- 편집기 명령은 있어야 한다(기본 `code` — Windows 에서는 PATHEXT 로 `code.cmd` 를 찾는다).
- 명령 문자열은 공백으로 나누되 `"…"`·`'…'` 안의 공백은 유지한다. `{path}` 자리에 경로, 없으면 맨 뒤. 셸을 거치지 않아 경로의 특수 글자가 명령이 되지 않는다.

## 검증 범위

- 리눅스: 단위 시험(`cargo test`) + 격리 인스턴스로 실제 동작(공백·한글 경로 문서 열기, 열기 명령 3종의 인자, 상대 문서 링크, 글꼴 직접 읽기 155개 중 154개가 fontconfig 와 일치).
- Windows·macOS: `platform` 중 Tauri 에 묶이지 않는 모듈(paths·launch·tools·fonts·memory)을 각 대상으로 `cargo check` 만 했다. `window` 와 앱 전체 빌드·실행은 확인하지 않았다. 경로·주소 규칙은 `ui/path.js` 를 Windows 정보로 돌려 확인했다.

## 이 계층 밖에 남은 플랫폼 의존

- 화면의 WebKitGTK 동작 우회(되돌리기 기록, 한글 조합, 툴팁, 초점 테두리, select 직접 그리기, 문서 안 `#` 링크·가운데 클릭 처리 등) — 다른 웹뷰에서도 해가 없게 짜여 있으나 필요 여부는 OS 별로 다시 봐야 한다.
- 설치·배포: `install.sh`(리눅스 사용자 설치), Tauri 번들 `deb` 만.
- 글꼴: CSS 는 `Noto Sans CJK KR` → `Malgun Gothic` → `system-ui`, 앱 내장 글꼴 없음.

## 새 기능을 넣을 때

1. OS 에 닿는 일이면 `platform/` 의 해당 파일(없으면 새 파일)에 API 를 만들고, OS 별 구현을 `#[cfg]` 로 나눈다.
2. 구현이 없는 OS 는 실패 대신 기능을 줄인 값을 돌려준다.
3. 순수 규칙(경로 변환·명령 나누기 등)은 OS 를 인자로 받는 함수로 떼어 모든 OS 경우를 한 곳에서 시험한다(`paths::from_slash_abs` 참고).
