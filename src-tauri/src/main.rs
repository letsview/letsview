// LetsView — 지정한 문서 폴더(기본 ~/reports)의 HTML·Markdown 문서를 찾고 보고 고치는 데스크탑 앱.
// 목록(제목·종류·수정일)·본문 전체 검색·미리보기·폴더/VS Code/브라우저로 열기·폴더 변화 실시간 반영.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use notify::{RecursiveMode, Watcher};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tauri::{Emitter, Manager, State};
use walkdir::WalkDir;

#[derive(Serialize, Clone)]
struct Doc {
    path: String,
    rel: String,
    kind: String,
    title: String,
    mtime: u64,
    size: u64,
}

#[derive(Serialize)]
struct Hit {
    path: String,
    count: usize,
    snippet: String,
}

/// 본문 검색 색인: 경로 → (수정시각, 소문자 평문). 수정시각이 같으면 다시 읽지 않는다.
#[derive(Default)]
struct Index(Mutex<HashMap<String, (u64, String)>>);

const MAX_SIZE: u64 = 20 * 1024 * 1024; // 이보다 큰 파일은 문서가 아니라 데이터로 본다

// ── 문서 폴더(설정) ─────────────────────────────────────────────────────────
// 설정 파일: $XDG_CONFIG_HOME/letsview/config.json (없으면 ~/.config/…) — {"root": "/home/…/reports"}
static ROOT: OnceLock<RwLock<PathBuf>> = OnceLock::new();

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

fn default_root() -> PathBuf {
    home().join("reports")
}

fn config_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".config"));
    base.join("letsview").join("config.json")
}

fn load_root() -> PathBuf {
    fs::read_to_string(config_path())
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("root").and_then(|r| r.as_str()).map(PathBuf::from))
        .filter(|p| p.is_dir())
        .unwrap_or_else(default_root)
}

fn reports_root() -> PathBuf {
    ROOT.get_or_init(|| RwLock::new(load_root())).read().unwrap().clone()
}

/// 경로가 문서 폴더 안인가 — 심볼릭 링크를 풀어 비교한다. 아직 없는 파일은 상위 폴더로 판단.
fn within_root(p: &Path) -> bool {
    let Ok(root) = fs::canonicalize(reports_root()) else { return false };
    let real = fs::canonicalize(p).or_else(|_| p.parent().map(fs::canonicalize).unwrap_or(Err(std::io::ErrorKind::NotFound.into())));
    real.map(|r| r.starts_with(&root)).unwrap_or(false)
}

fn skip_dir(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules" || name == "__pycache__"
}

fn doc_kind(name: &str) -> Option<&'static str> {
    let l = name.to_lowercase();
    if l.contains(".bak") {
        return None;
    }
    if l.ends_with(".html") || l.ends_with(".htm") {
        Some("html")
    } else if l.ends_with(".md") {
        Some("md")
    } else {
        None
    }
}

fn head(path: &Path, n: usize) -> String {
    let mut buf = vec![0u8; n];
    let len = fs::File::open(path).and_then(|mut f| f.read(&mut buf)).unwrap_or(0);
    String::from_utf8_lossy(&buf[..len]).into_owned()
}

fn html_title(text: &str) -> Option<String> {
    // <title> 이 없으면 첫 <h1> 의 글자(태그 제거)로 대신한다
    let lower = text.to_ascii_lowercase();
    let pick = |open: &str, close: &str| -> Option<String> {
        let a = lower.find(open)?;
        let a = lower[a..].find('>')? + a + 1;
        let b = lower[a..].find(close)? + a;
        let t = html_to_text(&text[a..b]);
        (!t.is_empty()).then_some(t)
    };
    pick("<title", "</title>").or_else(|| pick("<h1", "</h1>"))
}

fn md_title(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| l.starts_with("# "))
        .map(|l| l[2..].trim().to_string())
}

/// HTML → 평문: script·style·svg 안은 버리고 태그를 지운 뒤 공백을 접는다(검색용, 정확한 파서 아님).
fn html_to_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase(); // 바이트 위치가 원문과 같아야 한다
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut skipped = false;
            for tag in ["script", "style", "svg"] {
                if lower[i + 1..].starts_with(tag) {
                    let close = format!("</{tag}");
                    i = lower[i..].find(&close).map(|k| i + k).unwrap_or(bytes.len());
                    skipped = true;
                    break;
                }
            }
            if !skipped {
                i = lower[i..].find('>').map(|k| i + k + 1).unwrap_or(bytes.len());
            } else if i < bytes.len() {
                i = lower[i..].find('>').map(|k| i + k + 1).unwrap_or(bytes.len());
            }
            out.push(' ');
        } else {
            let ch_end = (i + 1..=bytes.len()).find(|&k| html.is_char_boundary(k)).unwrap_or(bytes.len());
            out.push_str(&html[i..ch_end]);
            i = ch_end;
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn scan() -> Vec<Doc> {
    let root = reports_root();
    let mut out = Vec::new();
    let walker = WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !(e.file_type().is_dir() && e.depth() > 0 && skip_dir(&e.file_name().to_string_lossy())));
    for e in walker.flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let Some(kind) = doc_kind(&name) else { continue };
        let Ok(meta) = e.metadata() else { continue };
        if meta.len() > MAX_SIZE {
            continue;
        }
        let text = head(e.path(), 64 * 1024);
        let title = if kind == "html" { html_title(&text) } else { md_title(&text) }.unwrap_or_else(|| name.clone());
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(Doc {
            path: e.path().to_string_lossy().into_owned(),
            rel: e.path().strip_prefix(&root).unwrap_or(e.path()).to_string_lossy().into_owned(),
            kind: kind.into(),
            title,
            mtime,
            size: meta.len(),
        });
    }
    out.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    out
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("md") | Some("txt") | Some("log") => "text/plain; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// rdoc://localhost/<절대경로> — ~/reports 아래 파일을 **문자셋을 붙여** 내준다.
/// Tauri asset 프로토콜은 text/html 에 charset 을 안 붙여, <meta charset> 이 없는 보고서(5건)를 WebKitGTK 가
/// Latin-1 로 읽어 한글이 깨졌다(11-08). 경로를 그대로 URL 경로로 쓰므로 문서 안 상대 링크·이미지도 풀린다.
fn serve_rdoc(request: &tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let path = PathBuf::from(pct_decode(request.uri().path()));
    let resp = |code: u16, mime: &str, body: Vec<u8>| {
        tauri::http::Response::builder()
            .status(code)
            .header("Content-Type", mime)
            .header("Cache-Control", "no-cache")
            .body(body)
            .unwrap()
    };
    if !within_root(&path) {
        return resp(403, "text/plain; charset=utf-8", "문서 폴더 밖 파일".as_bytes().to_vec());
    }
    match fs::read(&path) {
        Ok(body) => resp(200, mime_of(&path), body),
        Err(e) => resp(404, "text/plain; charset=utf-8", e.to_string().into_bytes()),
    }
}

fn in_reports(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    if within_root(&p) {
        Ok(p)
    } else {
        Err("문서 폴더 밖 파일".into())
    }
}

#[tauri::command]
fn list_docs() -> Vec<Doc> {
    scan()
}

/// 본문 전체 검색 — 공백으로 나눈 낱말이 모두 들어 있는 문서. 색인은 수정된 문서만 다시 읽는다.
#[tauri::command]
fn search(query: String, index: State<Index>) -> Vec<Hit> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return vec![];
    }
    let docs = scan();
    let mut idx = index.0.lock().unwrap();
    idx.retain(|k, _| docs.iter().any(|d| &d.path == k));
    let mut hits = Vec::new();
    for d in &docs {
        let fresh = idx.get(&d.path).map(|(m, _)| *m == d.mtime).unwrap_or(false);
        if !fresh {
            let raw = fs::read_to_string(&d.path).unwrap_or_default();
            let text = if d.kind == "html" { html_to_text(&raw) } else { raw };
            idx.insert(d.path.clone(), (d.mtime, text.to_lowercase()));
        }
        let text = &idx[&d.path].1;
        if !words.iter().all(|w| text.contains(w.as_str())) {
            continue;
        }
        let count = text.matches(words[0].as_str()).count();
        let pos = text.find(words[0].as_str()).unwrap_or(0);
        let mut a = pos.saturating_sub(60);
        while !text.is_char_boundary(a) {
            a -= 1;
        }
        let mut b = (pos + words[0].len() + 100).min(text.len());
        while !text.is_char_boundary(b) {
            b += 1;
        }
        hits.push(Hit { path: d.path.clone(), count, snippet: text[a..b].to_string() });
    }
    hits
}

fn md_to_html(text: &str) -> String {
    let mut opts = pulldown_cmark::Options::empty();
    opts.insert(pulldown_cmark::Options::ENABLE_TABLES);
    opts.insert(pulldown_cmark::Options::ENABLE_STRIKETHROUGH);
    opts.insert(pulldown_cmark::Options::ENABLE_TASKLISTS);
    let parser = pulldown_cmark::Parser::new_ext(text, opts);
    let mut body = String::new();
    pulldown_cmark::html::push_html(&mut body, parser);
    body
}

#[tauri::command]
fn render_md(path: String) -> Result<String, String> {
    let p = in_reports(&path)?;
    let text = fs::read_to_string(&p).map_err(|e| e.to_string())?;
    Ok(md_to_html(&text))
}

fn mtime_of(p: &Path) -> u64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn editable(p: &Path) -> Result<(), String> {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if doc_kind(&name).is_some() || name.to_lowercase().ends_with(".txt") {
        Ok(())
    } else {
        Err("편집할 수 있는 형식이 아님(.md·.html·.txt)".into())
    }
}

/// 편집기용 원문
#[tauri::command]
fn read_text(path: String) -> Result<String, String> {
    let p = in_reports(&path)?;
    editable(&p)?;
    fs::read_to_string(&p).map_err(|e| e.to_string())
}

/// 저장. base_mtime 은 편집을 시작할 때의 수정시각 — 그 사이 디스크에서 바뀌었으면 force 없이 거부("CONFLICT").
/// 반환: 저장 뒤 수정시각.
#[tauri::command]
fn write_text(path: String, text: String, base_mtime: u64, force: bool) -> Result<u64, String> {
    let p = in_reports(&path)?;
    editable(&p)?;
    if !force && p.exists() && mtime_of(&p) != base_mtime {
        return Err("CONFLICT".into());
    }
    // 같은 폴더의 임시 파일에 쓰고 이름을 바꿔, 쓰다 끊겨도 원본이 반쯤 깨지지 않게 한다
    let tmp = p.with_file_name(format!(".{}.letsview-tmp", p.file_name().unwrap().to_string_lossy()));
    fs::write(&tmp, text.as_bytes()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &p).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })?;
    Ok(mtime_of(&p))
}

/// 새 문서 만들기 — dir 은 문서 폴더 기준 상대 경로(비우면 맨 위), name 에 확장자가 없으면 kind 로 붙인다.
#[tauri::command]
fn create_doc(dir: String, name: String, kind: String, title: String) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return Err("파일 이름이 올바르지 않음".into());
    }
    let rel = Path::new(dir.trim().trim_matches('/'));
    if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err("폴더 경로에 .. 나 절대 경로는 쓸 수 없음".into());
    }
    let ext = if kind == "html" { "html" } else { "md" };
    let fname = if doc_kind(name).is_some() { name.to_string() } else { format!("{name}.{ext}") };
    let folder = reports_root().join(rel);
    let path = folder.join(&fname);
    if path.exists() {
        return Err(format!("이미 있음: {}", path.display()));
    }
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    if !within_root(&path) {
        return Err("문서 폴더 밖".into());
    }
    let title = if title.trim().is_empty() { fname.rsplit_once('.').map(|x| x.0).unwrap_or(&fname).to_string() } else { title.trim().to_string() };
    let body = if fname.to_lowercase().ends_with(".md") {
        format!("# {title}\n\n")
    } else {
        format!(
            "<!doctype html>\n<html lang=\"ko\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{title}</title>\n<style>\nbody{{max-width:900px;margin:0 auto;padding:28px 16px;font:15px/1.65 'Noto Sans CJK KR',system-ui,sans-serif}}\n</style></head><body>\n<h1>{title}</h1>\n\n</body></html>\n"
        )
    };
    fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// 새 문서 대화상자의 폴더 후보(문서 폴더 기준, 깊이 3까지)
#[tauri::command]
fn list_dirs() -> Vec<String> {
    let root = reports_root();
    let mut out: Vec<String> = WalkDir::new(&root)
        .max_depth(3)
        .into_iter()
        .filter_entry(|e| !(e.depth() > 0 && skip_dir(&e.file_name().to_string_lossy())))
        .flatten()
        .filter(|e| e.file_type().is_dir() && e.depth() > 0)
        .map(|e| e.path().strip_prefix(&root).unwrap_or(e.path()).to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// 편집 중 미리보기 — 저장 전 원문을 그대로 변환
#[tauri::command]
fn render_md_text(text: String) -> String {
    md_to_html(&text)
}

#[derive(Serialize)]
struct Settings {
    root: String,
    default_root: String,
    config_path: String,
}

#[tauri::command]
fn get_settings() -> Settings {
    Settings {
        root: reports_root().to_string_lossy().into_owned(),
        default_root: default_root().to_string_lossy().into_owned(),
        config_path: config_path().to_string_lossy().into_owned(),
    }
}

/// 문서 폴더 바꾸기 — 설정 파일에 저장하고, 색인을 비우고, 감시를 새 폴더로 옮긴다.
#[tauri::command]
fn set_root(root: String, app: tauri::AppHandle, index: State<Index>) -> Result<String, String> {
    let raw = root.trim();
    let expanded = if let Some(rest) = raw.strip_prefix("~/") { home().join(rest) } else { PathBuf::from(raw) };
    let p = fs::canonicalize(&expanded).map_err(|e| format!("{}: {e}", expanded.display()))?;
    if !p.is_dir() {
        return Err(format!("폴더가 아님: {}", p.display()));
    }
    let cfg = config_path();
    fs::create_dir_all(cfg.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&cfg, serde_json::json!({ "root": p }).to_string()).map_err(|e| e.to_string())?;
    *ROOT.get_or_init(|| RwLock::new(load_root())).write().unwrap() = p.clone();
    index.0.lock().unwrap().clear();
    arm_watcher(&app);
    let _ = app.emit("docs-changed", ());
    Ok(p.to_string_lossy().into_owned())
}

fn spawn(cmd: &str, arg: &Path) -> Result<(), String> {
    std::process::Command::new(cmd).arg(arg).spawn().map(|_| ()).map_err(|e| format!("{cmd}: {e}"))
}

/// how: "browser"(기본 앱) · "folder"(파일 관리자로 담긴 폴더) · "code"(VS Code)
#[tauri::command]
fn open_with(path: String, how: String) -> Result<(), String> {
    let p = in_reports(&path)?;
    match how.as_str() {
        "browser" => spawn("xdg-open", &p),
        "folder" => spawn("xdg-open", p.parent().unwrap_or(&p)),
        "code" => spawn("code", &p),
        _ => Err(format!("모르는 열기 방식: {how}")),
    }
}

#[tauri::command]
fn initial_path() -> Option<String> {
    // 실행 인자로 받은 파일(예: `letsview ~/reports/x.html`)을 처음에 연다
    std::env::args().nth(1).map(|a| fs::canonicalize(&a).map(|p| p.to_string_lossy().into_owned()).unwrap_or(a))
}

/// 폴더 감시 상태(상태바 표시용): None = 시작 전, Some(Ok) = 감시 중, Some(Err(사유)) = 실패
#[derive(Default)]
struct WatchState(Mutex<Option<Result<(), String>>>);

#[tauri::command]
fn watch_status(state: State<WatchState>) -> String {
    match &*state.0.lock().unwrap() {
        None => "starting".into(),
        Some(Ok(())) => "ok".into(),
        Some(Err(e)) => format!("error: {e}"),
    }
}

/// 화면 배율 — 메뉴 보기 › 확대·축소·원래 크기
struct Zoom(Mutex<f64>);

/// 감시기: 문서 폴더가 바뀌면 새로 건다(arm_watcher). 이벤트는 한 채널로 모아 처리 스레드가 1 s 로 묶는다.
struct Watch {
    tx: Mutex<mpsc::Sender<notify::Result<notify::Event>>>,
    current: Mutex<Option<notify::RecommendedWatcher>>,
}

fn arm_watcher(app: &tauri::AppHandle) {
    let set = |r: Result<(), String>| {
        *app.state::<WatchState>().0.lock().unwrap() = Some(r.clone());
        let _ = app.emit("watch-status", r.is_ok());
    };
    let w = app.state::<Watch>();
    let tx = w.tx.lock().unwrap().clone();
    *w.current.lock().unwrap() = None; // 옛 감시 해제
    let mut watcher = match notify::recommended_watcher(tx) {
        Ok(x) => x,
        Err(e) => return set(Err(e.to_string())),
    };
    if let Err(e) = watcher.watch(&reports_root(), RecursiveMode::Recursive) {
        return set(Err(e.to_string()));
    }
    *w.current.lock().unwrap() = Some(watcher);
    set(Ok(()));
}

/// 문서 폴더 아래 HTML·MD 가 생기거나 바뀌거나 지워지면 화면에 "docs-changed" 를 알린다(1 s 로 묶음).
fn start_watch_loop(app: tauri::AppHandle, rx: mpsc::Receiver<notify::Result<notify::Event>>) {
    std::thread::spawn(move || {
        let mut pending: Option<Instant> = None;
        loop {
            match rx.recv_timeout(Duration::from_millis(300)) {
                Ok(Ok(ev)) => {
                    let relevant = ev.paths.iter().any(|p| {
                        p.file_name()
                            .map(|n| {
                                let n = n.to_string_lossy();
                                !n.ends_with(".letsview-tmp") && doc_kind(&n).is_some()
                            })
                            .unwrap_or(false)
                    });
                    if relevant && pending.is_none() {
                        pending = Some(Instant::now());
                    }
                }
                Ok(Err(_)) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if let Some(t) = pending {
                if t.elapsed() >= Duration::from_secs(1) {
                    pending = None;
                    let _ = app.emit("docs-changed", ());
                }
            }
        }
    });
}

/// 메뉴바. 항목 id 는 화면(app.js)의 "menu" 이벤트 처리와 짝이다. 끝내기·배율은 여기서 처리한다.
fn build_menu(app: &tauri::App) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
    let it = |id: &str, label: &str, accel: Option<&str>| {
        let b = MenuItemBuilder::with_id(id, label);
        match accel {
            Some(a) => b.accelerator(a).build(app),
            None => b.build(app),
        }
    };
    let sep = || PredefinedMenuItem::separator(app);
    let file = SubmenuBuilder::new(app, "파일")
        .item(&it("new_doc", "새 문서…", Some("CmdOrCtrl+N"))?)
        .item(&it("save", "저장", Some("CmdOrCtrl+S"))?)
        .item(&sep()?)
        .item(&it("settings", "설정…", Some("CmdOrCtrl+,"))?)
        .item(&it("reload", "목록 다시 읽기", Some("F5"))?)
        .item(&sep()?)
        .item(&it("close_tab", "탭 닫기", Some("CmdOrCtrl+W"))?)
        .item(&it("close_others", "다른 탭 모두 닫기", None)?)
        .item(&it("close_all", "모든 탭 닫기", Some("CmdOrCtrl+Shift+W"))?)
        .item(&sep()?)
        .item(&it("quit", "끝내기", Some("CmdOrCtrl+Q"))?)
        .build()?;
    let edit = SubmenuBuilder::new(app, "편집")
        .item(&it("find", "검색", Some("CmdOrCtrl+K"))?)
        .item(&it("copy_path", "문서 경로 복사", Some("CmdOrCtrl+Shift+C"))?)
        .build()?;
    let view = SubmenuBuilder::new(app, "보기")
        .item(&it("toggle_side", "목록 보이기/숨기기", Some("CmdOrCtrl+B"))?)
        .item(&sep()?)
        .item(&it("next_tab", "다음 탭", Some("CmdOrCtrl+PageDown"))?)
        .item(&it("prev_tab", "이전 탭", Some("CmdOrCtrl+PageUp"))?)
        .item(&sep()?)
        .item(&it("zoom_in", "확대", Some("CmdOrCtrl+="))?)
        .item(&it("zoom_out", "축소", Some("CmdOrCtrl+-"))?)
        .item(&it("zoom_reset", "원래 크기", Some("CmdOrCtrl+0"))?)
        .build()?;
    let doc = SubmenuBuilder::new(app, "문서")
        .item(&it("toggle_edit", "편집 / 보기 전환", Some("CmdOrCtrl+E"))?)
        .item(&sep()?)
        .item(&it("open_folder", "담긴 폴더 열기", Some("CmdOrCtrl+Shift+O"))?)
        .item(&it("open_code", "VS Code 로 열기", Some("CmdOrCtrl+Shift+E"))?)
        .item(&it("open_browser", "기본 브라우저로 열기", Some("CmdOrCtrl+Shift+B"))?)
        .item(&sep()?)
        .item(&it("reload_tab", "문서 다시 불러오기", Some("CmdOrCtrl+R"))?)
        .build()?;
    let help = SubmenuBuilder::new(app, "도움말")
        .item(&it("shortcuts", "단축키", Some("F1"))?)
        .item(&it("about", "LetsView 정보", None)?)
        .build()?;
    MenuBuilder::new(app).items(&[&file, &edit, &view, &doc, &help]).build()
}

fn main() {
    let (tx, rx) = mpsc::channel();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Index::default())
        .manage(Watch { tx: Mutex::new(tx), current: Mutex::new(None) })
        .manage(WatchState::default())
        .manage(Zoom(Mutex::new(1.0)))
        .register_uri_scheme_protocol("rdoc", |_ctx, request| serve_rdoc(&request))
        .setup(|app| {
            let menu = build_menu(app)?;
            app.set_menu(menu)?;
            app.on_menu_event(|app, event| {
                let id = event.id().as_ref().to_string();
                let zoom = |f: &dyn Fn(f64) -> f64| {
                    let z = {
                        let st = app.state::<Zoom>();
                        let mut z = st.0.lock().unwrap();
                        *z = f(*z).clamp(0.5, 2.5);
                        *z
                    };
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.set_zoom(z);
                    }
                    let _ = app.emit("zoom", z);
                };
                match id.as_str() {
                    "quit" => app.exit(0),
                    "zoom_in" => zoom(&|z| (z * 1.1 * 100.0).round() / 100.0),
                    "zoom_out" => zoom(&|z| (z / 1.1 * 100.0).round() / 100.0),
                    "zoom_reset" => zoom(&|_| 1.0),
                    _ => {
                        let _ = app.emit("menu", id);
                    }
                }
            });
            start_watch_loop(app.handle().clone(), rx);
            arm_watcher(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_docs, search, render_md, render_md_text, open_with, initial_path, watch_status,
            read_text, write_text, create_doc, list_dirs, get_settings, set_root
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_to_text_drops_script_style_svg_and_tags() {
        let t = html_to_text("<html><style>.a{}</style><h1>제목 A</h1><svg><text>그림글자</text></svg><p>본문&amp;끝</p><script>var x</script></html>");
        assert_eq!(t, "제목 A 본문&끝");
    }

    #[test]
    fn titles() {
        assert_eq!(html_title("<head><TITLE> 보고서 </TITLE>").as_deref(), Some("보고서"));
        assert_eq!(html_title("<body><h1 class=\"x\">제목 <b>굵게</b></h1>").as_deref(), Some("제목 굵게"));
        assert_eq!(md_title("앞\n# 제목 하나\n## 둘").as_deref(), Some("제목 하나"));
        assert_eq!(doc_kind("a.html.bak-1"), None);
        assert_eq!(doc_kind("README.md"), Some("md"));
    }

    /// 시험 동안 문서 폴더를 바꾼다(전역) — 시험은 --test-threads=1 로 돈다
    fn use_root(p: &Path) {
        *ROOT.get_or_init(|| RwLock::new(load_root())).write().unwrap() = fs::canonicalize(p).unwrap();
    }

    #[test]
    fn create_edit_and_guard() {
        let tmp = std::env::temp_dir().join(format!("letsview-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        use_root(&tmp);
        // 새 문서: 폴더가 없으면 만들고, 확장자를 붙이고, 제목을 넣는다
        let p = create_doc("a/b".into(), "note".into(), "md".into(), "메모".into()).unwrap();
        assert!(p.ends_with("/a/b/note.md"));
        assert_eq!(fs::read_to_string(&p).unwrap(), "# 메모\n\n");
        assert!(create_doc("a/b".into(), "note".into(), "md".into(), "".into()).is_err(), "이미 있음");
        assert!(create_doc("../x".into(), "n".into(), "md".into(), "".into()).is_err(), "폴더 밖");
        assert!(create_doc("".into(), "a/b".into(), "md".into(), "".into()).is_err(), "이름에 /");
        let h = create_doc("".into(), "page".into(), "html".into(), "".into()).unwrap();
        assert!(fs::read_to_string(&h).unwrap().contains("<meta charset=\"utf-8\">"));
        // 저장: 기준 시각이 맞으면 쓰고, 다르면 CONFLICT, force 면 덮어쓴다
        let m0 = mtime_of(Path::new(&p));
        let m1 = write_text(p.clone(), "# 고침".into(), m0, false).unwrap();
        assert_eq!(read_text(p.clone()).unwrap(), "# 고침");
        assert_eq!(write_text(p.clone(), "x".into(), m1 + 999, false).unwrap_err(), "CONFLICT");
        write_text(p.clone(), "y".into(), 0, true).unwrap();
        assert_eq!(read_text(p.clone()).unwrap(), "y");
        // 폴더 밖·편집 불가 형식 거부
        assert!(read_text("/etc/hostname".into()).is_err());
        fs::write(tmp.join("data.bin"), b"x").unwrap();
        assert!(read_text(tmp.join("data.bin").to_string_lossy().into()).is_err());
        assert!(!fs::read_dir(tmp.join("a/b")).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("letsview-tmp")));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn real_reports_scan_and_search() {
        use_root(&default_root());
        let docs = scan();
        assert!(docs.len() > 100, "문서 {}", docs.len());
        let idx = Index::default();
        let t0 = std::time::Instant::now();
        let words = ["문서 검색", "letsview", "markdown"];
        for q in words {
            let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
            let mut map = idx.0.lock().unwrap();
            let mut n = 0;
            for d in &docs {
                if !map.contains_key(&d.path) {
                    let raw = fs::read_to_string(&d.path).unwrap_or_default();
                    let text = if d.kind == "html" { html_to_text(&raw) } else { raw };
                    map.insert(d.path.clone(), (d.mtime, text.to_lowercase()));
                }
                if words.iter().all(|w| map[&d.path].1.contains(w.as_str())) {
                    n += 1;
                }
            }
            println!("'{q}' → {n}개 문서");
        }
        println!("색인+검색 {:?}", t0.elapsed());
    }
}
