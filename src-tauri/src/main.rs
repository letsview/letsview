// Reports — ~/reports 의 HTML·Markdown 문서를 찾아 바로 보는 데스크탑 앱(최소 기능판).
// 목록(제목·종류·수정일)과 미리보기만. HTML 은 asset 프로토콜로 그대로, Markdown 은 여기서 HTML 로 변환한다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

#[derive(Serialize)]
struct Doc {
    path: String,
    rel: String,
    kind: String,
    title: String,
    mtime: u64,
    size: u64,
}

const MAX_SIZE: u64 = 20 * 1024 * 1024; // 이보다 큰 파일은 문서가 아니라 데이터로 본다

fn reports_root() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    PathBuf::from(home).join("reports")
}

fn skip_dir(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules" || name == "__pycache__"
}

fn head(path: &Path, n: usize) -> String {
    let mut buf = vec![0u8; n];
    let len = fs::File::open(path).and_then(|mut f| f.read(&mut buf)).unwrap_or(0);
    String::from_utf8_lossy(&buf[..len]).into_owned()
}

fn html_title(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let a = lower.find("<title>")? + 7;
    let b = lower[a..].find("</title>")? + a;
    let t = text[a..b].trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn md_title(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| l.starts_with("# "))
        .map(|l| l[2..].trim().to_string())
}

#[tauri::command]
fn list_docs() -> Vec<Doc> {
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
        let lname = name.to_lowercase();
        let kind = if lname.ends_with(".html") || lname.ends_with(".htm") {
            "html"
        } else if lname.ends_with(".md") {
            "md"
        } else {
            continue;
        };
        if lname.contains(".bak") {
            continue;
        }
        let meta = match e.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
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

#[tauri::command]
fn render_md(path: String) -> Result<String, String> {
    let p = PathBuf::from(&path);
    if !p.starts_with(reports_root()) {
        return Err("reports 밖 파일".into());
    }
    let text = fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let mut opts = pulldown_cmark::Options::empty();
    opts.insert(pulldown_cmark::Options::ENABLE_TABLES);
    opts.insert(pulldown_cmark::Options::ENABLE_STRIKETHROUGH);
    opts.insert(pulldown_cmark::Options::ENABLE_TASKLISTS);
    let parser = pulldown_cmark::Parser::new_ext(&text, opts);
    let mut body = String::new();
    pulldown_cmark::html::push_html(&mut body, parser);
    Ok(body)
}

#[tauri::command]
fn open_external(path: String) -> Result<(), String> {
    // 기본 앱(브라우저 등)으로 연다 — WebKitGTK 렌더링과 비교용
    std::process::Command::new("xdg-open")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn initial_path() -> Option<String> {
    // 실행 인자로 받은 파일(예: `reports-browser ~/reports/x.html`)을 처음에 연다
    std::env::args().nth(1).map(|a| {
        std::fs::canonicalize(&a).map(|p| p.to_string_lossy().into_owned()).unwrap_or(a)
    })
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_docs, render_md, open_external, initial_path])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
