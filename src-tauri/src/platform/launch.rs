//! 열기·실행 — 기본 앱으로 열기, 파일 관리자에서 보이기, 사용자가 설정한 명령 실행.
//!
//! 설정의 브라우저·폴더 명령이 비어 있으면 OS 기본 동작을 쓴다(리눅스 xdg-open 계열 · macOS open · Windows ShellExecute).

use std::path::Path;

use super::tools;

/// 문서·주소(http·https·mailto)를 OS 기본 앱으로 연다
pub fn open_default(target: &str) -> Result<(), String> {
    open::that_detached(target).map_err(|e| format!("기본 앱으로 열지 못함: {e}"))
}

/// 파일 관리자에서 보이기 — macOS·Windows 는 그 파일을 골라 둔 채, 그 밖(리눅스 등)은 담긴 폴더를 연다
#[cfg(target_os = "macos")]
pub fn reveal(path: &Path) -> Result<(), String> {
    spawn(tools::command("open").arg("-R").arg(path))
}

#[cfg(windows)]
pub fn reveal(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // explorer 는 '/select,"경로"' 를 한 덩어리로 받아야 해 인자를 그대로 넘긴다
    let mut c = tools::command("explorer");
    c.raw_arg(format!("/select,\"{}\"", path.display()));
    spawn(&mut c)
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn reveal(path: &Path) -> Result<(), String> {
    open_default(&path.parent().unwrap_or(path).to_string_lossy())
}

/// 설정의 명령 문자열 — 비면 OS 기본 동작. 옛 설정의 'xdg-open' 은 리눅스가 아니면 기본 동작으로 본다.
pub fn is_default_cmd(cmdline: &str) -> bool {
    let c = cmdline.trim();
    c.is_empty() || (!cfg!(any(target_os = "linux", target_os = "freebsd")) && c == "xdg-open")
}

/// 사용자 명령 실행 — `{path}` 자리에 경로, 없으면 맨 뒤. 따옴표("…", '…')로 공백 든 인자를 묶을 수 있다.
/// 셸을 거치지 않으므로 경로의 특수 글자가 명령으로 해석되지 않는다.
pub fn run_user_command(cmdline: &str, arg: &str) -> Result<(), String> {
    let mut parts = split_command(cmdline);
    if parts.is_empty() {
        return Err("명령이 비어 있음".into());
    }
    if parts.iter().any(|x| x.contains("{path}")) {
        for x in parts.iter_mut() {
            *x = x.replace("{path}", arg);
        }
    } else {
        parts.push(arg.to_string());
    }
    let program = parts.remove(0);
    if tools::resolve(&program).is_none() {
        return Err(format!("{program}: 명령을 찾을 수 없음"));
    }
    spawn(tools::command(&program).args(&parts))
}

/// 띄우고 끝나기를 기다려 거둔다 — 안 거두면 끝난 자식이 앱이 끝날 때까지 좀비로 남는다
fn spawn(c: &mut std::process::Command) -> Result<(), String> {
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// 명령 문자열 나누기 — 공백으로 나누되 따옴표 안의 공백은 유지. 역슬래시는 그대로 둔다(Windows 경로).
pub fn split_command(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for ch in s.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                has = true;
            }
            None if ch.is_whitespace() => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            None => {
                cur.push(ch);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_with_quotes() {
        assert_eq!(split_command("code"), vec!["code"]);
        assert_eq!(split_command("  google-chrome  --new-window "), vec!["google-chrome", "--new-window"]);
        assert_eq!(
            split_command(r#""C:\Program Files\Editor\ed.exe" -n "{path}""#),
            vec![r"C:\Program Files\Editor\ed.exe", "-n", "{path}"]
        );
        assert_eq!(split_command("ed '' x"), vec!["ed", "", "x"]);
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn default_cmd_rule() {
        assert!(is_default_cmd(""));
        assert!(is_default_cmd("  "));
        assert!(!is_default_cmd("nautilus"));
        assert_eq!(is_default_cmd("xdg-open"), !cfg!(any(target_os = "linux", target_os = "freebsd")));
    }

    #[test]
    fn missing_program_is_reported() {
        let e = run_user_command("letsview-없는-명령 --x", "/tmp/a").unwrap_err();
        assert!(e.contains("찾을 수 없음"), "{e}");
    }
}
