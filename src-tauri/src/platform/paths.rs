//! 경로 — 홈·설정·데이터 폴더, `~` 표기, rdoc:// 주소의 경로 부분 ↔ 파일 경로.

use std::path::{Path, PathBuf};

const APP_DIR: &str = "letsview";

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// 홈 폴더. 리눅스·macOS 는 HOME, Windows 는 USERPROFILE(없으면 HOMEDRIVE+HOMEPATH). 끝내 없으면 루트.
pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(p) = env_path("USERPROFILE") {
            return p;
        }
        if let (Some(d), Some(p)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH")) {
            let mut s = d;
            s.push(p);
            return PathBuf::from(s);
        }
        PathBuf::from("C:\\")
    }
    #[cfg(not(windows))]
    {
        env_path("HOME").unwrap_or_else(|| PathBuf::from("/"))
    }
}

/// 앱 설정 폴더(config.json·window.json).
/// 리눅스 $XDG_CONFIG_HOME/letsview(기본 ~/.config/letsview) · macOS ~/Library/Application Support/letsview · Windows %APPDATA%\letsview
pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    let base = home_dir().join("Library/Application Support");
    #[cfg(windows)]
    let base = env_path("APPDATA").unwrap_or_else(|| home_dir().join("AppData").join("Roaming"));
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home_dir().join(".config"));
    base.join(APP_DIR)
}

/// 앱 데이터 폴더(동기화 상태 등 지워도 다시 만들어지는 것).
/// 리눅스 $XDG_DATA_HOME/letsview(기본 ~/.local/share/letsview) · macOS 설정 폴더와 같음 · Windows %LOCALAPPDATA%\letsview
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    let base = home_dir().join("Library/Application Support");
    #[cfg(windows)]
    let base = env_path("LOCALAPPDATA").unwrap_or_else(|| home_dir().join("AppData").join("Local"));
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = env_path("XDG_DATA_HOME").unwrap_or_else(|| home_dir().join(".local/share"));
    base.join(APP_DIR)
}

/// 사용자 문서 폴더 — 첫 실행 기본 문서 폴더.
/// 리눅스 XDG 사용자 폴더(`$XDG_CONFIG_HOME/user-dirs.dirs` 의 XDG_DOCUMENTS_DIR, 예: ~/문서 · ~/Documents) ·
/// macOS ~/Documents · Windows %USERPROFILE%\Documents. 정해 둔 것이 없거나 홈 자체를 가리키면(꺼 둔 경우) ~/Documents.
pub fn documents_dir() -> PathBuf {
    let home = home_dir();
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let cfg = env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        if let Ok(text) = std::fs::read_to_string(cfg.join("user-dirs.dirs")) {
            if let Some(p) = xdg_documents(&text, &home) {
                return p;
            }
        }
    }
    home.join("Documents")
}

/// user-dirs.dirs 의 `XDG_DOCUMENTS_DIR="$HOME/문서"` → 경로(홈 자체면 None)
fn xdg_documents(text: &str, home: &Path) -> Option<PathBuf> {
    let line = text.lines().map(str::trim).find(|l| l.starts_with("XDG_DOCUMENTS_DIR="))?;
    let raw = line.trim_start_matches("XDG_DOCUMENTS_DIR=").trim().trim_matches('"');
    let p = if let Some(rest) = raw.strip_prefix("$HOME") {
        home.join(rest.trim_start_matches('/'))
    } else if raw.starts_with('/') {
        PathBuf::from(raw)
    } else {
        return None;
    };
    (p != home && p != home.join("")).then_some(p)
}

/// 설정 화면에 적힌 경로의 `~` 를 홈으로 — `~`, `~/…`, (Windows) `~\…`
pub fn expand_home(raw: &str) -> PathBuf {
    let raw = raw.trim();
    if raw == "~" {
        return home_dir();
    }
    let rest = raw.strip_prefix("~/").or_else(|| if cfg!(windows) { raw.strip_prefix("~\\") } else { None });
    match rest {
        Some(r) => home_dir().join(r),
        None => PathBuf::from(raw),
    }
}

/// 보이기용 경로 — 홈 아래면 `~` + 구분자 + 나머지, 아니면 그대로
pub fn display(p: &Path) -> String {
    match p.strip_prefix(home_dir()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.to_string_lossy()),
        Err(_) => p.to_string_lossy().into_owned(),
    }
}

/// 문서 폴더 기준 상대 경로 — 구분자를 항상 `/` 로(화면·패턴·동기화가 같은 표기를 쓴다)
pub fn rel_slash(p: &Path) -> String {
    let s = p.to_string_lossy();
    if std::path::MAIN_SEPARATOR == '/' {
        s.into_owned()
    } else {
        s.replace(std::path::MAIN_SEPARATOR, "/")
    }
}

/// 퍼센트 인코딩 풀기(잘못된 % 는 그대로 둔다)
pub fn pct_decode(s: &str) -> String {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// rdoc:// 주소의 경로 부분(퍼센트 인코딩 전) → 파일 경로.
/// 리눅스·macOS 는 그대로(`/home/a/b.md`). Windows 는 `/C:/a/b.md` → `C:\a\b.md`, `//server/share/…` → `\\server\share\…`.
pub fn from_url_path(url_path: &str) -> PathBuf {
    let s = pct_decode(url_path);
    from_slash_abs(&s, cfg!(windows))
}

fn from_slash_abs(s: &str, windows: bool) -> PathBuf {
    if !windows {
        return PathBuf::from(s);
    }
    let t = if s.starts_with("//") {
        s.to_string() // UNC
    } else {
        let b = s.as_bytes();
        if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
            s[1..].to_string()
        } else {
            s.to_string()
        }
    };
    PathBuf::from(t.replace('/', "\\"))
}

/// 파일 경로 → rdoc:// 주소의 경로 부분(인코딩 전, `/` 로 시작). [`from_url_path`] 의 역. 화면(ui/path.js `toUrlPath`)과 같은 규칙.
#[allow(dead_code)]
pub fn to_url_path(p: &Path) -> String {
    to_slash_abs(&p.to_string_lossy(), cfg!(windows))
}

fn to_slash_abs(s: &str, windows: bool) -> String {
    if !windows {
        return s.to_string();
    }
    let t = s.replace('\\', "/");
    if t.starts_with("//") {
        t
    } else {
        format!("/{t}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_documents_dir_parsing() {
        let h = Path::new("/home/u");
        assert_eq!(xdg_documents("XDG_DESKTOP_DIR=\"$HOME/바탕화면\"\nXDG_DOCUMENTS_DIR=\"$HOME/문서\"\n", h), Some(PathBuf::from("/home/u/문서")));
        assert_eq!(xdg_documents("XDG_DOCUMENTS_DIR=\"/data/docs\"", h), Some(PathBuf::from("/data/docs")));
        assert_eq!(xdg_documents("XDG_DOCUMENTS_DIR=\"$HOME/\"", h), None, "홈 자체 = 꺼 둠");
        assert_eq!(xdg_documents("# 없음", h), None);
    }

    #[test]
    fn url_path_round_trip_per_os() {
        // 리눅스·macOS: 그대로
        assert_eq!(from_slash_abs("/home/a/보고서.md", false), PathBuf::from("/home/a/보고서.md"));
        assert_eq!(to_slash_abs("/home/a/b.md", false), "/home/a/b.md");
        // Windows: 드라이브·UNC
        assert_eq!(to_slash_abs("C:\\Users\\a\\b.md", true), "/C:/Users/a/b.md");
        assert_eq!(from_slash_abs("/C:/Users/a/b.md", true), PathBuf::from("C:\\Users\\a\\b.md"));
        assert_eq!(to_slash_abs("\\\\srv\\share\\x.md", true), "//srv/share/x.md");
        assert_eq!(from_slash_abs("//srv/share/x.md", true), PathBuf::from("\\\\srv\\share\\x.md"));
    }

    #[test]
    fn decode_and_home() {
        assert_eq!(pct_decode("/a%20b/%ED%95%9C.md"), "/a b/한.md");
        assert_eq!(pct_decode("100%"), "100%");
        assert_eq!(pct_decode("%zz"), "%zz");
        assert_eq!(expand_home("~"), home_dir());
        assert_eq!(expand_home("~/x"), home_dir().join("x"));
        assert_eq!(expand_home("/abs"), PathBuf::from("/abs"));
        assert_eq!(display(&home_dir().join("r").join("a.md")), format!("~{0}r{0}a.md", std::path::MAIN_SEPARATOR));
        assert_eq!(display(&home_dir()), "~");
    }
}
