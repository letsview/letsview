//! 플랫폼 계층 — OS·외부 프로그램에 닿는 것은 모두 여기를 거친다.
//!
//! 앱 코드(main.rs·sync.rs)는 아래 기능별 API 만 쓰고, OS 마다 다른 구현은 각 파일 안의 `cfg` 로 나눈다.
//!
//! | 모듈 | 하는 일 | 리눅스 | macOS | Windows |
//! |---|---|---|---|---|
//! | [`paths`] | 홈·설정·데이터 폴더, `~` 표기, rdoc 주소 ↔ 경로 | XDG | ~/Library/Application Support | %APPDATA%·%LOCALAPPDATA% |
//! | [`launch`] | 기본 앱으로 열기, 폴더에서 보이기, 사용자 명령 실행 | xdg-open 등(`open` 크레이트) | open / open -R | ShellExecute / explorer /select |
//! | [`apps`] | 설치된 앱 찾기·골라 열기 | GIO(.desktop) | 미지원(기본 앱만) | SHAssocEnumHandlers(탐색기의 연결 프로그램) |
//! | [`tools`] | 보조 프로그램(pdftotext) 찾기·실행 | PATH | PATH | PATH + PATHEXT |
//! | [`fonts`] | 설치된 글꼴 가족 이름 | fontdb(fontconfig 설정의 폴더) | fontdb | fontdb |
//! | [`memory`] | 앱(본체 + 웹뷰 자식) 메모리 | /proc PSS | 미지원(빈 목록) | 미지원(빈 목록) |
//! | [`clipboard`] | 클립보드 글 읽기(편집기 메뉴 붙여넣기) | GTK 클립보드 | 미지원(화면이 읽음) | 미지원(화면이 읽음) |
//! | [`pdf`] | 문서를 PDF 파일로(화면 밖 웹뷰에 그려 인쇄) | WebKitGTK Print to File | 미지원(오류) | 미지원(오류) |
//! | [`window`] | 창 앞으로, 입력기 조합 표시 | GTK·X11·WebKitGTK | 일반 API | 일반 API |
//! | [`webview_engine`] | 웹뷰 엔진 이름(화면의 엔진 특성 표 ui/webview.js 가 쓴다) | webkitgtk | wkwebview | webview2 |
//!
//! 경로 규칙: **절대 경로는 OS 고유 형식 그대로**(화면에 넘길 때도), **문서 폴더 기준 상대 경로는 항상 `/`**.

pub mod apps;
pub mod clipboard;
pub mod fonts;
pub mod launch;
pub mod memory;
pub mod paths;
pub mod pdf;
pub mod tools;
pub mod window;

use serde::Serialize;

/// 화면(ui/path.js)에 넘기는 플랫폼 정보 — 경로를 나누고 잇고 줄여 보이는 데 쓴다.
#[derive(Serialize, Clone)]
pub struct Info {
    /// "linux" · "macos" · "windows" …
    pub os: &'static str,
    /// 절대 경로 구분자("/" 또는 "\\")
    pub sep: &'static str,
    /// 홈 폴더(끝 구분자 없음)
    pub home: String,
    /// 화면을 그리는 웹뷰 엔진 — Tauri 가 OS 마다 정해 쓴다. 화면(ui/webview.js)은 이 값으로 엔진 특성을 고른다
    pub webview: &'static str,
}

/// Tauri v2 의 OS 별 웹뷰: 리눅스 WebKitGTK · macOS/iOS WKWebView · Windows WebView2(Chromium) · 안드로이드 시스템 WebView
pub fn webview_engine() -> &'static str {
    match std::env::consts::OS {
        "linux" | "freebsd" | "dragonfly" | "netbsd" | "openbsd" => "webkitgtk",
        "macos" | "ios" => "wkwebview",
        "windows" => "webview2",
        "android" => "android-webview",
        _ => "unknown",
    }
}

pub fn info() -> Info {
    Info { os: std::env::consts::OS, sep: std::path::MAIN_SEPARATOR_STR, home: paths::home_dir().to_string_lossy().into_owned(), webview: webview_engine() }
}
