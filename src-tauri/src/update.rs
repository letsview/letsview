//! 앱 업데이트 — GitHub 릴리스의 latest.json 을 보고, 서명이 맞는 새 판만 받아 설치한다.
//!
//! 확인·내려받기·서명 확인은 tauri-plugin-updater 가 한다(공개 키는 tauri.conf.json, 비밀 키는 배포하는 쪽에만 있다).
//! 설치: Windows 는 설치 파일이 앱을 끄고 새 판으로 다시 켠다. deb 는 apt 로 직접 한다 — 플러그인의 방식(dpkg -i)은
//! 새 의존 패키지를 받지 못하고, 비밀번호 창을 취소해도 다른 비밀번호 창을 또 띄운다.
//! 설치 파일로 깐 것이 아니면(install.sh·개발 빌드) 새 판이 있다는 것만 알린다.

use serde::Serialize;
use std::sync::Mutex;
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// 마지막 확인에서 찾은 새 판
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

#[derive(Serialize)]
pub struct Info {
    version: String,
    notes: String,
    /// 앱 안에서 설치할 수 있는가. 아니면 받는 곳만 알려 준다
    can_install: bool,
    page: String,
}

const RELEASES: &str = "https://github.com/letsview/letsview/releases/latest";

fn can_install() -> bool {
    match tauri::utils::platform::bundle_type() {
        Some(BundleType::Deb) => cfg!(target_os = "linux"),
        Some(BundleType::Nsis) => cfg!(windows),
        _ => false,
    }
}

/// 새 판이 있으면 그 정보, 없으면 null
#[tauri::command]
pub async fn update_check(app: AppHandle, found: State<'_, Found>) -> Result<Option<Info>, String> {
    let updater = app.updater_builder().timeout(std::time::Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
    let new = match updater.check().await {
        Ok(u) => u,
        // 새 판은 있는데 이 OS 의 파일이 (아직) 없다 — 받을 수 있는 것이 없으니 없는 것과 같다
        Err(Error::TargetNotFound(_) | Error::TargetsNotFound(_)) => None,
        Err(Error::ReleaseNotFound) => return Err("업데이트 정보를 찾을 수 없음".into()),
        Err(e) => return Err(format!("업데이트를 확인하지 못함: {e}")),
    };
    let info = new.as_ref().map(|u| Info { version: u.version.clone(), notes: u.body.clone().unwrap_or_default(), can_install: can_install(), page: RELEASES.into() });
    *found.0.lock().unwrap() = new;
    Ok(info)
}

/// 받아서 설치한다. 진행은 "update-progress" [받은 바이트, 전체|null].
/// 리눅스는 설치가 끝나면 돌아온다(다시 켜기는 update_restart). Windows 는 돌아오지 않는다 — 설치 파일이 앱을 다시 켠다
#[tauri::command]
pub async fn update_install(app: AppHandle, found: State<'_, Found>) -> Result<(), String> {
    if !can_install() {
        return Err("이 설치본은 앱 안에서 업데이트할 수 없음".into());
    }
    let update = found.0.lock().unwrap().clone().ok_or("먼저 업데이트를 확인해야 함")?;
    let (mut got, mut told) = (0u64, 0u64);
    let bytes = update
        .download(
            |n, total| {
                got += n as u64;
                if got - told > 200_000 || Some(got) == total {
                    told = got;
                    let _ = app.emit("update-progress", (got, total));
                }
            },
            || {},
        )
        .await
        .map_err(|e| match e {
            Error::Minisign(_) | Error::MissingSignedVersion | Error::SignedVersionMismatch { .. } => format!("서명이 맞지 않아 설치하지 않음: {e}"),
            e => format!("내려받지 못함: {e}"),
        })?;
    let _ = app.emit("update-progress", (got, Some(got)));
    tauri::async_runtime::spawn_blocking(move || install(&app, &update, &bytes)).await.map_err(|e| e.to_string())?
}

#[cfg(target_os = "linux")]
fn install(_app: &AppHandle, _update: &Update, bytes: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    // 서명을 확인한 내용을 이 사용자만 쓸 수 있는 폴더에 둔다 — 관리자 권한으로 설치하는 사이 바뀌지 않게
    let dir = std::env::temp_dir().join(format!("letsview-update-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| e.to_string())?;
    let deb = dir.join("letsview.deb");
    let out = std::fs::write(&deb, bytes).and_then(|_| {
        // 관리자 비밀번호는 시스템 창(polkit)이 묻는다
        std::process::Command::new("pkexec").args(["apt-get", "install", "-y", "--no-install-recommends"]).arg(&deb).output()
    });
    let _ = std::fs::remove_dir_all(&dir);
    let out = out.map_err(|e| format!("설치하지 못함: {e}"))?;
    installed(out.status.code(), &String::from_utf8_lossy(&out.stderr))
}

/// pkexec 의 끝값: 126 = 비밀번호 창을 닫음, 127 = 허락받지 못함·실행 못 함
#[cfg(target_os = "linux")]
fn installed(code: Option<i32>, err: &str) -> Result<(), String> {
    match code {
        Some(0) => Ok(()),
        Some(126) => Err("설치를 취소함".into()),
        Some(127) => Err("관리자 권한을 받지 못해 설치하지 못함".into()),
        _ => Err(format!("설치하지 못함: {}", err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("알 수 없는 오류"))),
    }
}

#[cfg(windows)]
fn install(app: &AppHandle, update: &Update, bytes: &[u8]) -> Result<(), String> {
    // 설치 파일을 띄운 뒤 플러그인이 곧바로 프로세스를 끝낸다 — 평소 끝낼 때 하던 일을 먼저 한다
    crate::before_exit(app);
    update.install(bytes).map_err(|e| format!("설치하지 못함: {e}"))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn install(_: &AppHandle, _: &Update, _: &[u8]) -> Result<(), String> {
    Err("이 설치본은 앱 안에서 업데이트할 수 없음".into())
}

/// 새 판으로 다시 켠다(설치가 끝난 뒤)
#[tauri::command]
pub fn update_restart(app: AppHandle) {
    crate::before_exit(&app);
    app.restart();
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "linux")]
    fn tells_why_install_failed() {
        use super::installed;
        assert!(installed(Some(0), "").is_ok());
        assert!(installed(Some(126), "x").unwrap_err().contains("취소"));
        assert_eq!(installed(Some(100), "Reading…\nE: 의존 문제\n\n").unwrap_err(), "설치하지 못함: E: 의존 문제");
        assert!(installed(None, "").is_err());
    }
}
