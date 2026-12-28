//! 설치된 앱 찾기 — '다른 앱으로 열기' 메뉴.
//!
//! 리눅스는 GIO 로 .desktop 등록 정보를, Windows 는 탐색기의 '연결 프로그램' 목록을 읽는다(win.rs). 그 밖의 OS 는 찾지 않는다(None) — 화면은 '시스템 기본 앱' 하나만 보인다.

use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct App {
    /// 리눅스는 .desktop 이름, Windows 는 실행 파일 경로(스토어 앱은 앱 이름표)
    pub id: String,
    pub name: String,
    /// 그림(data 주소). 못 찾으면 없음
    pub icon: Option<String>,
    /// 이 형식의 시스템 기본 앱
    pub default: bool,
}

/// path 를 열 수 있는 앱 — 기본 앱, extra(이미 고른 적이 있는 앱) 순으로 앞에. all 이면 파일을 받는 앱 전부(이름 순).
/// 이 OS 에서 지원하지 않으면 None
pub fn list(app: &tauri::AppHandle, path: &Path, extra: Vec<String>, all: bool) -> Option<Vec<App>> {
    #[cfg(target_os = "linux")]
    return linux::list(app, path, extra, all);
    #[cfg(windows)]
    {
        let _ = app;
        win::list(path, extra, all)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (app, path, extra, all);
        None
    }
}

/// 고른 앱으로 연다
pub fn launch(app: &tauri::AppHandle, id: &str, path: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return linux::launch(app, id, path);
    #[cfg(windows)]
    {
        let (id, path) = (id.to_string(), path.to_path_buf());
        on_main(app, move || win::launch(&id, &path)).unwrap_or_else(|| Err("앱을 여는 데 너무 오래 걸림".into()))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (app, id, path);
        Err("이 OS 에서는 앱을 골라 열 수 없음".into())
    }
}

#[cfg(windows)]
mod win;

/// 주 스레드에서 돌린다 — GTK·GIO 와 Windows 셸은 창이 있는 주 스레드를 바란다
#[cfg(any(target_os = "linux", windows))]
fn on_main<T: Send + 'static>(app: &tauri::AppHandle, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .ok()?;
    rx.recv_timeout(std::time::Duration::from_secs(if cfg!(windows) { 30 } else { 5 })).ok()
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{on_main, App};
    use base64::Engine;
    use gtk::gio::{self, prelude::*, DesktopAppInfo};
    use gtk::prelude::IconThemeExt;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    pub fn list(app: &tauri::AppHandle, path: &Path, extra: Vec<String>, all: bool) -> Option<Vec<App>> {
        let path = path.to_path_buf();
        let found = on_main(app, move || {
            let theme = gtk::IconTheme::default();
            find(&path, &extra, all)
                .into_iter()
                .map(|(a, default)| {
                    let file = a.icon().zip(theme.as_ref()).and_then(|(i, t)| t.lookup_by_gicon(&i, 32, gtk::IconLookupFlags::empty())).and_then(|i| i.filename());
                    (App { id: id_of(&a), name: a.display_name().to_string(), icon: None, default }, file)
                })
                .collect::<Vec<_>>()
        })?;
        // 그림 읽기는 주 스레드 밖에서
        Some(found.into_iter().map(|(a, file)| App { icon: file.and_then(data_url), ..a }).collect())
    }

    pub fn launch(app: &tauri::AppHandle, id: &str, path: &Path) -> Result<(), String> {
        let (id, path) = (id.to_string(), path.to_path_buf());
        on_main(app, move || {
            let a = DesktopAppInfo::new(&id).filter(takes_files).ok_or_else(|| "앱을 찾을 수 없음 — 지워졌을 수 있다".to_string())?;
            a.launch(&[gio::File::for_path(&path)], None::<&gio::AppLaunchContext>).map_err(|e| format!("{}: {e}", a.display_name()))
        })
        .unwrap_or_else(|| Err("앱을 여는 데 너무 오래 걸림".into()))
    }

    fn id_of(a: &DesktopAppInfo) -> String {
        a.id().map(|s| s.to_string()).unwrap_or_default()
    }

    /// 파일을 받을 수 있고, 터미널이 필요 없고, 이 앱 자신이 아닌 것
    fn takes_files(a: &DesktopAppInfo) -> bool {
        let me = std::env::current_exe().ok().and_then(|p| p.file_name().map(PathBuf::from));
        let itself = id_of(a) == "letsview.desktop" || me.is_some_and(|m| a.executable().file_name().map(PathBuf::from) == Some(m));
        !itself && !a.boolean("Terminal") && (a.supports_files() || a.supports_uris())
    }

    fn is_editor(a: &DesktopAppInfo) -> bool {
        a.categories().is_some_and(|c| c.split(';').any(|x| x == "TextEditor" || x == "IDE"))
    }

    fn desktop(v: Vec<gio::AppInfo>) -> impl Iterator<Item = DesktopAppInfo> {
        v.into_iter().filter_map(|a| a.downcast::<DesktopAppInfo>().ok())
    }

    /// (앱, 기본 앱인가). 숨긴 등록(NoDisplay — 같은 앱을 두 번 등록한 것이 많다)은 기본 앱일 때만 쓴다
    fn find(path: &Path, extra: &[String], all: bool) -> Vec<(DesktopAppInfo, bool)> {
        let (ctype, _) = gio::content_type_guess(Some(path), &[]);
        let default = gio::AppInfo::default_for_type(&ctype, false).and_then(|a| a.downcast::<DesktopAppInfo>().ok());
        let default_id = default.as_ref().map(id_of);
        let mut every: Vec<DesktopAppInfo> = desktop(gio::AppInfo::all()).filter(|a| a.should_show()).collect();
        every.sort_by_key(|a| a.display_name().to_lowercase());
        let mut out: Vec<DesktopAppInfo> = vec![];
        if all {
            out = every;
        } else {
            out.extend(default);
            out.extend(extra.iter().filter_map(|id| DesktopAppInfo::new(id)));
            out.extend(desktop(gio::AppInfo::all_for_type(&ctype)).filter(|a| a.should_show()));
            // 편집기는 Markdown·HTML 을 연다고 등록하지 않은 것이 많다(VS Code 등) — 글이면 분류를 보고 더한다
            if ctype.starts_with("text/") {
                out.extend(every.into_iter().filter(is_editor));
            }
        }
        let (mut ids, mut same) = (HashSet::new(), HashSet::new());
        out.into_iter()
            .filter(takes_files)
            .filter(|a| ids.insert(id_of(a)) && same.insert((a.display_name().to_string(), a.commandline())))
            .map(|a| {
                let d = Some(id_of(&a)) == default_id;
                (a, d)
            })
            .collect()
    }

    fn data_url(file: PathBuf) -> Option<String> {
        let mime = match file.extension()?.to_str()?.to_lowercase().as_str() {
            "png" => "image/png",
            "svg" => "image/svg+xml",
            _ => return None,
        };
        let data = std::fs::read(&file).ok().filter(|d| d.len() < 512 * 1024)?;
        Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(data)))
    }
}
