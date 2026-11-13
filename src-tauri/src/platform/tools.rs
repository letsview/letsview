//! 보조 프로그램 — PATH 에서 찾아 실행한다(지금은 pdftotext 하나). 없으면 None(부르는 쪽이 기능을 조용히 줄인다).
//!
//! Windows 는 PATHEXT(.COM;.EXE;.BAT;.CMD…)로 확장자를 붙여 찾는다 — `code` 처럼 .cmd 로 깔린 명령도 실행된다
//! (.bat/.cmd 의 인자 이스케이프는 Rust 표준 라이브러리가 맡는다).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 앱이 쓰는 보조 프로그램
#[derive(Clone, Copy, Debug)]
pub enum Tool {
    /// poppler — PDF 본문(검색 색인). 제목·쪽수는 lopdf, 글꼴 목록은 fontdb 가 맡는다(외부 프로그램 없음)
    PdfToText,
}

impl Tool {
    pub fn program(self) -> &'static str {
        match self {
            Tool::PdfToText => "pdftotext",
        }
    }
}

/// 프로그램 이름 → 실행 파일 경로. 경로가 들어 있으면(구분자 포함) 그 파일이 있는지만 본다.
pub fn resolve(program: &str) -> Option<PathBuf> {
    let p = Path::new(program);
    if p.components().count() > 1 || p.is_absolute() {
        return candidates(p).into_iter().find(|c| c.is_file());
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).flat_map(|dir| candidates(&dir.join(program))).find(|c| c.is_file())
}

/// 한 경로의 실행 파일 후보 — Windows 는 확장자가 없으면 PATHEXT 를 차례로 붙인다
fn candidates(p: &Path) -> Vec<PathBuf> {
    if cfg!(windows) && p.extension().is_none() {
        let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let mut v: Vec<PathBuf> = exts.split(';').filter(|e| !e.is_empty()).map(|e| p.with_extension(e.trim_start_matches('.'))).collect();
        v.push(p.to_path_buf());
        v
    } else {
        vec![p.to_path_buf()]
    }
}

/// 찾은 실행 파일로 명령 만들기(못 찾으면 이름 그대로 — 실행 오류가 '찾을 수 없음'을 알린다)
pub fn command(program: &str) -> Command {
    let mut c = Command::new(resolve(program).unwrap_or_else(|| PathBuf::from(program)));
    no_console_window(&mut c);
    c
}

/// 경로를 아는 실행 파일(플러그인 등)로 명령 만들기 — PATH 를 찾지 않는다
pub fn command_at(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    no_console_window(&mut c);
    c
}

/// Windows 에서 콘솔 프로그램을 부를 때 검은 창이 번쩍이지 않게
fn no_console_window(_c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        _c.creation_flags(CREATE_NO_WINDOW);
    }
}

/// 보조 프로그램을 실행해 표준 출력을 받는다. 프로그램이 없거나 실행에 실패하면 None.
pub fn capture<I, S>(tool: Tool, args: I) -> Option<Vec<u8>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let exe = resolve(tool.program())?;
    let mut c = Command::new(exe);
    no_console_window(&mut c);
    c.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    c.output().ok().map(|o| o.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_from_path_and_absolute() {
        // 어느 OS 에나 있는 것 — 리눅스·macOS 의 sh, Windows 의 cmd
        let name = if cfg!(windows) { "cmd" } else { "sh" };
        let p = resolve(name).expect("PATH 에서 찾음");
        assert!(p.is_file());
        assert_eq!(resolve(&p.to_string_lossy()), Some(p));
        assert!(resolve("letsview-없는-프로그램").is_none());
    }
}
