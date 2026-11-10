// 빌드 정보: 정보 창에 보일 커밋(짧은 해시, 커밋 안 된 변경이 있으면 -dirty)과 커밋 날짜.
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let hash = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).map_or(false, |s| !s.is_empty());
    let date = git(&["log", "-1", "--format=%cd", "--date=short"]).unwrap_or_default();
    println!("cargo:rustc-env=LV_GIT={}{}", hash, if dirty && !hash.is_empty() { "-dirty" } else { "" });
    println!("cargo:rustc-env=LV_GIT_DATE={date}");
    for p in ["../.git/HEAD", "../.git/index", "../.git/refs"] {
        println!("cargo:rerun-if-changed={p}");
    }
    tauri_build::build()
}
