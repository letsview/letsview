// LetsView — 지정한 문서 폴더(기본 ~/reports)의 HTML·Markdown 문서를 찾고 보고 고치는 데스크탑 앱.
// 목록(제목·종류·수정일)·본문 전체 검색·미리보기·폴더/다른 앱/브라우저로 열기·폴더 변화 실시간 반영.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod history;
mod index;
mod mdpage;
mod pdfexport;
mod platform;
mod plugin;
mod sync;
mod tags;
mod update;
#[cfg(not(test))]
use index::SqliteStore;
use index::{Entry, Index, Stamp};
use notify::{RecursiveMode, Watcher};
use platform::paths::pct_decode;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager, State};
use walkdir::WalkDir;

#[derive(Serialize, Clone)]
struct Doc {
    path: String,
    /// 문서가 속한 문서 폴더의 이름
    root: String,
    /// 그 폴더 기준 상대 경로
    rel: String,
    kind: String,
    title: String,
    mtime: u64,
    size: u64,
    /// 색인이 '그대로인가' 를 보는 값(화면에는 안 보낸다)
    #[serde(skip)]
    stamp: Stamp,
    /// 형식별 덧붙임 정보(PDF 쪽수 등). 없으면 빈 문자열
    info: String,
    /// 직접 단 태그(태그 DB)
    tags: Vec<String>,
    /// 문서에 적힌 태그(Markdown 앞머리·HTML keywords) — 앱에서 떼지 못한다
    doc_tags: Vec<String>,
    /// 문서 폴더 밖에서 직접 연 파일(목록에는 안 들어간다)
    external: bool,
    /// 바로 시작한 문서(NOTE_날짜_시각 자동 이름) — 이름·위치를 아직 안 정했다
    auto: bool,
}

/// 파일 내용에서 얻는 것
struct Head {
    title: String,
    info: String,
    tags: Vec<String>,
}

#[derive(Serialize)]
struct Hit {
    path: String,
    count: usize,
    snippet: String,
    /// PDF: 첫 일치가 있는 쪽(pdftotext 의 쪽 구분 \f 로 센다)
    page: Option<u32>,
}

/// 앱이 쓰는 태그 DB 하나 — 시험은 메모리에 둔다
fn shared_tags() -> &'static tags::Tags {
    static TAGS: OnceLock<tags::Tags> = OnceLock::new();
    #[cfg(test)]
    return TAGS.get_or_init(tags::Tags::in_memory);
    #[cfg(not(test))]
    TAGS.get_or_init(|| tags::Tags::open(&data_dir()))
}

/// 앱이 쓰는 변경 이력 하나 — 시험은 메모리에 둔다
fn shared_history() -> &'static history::History {
    static HISTORY: OnceLock<history::History> = OnceLock::new();
    #[cfg(test)]
    return HISTORY.get_or_init(history::History::in_memory);
    #[cfg(not(test))]
    HISTORY.get_or_init(|| history::History::open(&data_dir().join("history.sqlite3")))
}

/// 앱이 쓰는 색인 하나 — 데이터 폴더의 index.sqlite3. 시험은 사용자 색인을 건드리지 않게 메모리에 둔다
fn shared_index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    #[cfg(test)]
    return INDEX.get_or_init(Index::in_memory);
    #[cfg(not(test))]
    INDEX.get_or_init(|| Index::new(SqliteStore::open(&data_dir().join("index.sqlite3"))))
}

// ── 설정 ────────────────────────────────────────────────────────────────────
// 설정 파일: platform::paths::config_dir()/config.json (리눅스 ~/.config/letsview). 빠진 키는 기본값으로 채운다.
// 화면의 설정 탭에서 항목을 바꾸는 즉시 set_config 로 저장·적용된다.
#[derive(Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
struct Config {
    /// 문서 폴더 목록(순서대로 훑는다. 같은 파일이 여러 폴더에 걸리면 앞 폴더에 한 번만)
    roots: Vec<RootEntry>,
    /// 목록에서 뺄 파일·폴더 이름 패턴(* ? 와일드카드, 대소문자 무시)
    exclude: Vec<String>,
    /// 이보다 큰 파일은 문서가 아니라 데이터로 본다(MB)
    max_size_mb: u64,
    /// 목록에 넣을 형식(html·md·pdf·image)
    formats: Vec<String>,
    /// PDF 최대 크기(MB) — PDF 는 커서 따로 둔다
    max_pdf_mb: u64,
    /// 목록 기본 정렬: "mtime"(최신순) | "name"(이름순)
    sort: String,
    /// 목록 보기: "flat"(목록) | "tree"(폴더 구조)
    list_view: String,
    editor_font_size: u32,
    tab_size: u32,
    /// 편집 중 입력이 멈추고 1.5 s 뒤 자동 저장
    autosave: bool,
    /// Markdown·HTML 의 변경 이력을 남긴다(history 모듈). 끄면 새로 남기지 않고, 남긴 것은 그대로 둔다
    history: bool,
    /// 켤 때와 하루에 한 번 새 판이 있는지 본다(GitHub 릴리스). 알리기만 하고 설치는 사용자가 누른다
    update_check: bool,
    /// 외부 프로그램 — {path} 가 있으면 그 자리에, 없으면 맨 뒤에 경로를 붙인다
    /// '다른 앱으로 열기' 의 사용자 지정 명령. 비면 메뉴에 없다
    open_cmd: String,
    browser_cmd: String,
    folder_cmd: String,
    /// "system" | "light" | "dark"
    theme: String,
    /// 화면 언어 "system" | "ko" | "en" — 번역은 화면(ui/i18n.js)이 한다. 없으면 한국어(예전 설정 그대로)
    lang: String,
    /// 언어를 적지 않은 Markdown 코드 블록도 내용으로 언어를 짐작해 색칠(기본 끔 — 로그·출력이 엉뚱하게 칠해질 수 있어)
    code_autodetect: bool,
    /// Markdown 코드 블록 긴 줄을 블록 폭에서 접어 보이기(기본 끔 — 끄면 가로 스크롤)
    code_wrap: bool,
    /// 시작할 때 지난번 탭 복원
    restore_tabs: bool,
    /// 열린 탭 수 상한(0 = 끔). 넘으면 가장 오래 안 본 탭부터 닫는다(저장 안 된 탭·설정 탭 제외)
    max_tabs: u32,
    /// 이만큼(분) 안 본 탭은 문서를 내려 메모리를 돌려준다(0 = 끔). 다시 누르면 읽고 스크롤 자리로 간다(편집 중·설정 탭 제외)
    unload_after_min: u32,
    /// 목록 글꼴 이름(빈 값 = 앱 기본)과 크기(px, 제목 줄 기준 — 경로·요약 줄은 비율대로)
    list_font: String,
    list_font_size: u32,
    /// Markdown 본문 글꼴 이름(빈 값 = 기본)과 크기(px, 본문 기준 — 제목·표는 비율대로). HTML 문서는 제 스타일을 쓴다
    body_font: String,
    body_font_size: u32,
    /// 실험실: 문서 책갈피(문서 단위 — 위치는 기억하지 않는다). 목록은 화면이 저장(PC 별)
    labs_bookmarks: bool,
    /// 플러그인 켜고 끔(id → 켬). 없는 id 는 출처 기본값(함께 배포·개발용 켬, 사용자 설치 끔) — docs/plugins.md
    plugins: std::collections::BTreeMap<String, bool>,
    /// 플러그인 설정(id → 기본값과 다른 값만). 형식은 각 플러그인 매니페스트의 settings 선언 — docs/plugins.md
    plugin_settings: std::collections::BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
    /// 받을 폴더 — 공유 창 받기 모드에서 마지막에 고른 곳(비면 첫 문서 폴더의 "받은 문서"). 받기는 그 창이 열린 동안만 켜진다
    receive_inbox: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            roots: vec![default_root_entry()],
            exclude: vec![".*".into(), "node_modules".into(), "__pycache__".into(), "*.bak*".into()],
            max_size_mb: 20,
            formats: KINDS.iter().map(|k| k.to_string()).collect(),
            max_pdf_mb: 200,
            sort: "mtime".into(),
            list_view: "flat".into(),
            editor_font_size: 13,
            tab_size: 2,
            autosave: false,
            history: true,
            update_check: true,
            open_cmd: String::new(),
            browser_cmd: String::new(), // 비면 OS 기본 앱(platform::launch)
            folder_cmd: String::new(),
            theme: "system".into(),
            lang: "ko".into(),
            code_autodetect: false,
            code_wrap: false,
            restore_tabs: true,
            max_tabs: 0,
            unload_after_min: 10,
            list_font: String::new(),
            list_font_size: 14,
            body_font: String::new(),
            body_font_size: 15,
            labs_bookmarks: false,
            plugins: Default::default(),
            plugin_settings: Default::default(),
            receive_inbox: String::new(),
        }
    }
}

#[derive(Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
struct RootEntry {
    /// 목록에 붙는 짧은 이름
    name: String,
    path: PathBuf,
    #[serde(default = "yes")]
    enabled: bool,
    /// WebDAV 동기화(없으면 끔). 비밀번호는 여기 두지 않고 시스템 키링에
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sync: Option<SyncConf>,
}

#[derive(Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
struct SyncConf {
    /// 서버 폴더 주소(http(s)://…/)
    url: String,
    user: String,
    /// 자동 동기화 주기(분). 0 = 수동만
    #[serde(default)]
    interval_min: u32,
    #[serde(default = "yes")]
    enabled: bool,
    /// 동기화할 파일: "docs" = 문서 + 딸린 웹 파일(기본) · "all" = 폴더 전체 · "custom" = docs + extra 형식
    #[serde(default = "sync_docs")]
    scope: String,
    /// custom 일 때 더 맞출 확장자(점 없이 소문자, 예: json·csv)
    #[serde(default)]
    extra: Vec<String>,
    /// all·custom 일 때 파일 하나 크기 상한(MB) — 대용량 로그·rosbag 이 딸려 가지 않게
    #[serde(default = "sync_max_mb")]
    max_mb: u32,
}
fn sync_docs() -> String {
    "docs".into()
}
fn sync_max_mb() -> u32 {
    50
}

/// HTML 문서가 따로 불러 쓰는 웹 파일 — '문서' 범위에도 함께 맞춘다(다른 PC 에서 같은 모양으로 열리게)
const WEB_ASSETS: [&str; 10] = ["css", "js", "mjs", "woff", "woff2", "ttf", "otf", "eot", "ico", "map"];

/// 동기화 거르기 — name 이 '폴더/' 꼴이면 폴더(제외 패턴만 본다)
fn sync_keep(conf: &Config, sc: &SyncConf, name: &str) -> bool {
    if let Some(dir) = name.strip_suffix('/') {
        return !excluded(dir, conf);
    }
    if excluded(name, conf) || name == tags::REMOTE_NAME {
        return false; // 태그 파일은 태그 동기화가 맡는다
    }
    if sc.scope == "all" {
        return true;
    }
    if doc_kind(name).map_or(false, |k| conf.formats.iter().any(|f| f == k)) {
        return true;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    WEB_ASSETS.contains(&ext.as_str()) || (sc.scope == "custom" && sc.extra.iter().any(|x| *x == ext))
}

fn yes() -> bool {
    true
}

static CONFIG: OnceLock<RwLock<Config>> = OnceLock::new();

fn home() -> PathBuf {
    platform::paths::home_dir()
}

/// 기본 문서 폴더 — 예전 기본값 ~/reports 가 있으면 그대로(쓰던 사람은 바뀌지 않게), 없으면 사용자 문서 폴더
/// (리눅스 XDG 사용자 폴더 ~/문서·~/Documents, 그 밖 ~/Documents — platform::paths::documents_dir)
fn default_root() -> PathBuf {
    let old = home().join("reports");
    if old.is_dir() {
        return old;
    }
    platform::paths::documents_dir()
}

fn default_root_entry() -> RootEntry {
    let path = default_root();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| "docs".into());
    RootEntry { name, path, enabled: true, sync: None }
}

fn config_path() -> PathBuf {
    platform::paths::config_dir().join("config.json")
}

fn load_config() -> Config {
    let v: Option<serde_json::Value> = fs::read_to_string(config_path()).ok().and_then(|t| serde_json::from_str(&t).ok());
    let mut c: Config = v.as_ref().and_then(|v| serde_json::from_value(migrate(v.clone())).ok()).unwrap_or_default();
    c.roots.retain(|r| r.path.is_dir());
    if c.roots.is_empty() {
        // 첫 실행(또는 폴더가 모두 사라짐) — 기본 문서 폴더가 없으면 만든다(없으면 새 문서를 만들 수 없었다)
        let d = default_root_entry();
        if let Err(e) = fs::create_dir_all(&d.path) {
            eprintln!("기본 문서 폴더를 만들지 못함({}): {e}", d.path.display());
        }
        c.roots = vec![d];
    }
    c
}

/// 옛 설정({"root": "…"}) → {"roots": [{name, path, enabled}]}, 편집기 명령(code_cmd) → 사용자 지정 명령(open_cmd)
fn migrate(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(o) = v.as_object_mut() {
        if !o.contains_key("roots") {
            if let Some(r) = o.remove("root").and_then(|r| r.as_str().map(String::from)) {
                let name = Path::new(&r).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "docs".into());
                o.insert("roots".into(), serde_json::json!([{ "name": name, "path": r, "enabled": true }]));
            }
        } else {
            o.remove("root");
        }
        // 옛 기본값 "code" 는 고른 것이 아니므로 버린다 — VS Code 는 설치돼 있으면 앱 목록에 나온다
        if let Some(c) = o.remove("code_cmd").filter(|c| c.as_str().is_some_and(|c| c.trim() != "code")) {
            o.entry("open_cmd").or_insert(c);
        }
    }
    v
}

fn config_lock() -> &'static RwLock<Config> {
    CONFIG.get_or_init(|| RwLock::new(load_config()))
}

fn cfg() -> Config {
    config_lock().read().unwrap().clone()
}

/// 켜 둔 문서 폴더(실제 경로로 푼 것)
fn active_roots(c: &Config) -> Vec<(String, PathBuf)> {
    c.roots
        .iter()
        .filter(|r| r.enabled)
        .filter_map(|r| dunce::canonicalize(&r.path).ok().map(|p| (r.name.clone(), p)))
        .collect()
}

fn expand_home(raw: &str) -> PathBuf {
    platform::paths::expand_home(raw)
}

/// 현재 설정에 부분 변경(patch)을 덮어 검증한 새 설정. 화면은 바꾼 키 하나만 보낸다.
fn bad_range(what: &str) -> Result<Config, String> {
    Err(format!("{what} 값이 범위를 벗어남"))
}

fn apply_patch(cur: &Config, patch: &serde_json::Value) -> Result<Config, String> {
    let mut v = serde_json::to_value(cur).map_err(|e| e.to_string())?;
    let (Some(obj), Some(p)) = (v.as_object_mut(), patch.as_object()) else { return Err("설정 형식 오류".into()) };
    for (k, val) in p {
        if !obj.contains_key(k) {
            return Err(format!("모르는 설정: {k}"));
        }
        obj.insert(k.clone(), val.clone());
    }
    let mut c: Config = serde_json::from_value(v).map_err(|e| format!("값 형식 오류: {e}"))?;
    let mut seen_names = std::collections::HashSet::new();
    let mut seen_paths = std::collections::HashSet::new();
    let mut roots = Vec::new();
    for r in &c.roots {
        let raw = expand_home(&r.path.to_string_lossy());
        let path = dunce::canonicalize(&raw).map_err(|e| format!("문서 폴더 {}: {e}", raw.display()))?;
        if !path.is_dir() {
            return Err(format!("폴더가 아님: {}", path.display()));
        }
        if !seen_paths.insert(path.clone()) {
            return Err(format!("같은 폴더가 두 번 있음: {}", path.display()));
        }
        let mut name = r.name.trim().to_string();
        if name.is_empty() {
            name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "docs".into());
        }
        if !seen_names.insert(name.clone()) {
            return Err(format!("폴더 이름이 겹침: {name}"));
        }
        if let Some(sc) = &r.sync {
            let u = sc.url.trim();
            if !(u.starts_with("http://") || u.starts_with("https://")) {
                return Err("서버 주소는 http:// 또는 https:// 로 시작해야 함".into());
            }
            if sc.user.trim().is_empty() {
                return Err("동기화 사용자 이름이 비어 있음".into());
            }
            if sc.interval_min > 24 * 60 {
                return bad_range("동기화 주기(0–1440분)");
            }
            if !["docs", "all", "custom"].contains(&sc.scope.as_str()) {
                return bad_range("동기화 범위");
            }
            if !(1..=2000).contains(&sc.max_mb) {
                return bad_range("동기화 파일 크기 상한(1–2000 MB)");
            }
        }
        let sync = r.sync.clone().map(|mut s| {
            s.url = s.url.trim().to_string();
            if !s.url.ends_with('/') {
                s.url.push('/');
            }
            s.user = s.user.trim().to_string();
            // 확장자: 점·공백 떼고 소문자, 글자·숫자만, 중복 없이
            let mut ex: Vec<String> = Vec::new();
            for x in &s.extra {
                let x = x.trim().trim_start_matches('.').to_lowercase();
                if !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric()) && !ex.contains(&x) {
                    ex.push(x);
                }
            }
            s.extra = ex;
            s
        });
        roots.push(RootEntry { name, path, enabled: r.enabled, sync });
    }
    if roots.is_empty() {
        return Err("문서 폴더가 하나는 있어야 함".into());
    }
    c.roots = roots;
    c.exclude = c.exclude.iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    let bad = |what: &str| Err(format!("{what} 값이 범위를 벗어남"));
    if !(1..=500).contains(&c.max_size_mb) {
        return bad("최대 크기(1–500 MB)");
    }
    if !(1..=2000).contains(&c.max_pdf_mb) {
        return bad("PDF 최대 크기(1–2000 MB)");
    }
    c.formats.retain(|f| KINDS.contains(&f.as_str()));
    c.formats.dedup();
    if c.formats.is_empty() {
        return Err("목록에 넣을 형식을 하나 이상 고르세요".into());
    }
    if !["mtime", "name"].contains(&c.sort.as_str()) {
        return bad("정렬");
    }
    if !["flat", "tree"].contains(&c.list_view.as_str()) {
        return bad("목록 보기");
    }
    if !["system", "light", "dark"].contains(&c.theme.as_str()) {
        return bad("화면 테마");
    }
    if !["system", "ko", "en"].contains(&c.lang.as_str()) {
        return bad("언어");
    }
    if !(9..=32).contains(&c.editor_font_size) {
        return bad("편집기 글꼴 크기(9–32)");
    }
    if !(1..=8).contains(&c.tab_size) {
        return bad("탭 크기(1–8)");
    }
    if c.max_tabs > 200 {
        return bad("탭 개수 상한(0–200)");
    }
    if c.unload_after_min > 1440 {
        return bad("안 본 탭 내리기(0–1440분)");
    }
    if !(10..=24).contains(&c.list_font_size) {
        return bad("목록 글꼴 크기(10–24)");
    }
    if !(10..=32).contains(&c.body_font_size) {
        return bad("본문 글꼴 크기(10–32)");
    }
    for (what, f) in [("목록 글꼴", &mut c.list_font), ("본문 글꼴", &mut c.body_font)] {
        *f = f.trim().to_string();
        // CSS font-family 에 따옴표로 넣는다 — 따옴표·괄호·역슬래시·세미콜론이 들어가면 스타일을 깨므로 받지 않는다
        if f.chars().count() > 100 || f.chars().any(|ch| "\"'\\;{}<>".contains(ch) || ch.is_control()) {
            return Err(format!("{what} 이름에 쓸 수 없는 글자가 있음"));
        }
    }
    Ok(c)
}

/// 와일드카드(* ?) 이름 비교, 대소문자 무시
fn glob_match(pat: &str, name: &str) -> bool {
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut i, mut j, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while j < n.len() {
        if i < p.len() && (p[i] == '?' || p[i] == n[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

fn excluded(name: &str, c: &Config) -> bool {
    c.exclude.iter().any(|pat| glob_match(pat, name))
}

/// 경로가 문서 폴더 안인가 — 심볼릭 링크를 풀어 비교한다. 아직 없는 파일은 상위 폴더로 판단.
fn within_root(p: &Path) -> bool {
    let roots = active_roots(&cfg());
    let real = dunce::canonicalize(p).or_else(|_| p.parent().map(dunce::canonicalize).unwrap_or(Err(std::io::ErrorKind::NotFound.into())));
    real.map(|r| roots.iter().any(|(_, root)| r.starts_with(root))).unwrap_or(false)
}

/// 목록에 넣는 형식: html · md · pdf · image
fn doc_kind(name: &str) -> Option<&'static str> {
    let l = name.to_lowercase();
    let ext = l.rsplit_once('.').map(|x| x.1).unwrap_or("");
    match ext {
        "html" | "htm" => Some("html"),
        "md" => Some("md"),
        "pdf" => Some("pdf"),
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" => Some("image"),
        _ => None,
    }
}

const KINDS: [&str; 4] = ["html", "md", "pdf", "image"];

/// PDF 정보(제목·쪽수) — lopdf 로 읽는다. 없으면 None. 목록은 색인에 기억한 값을 쓴다(scan)
fn pdf_info(path: &Path) -> (Option<String>, Option<u32>) {
    // lopdf 의 메타데이터 읽기 — 문서 전체가 아니라 트레일러·Info·쪽 트리만 읽는다. 암호·손상 등으로 못 읽으면 제목·쪽수 없이
    match lopdf::Document::load_metadata(path) {
        Ok(m) => (m.title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()), (m.page_count > 0).then_some(m.page_count)),
        Err(_) => (None, None),
    }
}

/// PDF 본문(검색 색인용) — pdftotext 가 없으면 None(제목·경로로만 걸린다)
fn pdf_text(path: &Path) -> Option<String> {
    platform::tools::capture(platform::tools::Tool::PdfToText, [std::ffi::OsStr::new("-q"), "-enc".as_ref(), "UTF-8".as_ref(), path.as_os_str(), "-".as_ref()])
        .map(|o| String::from_utf8_lossy(&o).into_owned())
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
    tags::split_front(text)
        .1
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("# "))
        .map(|l| l[2..].trim().to_string())
}

// ── 문서 이름 규칙(화면은 이 결과만 쓴다) ──────────────────────────────────
const AUTO_PREFIX: &str = "NOTE_";

/// 바로 시작한 문서 이름인가 — `NOTE_YYYY-MM-DD_HHMMSS[-n].(md|html)`
fn is_auto_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    if ext != "md" && ext != "html" {
        return false;
    }
    let Some(rest) = stem.strip_prefix(AUTO_PREFIX) else { return false };
    let (Some(stamp), Some(suffix)) = (rest.get(..17), rest.get(17..)) else { return false };
    let ok_suffix = suffix.is_empty() || (suffix.len() > 1 && suffix.starts_with('-') && suffix[1..].bytes().all(|b| b.is_ascii_digit()));
    is_stamp(stamp) && ok_suffix
}

/// `YYYY-MM-DD_HHMMSS`
fn is_stamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 17
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'_',
            _ => c.is_ascii_digit(),
        })
}

/// 문서 제목 → 파일 이름 후보: 못 쓰는 글자(\ / : * ? " < > | 제어 문자)는 공백, 공백 묶음은 `_`, 앞 점 제거, 80자.
/// 제목이 없거나 자동 이름이거나 지금 이름과 같으면 빈 문자열.
fn name_from_title(title: &str, kind: &str, current_stem: &str) -> String {
    let title = title.trim();
    if title.is_empty() || is_auto_name(&format!("{title}.{kind}")) || title == current_stem {
        return String::new();
    }
    let cleaned: String = title.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join("_");
    joined.trim_start_matches('.').chars().take(80).collect()
}

/// 이름 바꾸기 후보 — 편집 중이면 그 글(text), 아니면 파일 앞부분에서 첫 제목(md `# `, html `<title>`·`<h1>`)을 뽑는다
#[tauri::command]
fn suggest_name(path: String, text: Option<String>) -> String {
    let p = Path::new(&path);
    let file = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let kind = match doc_kind(&file) {
        Some(k @ ("md" | "html")) => k,
        _ => return String::new(),
    };
    let stem = file.rsplit_once('.').map(|x| x.0).unwrap_or(&file).to_string();
    let body = text.unwrap_or_else(|| head(p, 64 * 1024));
    let title = if kind == "md" { md_title(&body) } else { html_title(&body) };
    title.map(|t| name_from_title(&t, kind, &stem)).unwrap_or_default()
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

/// 문서 폴더 안 파일 하나 → 목록 항목. 형식·제외 이름·그림 폴더·크기 제한을 넘지 못하면 None(목록에 안 넣는다)
/// 목록 항목 하나 — 제목까지 파일에서 읽는다
fn doc_entry(path: &Path, root_name: &str, root: &Path, conf: &Config, max_size: u64) -> Option<Doc> {
    let mut d = doc_stat(path, root_name, root, conf, max_size)?;
    d.fill(read_head(&d));
    Some(d)
}

impl Doc {
    fn fill(&mut self, h: Head) {
        (self.title, self.info, self.doc_tags) = (h.title, h.info, h.tags);
    }
}

fn read_head(d: &Doc) -> Head {
    let p = Path::new(&d.path);
    title_info(p, &d.kind, &p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

fn stamp_of(meta: &fs::Metadata) -> Stamp {
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos() as i64).unwrap_or(0);
    Stamp { mtime, size: meta.len() as i64 }
}

/// 목록 항목에서 제목·덧붙임 정보만 빈 것 — 파일 내용은 읽지 않는다
fn doc_stat(path: &Path, root_name: &str, root: &Path, conf: &Config, max_size: u64) -> Option<Doc> {
    let name = path.file_name()?.to_string_lossy().to_string();
    let kind = doc_kind(&name)?;
    if !conf.formats.iter().any(|f| f == kind) || excluded(&name, conf) || (kind == "image" && in_assets_dir(path)) {
        return None;
    }
    let meta = fs::metadata(path).ok().filter(|m| m.is_file())?;
    let limit = if kind == "pdf" { conf.max_pdf_mb * 1024 * 1024 } else { max_size };
    if meta.len() > limit {
        return None;
    }
    let stamp = stamp_of(&meta);
    Some(Doc {
        path: path.to_string_lossy().into_owned(),
        root: root_name.to_string(),
        rel: platform::paths::rel_slash(path.strip_prefix(root).unwrap_or(path)),
        kind: kind.into(),
        title: String::new(),
        mtime: (stamp.mtime / 1_000_000_000) as u64,
        size: meta.len(),
        stamp,
        info: String::new(),
        tags: vec![],
        doc_tags: vec![],
        external: false,
        auto: is_auto_name(&name),
    })
}

/// 경로 하나를 목록 규칙으로 다시 본다 — 켜 둔 문서 폴더 순서대로 처음 담는 폴더(scan 의 중복 제거와 같음),
/// 그 사이 폴더 이름이 제외 대상이면 목록 밖. 없거나 목록 밖이면 None.
fn doc_for_path(path: &Path, conf: &Config) -> Option<Doc> {
    let max_size = conf.max_size_mb * 1024 * 1024;
    for (root_name, root) in active_roots(conf) {
        let Ok(rel) = path.strip_prefix(&root) else { continue };
        let parent_excluded = rel
            .parent()
            .map(|d| d.components().any(|c| excluded(&c.as_os_str().to_string_lossy(), conf)))
            .unwrap_or(false);
        if parent_excluded {
            return None;
        }
        return doc_entry(path, &root_name, &root, conf, max_size);
    }
    None
}

#[derive(serde::Serialize)]
struct DocAt {
    path: String,
    /// None = 목록에서 빠짐(지움·옮김·제외)
    doc: Option<Doc>,
}

/// 감시기가 알려 준 경로만 다시 본다 — 목록 전체를 다시 훑지 않는다(docs-changed 의 paths)
#[tauri::command(async)]
fn docs_at(paths: Vec<String>) -> Vec<DocAt> {
    let conf = cfg();
    let mut out: Vec<DocAt> = paths.into_iter().map(|p| { let doc = doc_for_path(Path::new(&p), &conf); DocAt { path: p, doc } }).collect();
    attach_tags(out.iter_mut().filter_map(|d| d.doc.as_mut()));
    out
}

/// 목록 항목에 직접 단 태그를 붙인다
fn attach_tags<'a>(docs: impl Iterator<Item = &'a mut Doc>) {
    let roots = active_roots(&cfg());
    let items = docs.map(|d| tags::Item { path: &d.path, stamp: d.stamp, tags: &mut d.tags }).collect();
    shared_tags().attach(items, |p| roots.iter().any(|(_, r)| Path::new(p).starts_with(r)));
}

/// 태그 달기·떼기 — 목록에 있는 문서만. 바뀐 항목을 돌려준다
#[tauri::command(async)]
fn edit_tags(path: String, add: Vec<String>, remove: Vec<String>) -> Result<Doc, String> {
    let find = || docs_at(vec![path.clone()]).pop().and_then(|d| d.doc).ok_or_else(|| "문서 폴더의 문서에만 태그를 달 수 있음".to_string());
    find()?;
    shared_tags().edit(&path, &add, &remove)?;
    find()
}

fn scan() -> Vec<Doc> {
    scan_with(shared_index())
}

/// 문서 폴더를 훑는다. 제목은 색인에서 얻고, 새 문서·바뀐 문서만 파일을 읽는다
fn scan_with(index: &Index) -> Vec<Doc> {
    let conf = cfg();
    let max_size = conf.max_size_mb * 1024 * 1024;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new(); // 폴더가 겹쳐도 한 번만
    let mut walked = Vec::new(); // 끝까지 훑은 폴더 — 여기서 안 보인 문서만 '없어졌다' 고 본다
    for (root_name, root) in active_roots(&conf) {
        let mut whole = true;
        let walker = WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| !(e.file_type().is_dir() && e.depth() > 0 && excluded(&e.file_name().to_string_lossy(), &conf)));
        for e in walker {
            let Ok(e) = e else {
                whole = false;
                continue;
            };
            if !e.file_type().is_file() || seen.contains(e.path()) {
                continue;
            }
            if let Some(d) = doc_stat(e.path(), &root_name, &root, &conf, max_size) {
                seen.insert(e.path().to_path_buf());
                out.push(d);
            }
        }
        if whole {
            walked.push(root);
        }
    }
    let mut known = index.metas();
    let mut fresh = Vec::new();
    for (i, d) in out.iter_mut().enumerate() {
        match known.remove(&d.path) {
            Some(m) if m.stamp == d.stamp => d.fill(Head { title: m.title, info: m.info, tags: m.tags }),
            _ => {
                d.fill(read_head(d));
                fresh.push(i);
            }
        }
    }
    // 남은 것 = 목록에 없는 문서. 꺼 두었거나 지금 못 읽는 폴더(빠진 외장 디스크 등)의 것은 남겨 두고,
    // 끝까지 훑은 폴더에서 없어졌거나 설정에서 뺀 폴더의 것만 지운다
    let configured: Vec<PathBuf> = conf.roots.iter().map(|r| dunce::canonicalize(&r.path).unwrap_or_else(|_| r.path.clone())).collect();
    let gone: Vec<&str> = known
        .keys()
        .map(String::as_str)
        .filter(|p| walked.iter().any(|w| Path::new(p).starts_with(w)) || !configured.iter().any(|r| Path::new(p).starts_with(r)))
        .collect();
    if !fresh.is_empty() || !gone.is_empty() {
        let changed: Vec<Entry> = fresh.iter().map(|&i| &out[i]).map(|d| Entry { path: &d.path, stamp: d.stamp, title: &d.title, info: &d.info, tags: &d.doc_tags }).collect();
        index.update(&changed, &gone);
    }
    out.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    out
}

/// 문서 제목과 덧붙임 정보(PDF 쪽수) — 제목이 없으면 파일 이름
fn title_info(path: &Path, kind: &str, name: &str) -> Head {
    let mut info = String::new();
    let mut tags = vec![];
    let title = match kind {
        "html" => {
            let t = head(path, 64 * 1024);
            tags = tags::from_html(&t);
            html_title(&t)
        }
        "md" => {
            let t = head(path, 64 * 1024);
            tags = tags::from_md(&t);
            md_title(&t)
        }
        "pdf" => {
            let (t, n) = pdf_info(path);
            if let Some(n) = n {
                info = format!("{n}쪽");
            }
            t
        }
        _ => None,
    }
    .unwrap_or_else(|| name.to_string());
    Head { title, info, tags }
}

// ── 문서 폴더 밖 파일 ─────────────────────────────────────────────────────
// 사용자가 '파일 열기' 로 직접 고른 파일만 허용한다(실제 경로로 기억). 읽기·편집·이름 바꾸기·휴지통은 그 파일 하나,
// rdoc 로 내주는 것은 그 파일이 든 폴더 아래(HTML 이 쓰는 CSS·이미지·스크립트)까지.
static EXTERNAL: OnceLock<Mutex<std::collections::HashSet<PathBuf>>> = OnceLock::new();
fn externals() -> std::sync::MutexGuard<'static, std::collections::HashSet<PathBuf>> {
    EXTERNAL.get_or_init(Default::default).lock().unwrap()
}
fn is_external(p: &Path) -> bool {
    dunce::canonicalize(p).map(|r| externals().contains(&r)).unwrap_or(false)
}
fn under_external_dir(p: &Path) -> bool {
    let Ok(r) = dunce::canonicalize(p) else { return false };
    externals().iter().any(|f| f.parent().is_some_and(|d| r.starts_with(d)))
}

/// 문서 폴더 밖 파일을 열 수 있게 등록하고 문서 정보를 돌려준다. 문서 폴더 안 파일이면 등록 없이 그대로(external=false).
/// 정보 창용 빌드 정보: 버전(Cargo.toml)·커밋·커밋 날짜(build.rs 가 넣음).
#[tauri::command]
fn app_info() -> serde_json::Value {
    serde_json::json!({ "version": env!("CARGO_PKG_VERSION"), "git": env!("LV_GIT"), "date": env!("LV_GIT_DATE") })
}

#[tauri::command]
fn external_doc(path: String) -> Result<Doc, String> {
    let real = dunce::canonicalize(&path).map_err(|_| format!("파일이 없음: {path}"))?;
    let meta = fs::metadata(&real).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(format!("파일이 아님: {}", real.display()));
    }
    let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let kind = doc_kind(&name).ok_or_else(|| format!("열 수 없는 형식(HTML·Markdown·PDF·이미지만): {name}"))?;
    let inside = within_root(&real);
    if !inside {
        externals().insert(real.clone());
    }
    let mtime = mtime_of(&real);
    let h = title_info(&real, kind, &name);
    let p = real.to_string_lossy().into_owned();
    let rel = platform::paths::display(&real);
    Ok(Doc { path: p, root: String::new(), rel, kind: kind.into(), title: h.title, mtime, size: meta.len(), stamp: stamp_of(&meta), info: h.info, tags: vec![], doc_tags: h.tags, external: !inside, auto: inside && is_auto_name(&name) })
}


/// ③ 문서 안 `#` 링크(목차 등): 엔진과 무관하게 앱이 직접 처리한다 — 사용자 프로토콜 틀에서 같은 문서 안 이동이 엔진마다 다르고(WebKitGTK 는 안 됨),
/// 미리보기는 <base> 때문에 폴더로 간다 —
/// 대상(id·name, 없으면 제목 글자로 만든 GitHub 식 이름)을 찾아 직접 스크롤한다. 대상이 없으면 문서의 기본 동작(해시 라우터 등)에 맡긴다.
/// 문서 안 보조 스크립트 ① 단축키 전달: 문서(iframe) 안에 초점이 있어도 앱 단축키가 먹도록 Ctrl/Alt/F키·Esc 를 부모에 넘긴다
/// (복사·붙여넣기 등 Ctrl+A/C/V/X/Z/Y 는 그대로 둔다). ② 문서 안 찾기(Ctrl+F) — 앱이 다른 출처(rdoc://)의 문서를 직접 만질 수 없어, 문서에 넣어 두고
/// postMessage({lvFind, q, dir}) 로 부린다. 일치를 <mark> 로 감싸고 현재 위치로 스크롤, {lvFound, n, i} 로 답한다.
// (문서 글자 다듬기를 회색조 한 방식으로 고정 — 스크롤로 새로 그린 부분만 서브픽셀로 그려져 굵어 보이던 것. 앱 화면과 같음)
const FIND_JS: &str = r#"(function(){
if(window.__lvFind)return;window.__lvFind=1;
var marks=[],cur=-1,last=null;
var st=document.createElement('style');
st.textContent='html{-webkit-font-smoothing:antialiased}mark.__lvf{background:#fde68a;color:inherit;padding:0;border-radius:2px}mark.__lvf.__cur{background:#f59e0b;box-shadow:0 0 0 2px #f59e0b}';
(document.head||document.documentElement).appendChild(st);
function clear(){marks.forEach(function(m){var p=m.parentNode;if(!p)return;p.replaceChild(document.createTextNode(m.textContent),m);p.normalize();});marks=[];cur=-1;last=null;}
function build(q){clear();last=q;if(!q||!document.body)return;var ql=q.toLowerCase();
var w=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT,{acceptNode:function(n){var p=n.parentNode;if(!p)return 2;var t=p.nodeName;
if(t==='SCRIPT'||t==='STYLE'||t==='NOSCRIPT'||t==='TEXTAREA'||t==='BUTTON')return 2;if(p.closest&&p.closest('svg'))return 2;
return n.nodeValue.toLowerCase().indexOf(ql)>=0?1:2;}});
var nodes=[];while(w.nextNode())nodes.push(w.currentNode);
nodes.forEach(function(n){var s=n.nodeValue,l=s.toLowerCase(),i=0,j,f=document.createDocumentFragment();
while((j=l.indexOf(ql,i))>=0){f.appendChild(document.createTextNode(s.slice(i,j)));var m=document.createElement('mark');m.className='__lvf';m.textContent=s.slice(j,j+q.length);f.appendChild(m);marks.push(m);i=j+q.length;}
f.appendChild(document.createTextNode(s.slice(i)));n.parentNode.replaceChild(f,n);});}
function go(d){if(!marks.length)return;if(cur>=0)marks[cur].classList.remove('__cur');cur=(cur+d+marks.length)%marks.length;var m=marks[cur];m.classList.add('__cur');m.scrollIntoView({block:'center'});}
document.addEventListener('keydown',function(e){var k=e.key,c=e.ctrlKey||e.metaKey;
if(!(c||e.altKey||/^F[0-9]+$/.test(k)||k==='Escape'))return;
if(c&&!e.shiftKey&&!e.altKey&&/^[acvxzy]$/i.test(k))return;
if(k==='Control'||k==='Shift'||k==='Alt'||k==='Meta')return;
e.preventDefault();parent.postMessage({lvKey:1,key:k,code:e.code,ctrl:c,shift:e.shiftKey,alt:e.altKey},'*');},true);
document.addEventListener('mousedown',function(){parent.postMessage({lvClick:1},'*');},true);
function __lvJump(id){if(!id){scrollTo(0,0);return true;}
var slug=function(t){return t.trim().toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu,'').replace(/\s/g,'-');};
var el=document.getElementById(id)||document.getElementsByName(id)[0];
if(!el){var hs=document.querySelectorAll('h1,h2,h3,h4,h5,h6'),k=slug(id);for(var i=0;i<hs.length;i++){if(slug(hs[i].textContent)===k){el=hs[i];break;}}}
if(!el)return false;el.scrollIntoView({block:'start'});try{history.replaceState(null,'','#'+encodeURIComponent(id));}catch(x){}return true;}
function __lvLink(e){if(e.defaultPrevented)return;var a=e.target.closest&&e.target.closest('a[href]');if(!a)return;var h=(a.getAttribute('href')||'').trim();
if(h.charAt(0)==='#'){if(e.button!==0||e.ctrlKey||e.metaKey||e.shiftKey)return;var id=h.slice(1);try{id=decodeURIComponent(id);}catch(x){}if(__lvJump(id))e.preventDefault();return;}
if(/^javascript:/i.test(h)||a.hasAttribute('download'))return;
e.preventDefault();parent.postMessage({lvLink:1,href:a.href,nt:!!(e.button===1||e.ctrlKey||e.metaKey||e.shiftKey)},'*');}
document.addEventListener('click',function(e){if(e.button===0)__lvLink(e);},false);
document.addEventListener('mousedown',function(e){if(e.button===1&&e.target.closest&&e.target.closest('a[href]'))e.preventDefault();},true);
document.addEventListener('mouseup',function(e){if(e.button===1)__lvLink(e);},false);
document.addEventListener('auxclick',function(e){if(e.target.closest&&e.target.closest('a[href]'))e.preventDefault();},true);
document.addEventListener('click',function(e){if(e.button===1&&e.target.closest&&e.target.closest('a[href]'))e.preventDefault();},true);
document.addEventListener('mouseover',function(e){var a=e.target.closest&&e.target.closest('a[href]');if(a){var h=(a.getAttribute('href')||'').trim();parent.postMessage({lvHover:h.charAt(0)==='#'?h:a.href},'*');}},true);
document.addEventListener('mouseout',function(e){var a=e.target.closest&&e.target.closest('a[href]');if(a&&!(e.relatedTarget&&a.contains(e.relatedTarget)))parent.postMessage({lvHover:''},'*');},true);
var __lvPr=0,__lvSc=0;
document.addEventListener('mousedown',function(e){if(e.button===0){__lvPr=1;parent.postMessage({lvPress:1},'*');}},true);
function __lvUp(){if(__lvPr){__lvPr=0;parent.postMessage({lvPress:0},'*');}}
addEventListener('mouseup',__lvUp,true);document.addEventListener('mousemove',function(e){if(__lvPr&&!e.buttons)__lvUp();},true);
addEventListener('scroll',function(){var t=Date.now();if(t-__lvSc>150){__lvSc=t;parent.postMessage({lvScrolling:1},'*');}},{passive:true});
var __lvSt=0;addEventListener('scroll',function(){clearTimeout(__lvSt);__lvSt=setTimeout(function(){parent.postMessage({lvScroll:1,x:scrollX,y:scrollY},'*');},250);},{passive:true});
document.addEventListener('contextmenu',function(e){var t=e.target;if(t.closest&&t.closest('input,textarea,select,[contenteditable]'))return;e.preventDefault();
var a=t.closest&&t.closest('a[href]'),im=t.closest&&t.closest('img'),sv=t.closest&&t.closest('svg');while(sv&&sv.ownerSVGElement)sv=sv.ownerSVGElement;window.__lvSvg=sv||null;
parent.postMessage({lvCtx:1,x:e.clientX,y:e.clientY,sel:String(getSelection()),link:a?a.href:'',img:im?im.src:'',svg:!!sv},'*');},true);
function svgOut(sv){var NS='http://www.w3.org/2000/svg',c=sv.cloneNode(true),r=sv.getBoundingClientRect();
var P=['fill','fill-opacity','fill-rule','stroke','stroke-width','stroke-opacity','stroke-dasharray','stroke-linecap','stroke-linejoin','font-family','font-size','font-weight','font-style','text-anchor','dominant-baseline','letter-spacing','visibility','color','opacity','display','stop-color','stop-opacity'];
var OWN={opacity:1,display:1,'stop-color':1,'stop-opacity':1},SKIP={STYLE:1,SCRIPT:1,TITLE:1,DESC:1,METADATA:1};
var a=[sv].concat([].slice.call(sv.querySelectorAll('*'))),b=[c].concat([].slice.call(c.querySelectorAll('*')));
for(var i=0;i<a.length;i++){var el=a[i];if(SKIP[el.tagName.toUpperCase()]||el.namespaceURI!==NS)continue;var cs=getComputedStyle(el),ps=i&&el.parentElement?getComputedStyle(el.parentElement):null,st='';
for(var j=0;j<P.length;j++){var k=P[j],v=cs.getPropertyValue(k);if(!v||(ps&&!OWN[k]&&ps.getPropertyValue(k)===v)||(OWN[k]&&i&&(v==='1'||v==='inline'||v==='block'||v==='rgb(0, 0, 0)')))continue;st+=k+':'+v+';';}
if(st)b[i].setAttribute('style',st+(b[i].getAttribute('style')||''));}
[].slice.call(c.querySelectorAll('script')).forEach(function(x){x.remove()});
c.setAttribute('xmlns',NS);if(c.innerHTML.indexOf('xlink:')>=0)c.setAttribute('xmlns:xlink','http://www.w3.org/1999/xlink');
var w=Math.round(r.width),h=Math.round(r.height);if(!c.getAttribute('viewBox')&&w&&h)c.setAttribute('viewBox','0 0 '+w+' '+h);c.setAttribute('width',w);c.setAttribute('height',h);
var tt=sv.querySelector('title'),bg=getComputedStyle(document.body).backgroundColor;if(!bg||bg==='rgba(0, 0, 0, 0)'||bg==='transparent')bg='#ffffff';
return{text:'<?xml version="1.0" encoding="UTF-8"?>\n'+new XMLSerializer().serializeToString(c),w:w,h:h,name:(tt&&tt.textContent.trim())||sv.id||'',bg:bg};}
window.addEventListener('message',function(e){var d=e.data;if(!d||!d.lvDo)return;
if(d.lvDo==='selectAll'&&document.body)getSelection().selectAllChildren(document.body);
else if(d.lvDo==='imgToggle'&&document.body)document.body.classList.toggle('full');
else if(d.lvDo==='svgGet'){var o=null;try{if(window.__lvSvg&&window.__lvSvg.isConnected)o=svgOut(window.__lvSvg);}catch(x){}parent.postMessage({lvSvg:1,svg:o},'*');}
else if(d.lvDo==='back')history.back();
else if(d.lvDo==='jump')__lvJump(d.id||'');
else if(d.lvDo==='scrollTo')scrollTo(d.x||0,d.y||0);
else if(d.lvDo==='repaint'){var x=scrollX,y=scrollY,dy=y>0?-1:1;scrollTo(x,y+dy);scrollTo(x,y);var r=document.documentElement;r.style.opacity='0.999';requestAnimationFrame(function(){r.style.opacity='';});}});
window.addEventListener('message',function(e){var d=e.data;if(!d||!d.lvFind)return;
if(d.lvFind==='clear')clear();else if(d.q!==last){build(d.q);go(1);}else if(d.dir)go(d.dir);
e.source.postMessage({lvFound:1,n:marks.length,i:cur+1,q:last},'*');});
})();"#;

#[tauri::command]
fn find_js() -> &'static str {
    FIND_JS
}

/// Markdown 본문(render_md·render_md_text 결과) → 보기 페이지(srcdoc). 글꼴·코드 짐작 칠하기는 설정에서,
/// 화면 언어 문구와 앱 출처(vendor 주소)는 화면이 준다 — mdpage.rs
#[tauri::command]
fn md_page(body: String, base: String, origin: String, labels: mdpage::Labels) -> String {
    let c = cfg();
    mdpage::page(&body, &mdpage::Opts {
        base: &base,
        origin: &origin,
        labels: &labels,
        body_font: &c.body_font,
        body_font_size: c.body_font_size,
        code_autodetect: c.code_autodetect,
        code_wrap: c.code_wrap,
        find_js: FIND_JS,
    })
}

/// HTML 응답에 찾기 스크립트를 붙인다(마지막 </body> 앞, 없으면 끝). 디스크의 파일은 바꾸지 않는다.
fn inject_find(body: Vec<u8>) -> Vec<u8> {
    let tag = format!("<script>{FIND_JS}</script>");
    let text = String::from_utf8_lossy(&body);
    let lower = text.to_ascii_lowercase();
    let out = match lower.rfind("</body>") {
        Some(i) => format!("{}{}{}", &text[..i], tag, &text[i..]),
        None => format!("{text}{tag}"),
    };
    out.into_bytes()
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

/// 문서 프로토콜 rdoc(리눅스·macOS rdoc://localhost/<경로>, Windows http://rdoc.localhost/<경로> — platform::paths 규칙) — 문서 폴더 아래 파일을 **문자셋을 붙여** 내준다.
/// Tauri asset 프로토콜은 text/html 에 charset 을 안 붙여, <meta charset> 이 없는 보고서(5건)를 웹뷰가
/// Latin-1 로 읽어 한글이 깨졌다(11-08, WebKitGTK). 엔진과 무관하게 UTF-8 을 붙인다. 경로를 그대로 URL 경로로 쓰므로 문서 안 상대 링크·이미지도 풀린다.
fn serve_rdoc(request: &tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let path = platform::paths::from_url_path(request.uri().path());
    let resp = |code: u16, mime: &str, body: Vec<u8>| {
        tauri::http::Response::builder()
            .status(code)
            .header("Content-Type", mime)
            .header("Cache-Control", "no-cache")
            .body(body)
            .unwrap()
    };
    if !within_root(&path) && !under_external_dir(&path) {
        return resp(403, "text/plain; charset=utf-8", "문서 폴더 밖 파일".as_bytes().to_vec());
    }
    match fs::read(&path) {
        Ok(body) => {
            let mime = mime_of(&path);
            let body = if mime.starts_with("text/html") { inject_find(body) } else { body };
            resp(200, mime, body)
        }
        Err(e) => resp(404, "text/plain; charset=utf-8", e.to_string().into_bytes()),
    }
}

fn in_reports(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    if within_root(&p) || is_external(&p) {
        Ok(p)
    } else {
        Err("문서 폴더 밖 파일".into())
    }
}

// 목록·검색은 파일을 많이 읽으므로 별도 스레드에서(async) — 화면(메인 스레드)을 막지 않는다
#[tauri::command(async)]
fn list_docs() -> Vec<Doc> {
    let t0 = Instant::now();
    let mut docs = scan();
    attach_tags(docs.iter_mut());
    eprintln!("[letsview] list_docs {}개 {:?}", docs.len(), t0.elapsed());
    docs
}

/// 본문 전체 검색 — 공백으로 나눈 낱말이 모두 들어 있는 문서. 색인은 수정된 문서만 다시 읽는다.
#[tauri::command(async)]
fn search(query: String) -> Vec<Hit> {
    let t0 = Instant::now();
    let hits = search_inner(&query, shared_index());
    eprintln!("[letsview] search '{query}' → {}개 {:?}", hits.len(), t0.elapsed());
    hits
}

fn search_inner(query: &str, index: &Index) -> Vec<Hit> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return vec![];
    }
    let docs = scan_with(index);
    let kinds: HashMap<&str, &str> = docs.iter().map(|d| (d.path.as_str(), d.kind.as_str())).collect();
    // 이미지는 본문 없음(제목·경로로만)
    index.refresh_bodies(docs.iter().filter(|d| d.kind != "image").map(|d| (d.path.as_str(), d.stamp)), |p| body_text(p, kinds[p]));
    let mut hits: HashMap<String, Hit> = HashMap::new();
    let ok = index.search(&words, |path, text| {
        if let Some(kind) = kinds.get(path) {
            hits.insert(path.to_string(), hit_of(path, kind, text, &words[0]));
        }
    });
    if !ok {
        // 색인을 못 쓰면 문서를 직접 읽는다 — 느리지만 결과는 같다
        hits.clear();
        for d in &docs {
            let text = body_text(&d.path, &d.kind).unwrap_or_default().to_lowercase();
            if words.iter().all(|w| text.contains(w.as_str())) {
                hits.insert(d.path.clone(), hit_of(&d.path, &d.kind, &text, &words[0]));
            }
        }
    }
    docs.iter().filter_map(|d| hits.remove(&d.path)).collect()
}

/// 검색할 글(평문). 읽지 못하면 None
fn body_text(path: &str, kind: &str) -> Option<String> {
    match kind {
        "html" => fs::read_to_string(path).ok().map(|t| html_to_text(&t)),
        "md" => fs::read_to_string(path).ok(),
        "pdf" => pdf_text(Path::new(path)),
        _ => None,
    }
}

/// 검색 결과 한 건 — 첫 낱말의 횟수와 첫 자리 앞뒤 글. text 는 소문자 본문(word 가 들어 있다)
fn hit_of(path: &str, kind: &str, text: &str, word: &str) -> Hit {
    let count = text.matches(word).count();
    let pos = text.find(word).unwrap_or(0);
    let mut a = pos.saturating_sub(60);
    while !text.is_char_boundary(a) {
        a -= 1;
    }
    let mut b = (pos + word.len() + 100).min(text.len());
    while !text.is_char_boundary(b) {
        b += 1;
    }
    let page = (kind == "pdf").then(|| text[..pos].matches('\u{c}').count() as u32 + 1);
    Hit { path: path.to_string(), count, snippet: text[a..b].replace('\u{c}', " "), page }
}

fn md_to_html(text: &str) -> String {
    let mut opts = pulldown_cmark::Options::empty();
    opts.insert(pulldown_cmark::Options::ENABLE_TABLES);
    opts.insert(pulldown_cmark::Options::ENABLE_STRIKETHROUGH);
    opts.insert(pulldown_cmark::Options::ENABLE_TASKLISTS);
    opts.insert(pulldown_cmark::Options::ENABLE_MATH); // $…$ · $$…$$ → span.math — 화면이 KaTeX 로 그린다
    // 앞머리(---로 감싼 이름: 값)는 문서 정보라 본문에 보이지 않는다
    let parser = pulldown_cmark::Parser::new_ext(tags::split_front(text).1, opts);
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
    if matches!(doc_kind(&name), Some("md") | Some("html")) || name.to_lowercase().ends_with(".txt") {
        Ok(())
    } else {
        Err("편집할 수 있는 형식이 아님(.md·.html·.txt)".into())
    }
}

// ── 문서에 넣는 그림 ─────────────────────────────────────────────────────
// 그림은 문서 옆 `<문서 이름>.assets/` 폴더에 둔다(Typora 방식). 이 폴더 안 그림은 목록에 따로 올리지 않는다.
const ASSET_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "svg", "webp"];

/// 그림이 문서 딸림 폴더(`*.assets`) 안에 있는가
fn in_assets_dir(p: &Path) -> bool {
    p.parent().and_then(|d| d.file_name()).is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with(".assets"))
}

/// 파일 이름을 안전하게: 경로 구분·제어 문자를 빼고, 확장자가 그림이 아니면 거부
fn asset_name(name: &str) -> Result<String, String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let clean: String = base.chars().map(|c| if c.is_control() || r#":*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_start_matches('.').to_string();
    let ext = clean.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
    if clean.is_empty() || !ASSET_EXTS.contains(&ext.as_str()) {
        return Err(format!("그림 파일만 넣을 수 있음(png·jpg·gif·svg·webp): {name}"));
    }
    Ok(clean)
}

/// 문서 딸림 폴더에 그림을 쓰고 문서 기준 상대 경로를 돌려준다.
/// 같은 이름이 있으면 내용이 같을 때 그대로 쓰고, 다르면 `이름-2.png` 처럼 번호를 붙인다.
fn put_asset(doc: &str, name: &str, data: &[u8]) -> Result<String, String> {
    let doc = in_reports(doc)?;
    editable(&doc)?;
    let stem = doc.file_stem().map(|s| s.to_string_lossy().into_owned()).ok_or("문서 이름이 없음")?;
    let folder = format!("{stem}.assets");
    let dir = doc.parent().ok_or("문서 폴더가 없음")?.join(&folder);
    let name = asset_name(name)?;
    let (s, e) = name.rsplit_once('.').unwrap();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut n = 1;
    loop {
        let file = if n == 1 { name.clone() } else { format!("{s}-{n}.{e}") };
        let path = dir.join(&file);
        match fs::read(&path) {
            Ok(old) if old == data => return Ok(format!("{folder}/{file}")),
            Ok(_) => n += 1,
            Err(_) => {
                fs::write(&path, data).map_err(|e| e.to_string())?;
                return Ok(format!("{folder}/{file}"));
            }
        }
    }
}

/// 붙여넣은 그림(바이트) 저장 — 본문은 날 바이트, 문서 경로·파일 이름은 머리(x-doc·x-name, %인코딩)로 받는다
#[tauri::command]
fn save_asset(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("그림 바이트가 아님".into()) };
    let h = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(pct_decode).ok_or(format!("{k} 없음"));
    put_asset(&h("x-doc")?, &h("x-name")?, data)
}

/// 문서 속 SVG 를 SVG·PNG 파일로 내보내기 — 경로는 사용자가 저장 대화상자에서 고른 곳(x-path, %인코딩), 본문은 날 바이트.
/// 확장자는 .svg·.png 만 받는다(이 명령으로 다른 종류의 파일을 쓰지 못하게)
#[tauri::command]
fn export_file(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("내보낼 바이트가 아님".into()) };
    let path = request.headers().get("x-path").and_then(|v| v.to_str().ok()).map(pct_decode).ok_or("x-path 없음")?;
    let p = PathBuf::from(&path);
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !p.is_absolute() || !(ext == "svg" || ext == "png") {
        return Err(format!("SVG·PNG 파일로만 저장할 수 있음: {path}"));
    }
    fs::write(&p, data).map_err(|e| format!("{path}: {e}"))
}

/// 문서를 PDF 로 내보내기 — 경로는 사용자가 저장 대화상자에서 고른 곳(.pdf 만). 문서를 화면 밖 웹뷰에 다시 그려 찍는다
/// (pdfexport·platform::pdf). 그리는 일은 화면 스레드에서 하므로 기다림은 다른 스레드에서
/// `screen_width` 가 있으면 '화면 그대로'(그 폭으로 배치해 A4 폭에 맞게 줄임), 없으면 '종이에 맞춤'
#[tauri::command]
async fn export_pdf(app: tauri::AppHandle, path: String, out: String, title: String, labels: mdpage::Labels, screen_width: Option<u32>) -> Result<(), String> {
    let job = pdfexport::job(&app, &path, &out, &title, &labels, screen_width)?;
    tauri::async_runtime::spawn_blocking(move || platform::pdf::export(&app, job)).await.map_err(|e| e.to_string())?
}

/// 고르거나 끌어 놓은 그림 파일을 문서 딸림 폴더로 복사
#[tauri::command]
fn copy_asset(doc: String, src: String) -> Result<String, String> {
    let name = Path::new(&src).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    asset_name(&name)?;
    let data = fs::read(&src).map_err(|e| format!("{src}: {e}"))?;
    put_asset(&doc, &name, &data)
}

/// 클립보드의 글(편집기 메뉴 '붙여넣기'). 이 OS 에서 못 읽으면 None — 화면이 navigator.clipboard 로 읽는다
#[tauri::command]
async fn clipboard_text(app: tauri::AppHandle) -> Option<String> {
    platform::clipboard::read_text(&app)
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
fn write_text(path: String, text: String, base_mtime: u64, force: bool, auto: Option<bool>, app: tauri::AppHandle) -> Result<u64, String> {
    note_history(Path::new(&path), "external"); // 덮기 전 내용 — 이미 남긴 그대로면 읽지 않는다
    let (p, m) = write_text_file(&path, &text, base_mtime, force)?;
    note_history(&p, if auto == Some(true) { "auto" } else { "app" });
    // 플러그인 이벤트(구독한 실행 중 플러그인에만, 기다리지 않음)
    if let (Some(h), Some(kind)) = (app.try_state::<plugin::Host>(), p.file_name().and_then(|n| doc_kind(&n.to_string_lossy()))) {
        let _ = h.emit_event("doc.saved", &serde_json::json!({"path": p, "kind": kind}));
    }
    Ok(m)
}

/// write_text 의 파일 쓰기(시험이 직접 부른다). 돌려주는 값: (경로, 저장 뒤 수정시각)
fn write_text_file(path: &str, text: &str, base_mtime: u64, force: bool) -> Result<(PathBuf, u64), String> {
    let p = in_reports(path)?;
    editable(&p)?;
    if !force && p.exists() && mtime_of(&p) != base_mtime {
        return Err("CONFLICT".into());
    }
    replace_file(&p, text.as_bytes())?;
    let m = mtime_of(&p);
    Ok((p, m))
}

/// 같은 폴더의 임시 파일에 쓰고 이름을 바꿔, 쓰다 끊겨도 원본이 반쯤 깨지지 않게 한다
fn replace_file(p: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = p.with_file_name(format!(".{}.letsview-tmp", p.file_name().unwrap().to_string_lossy()));
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    fs::rename(&tmp, p).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

// ── 변경 이력 ────────────────────────────────────────────────────────────
// 앱의 저장·동기화는 쓰기 앞뒤로 바로 남기고, 처음 본 문서와 밖에서 바뀐 문서는 배경 스레드(start_history)가 남긴다

/// 지금 내용을 남긴다(Markdown·HTML 만). 이력은 거드는 것이라 실패는 알리기만 한다
fn note_history(p: &Path, source: &str) {
    let kind = p.file_name().and_then(|n| doc_kind(&n.to_string_lossy()));
    if !matches!(kind, Some("md" | "html")) || !p.is_file() {
        return;
    }
    let c = cfg();
    if !c.history {
        return;
    }
    let roots = active_roots(&c);
    if let Err(e) = shared_history().note(p, source, |q| roots.iter().any(|(_, r)| Path::new(q).starts_with(r))) {
        eprintln!("[letsview] 이력 남기기 실패({}): {e}", p.display());
    }
}

static HISTORY_TX: OnceLock<Mutex<mpsc::Sender<Option<Vec<String>>>>> = OnceLock::new();

/// 배경에서 남기게 한다. None = 문서 폴더 전체(바뀐 것만 읽는다)
fn queue_history(paths: Option<Vec<String>>) {
    if let Some(tx) = HISTORY_TX.get() {
        let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(paths);
    }
}

fn start_history() {
    let (tx, rx) = mpsc::channel::<Option<Vec<String>>>();
    let _ = HISTORY_TX.set(Mutex::new(tx));
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3)); // 첫 화면이 먼저
        queue_history(None);
        while let Ok(paths) = rx.recv() {
            if !cfg().history {
                continue;
            }
            // 목록에 드는 문서만(제외 패턴·크기 상한을 같이 따른다)
            let docs: Vec<Doc> = match paths {
                None => scan(),
                Some(p) => docs_at(p).into_iter().filter_map(|d| d.doc).collect(),
            };
            for d in &docs {
                note_history(Path::new(&d.path), "external");
            }
            if let Err(e) = shared_history().trim() {
                eprintln!("[letsview] 이력 정리 실패: {e}");
            }
        }
    });
}

#[derive(Serialize)]
struct HistoryView {
    /// 설정에서 켜 두었는가
    on: bool,
    /// 너무 커서 남기지 않는 문서
    too_big: bool,
    /// 파일이 지금 없다(지웠거나 앱 밖에서 옮겼다)
    gone: bool,
    /// 최근 것이 앞. 켜 두었으면 맨 앞이 지금 내용
    revs: Vec<history::Rev>,
}

#[tauri::command(async)]
fn history_list(path: String) -> Result<HistoryView, String> {
    let p = in_reports(&path)?;
    note_history(&p, "external");
    let too_big = fs::metadata(&p).map(|m| m.len() > history::MAX_DOC).unwrap_or(false);
    Ok(HistoryView { on: cfg().history, too_big, gone: !p.is_file(), revs: shared_history().list(&path)? })
}

/// 기록 id 에서 to(다른 기록, 없으면 지금 파일)로 바뀐 줄
#[tauri::command(async)]
fn history_diff(path: String, id: Option<i64>, to: Option<i64>) -> Result<history::Diff, String> {
    let p = in_reports(&path)?;
    let of = |id: i64| shared_history().data(&path, id);
    let old = id.map(of).transpose()?.unwrap_or_default();
    let new = match to {
        Some(t) => of(t)?,
        None => fs::read(&p).map_err(|e| e.to_string())?,
    };
    Ok(history::diff(&old, &new))
}

/// 기록 id 의 내용으로 되돌린다. 지금 내용도 먼저 남기므로 되돌린 것을 다시 되돌릴 수 있다
#[tauri::command(async)]
fn history_restore(path: String, id: i64) -> Result<(), String> {
    let p = in_reports(&path)?;
    editable(&p)?;
    let h = shared_history();
    let data = h.data(&path, id)?;
    // 이력을 꺼 두었어도 남긴다. 지금 내용이 정말 남은 것을 보고서만 덮는다
    h.note(&p, "external", |_| false)?;
    let now = fs::read(&p).map_err(|e| e.to_string())?;
    if h.list(&path)?.first().map(|r| h.data(&path, r.id)).transpose()? != Some(now) {
        return Err("지금 내용을 이력에 남기지 못해 되돌리지 않았음".into());
    }
    replace_file(&p, &data)?;
    h.note(&p, "restore", |_| false).map(|_| ())
}

#[tauri::command(async)]
fn history_forget(path: String) -> Result<(), String> {
    in_reports(&path)?;
    shared_history().forget(&path)
}

/// 새 문서 만들기 — dir 은 문서 폴더 기준 상대 경로(비우면 맨 위), name 에 확장자가 없으면 kind 로 붙인다.
#[tauri::command]
fn create_doc(root: String, dir: String, name: String, kind: String, title: String, blank: Option<bool>, stamp: Option<String>) -> Result<String, String> {
    // 이름 없이 stamp(화면의 현지 시각 YYYY-MM-DD_HHMMSS)만 주면 바로 시작한 문서 — NOTE_<stamp>, 있으면 -2 … -20
    if name.trim().is_empty() {
        if let Some(st) = stamp.as_deref().filter(|s| is_stamp(s)) {
            let base = format!("{AUTO_PREFIX}{st}");
            for i in 1..=20 {
                let n = if i > 1 { format!("{base}-{i}") } else { base.clone() };
                match create_doc(root.clone(), dir.clone(), n, kind.clone(), title.clone(), blank, None) {
                    Err(e) if e.starts_with("이미 있음") && i < 20 => continue,
                    r => return r,
                }
            }
        }
    }
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return Err("파일 이름이 올바르지 않음".into());
    }
    let rel = Path::new(dir.trim().trim_matches('/'));
    if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err("폴더 경로에 .. 나 절대 경로는 쓸 수 없음".into());
    }
    let ext = if kind == "html" { "html" } else { "md" };
    let fname = if matches!(doc_kind(name), Some("md") | Some("html")) { name.to_string() } else { format!("{name}.{ext}") };
    let base = active_roots(&cfg())
        .into_iter()
        .find(|(n, _)| n == &root)
        .map(|(_, p)| p)
        .ok_or_else(|| format!("켜 둔 문서 폴더에 없음: {root}"))?;
    let folder = base.join(rel);
    let path = folder.join(&fname);
    if path.exists() {
        return Err(format!("이미 있음: {}", path.display()));
    }
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    if !within_root(&path) {
        return Err("문서 폴더 밖".into());
    }
    let body = if blank.unwrap_or(false) {
        doc_template(&fname, None)
    } else {
        let title = if title.trim().is_empty() { fname.rsplit_once('.').map(|x| x.0).unwrap_or(&fname).to_string() } else { title.trim().to_string() };
        doc_template(&fname, Some(&title))
    };
    fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// 새 문서 첫 내용. title 이 None 이면 바로 시작하는 빈 문서(제목 자리만 비워 둔다 — 목록 제목은 첫 제목을 쓰면 따라온다)
fn doc_template(fname: &str, title: Option<&str>) -> String {
    let md = fname.to_lowercase().ends_with(".md");
    match (md, title) {
        (true, Some(t)) => format!("# {t}\n\n"),
        (true, None) => "# \n\n".to_string(),
        (false, t) => {
            let head = t.map(|t| format!("<title>{t}</title>\n")).unwrap_or_default();
            let h1 = t.unwrap_or("");
            format!(
                "<!doctype html>\n<html lang=\"ko\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n{head}<style>\nbody{{max-width:900px;margin:0 auto;padding:28px 16px;font:15px/1.65 'Noto Sans CJK KR',system-ui,sans-serif}}\n</style></head><body>\n<h1>{h1}</h1>\n\n</body></html>\n"
            )
        }
    }
}

/// 바로 시작한 문서를 아무것도 안 쓰고 닫았을 때 — 내용이 빈 문서 그대로이고 딸린 그림 폴더가 없을 때만 지운다. 반환: 지웠는가
#[tauri::command]
fn discard_blank(path: String) -> Result<bool, String> {
    let p = in_reports(&path)?;
    if is_external(&p) {
        return Ok(false);
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let Ok(text) = fs::read_to_string(&p) else { return Ok(false) };
    if text != doc_template(&name, None) || assets_of(&p).is_some() {
        return Ok(false);
    }
    fs::remove_file(&p).map_err(|e| e.to_string())?;
    Ok(true)
}

/// 새 문서 대화상자의 폴더 후보(그 문서 폴더 기준, 깊이 3까지)
#[tauri::command]
fn list_dirs(root: String) -> Vec<String> {
    let conf = cfg();
    let Some((_, base)) = active_roots(&conf).into_iter().find(|(n, _)| n == &root) else { return vec![] };
    let mut out: Vec<String> = WalkDir::new(&base)
        .max_depth(3)
        .into_iter()
        .filter_entry(|e| !(e.depth() > 0 && excluded(&e.file_name().to_string_lossy(), &conf)))
        .flatten()
        .filter(|e| e.file_type().is_dir() && e.depth() > 0)
        .map(|e| platform::paths::rel_slash(e.path().strip_prefix(&base).unwrap_or(e.path())))
        .collect();
    out.sort();
    out
}

/// 설치된 글꼴 가족 이름(설정의 글꼴 고르기) — platform::fonts(fc-list, 없으면 글꼴 파일 직접 읽기). 못 구하면 빈 목록, 화면은 직접 입력도 받는다
#[tauri::command(async)]
fn list_fonts() -> Vec<String> {
    platform::fonts::families()
}

/// 편집 중 미리보기 — 저장 전 원문을 그대로 변환
#[tauri::command]
fn render_md_text(text: String) -> String {
    md_to_html(&text)
}

#[derive(Serialize)]
struct ConfigView {
    config: Config,
    default_root: String,
    config_path: String,
    defaults: Config,
}

#[tauri::command]
fn get_config() -> ConfigView {
    ConfigView {
        config: cfg(),
        default_root: default_root().to_string_lossy().into_owned(),
        config_path: config_path().to_string_lossy().into_owned(),
        defaults: Config::default(),
    }
}

/// 설정 바꾸기 — 바꾼 키만 받아 검증·저장하고 바로 적용한다.
/// 문서 폴더·제외 패턴·최대 크기가 바뀌면 목록을 다시 읽게 한다(폴더면 감시도 옮긴다).
#[tauri::command]
fn set_config(patch: serde_json::Value, app: tauri::AppHandle) -> Result<Config, String> {
    let cur = cfg();
    let next = apply_patch(&cur, &patch)?;
    let path = config_path();
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&path, serde_json::to_string_pretty(&next).unwrap()).map_err(|e| e.to_string())?;
    *config_lock().write().unwrap() = next.clone();
    if cur.plugins != next.plugins {
        if let Some(h) = app.try_state::<plugin::Host>() {
            h.replace_enabled(next.plugins.clone());
        }
    }
    if cur.plugin_settings != next.plugin_settings {
        if let Some(h) = app.try_state::<plugin::Host>() {
            h.replace_settings(next.plugin_settings.clone());
        }
    }
    let list_changed = cur.roots != next.roots
        || cur.exclude != next.exclude
        || cur.max_size_mb != next.max_size_mb
        || cur.formats != next.formats
        || cur.max_pdf_mb != next.max_pdf_mb;
    if cur.roots != next.roots {
        arm_watcher(&app);
    }
    if list_changed || (next.history && !cur.history) {
        queue_history(None);
    }
    if list_changed {
        let _ = app.emit("docs-changed", ());
    }
    Ok(next)
}

/// 설정 명령이 비어 있으면(또는 다른 OS 의 옛 'xdg-open') OS 기본 동작, 아니면 그 명령
fn run_or_default(cmd: &str, arg: &str, default: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if platform::launch::is_default_cmd(cmd) {
        default()
    } else {
        platform::launch::run_user_command(cmd, arg)
    }
}

/// '다른 앱으로 열기' 에 보일 앱(platform::apps). null = 이 OS 에서는 찾지 않음
#[tauri::command(async)]
fn list_apps(app: tauri::AppHandle, path: String, extra: Vec<String>, all: bool) -> Result<Option<Vec<platform::apps::App>>, String> {
    Ok(platform::apps::list(&app, &in_reports(&path)?, extra, all))
}

#[tauri::command(async)]
fn open_with_app(app: tauri::AppHandle, path: String, id: String) -> Result<(), String> {
    platform::apps::launch(&app, &id, &in_reports(&path)?)
}

/// how: "browser"(기본 앱) · "folder"(파일 관리자로 담긴 폴더) · "default"(시스템 기본 앱) · "custom"(사용자 지정 명령)
#[tauri::command]
fn open_with(path: String, how: String) -> Result<(), String> {
    let p = in_reports(&path)?;
    match how.as_str() {
        "browser" => run_or_default(&cfg().browser_cmd, &p.to_string_lossy(), || platform::launch::open_default(&p.to_string_lossy())),
        "folder" => {
            let c = cfg().folder_cmd;
            let dir = p.parent().unwrap_or(&p).to_string_lossy().into_owned();
            run_or_default(&c, &dir, || platform::launch::reveal(&p))
        }
        "default" => platform::launch::open_default(&p.to_string_lossy()),
        "custom" => platform::launch::run_user_command(&cfg().open_cmd, &p.to_string_lossy()),
        // 폴더 자체를 파일 관리자로(목록의 폴더 구조에서)
        "dir" if p.is_dir() => run_or_default(&cfg().folder_cmd, &p.to_string_lossy(), || platform::launch::open_default(&p.to_string_lossy())),
        "dir" => Err(format!("폴더가 아님: {}", p.display())),
        _ => Err(format!("모르는 열기 방식: {how}")),
    }
}

/// 앱 메모리 사용량 — platform::memory(본체 + 웹뷰 하위 프로세스). 반환: [(이름, kB)], 미지원 OS 는 빈 목록
#[tauri::command(async)]
fn mem_usage() -> Vec<(String, u64)> {
    platform::memory::process_tree_usage()
}

/// 문서 이름 바꾸기 — 같은 폴더 안에서 파일 이름만. 확장자를 안 쓰면 원래 확장자를 붙인다. 반환: 새 경로
#[tauri::command]
fn rename_doc(path: String, name: String) -> Result<String, String> {
    let p = in_reports(&path)?;
    let new_name = checked_new_name(&p, &name)?;
    move_doc_to(&p, p.with_file_name(&new_name))
}

/// 새 파일 이름 검사 — 확장자를 안 쓰면 원래 확장자를 붙인다
fn checked_new_name(p: &Path, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." || name.starts_with('.') {
        return Err("파일 이름이 올바르지 않음".into());
    }
    let mut new_name = name.to_string();
    if let Some(ext) = p.extension().map(|e| e.to_string_lossy().to_lowercase()) {
        if !new_name.to_lowercase().ends_with(&format!(".{ext}")) {
            new_name = format!("{new_name}.{ext}");
        }
    }
    Ok(new_name)
}

/// 이름·위치 정하기 — 다른 문서 폴더·하위 폴더로 옮기며 이름도 바꾼다(폴더가 없으면 만든다). 그림 폴더(.assets)도 함께
#[tauri::command]
fn move_doc(path: String, root: String, dir: String, name: String) -> Result<String, String> {
    let p = in_reports(&path)?;
    if is_external(&p) && !within_root(&p) {
        return Err("문서 폴더 밖 파일은 옮길 수 없음".into());
    }
    let new_name = checked_new_name(&p, &name)?;
    let rel = Path::new(dir.trim().trim_matches('/'));
    if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err("폴더 경로에 .. 나 절대 경로는 쓸 수 없음".into());
    }
    let base = active_roots(&cfg())
        .into_iter()
        .find(|(n, _)| n == &root)
        .map(|(_, p)| p)
        .ok_or_else(|| format!("켜 둔 문서 폴더에 없음: {root}"))?;
    let folder = base.join(rel);
    let np = folder.join(&new_name);
    if np != p && np.exists() {
        return Err(format!("이미 있음: {}", np.display()));
    }
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    if !within_root(&np) {
        return Err("문서 폴더 밖".into());
    }
    move_doc_to(&p, np)
}

/// 문서를 np 로 옮긴다(같은 폴더면 이름 바꾸기). 반환: 새 경로
fn move_doc_to(p: &Path, np: PathBuf) -> Result<String, String> {
    let new_name = np.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if np == p {
        return Ok(p.to_string_lossy().into_owned());
    }
    if np.exists() {
        return Err(format!("이미 있음: {}", np.display()));
    }
    // 딸린 그림 폴더(<이름>.assets) — 새 이름 폴더가 이미 있으면 아무것도 바꾸지 않고 거부
    let stem = |q: &Path| q.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (old_stem, new_stem) = (stem(&p), stem(&np));
    let old_assets = p.with_file_name(format!("{old_stem}.assets"));
    let new_assets = np.with_file_name(format!("{new_stem}.assets"));
    let move_assets = old_assets.is_dir() && editable(p).is_ok() && old_assets != new_assets;
    if move_assets && new_assets.exists() {
        return Err(format!("그림 폴더가 이미 있음: {}", new_assets.display()));
    }
    let was_external = is_external(p);
    fs::rename(p, &np).map_err(|e| e.to_string())?;
    shared_tags().moved(&p.to_string_lossy(), &np.to_string_lossy());
    shared_history().moved(&p.to_string_lossy(), &np.to_string_lossy());
    if move_assets {
        if let Err(e) = fs::rename(&old_assets, &new_assets) {
            // 문서 이름도 되돌린다
            if fs::rename(&np, p).is_ok() {
                shared_tags().moved(&np.to_string_lossy(), &p.to_string_lossy());
                shared_history().moved(&np.to_string_lossy(), &p.to_string_lossy());
            }
            return Err(format!("그림 폴더 이름을 바꾸지 못함: {e}"));
        }
        // 문서 속 그림 경로를 새 폴더 이름으로. 바꾸지 못하면 폴더는 옮겨졌으니 알리기만 한다
        if let Ok(text) = fs::read_to_string(&np) {
            let out = relink_assets(&text, &old_stem, &new_stem);
            if out != text {
                let tmp = np.with_file_name(format!(".{new_name}.letsview-tmp"));
                if fs::write(&tmp, out.as_bytes()).and_then(|_| fs::rename(&tmp, &np)).is_err() {
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("그림 폴더는 옮겼으나 문서 속 경로를 고치지 못함: {}", np.display()));
                }
                note_history(&np, "app");
            }
        }
    }
    if was_external {
        // 바뀐 이름도 계속 열 수 있게 — 허용 목록의 실제 경로를 바꾼다
        let mut ex = externals();
        ex.retain(|f| f.exists());
        if let Ok(r) = dunce::canonicalize(&np) {
            ex.insert(r);
        }
    }
    Ok(np.to_string_lossy().into_owned())
}

/// 문서 속 `<옛 이름>.assets/` 경로를 `<새 이름>.assets/` 로. 경로가 시작되는 자리(괄호·꺾쇠·따옴표·= ·공백·./ 뒤)만 바꾼다.
/// Markdown 맨 링크 `(…)` 와 공백 뒤에는 띄어쓰기·괄호가 링크를 끊지 않게 %인코딩한 이름을 쓰고, `<…>`·따옴표 안에는 그대로 쓴다.
/// 옛 이름은 그대로 쓴 것·%20 만 바꾼 것·전부 %인코딩한 것을 모두 찾는다.
fn relink_assets(text: &str, old: &str, new: &str) -> String {
    let light = |s: &str| s.replace('%', "%25").replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('<', "%3C").replace('>', "%3E");
    let mut olds = vec![old.to_string(), old.replace(' ', "%20"), urlencoding::encode(old).into_owned()];
    olds.dedup();
    let mut out = text.to_string();
    for o in &olds {
        let pat = format!("{o}.assets/");
        let mut res = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(i) = rest.find(&pat) {
            let before = &rest[..i];
            let prev = before.chars().last();
            let dot_slash = before.ends_with("./");
            let ok = dot_slash || matches!(prev, None | Some('(' | '<' | '"' | '\'' | '=' | ' ' | '\t' | '\n'));
            res.push_str(before);
            if ok {
                let p0 = if dot_slash { before[..before.len() - 2].chars().last() } else { prev };
                let raw = matches!(p0, Some('<' | '"' | '\'' | '='));
                res.push_str(&format!("{}.assets/", if raw { new.to_string() } else { light(new) }));
            } else {
                res.push_str(&pat);
            }
            rest = &rest[i + pat.len()..];
        }
        res.push_str(rest);
        out = res;
    }
    out
}

/// 문서를 시스템 휴지통으로 — 영구 삭제하지 않아 휴지통에서 되살릴 수 있다
#[tauri::command(async)]
fn trash_doc(path: String) -> Result<Option<String>, String> {
    let p = in_reports(&path)?;
    if !p.is_file() {
        return Err("문서 폴더 밖 파일".into());
    }
    let assets = assets_of(&p);
    trash::delete(&p).map_err(|e| format!("휴지통으로 옮기지 못함: {e}"))?;
    // 딸린 그림 폴더도 함께. 문서는 이미 옮겼으니 실패하면 오류 대신 경고로 돌려준다
    Ok(assets.and_then(|a| trash::delete(&a).err().map(|e| format!("그림 폴더를 휴지통으로 옮기지 못함: {} ({e})", a.display()))))
}

/// 문서(.md·.html)에 딸린 그림 폴더 `<이름>.assets` — 있을 때만
fn assets_of(p: &Path) -> Option<PathBuf> {
    editable(p).ok()?;
    let stem = p.file_stem()?.to_string_lossy();
    Some(p.with_file_name(format!("{stem}.assets"))).filter(|a| a.is_dir())
}

/// 휴지통 확인 창에 알릴 딸린 그림 폴더: (폴더 이름, 파일 수)
#[tauri::command]
fn doc_assets(path: String) -> Option<(String, usize)> {
    let a = assets_of(&in_reports(&path).ok()?)?;
    let n = WalkDir::new(&a).into_iter().flatten().filter(|e| e.file_type().is_file()).count();
    Some((a.file_name()?.to_string_lossy().into_owned(), n))
}

/// 만든 때는 넣지 않는다: 저장이 새 파일로 바꿔치기라(write_text_file·다른 편집기도) 마지막 저장 때가 나온다.
/// '파일 정보' 창에 보일 것 — 목록에 없는 것만(이름·종류·크기·수정한 때는 화면이 안다). 디스크에 저장된 파일 기준
#[derive(Serialize)]
struct FileInfo {
    size: u64,
    mtime: u64,
    readonly: bool,
    /// 링크면 가리키는 실제 파일
    target: Option<String>,
    /// 보이는 글(Markdown 기호·HTML 태그 제외)의 양. 그림이거나 읽지 못하면 없음
    text: Option<TextCount>,
    /// 딸린 그림 폴더: (이름, 파일 수, 크기 합)
    assets: Option<(String, usize, u64)>,
}

#[derive(Serialize, Debug, PartialEq)]
struct TextCount {
    chars: usize,
    /// 공백·줄바꿈을 뺀 글자 수
    solid: usize,
    words: usize,
}

fn count_text(path: &str, kind: &str) -> Option<TextCount> {
    let raw = body_text(path, kind)?;
    let t = if kind == "md" { html_to_text(&md_to_html(&raw)) } else { raw };
    let words: Vec<&str> = t.split_whitespace().collect();
    let solid = words.iter().map(|w| w.chars().count()).sum::<usize>();
    // 낱말 사이는 한 칸으로 센다 — 들여쓰기·빈 줄이 글자 수를 부풀리지 않게
    Some(TextCount { chars: solid + words.len().saturating_sub(1), solid, words: words.len() })
}

#[tauri::command(async)]
fn file_info(path: String) -> Result<FileInfo, String> {
    let p = in_reports(&path)?;
    let meta = fs::metadata(&p).map_err(|e| e.to_string())?;
    let kind = p.file_name().and_then(|n| doc_kind(&n.to_string_lossy()));
    let assets = assets_of(&p).and_then(|a| {
        let sizes: Vec<u64> = WalkDir::new(&a).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| e.metadata().map(|m| m.len()).unwrap_or(0)).collect();
        Some((a.file_name()?.to_string_lossy().into_owned(), sizes.len(), sizes.iter().sum()))
    });
    Ok(FileInfo {
        size: meta.len(),
        mtime: mtime_of(&p),
        readonly: fs::OpenOptions::new().append(true).open(&p).is_err(), // 권한 값이 아니라 실제로 쓸 수 있는지. 내용은 안 바뀐다
        target: fs::symlink_metadata(&p).ok().filter(|m| m.is_symlink()).and_then(|_| dunce::canonicalize(&p).ok()).map(|t| t.to_string_lossy().into_owned()),
        text: kind.and_then(|k| count_text(&path, k)),
        assets,
    })
}

/// 파일의 SHA-256(소문자 16진수, sha256sum 과 같은 값). 큰 PDF 도 메모리에 다 올리지 않고 나눠 읽는다
fn sha256_file(p: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let (mut f, mut h, mut buf) = (fs::File::open(p)?, Sha256::new(), vec![0u8; 256 * 1024]);
    loop {
        match f.read(&mut buf) {
            Ok(0) => return Ok(format!("{:x}", h.finalize())),
            Ok(n) => h.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// 파일 정보 창의 해시 — 큰 파일은 걸릴 수 있어 file_info 와 따로 부른다
#[tauri::command(async)]
fn file_hash(path: String) -> Result<String, String> {
    sha256_file(&in_reports(&path)?).map_err(|e| e.to_string())
}

// ── WebDAV 동기화 ────────────────────────────────────────────────────────
// 비밀번호는 시스템 키링(GNOME Keyring·macOS 키체인·Windows 자격 증명)에 '사용자@주소' 로 둔다

fn key_entry(url: &str, user: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("LetsView WebDAV", &format!("{user}@{url}")).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn sync_set_password(url: String, user: String, password: String) -> Result<(), String> {
    let e = key_entry(&url, &user)?;
    if password.is_empty() {
        let _ = e.delete_credential();
        return Ok(());
    }
    e.set_password(&password).map_err(|e| format!("키링에 저장하지 못함: {e}"))
}

#[tauri::command(async)]
fn sync_has_password(url: String, user: String) -> bool {
    key_entry(&url, &user).and_then(|e| e.get_password().map_err(|e| e.to_string())).is_ok()
}

/// 연결 시험 — password 가 비었으면 키링에 저장된 것으로. 반환: 서버 폴더가 이미 있는가
/// (없으면 인증은 된 것 — 첫 동기화 때 만든다)
#[tauri::command(async)]
fn sync_test(url: String, user: String, password: String) -> Result<bool, String> {
    let pw = if password.is_empty() { key_entry(&url, &user)?.get_password().map_err(|_| "저장된 비밀번호가 없음".to_string())? } else { password };
    match sync::Dav::new(&url, &user, &pw)?.check() {
        Ok(()) => Ok(true),
        Err(e) if e.contains("404") => Ok(false),
        Err(e) => Err(e),
    }
}

fn data_dir() -> PathBuf {
    platform::paths::data_dir()
}

static SYNC_BUSY: Mutex<()> = Mutex::new(());

// ── 동기화 주기 실행(Rust) ─────────────────────────────────────────────
// 종전에는 화면이 30 s 마다 주기를 보고 sync_now 를 불렀다 — 화면이 멈추거나 다시 불러오면 주기·마지막 시각이 흐트러졌다.
// 이제 Rust 스레드가 주기를 보고 돌린다. 화면은 저장 안 된 문서(건너뛸 것)와 시간대만 알려 주고(sync_ui_state),
// 결과는 sync-result 이벤트로 받는다(토스트·목록 다시 읽기·많은 삭제 확인은 화면).
#[derive(Default)]
struct SyncSched {
    /// 폴더 이름 → 마지막 성공 시각(unix 초). 손으로 한 동기화도 남긴다
    last: HashMap<String, u64>,
    /// 편집 중 저장 안 된 문서(절대 경로) — 동기화에서 건너뛴다
    dirty: Vec<String>,
    /// 화면의 시간대(분, UTC 기준 동쪽 +) — 충돌 사본 이름의 현지 시각
    tz_offset_min: i32,
    /// 화면이 한 번이라도 상태를 알려 줬는가(이벤트를 받을 준비) — 그 전에는 돌리지 않는다
    ui_ready: bool,
}
fn sched() -> std::sync::MutexGuard<'static, SyncSched> {
    static S: OnceLock<Mutex<SyncSched>> = OnceLock::new();
    S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}
fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
const SYNC_TICK_S: u64 = 30;

/// 화면 → Rust: 저장 안 된 문서 목록과 시간대(바뀔 때마다)
#[tauri::command]
fn sync_ui_state(dirty: Vec<String>, tz_offset_min: i32) {
    let mut s = sched();
    s.dirty = dirty;
    s.tz_offset_min = tz_offset_min.clamp(-14 * 60, 14 * 60);
    s.ui_ready = true;
}

/// unix 초 + 시간대(분) → `YYYY-MM-DD HHMM`(충돌 사본 이름 — 화면 stampNow 와 같은 모양)
fn local_stamp(secs: u64, tz_offset_min: i32) -> String {
    let t = secs as i64 + tz_offset_min as i64 * 60;
    let (days, rem) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // 날짜 ← 1970-01-01 부터 일 수 (Howard Hinnant civil_from_days)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}{:02}", rem / 3600, rem % 3600 / 60)
}

/// 주기가 지난 폴더 — 켜 둠·동기화 켬·주기 > 0, 마지막 성공에서 주기 이상 지남(한 번도 안 했으면 바로)
fn due_roots(conf: &Config, last: &HashMap<String, u64>, now: u64) -> Vec<String> {
    conf.roots
        .iter()
        .filter(|r| r.enabled)
        .filter_map(|r| r.sync.as_ref().filter(|sc| sc.enabled && sc.interval_min > 0).map(|sc| (r, sc)))
        .filter(|(r, sc)| now.saturating_sub(last.get(&r.name).copied().unwrap_or(0)) >= sc.interval_min as u64 * 60)
        .map(|(r, _)| r.name.clone())
        .collect()
}

fn start_sync_scheduler(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(SYNC_TICK_S));
        let (ready, skip, tz) = { let s = sched(); (s.ui_ready, s.dirty.clone(), s.tz_offset_min) };
        if !ready {
            continue;
        }
        let due = { let last = sched().last.clone(); due_roots(&cfg(), &last, now_secs()) };
        if due.is_empty() {
            continue;
        }
        let _ = app.emit("sync-running", true);
        for root in due {
            let r = sync_root(&root, false, &skip, &local_stamp(now_secs(), tz));
            let payload = match &r {
                Ok(rep) => serde_json::json!({ "root": root, "report": rep }),
                Err(e) => serde_json::json!({ "root": root, "error": e }),
            };
            let _ = app.emit("sync-result", payload);
        }
        let _ = app.emit("sync-running", false);
    });
}

/// 문서 폴더 하나를 지금 동기화. force = 많이 지우는 것도 진행, skip = 건너뛸 절대 경로(편집 중 저장 안 된 문서),
/// stamp = 충돌 사본 이름에 넣을 지금 시각(화면이 지역 시각으로 준다)
#[tauri::command(async)]
fn sync_now(root: String, force: bool, skip: Vec<String>, stamp: String) -> Result<sync::Report, String> {
    sync_root(&root, force, &skip, &stamp)
}

/// 동기화 한 번(손으로·주기 공통). 성공하면 그 폴더의 마지막 동기화 시각을 남긴다 — 주기 실행이 이 시각부터 센다
fn sync_root(root: &str, force: bool, skip: &[String], stamp: &str) -> Result<sync::Report, String> {
    let Ok(_busy) = SYNC_BUSY.try_lock() else { return Err("BUSY".into()) };
    let rep = sync_root_locked(root, force, skip, stamp)?;
    sched().last.insert(root.to_string(), now_secs());
    Ok(rep)
}

fn sync_root_locked(root: &str, force: bool, skip: &[String], stamp: &str) -> Result<sync::Report, String> {
    let conf = cfg();
    let r = conf.roots.iter().find(|r| r.name == root).ok_or_else(|| format!("켜 둔 문서 폴더에 없음: {root}"))?;
    let sc = r.sync.clone().ok_or("이 문서 폴더는 동기화를 쓰지 않음")?;
    let path = dunce::canonicalize(&r.path).map_err(|e| e.to_string())?;
    let pw = key_entry(&sc.url, &sc.user)?.get_password().map_err(|_| "저장된 비밀번호가 없음".to_string())?;
    let dav = sync::Dav::new(&sc.url, &sc.user, &pw)?;
    let keep = |name: &str| sync_keep(&conf, &sc, name);
    // 문서 범위는 목록과 같은 크기 상한, 폴더 전체·직접 지정은 동기화 설정의 상한
    let max = if sc.scope == "docs" { conf.max_size_mb.max(conf.max_pdf_mb) as u64 } else { sc.max_mb as u64 } * 1024 * 1024;
    let skip: std::collections::HashSet<String> =
        skip.iter().filter_map(|p| Path::new(p).strip_prefix(&path).ok().map(|x| x.to_string_lossy().replace('\\', "/"))).collect();
    let state = sync::state_path(&data_dir().join("sync"), &path, &sc.url);
    let mut rep = sync::run(&dav, &path, &state, &keep, max, &skip, force, stamp)?;
    // 태그는 문서를 맞춘 뒤에 — 새로 받은 문서에도 바로 붙는다. 실패해도 문서 동기화는 된 것
    match shared_tags().sync(&path, &dav) {
        Ok(changed) => rep.tags = changed,
        Err(e) => rep.errors.push(format!("태그: {e}")),
    }
    eprintln!(
        "[letsview] sync {root}: 올림 {} 받음 {} 로컬삭제 {} 서버삭제 {} 충돌 {} 오류 {}",
        rep.uploaded.len(), rep.downloaded.len(), rep.deleted_local.len(), rep.deleted_remote.len(), rep.conflicts.len(), rep.errors.len()
    );
    Ok(rep)
}

/// 문서 안 링크(http/https)를 설정의 브라우저 명령으로 연다 — 본문 오른쪽 클릭 메뉴
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if url.starts_with("mailto:") {
        return platform::launch::open_default(&url); // 메일 주소는 기본 메일 앱으로
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!("http(s) 주소만 열 수 있음: {url}"));
    }
    let b = cfg().browser_cmd;
    run_or_default(&b, &url, || platform::launch::open_default(&url))
}

/// 화면의 경로 처리(ui/path.js)용 — OS·구분자·홈
#[tauri::command]
fn platform_info() -> platform::Info {
    platform::info()
}

#[tauri::command]
fn initial_path() -> Option<String> {
    // 실행 인자로 받은 파일(예: `letsview ~/reports/x.html`)을 처음에 연다
    std::env::args().nth(1).map(|a| dunce::canonicalize(&a).map(|p| p.to_string_lossy().into_owned()).unwrap_or(a))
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
    let mut errs = Vec::new();
    for (name, root) in active_roots(&cfg()) {
        if let Err(e) = watcher.watch(&root, RecursiveMode::Recursive) {
            errs.push(format!("{name}: {e}"));
        }
    }
    if !errs.is_empty() {
        *w.current.lock().unwrap() = Some(watcher);
        return set(Err(errs.join("; ")));
    }
    *w.current.lock().unwrap() = Some(watcher);
    set(Ok(()));
}

/// 문서 폴더 아래 HTML·MD 가 생기거나 바뀌거나 지워지면 화면에 "docs-changed" 를 알린다(1 s 로 묶음).
/// 감시 한 묶음(1 s)에서 이보다 많이 바뀌면 경로 대신 전체 다시 읽기를 알린다
const WATCH_BATCH_MAX: usize = 300;

fn start_watch_loop(app: tauri::AppHandle, rx: mpsc::Receiver<notify::Result<notify::Event>>) {
    std::thread::spawn(move || {
        let mut pending: Option<Instant> = None;
        let mut paths: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok(ev)) => {
                    // 읽기(Access)·속성 변경은 무시한다 — 앱이 목록·미리보기를 위해 파일을 읽을 때도 이벤트가 나서,
                    // 그걸 '변경'으로 보면 읽기 → 이벤트 → 다시 읽기가 1 s 마다 되풀이됐다(11-08).
                    use notify::event::{EventKind, ModifyKind};
                    let changed = matches!(
                        ev.kind,
                        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Name(_) | ModifyKind::Any)
                    );
                    let docs: Vec<&PathBuf> = if changed {
                        ev.paths
                            .iter()
                            .filter(|p| {
                                p.file_name()
                                    .map(|n| {
                                        let n = n.to_string_lossy();
                                        !n.ends_with(".letsview-tmp") && doc_kind(&n).is_some()
                                    })
                                    .unwrap_or(false)
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    if !docs.is_empty() {
                        paths.extend(docs.into_iter().map(|p| p.to_string_lossy().into_owned()));
                        if pending.is_none() {
                            pending = Some(Instant::now());
                        }
                    }
                }
                Ok(Err(_)) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if let Some(t) = pending {
                if t.elapsed() >= Duration::from_secs(1) {
                    pending = None;
                    // 바뀐 문서 경로만 보낸다(화면은 그 항목만 다시 본다). 너무 많으면(폴더째 복사 등) 전체 다시 읽기
                    let batch = std::mem::take(&mut paths);
                    let payload = if batch.len() <= WATCH_BATCH_MAX {
                        serde_json::json!({ "paths": batch })
                    } else {
                        serde_json::json!({ "paths": null })
                    };
                    let _ = app.emit("docs-changed", &payload);
                    queue_history(payload["paths"].as_array().map(|v| v.iter().filter_map(|p| p.as_str().map(String::from)).collect()));
                    if let Some(h) = app.try_state::<plugin::Host>() {
                        let _ = h.emit_event("folder.changed", &payload);
                    }
                }
            }
        }
    });
}

/// 창 위치 파일 — 크기·최대화는 플러그인이 맡고, 위치만 직접 저장한다.
/// 장식을 끈 GTK 창에서 플러그인은 외곽 위치(안쪽보다 그림자/헤더 몫만큼 위)를 저장하고
/// 그 값을 안쪽 위치로 되살려, 켤 때마다 창이 위로 밀린다. 그래서 안쪽 위치로 저장·복원한다.
fn window_pos_path() -> PathBuf {
    config_path().with_file_name("window.json")
}

fn save_window_pos(w: &tauri::WebviewWindow) {
    if w.is_maximized().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
        return; // 최대화·최소화 중 위치는 의미 없음 — 직전 일반 위치를 유지
    }
    if let Ok(p) = w.inner_position() {
        let _ = fs::create_dir_all(config_path().parent().unwrap());
        let _ = fs::write(window_pos_path(), serde_json::json!({ "x": p.x, "y": p.y }).to_string());
    }
}

fn restore_window_pos(w: &tauri::WebviewWindow) {
    let Some(v) = fs::read_to_string(window_pos_path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
        return;
    };
    let (Some(x), Some(y)) = (v["x"].as_i64(), v["y"].as_i64()) else { return };
    let (x, y) = (x as i32, y as i32);
    // 모니터 구성이 바뀌어 화면 밖이면 되살리지 않는다(창 왼쪽 위 100 px 가 어느 모니터에든 보여야 함)
    let visible = w.available_monitors().unwrap_or_default().iter().any(|m| {
        let (mp, ms) = (m.position(), m.size());
        x + 100 > mp.x && x < mp.x + ms.width as i32 && y + 20 > mp.y && y < mp.y + ms.height as i32
    });
    if visible {
        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    }
}


/// 테마의 바탕색 — 설정이 '시스템'이면 창 관리자 테마를 따른다(app.css 의 --bg 와 같은 값)
fn theme_bg(w: &tauri::WebviewWindow) -> tauri::window::Color {
    let dark = match cfg().theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => matches!(w.theme(), Ok(tauri::Theme::Dark)),
    };
    if dark { tauri::window::Color(0x0f, 0x12, 0x16, 0xff) } else { tauri::window::Color(0xff, 0xff, 0xff, 0xff) }
}

/// 창을 보이고 저장한 자리로. 창 관리자가 뜰 때 '처음 놓기' 규칙으로 위치를 고치므로 뜬 뒤 한 번 더 놓는다
fn show_main(w: &tauri::WebviewWindow) {
    let _ = w.show();
    let _ = w.set_focus();
    restore_window_pos(w);
    let w2 = w.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(80));
        restore_window_pos(&w2);
    });
}

/// 화면 준비 완료(테마·글자·목록을 그린 뒤) — 숨겨 둔 창을 이제 보인다. 시작 때 흰 화면·검은 화면이 번쩍이던 것(11-08)
#[tauri::command]
fn app_ready(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        if !w.is_visible().unwrap_or(true) {
            show_main(&w);
        }
    }
}

/// 창 상태 저장 — 저장 안 된 문서를 버리고 끝낼 때(destroy)는 닫기 이벤트를 거치지 않아 직접 부른다
#[tauri::command]
fn save_window_state(app: tauri::AppHandle) {
    use tauri_plugin_window_state::{AppHandleExt, StateFlags};
    if let Some(w) = app.get_webview_window("main") {
        save_window_pos(&w);
    }
    let _ = app.save_window_state(StateFlags::SIZE | StateFlags::MAXIMIZED);
}

/// 화면 쪽 오류·진단을 터미널(stderr)로 — 개발용
#[tauri::command]
fn ui_log(msg: String) {
    eprintln!("[ui] {msg}");
}

/// 화면 배율 바꾸기 — 메뉴(HTML)·단축키에서 부른다. action: "in" | "out" | "reset". 반환: 새 배율
#[tauri::command]
fn zoom(action: String, app: tauri::AppHandle, z: State<Zoom>) -> f64 {
    let v = {
        let mut cur = z.0.lock().unwrap();
        *cur = match action.as_str() {
            "in" => (*cur * 1.1 * 100.0).round() / 100.0,
            "out" => (*cur / 1.1 * 100.0).round() / 100.0,
            _ => 1.0,
        }
        .clamp(0.5, 2.5);
        *cur
    };
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_zoom(v);
    }
    v
}

// ── 플러그인 ────────────────────────────────────────────────────────────────
// 본체 밖 실행 파일을 인터페이스 단위로 부른다(plugin 모듈 · docs/plugins.md). 화면은 ui/plugins.js(LVPlugins)로만 닿는다.

/// 플러그인 → 화면: 알림은 "plugin://event", 목록·상태 변화는 "plugin://changed", 로그는 stderr
struct PluginSink(tauri::AppHandle);

impl plugin::Sink for PluginSink {
    fn event(&self, plugin: &str, method: &str, params: serde_json::Value) {
        let _ = self.0.emit("plugin://event", serde_json::json!({"plugin": plugin, "method": method, "params": params}));
    }
    fn request(&self, plugin: &str, method: &str, params: serde_json::Value) -> Result<serde_json::Value, plugin::rpc::RpcError> {
        match method {
            "host/confirmIncoming" => Ok(confirm_incoming(&self.0, plugin, params)),
            _ => Err(plugin::rpc::RpcError::not_found(method)),
        }
    }
    fn log(&self, plugin: &str, line: &str) {
        eprintln!("[plugin:{plugin}] {line}");
    }
    fn changed(&self) {
        let _ = self.0.emit("plugin://changed", ());
    }
}

/// 찾을 위치(앞이 이김): LETSVIEW_PLUGINS(개발용, OS 경로 구분자로 여럿) → 데이터 폴더 plugins(사용자 설치) → 함께 배포.
/// 함께 배포 = 앱 리소스 plugins(deb: /usr/lib/LetsView/plugins) · 실행 파일 기준 ../lib/letsview/plugins(install.sh: ~/.local/lib/letsview/plugins)
fn plugin_roots(app: &tauri::AppHandle) -> Vec<(PathBuf, plugin::registry::Source)> {
    use plugin::registry::Source;
    let mut v: Vec<(PathBuf, Source)> = std::env::var_os("LETSVIEW_PLUGINS")
        .map(|s| std::env::split_paths(&s).map(|p| (p, Source::Dev)).collect())
        .unwrap_or_default();
    v.push((user_plugin_dir(), Source::User));
    let mut bundled = Vec::new();
    if let Ok(r) = app.path().resource_dir() {
        bundled.push(r.join("plugins"));
    }
    if let Some(bin) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        bundled.push(bin.join("..").join("lib").join("letsview").join("plugins"));
    }
    for b in bundled {
        let b = dunce::canonicalize(&b).unwrap_or(b);
        if !v.iter().any(|(p, _)| *p == b) {
            v.push((b, Source::Bundled));
        }
    }
    v
}

fn user_plugin_dir() -> PathBuf {
    data_dir().join("plugins")
}

// ── 받기(share-receive) ──
// 공유 창의 받기 모드가 열린 동안만 켠다(share_receive_start ~ stop). 들어오는 전송을 플러그인이 알리면(host/confirmIncoming)
// 화면(공유 창)에 묻고 답을 기다린다. 저장 폴더는 본체가 정한다(겹치면 하위 폴더 — plugin::share::receive_dir).

/// 지금 받기를 켠 플러그인과 받을 폴더
static RECEIVING: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
/// 화면의 답을 기다리는 수락 요청: 번호 → 답 보낼 곳
static INCOMING: OnceLock<Mutex<HashMap<u64, mpsc::Sender<bool>>>> = OnceLock::new();
static INCOMING_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
/// 수락 답을 기다리는 시간 — 보내는 쪽이 지치기 전에
const INCOMING_WAIT: Duration = Duration::from_secs(55);

fn confirm_incoming(app: &tauri::AppHandle, plugin: &str, p: serde_json::Value) -> serde_json::Value {
    let deny = serde_json::json!({"accept": false});
    let Some(inbox) = RECEIVING.lock().unwrap().as_ref().filter(|(id, _)| id == plugin).map(|(_, d)| d.clone()) else {
        return deny; // 받기 모드가 아니다
    };
    let rels: Vec<String> = p["items"].as_array().map(|a| a.iter().filter_map(|i| i["rel"].as_str().map(str::to_string)).collect()).unwrap_or_default();
    if rels.is_empty() {
        return deny;
    }
    let dir = plugin::share::receive_dir(&inbox, &rels);
    let id = INCOMING_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let (tx, rx) = mpsc::channel();
    INCOMING.get_or_init(Default::default).lock().unwrap().insert(id, tx);
    let _ = app.emit(
        "share://incoming",
        serde_json::json!({"reqId": id, "plugin": plugin, "from": p["from"], "items": p["items"], "totalBytes": p["totalBytes"], "skipped": p["skipped"], "dir": dir, "waitSecs": INCOMING_WAIT.as_secs()}),
    );
    if let Some(w) = app.get_webview_window("main") {
        platform::window::bring_to_front(&w);
    }
    let accept = rx.recv_timeout(INCOMING_WAIT).unwrap_or(false);
    INCOMING.get_or_init(Default::default).lock().unwrap().remove(&id);
    if !accept {
        return deny;
    }
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("받을 폴더를 만들지 못함({}): {e}", dir.display());
        return deny;
    }
    serde_json::json!({"accept": true, "dir": dir})
}

/// 공유 창의 수락 답
#[tauri::command]
fn share_incoming_answer(req_id: u64, accept: bool) {
    if let Some(tx) = INCOMING.get_or_init(Default::default).lock().unwrap().remove(&req_id) {
        let _ = tx.send(accept);
    }
}

/// 받을 폴더 기본값: 첫 문서 폴더 안 "받은 문서"
fn default_inbox(c: &Config) -> PathBuf {
    active_roots(c).first().map(|(_, p)| p.join("받은 문서")).unwrap_or_else(|| default_root().join("받은 문서"))
}

fn save_config(next: Config) -> Result<(), String> {
    let path = config_path();
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&path, serde_json::to_string_pretty(&next).unwrap()).map_err(|e| e.to_string())?;
    *config_lock().write().unwrap() = next;
    Ok(())
}

/// 받기 모드 시작 — `inbox` 를 주면 받을 폴더를 그것으로 바꿔 기억한다. 돌려주는 값: {dir, alias}(이 기기의 이름)
#[tauri::command(async)]
fn share_receive_start(id: String, inbox: Option<String>, host: State<plugin::Host>) -> Result<serde_json::Value, String> {
    if !host.providers("share-receive").iter().any(|p| p.id == id) {
        return Err(format!("{id} 는 받기를 지원하지 않거나 꺼져 있음"));
    }
    let mut c = cfg();
    if let Some(raw) = inbox.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        c.receive_inbox = expand_home(raw).to_string_lossy().into_owned();
        save_config(c.clone())?;
    }
    let dir = if c.receive_inbox.is_empty() { default_inbox(&c) } else { PathBuf::from(&c.receive_inbox) };
    fs::create_dir_all(&dir).map_err(|e| format!("받을 폴더를 만들지 못함({}): {e}", dir.display()))?;
    let dir = dunce::canonicalize(&dir).unwrap_or(dir);
    // 다른 플러그인이 받기 중이면 먼저 끈다(한 번에 하나)
    let prev = RECEIVING.lock().unwrap().take();
    if let Some((p, _)) = prev.filter(|(p, _)| *p != id) {
        let _ = host.call(&p, "share/receive.set", serde_json::json!({"enabled": false}), None);
    }
    let r = host.call(&id, "share/receive.set", serde_json::json!({"enabled": true}), None)?;
    *RECEIVING.lock().unwrap() = Some((id, dir.clone()));
    Ok(serde_json::json!({"dir": dir, "alias": r["alias"]}))
}

/// 받기 모드 끝(공유 창을 닫거나 보내기로 바꿀 때)
#[tauri::command(async)]
fn share_receive_stop(id: String, host: State<plugin::Host>) {
    {
        let mut g = RECEIVING.lock().unwrap();
        if g.as_ref().is_some_and(|(p, _)| *p == id) {
            *g = None;
        }
    }
    // 대기 중인 수락 요청은 거절로 끝낸다
    for (_, tx) in INCOMING.get_or_init(Default::default).lock().unwrap().drain() {
        let _ = tx.send(false);
    }
    if let Err(e) = host.call(&id, "share/receive.set", serde_json::json!({"enabled": false}), None) {
        eprintln!("[plugin:{id}] 받기 끄기 실패: {e}");
    }
}

fn start_plugin_host(app: &tauri::AppHandle) {
    let info = serde_json::json!({"name": "LetsView", "version": env!("CARGO_PKG_VERSION"), "locale": cfg().lang, "os": std::env::consts::OS});
    let opt = plugin::Options::new(plugin_roots(app), data_dir().join("plugin-data"), info);
    let host = plugin::Host::new(opt, std::sync::Arc::new(PluginSink(app.clone())), cfg().plugins, cfg().plugin_settings);
    app.manage(host);
    let app = app.clone();
    std::thread::spawn(move || app.state::<plugin::Host>().start_startup());
}

#[tauri::command(async)]
fn plugins_list(host: State<plugin::Host>) -> Vec<plugin::PluginInfo> {
    host.list()
}

#[tauri::command(async)]
fn plugins_rescan(host: State<plugin::Host>) -> Vec<plugin::PluginInfo> {
    host.rescan();
    host.list()
}

/// 켜고 끄기 — 설정(config.json 의 plugins)에 남기고 바로 적용
#[tauri::command(async)]
fn plugin_set_enabled(id: String, enabled: bool, host: State<plugin::Host>) -> Result<Vec<plugin::PluginInfo>, String> {
    host.set_enabled(&id, enabled)?;
    let mut next = cfg();
    next.plugins.insert(id, enabled);
    let path = config_path();
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&path, serde_json::to_string_pretty(&next).unwrap()).map_err(|e| e.to_string())?;
    *config_lock().write().unwrap() = next;
    Ok(host.list())
}

/// 창에 떨군 경로 가르기(끌어 놓기로 열기) — 각 경로의 종류: "dir"(폴더) · 문서 종류(md·html·pdf·image) · "other"
#[tauri::command(async)]
fn classify_paths(paths: Vec<String>) -> Vec<(String, String)> {
    paths
        .into_iter()
        .take(200)
        .map(|p| {
            let path = Path::new(&p);
            let kind = if path.is_dir() {
                "dir".to_string()
            } else if path.is_file() {
                path.file_name().and_then(|n| doc_kind(&n.to_string_lossy())).unwrap_or("other").to_string()
            } else {
                "other".to_string()
            };
            (p, kind)
        })
        .collect()
}

/// 화면에서 일어난 플러그인 이벤트(doc.opened·doc.activeChanged) — 검사·전달은 plugin::events. 돌려주는 값: 보낸 플러그인 수
#[tauri::command(async)]
fn plugins_emit(name: String, data: serde_json::Value, host: State<plugin::Host>) -> Result<usize, String> {
    if !matches!(name.as_str(), "doc.opened" | "doc.activeChanged") {
        return Err(format!("화면이 보낼 수 없는 이벤트: {name}"));
    }
    host.emit_event(&name, &data)
}

/// 플러그인 양식 단추 누름 — button 이 null 이면 Esc·닫기(취소). 돌려주는 값: 양식을 닫았는지
#[tauri::command(async)]
fn plugin_form_action(id: String, form_id: u64, button: Option<String>, values: serde_json::Map<String, serde_json::Value>, host: State<plugin::Host>) -> Result<bool, String> {
    host.form_action(&id, form_id, button.as_deref(), &values)
}

/// 플러그인 명령 실행(메뉴·팔레트·단축키) — 문맥은 화면이 만든다: {doc: {path, kind, title}?, selection?}.
/// 선언·조건·결과 모양 검사는 plugin::commands. 돌려주는 값: {message?, copy?}
#[tauri::command(async)]
fn plugin_command(id: String, command: String, context: serde_json::Value, host: State<plugin::Host>) -> Result<serde_json::Value, String> {
    host.run_command(&id, &command, &context, Some(std::time::Duration::from_secs(30)))
}

/// 플러그인 설정 선언과 지금 값(설정 창)
#[tauri::command(async)]
fn plugin_settings_get(id: String, host: State<plugin::Host>) -> Result<plugin::SettingsView, String> {
    host.settings(&id)
}

/// 플러그인 설정 저장 — 형식 검사는 본체가 한다(틀리면 무엇이 틀렸는지 오류로). 빈 객체 = 모두 기본값
#[tauri::command(async)]
fn plugin_settings_set(id: String, values: serde_json::Map<String, serde_json::Value>, host: State<plugin::Host>) -> Result<plugin::SettingsView, String> {
    let stored = host.set_settings(&id, &values)?;
    let mut next = cfg();
    if stored.is_empty() {
        next.plugin_settings.remove(&id);
    } else {
        next.plugin_settings.insert(id.clone(), stored);
    }
    save_config(next)?;
    host.settings(&id)
}

/// 사용자 플러그인 폴더를 만들고 파일 관리자로 연다
#[tauri::command(async)]
fn plugins_open_dir() -> Result<String, String> {
    let d = user_plugin_dir();
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    platform::launch::open_default(&d.to_string_lossy())?;
    Ok(d.to_string_lossy().into_owned())
}

#[tauri::command(async)]
fn plugin_providers(cap: String, host: State<plugin::Host>) -> Vec<plugin::PluginInfo> {
    host.providers(&cap)
}

/// 화면 → 플러그인 호출. 인터페이스 이름으로만 부른다: 그 인터페이스를 제공하는 플러그인의 `<cap>/…` 메서드만 허용
#[tauri::command(async)]
fn plugin_call(cap: String, id: String, method: String, params: serde_json::Value, host: State<plugin::Host>) -> Result<serde_json::Value, String> {
    if !method.starts_with(&format!("{cap}/")) {
        return Err(format!("{cap} 인터페이스의 메서드가 아님: {method}"));
    }
    if method == "share/send" {
        return Err("share/send 는 share_send 로 — 보낼 파일은 본체가 정한다".into());
    }
    if !host.providers(&cap).iter().any(|p| p.id == id) {
        return Err(format!("{id} 는 {cap} 를 제공하지 않거나 꺼져 있음"));
    }
    host.call(&id, &method, params, None)
}

// ── 공유(share 인터페이스, plugin::share) ──
// 보낼 파일 묶음은 본체가 문서 경로로 만든다 — 화면은 문서 경로와 받는 곳만 고른다.

fn doc_bundle(path: &str) -> Result<Vec<plugin::share::Item>, String> {
    let p = dunce::canonicalize(path).map_err(|e| format!("파일이 없음: {path} ({e})"))?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if doc_kind(&name).is_none() {
        return Err(format!("공유할 수 있는 문서가 아님: {name}"));
    }
    plugin::share::bundle(&p, assets_of(&p).as_deref())
}

/// 공유 창에 보일 묶음: [{rel, size}] + 합계
#[tauri::command(async)]
fn share_bundle(path: String) -> Result<serde_json::Value, String> {
    let items = doc_bundle(&path)?;
    let total: u64 = items.iter().map(|i| i.size).sum();
    Ok(serde_json::json!({
        "items": items.iter().map(|i| serde_json::json!({"rel": i.rel, "size": i.size})).collect::<Vec<_>>(),
        "totalBytes": total,
    }))
}

/// 보내기 — 묶음을 만들어 플러그인의 share/send 로. 돌려받는 값: {transferId, …}(진행·끝은 plugin://event)
#[tauri::command(async)]
fn share_send(id: String, target: String, value: Option<String>, path: String, note: Option<String>, host: State<plugin::Host>) -> Result<serde_json::Value, String> {
    if !host.providers("share").iter().any(|p| p.id == id) {
        return Err(format!("{id} 는 share 를 제공하지 않거나 꺼져 있음"));
    }
    let items = doc_bundle(&path)?;
    host.call(&id, "share/send", serde_json::json!({"target": target, "value": value, "items": items, "note": note}), None)
}

/// 끝낼 때 플러그인 프로세스를 정상 종료(shutdown → exit, 2 s 뒤 강제)
fn stop_plugins(app: &tauri::AppHandle) {
    if let Some(h) = app.try_state::<plugin::Host>() {
        h.stop_all();
    }
}

/// 업데이트로 끝낼 때 — 창 닫기(CloseRequested)와 Exit 를 거치지 않으므로 거기서 하던 일을 여기서
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn before_exit(app: &tauri::AppHandle) {
    save_window_state(app.clone());
    stop_plugins(app);
}

fn main() {
    let (tx, rx) = mpsc::channel();
    let mut builder = tauri::Builder::default();
    // 한 번에 하나만 — 두 번째 실행은 넘겨받은 파일을 떠 있는 창에 넘기고 바로 끝난다.
    // (두 개가 뜨면 열린 탭 기억·창 위치·설정을 서로 덮어쓰고 감시·색인·화면 프로세스가 두 벌 돈다)
    // LETSVIEW_MULTI=1 이면 건너뛴다 — 설정·저장소를 따로 둔 시험용 인스턴스를 나란히 띄울 때
    if std::env::var_os("LETSVIEW_MULTI").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            if let Some(w) = app.get_webview_window("main") {
                platform::window::bring_to_front(&w);
            }
            if let Some(a) = argv.get(1) {
                let p = Path::new(&cwd).join(a);
                let p = dunce::canonicalize(&p).unwrap_or(p);
                let _ = app.emit("open-path", p.to_string_lossy().into_owned());
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Found::default())
        // 창 크기·최대화 상태를 끌 때 저장하고 켤 때 되살린다. 위치는 직접(save/restore_window_pos).
        // 보이기·장식 상태는 저장하지 않는다 — 장식은 항상 끈 채(제목줄은 화면이 그린다)
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .build(),
        )
        .manage(Watch { tx: Mutex::new(tx), current: Mutex::new(None) })
        .manage(WatchState::default())
        .manage(Zoom(Mutex::new(1.0)))
        .register_uri_scheme_protocol("rdoc", |_ctx, request| serve_rdoc(&request))
        .setup(|app| {
            start_sync_scheduler(app.handle().clone());
            start_plugin_host(app.handle());
            // 메뉴바·제목줄·창 버튼은 화면(HTML)이 그린다 — 모든 OS 에서 같은 모양(창 장식은 tauri.conf 에서 끔)
            if let Some(w) = app.get_webview_window("main") {
                // 한글 등 입력기의 조합 중 글자를 입력칸 안에(platform::window 설명)
                platform::window::enable_ime_preedit(&w);
                // 스크롤바 등을 끄는 중엔 창 가장자리 크기 조절 커서를 띄우지 않게(platform::window 설명)
                platform::window::quiet_edge_cursor_while_dragging(&w);
                // 창 배경을 테마 색으로 — 화면이 그려지기 전 한 프레임이 비어도 흰색·검은색이 번쩍이지 않게
                let _ = w.set_background_color(Some(theme_bg(&w)));
                restore_window_pos(&w);
                // 창은 숨긴 채 만든다(tauri.conf visible:false). 화면이 준비되면 app_ready 가 보인다.
                // 준비 신호가 오지 않아도(화면 오류 등) 3 s 뒤에는 보인다
                let w2 = w.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    if !w2.is_visible().unwrap_or(true) {
                        show_main(&w2);
                    }
                });
            }
            start_history();
            start_watch_loop(app.handle().clone(), rx);
            arm_watcher(app.handle());
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { .. } = e {
                if let Some(w) = w.app_handle().get_webview_window(w.label()) {
                    save_window_pos(&w);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            update::update_check, update::update_install, update::update_restart, list_docs, edit_tags, search, render_md, save_asset, copy_asset, export_file, export_pdf, find_js, render_md_text, open_with, file_info, file_hash, history_list, history_diff, history_restore, history_forget, list_apps, open_with_app, initial_path, platform_info, watch_status,
            read_text, write_text, create_doc, discard_blank, move_doc, list_dirs, get_config, set_config, zoom, ui_log, save_window_state, open_url, mem_usage, rename_doc, trash_doc, doc_assets, sync_set_password, sync_has_password, sync_test, sync_now, app_ready, list_fonts, clipboard_text, external_doc, app_info, suggest_name, docs_at, sync_ui_state, md_page,
            plugins_list, plugins_rescan, plugin_set_enabled, plugin_settings_get, plugin_settings_set, plugin_command, plugin_form_action, plugins_emit, classify_paths, plugins_open_dir, plugin_providers, plugin_call, share_bundle, share_send, share_receive_start, share_receive_stop, share_incoming_answer
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, e| {
            if let tauri::RunEvent::Exit = e {
                stop_plugins(app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_visible_text() {
        let d = std::env::temp_dir().join(format!("lv-count-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let of = |name: &str, text: &str, kind: &str| {
            fs::write(d.join(name), text).unwrap();
            count_text(&d.join(name).to_string_lossy(), kind)
        };
        let want = Some(TextCount { chars: 8, solid: 6, words: 3 });
        assert_eq!(of("a.md", "---\ntags: [x]\n---\n# 제목\n\n**굵은** [글]\n", "md").map(|t| t.words), Some(3), "앞머리·기호 제외");
        assert_eq!(of("b.md", "# 제목\n\n\n- **굵은**   `글자`\n", "md"), want);
        assert_eq!(of("c.html", "<style>p{}</style><h1>제목</h1><p><b>굵은</b> 글자</p>", "html"), want);
        assert_eq!(of("d.md", "", "md"), Some(TextCount { chars: 0, solid: 0, words: 0 }));
        assert_eq!(of("e.png", "", "image"), None);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn html_to_text_drops_script_style_svg_and_tags() {
        let t = html_to_text("<html><style>.a{}</style><h1>제목 A</h1><svg><text>그림글자</text></svg><p>본문&amp;끝</p><script>var x</script></html>");
        assert_eq!(t, "제목 A 본문&끝");
    }

    #[test]
    fn find_script_injected_before_body_end() {
        let out = String::from_utf8(inject_find(b"<html><body><p>x</p></BODY></html>".to_vec())).unwrap();
        let i = out.find("<script>").unwrap();
        assert!(i < out.find("</BODY>").unwrap() && out.contains("lvFind"));
        let out = String::from_utf8(inject_find(b"<p>no body</p>".to_vec())).unwrap();
        assert!(out.ends_with("</script>"));
    }

    #[test]
    fn kinds_and_pdf() {
        assert_eq!(doc_kind("a.PDF"), Some("pdf"));
        assert_eq!(doc_kind("plot.Png"), Some("image"));
        assert_eq!(doc_kind("x.svg"), Some("image"));
        assert_eq!(doc_kind("data.csv"), None);
        // 실제 PDF 가 있으면 제목·쪽수·본문을 뽑아 본다(없으면 건너뜀)
        let pdf = home().join("Downloads/AGL HMI Framework_arch_0_9_2.pdf");
        if pdf.exists() {
            let (_, n) = pdf_info(&pdf);
            assert_eq!(n, Some(104));
            assert!(pdf_text(&pdf).unwrap().contains("HMI Framework"));
        }
        let c = test_config();
        assert!(apply_patch(&c, &serde_json::json!({"formats": []})).is_err());
        assert_eq!(apply_patch(&c, &serde_json::json!({"formats": ["pdf", "zip"]})).unwrap().formats, vec!["pdf"]);
    }

    #[test]
    fn fonts_config_and_list() {
        let c = test_config();
        assert_eq!((c.list_font_size, c.body_font_size), (14, 15));
        let ok = apply_patch(&c, &serde_json::json!({"list_font": "  Noto Serif CJK KR ", "body_font_size": 18})).unwrap();
        assert_eq!((ok.list_font.as_str(), ok.body_font_size), ("Noto Serif CJK KR", 18));
        assert!(apply_patch(&c, &serde_json::json!({"body_font": "x'; } body{color:red"})).is_err());
        assert!(apply_patch(&c, &serde_json::json!({"list_font_size": 9})).is_err());
        assert!(apply_patch(&c, &serde_json::json!({"body_font_size": 33})).is_err());
    }

    #[test]
    fn external_file_is_allowed_only_after_opening() {
        let dir = std::env::temp_dir().join(format!("lv_ext_{}", std::process::id()));
        fs::create_dir_all(dir.join("img")).unwrap();
        let f = dir.join("밖.md");
        fs::write(&f, "# 바깥 문서\n").unwrap();
        fs::write(dir.join("img/a.png"), b"x").unwrap();
        fs::write(dir.join("메모.txt"), b"x").unwrap();
        let other = std::env::temp_dir().join(format!("lv_ext_other_{}.md", std::process::id()));
        fs::write(&other, "x").unwrap();
        assert!(in_reports(f.to_str().unwrap()).is_err());
        let d = external_doc(f.to_string_lossy().into_owned()).unwrap();
        assert!(d.external && d.kind == "md" && d.title == "바깥 문서" && d.root.is_empty());
        assert!(in_reports(f.to_str().unwrap()).is_ok());
        assert!(under_external_dir(&dir.join("img/a.png"))); // HTML 이 쓰는 딸린 파일
        assert!(in_reports(dir.join("img/a.png").to_str().unwrap()).is_err()); // 편집·삭제는 그 파일만
        assert!(!under_external_dir(&other));
        assert!(external_doc(dir.join("메모.txt").to_string_lossy().into_owned()).is_err()); // 형식
        assert!(external_doc(dir.join("없음.md").to_string_lossy().into_owned()).is_err());
        // 이름을 바꿔도 계속 열린다
        let np = rename_doc(f.to_string_lossy().into_owned(), "새이름".into()).unwrap();
        assert!(np.ends_with("새이름.md") && in_reports(&np).is_ok());
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_file(&other);
    }

    #[test]
    fn auto_names() {
        assert!(is_auto_name("NOTE_2026-11-13_134001.md"));
        assert!(is_auto_name("NOTE_2026-11-13_134001-2.html"));
        assert!(!is_auto_name("NOTE_2026-11-13_134001-.md"), "번호 없는 -");
        assert!(!is_auto_name("NOTE_2026-11-13_1340.md"), "시각 자리 수");
        assert!(!is_auto_name("NOTE_2026-11-13_134001.pdf"), "형식");
        assert!(!is_auto_name("note_2026-11-13_134001.md"), "대소문자");
        assert!(!is_auto_name("회의록.md"));
        assert!(is_stamp("2026-11-13_134001") && !is_stamp("2026-11-13 134001"));
    }

    #[test]
    fn names_from_titles() {
        assert_eq!(name_from_title("주간 회의: 안건/정리", "md", "x"), "주간_회의_안건_정리");
        assert_eq!(name_from_title("  ..숨김  ", "md", "x"), "숨김");
        assert_eq!(name_from_title("같음", "md", "같음"), "", "지금 이름과 같으면 제안 없음");
        assert_eq!(name_from_title("NOTE_2026-11-13_134001", "md", "x"), "", "자동 이름 제목은 제안 없음");
        assert_eq!(name_from_title("", "md", "x"), "");
        assert_eq!(name_from_title(&"가".repeat(100), "md", "x").chars().count(), 80);
    }

    #[test]
    fn suggest_name_reads_title() {
        let tmp = std::env::temp_dir().join(format!("lv_sug_{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let md = tmp.join("NOTE_2026-11-13_134001.md");
        fs::write(&md, "# 새 계획 초안\n\n본문").unwrap();
        let p = md.to_string_lossy().into_owned();
        assert_eq!(suggest_name(p.clone(), None), "새_계획_초안", "파일에서 읽기");
        assert_eq!(suggest_name(p, Some("# 고친 제목".into())), "고친_제목", "편집 중인 글이 우선");
        let html = tmp.join("a.html");
        fs::write(&html, "<html><head><title>쪽 제목</title></head><body><h1>큰 제목</h1></body></html>").unwrap();
        assert_eq!(suggest_name(html.to_string_lossy().into_owned(), None), "쪽_제목", "html 은 <title> 먼저(목록 제목과 같은 규칙)");
        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn titles() {
        assert_eq!(html_title("<head><TITLE> 보고서 </TITLE>").as_deref(), Some("보고서"));
        assert_eq!(html_title("<body><h1 class=\"x\">제목 <b>굵게</b></h1>").as_deref(), Some("제목 굵게"));
        assert_eq!(md_title("앞\n# 제목 하나\n## 둘").as_deref(), Some("제목 하나"));
        assert!(excluded("a.html.bak-1", &Config::default()));
        assert_eq!(doc_kind("README.md"), Some("md"));
    }

    /// 시험 동안 문서 폴더를 바꾼다(전역) — 시험은 --test-threads=1 로 돈다
    // 문서 폴더 설정은 전역이라, 그것을 바꾸는 시험끼리 동시에 돌면 서로의 폴더를 덮는다 — 차례로 돌린다
    static ROOT_TEST: Mutex<()> = Mutex::new(());
    /// 시험용 기본 설정 — 문서 폴더를 임시 폴더로 둔다. Config::default() 의 ~/reports 는 개발 PC 에만 있어
    /// 깨끗한 환경(CI)에서 apply_patch 가 "문서 폴더 …: No such file" 로 실패했다
    fn test_config() -> Config {
        let mut c = Config::default();
        c.roots[0].path = std::env::temp_dir();
        c
    }

    fn use_root(p: &Path) -> std::sync::MutexGuard<'static, ()> {
        let g = ROOT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        config_lock().write().unwrap().roots = vec![RootEntry { name: "t".into(), path: dunce::canonicalize(p).unwrap(), enabled: true, sync: None }];
        g
    }

    #[test]
    fn history_follows_edits_and_restores() {
        let tmp = std::env::temp_dir().join(format!("letsview-test-history-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let _g = use_root(&tmp);
        let p = dunce::canonicalize(&tmp).unwrap().join("a.md");
        let path = p.to_string_lossy().into_owned();
        fs::write(&p, "처음\n").unwrap();
        note_history(&p, "external");
        for t in ["둘째 판\n", "셋째 판이다\n"] {
            write_text_file(&path, t, 0, true).unwrap();
            note_history(&p, "app");
        }
        let v = history_list(path.clone()).unwrap();
        assert_eq!((v.on, v.revs.len()), (true, 3));
        let first = v.revs[2].id;
        let d = history_diff(path.clone(), Some(first), None).unwrap();
        assert_eq!(d.lines.iter().map(|l| (l.0, l.1.as_str())).collect::<Vec<_>>(), [('-', "처음"), ('+', "셋째 판이다")]);
        fs::write(&p, "밖에서 고쳐 아직 안 남긴 글\n").unwrap();
        history_restore(path.clone(), first).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "처음\n");
        let v = history_list(path.clone()).unwrap();
        assert_eq!(v.revs.iter().map(|r| r.source.as_str()).collect::<Vec<_>>(), ["restore", "external", "app", "app", "first"]);
        history_restore(path.clone(), v.revs[1].id).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "밖에서 고쳐 아직 안 남긴 글\n", "되돌린 것을 다시 되돌림");
        // 너무 커서 못 남기는 내용은 덮지 않는다
        fs::write(&p, vec![b'x'; history::MAX_DOC as usize + 1]).unwrap();
        assert!(history_restore(path.clone(), first).is_err());
        assert_eq!(fs::metadata(&p).unwrap().len(), history::MAX_DOC + 1);
        assert!(history_list("/etc/hostname".into()).is_err(), "문서 폴더 밖");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn docs_at_matches_scan() {
        let tmp = std::env::temp_dir().join(format!("letsview-test-docsat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("a/node_modules")).unwrap();
        let _g = use_root(&tmp);
        let root = dunce::canonicalize(&tmp).unwrap();
        fs::write(root.join("a/doc.md"), "# 제목\n").unwrap();
        fs::write(root.join("a/node_modules/x.md"), "# 숨김\n").unwrap();
        fs::write(root.join("a/old.md.bak-1"), "x").unwrap();
        // 감시기는 OS 고유 구분자로 경로를 준다 — join("a/doc.md") 는 Windows 에서 '\\' 와 '/' 가 섞이므로 구성 요소로 다시 짓는다
        let at = |p: &Path| docs_at(vec![p.components().collect::<PathBuf>().to_string_lossy().into_owned()]).pop().unwrap().doc;
        let d = at(&root.join("a/doc.md")).expect("목록 대상");
        assert_eq!((d.rel.as_str(), d.title.as_str(), d.root.as_str()), ("a/doc.md", "제목", "t"));
        let listed = scan().into_iter().find(|x| x.path == d.path).expect("scan 에도");
        assert_eq!((listed.title, listed.rel, listed.mtime), (d.title.clone(), d.rel.clone(), d.mtime), "scan 과 같은 항목");
        assert!(at(&root.join("a/node_modules/x.md")).is_none(), "제외 폴더 안");
        assert!(at(&root.join("a/old.md.bak-1")).is_none(), "제외 이름");
        assert!(at(Path::new("/nonexistent/z.md")).is_none(), "문서 폴더 밖");
        fs::remove_file(root.join("a/doc.md")).unwrap();
        assert!(at(&root.join("a/doc.md")).is_none(), "지운 파일 = 목록에서 빠짐");
        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn sync_schedule() {
        // 2026-11-13 04:55:00 UTC = 13:55 KST(+540)
        assert_eq!(local_stamp(1_794_545_700, 540), "2026-11-13 1355");
        assert_eq!(local_stamp(1_794_545_700, 0), "2026-11-13 0455");
        assert_eq!(local_stamp(1_794_545_700, -300), "2026-11-12 2355", "날짜가 넘어가는 시간대");
        assert_eq!(local_stamp(951_782_400, 0), "2000-02-29 0000", "윤일");
        let mut c = test_config();
        let sc = |min: u32, on: bool| Some(SyncConf { url: "http://x/".into(), user: "u".into(), interval_min: min, enabled: on, scope: "docs".into(), extra: vec![], max_mb: 50 });
        c.roots = vec![
            RootEntry { name: "a".into(), path: "/a".into(), enabled: true, sync: sc(5, true) },
            RootEntry { name: "b".into(), path: "/b".into(), enabled: true, sync: sc(0, true) },
            RootEntry { name: "c".into(), path: "/c".into(), enabled: false, sync: sc(5, true) },
            RootEntry { name: "d".into(), path: "/d".into(), enabled: true, sync: sc(5, false) },
            RootEntry { name: "e".into(), path: "/e".into(), enabled: true, sync: None },
        ];
        let mut last = HashMap::new();
        assert_eq!(due_roots(&c, &last, 10_000), vec!["a"], "주기 0(수동)·꺼진 폴더·동기화 끔·미설정은 제외, 한 번도 안 했으면 바로");
        last.insert("a".to_string(), 10_000);
        assert!(due_roots(&c, &last, 10_000 + 299).is_empty(), "5분 전");
        assert_eq!(due_roots(&c, &last, 10_000 + 300), vec!["a"], "5분 지남");
    }

    #[test]
    fn glob_and_patch() {
        assert!(glob_match(".*", ".git") && !glob_match(".*", "a.git"));
        assert!(glob_match("*.bak*", "x.html.bak-20261008") && glob_match("NODE_modules", "node_modules"));
        assert!(glob_match("run_??", "run_01") && !glob_match("run_??", "run_1"));
        let cur = test_config();
        let c = apply_patch(&cur, &serde_json::json!({"max_size_mb": 50, "theme": "dark", "roots": [{"name": "", "path": "~", "enabled": true}]})).unwrap();
        assert_eq!((c.max_size_mb, c.theme.as_str(), c.roots[0].path.clone()), (50, "dark", dunce::canonicalize(home()).unwrap()));
        assert!(!c.roots[0].name.is_empty(), "빈 이름은 폴더 이름으로");
        // 두 번째 폴더는 홈과 다른 실제 폴더 — "/tmp" 는 Windows 에 없다
        let other = std::env::temp_dir().to_string_lossy().into_owned();
        let two = |a: &str, b: &str| serde_json::json!({"roots": [{"name": a, "path": "~", "enabled": true}, {"name": b, "path": other, "enabled": true}]});
        assert!(apply_patch(&cur, &two("x", "y")).is_ok());
        assert!(apply_patch(&cur, &two("x", "x")).is_err(), "이름 겹침");
        assert!(apply_patch(&cur, &serde_json::json!({"roots": [{"name": "a", "path": "~"}, {"name": "b", "path": "~/"}]})).is_err(), "같은 폴더");
        assert!(apply_patch(&cur, &serde_json::json!({"roots": []})).is_err(), "폴더 0개");
        // 옛 설정 옮기기
        let m: Config = serde_json::from_value(migrate(serde_json::json!({"root": "/tmp", "theme": "dark"}))).unwrap();
        assert_eq!((m.roots.len(), m.roots[0].name.as_str(), m.theme.as_str()), (1, "tmp", "dark"));
        assert!(apply_patch(&cur, &serde_json::json!({"max_size_mb": 0})).is_err());
        assert!(apply_patch(&cur, &serde_json::json!({"sort": "size"})).is_err());
        assert!(apply_patch(&cur, &serde_json::json!({"list_view": "grid"})).is_err());
        assert_eq!(apply_patch(&cur, &serde_json::json!({"list_view": "tree"})).unwrap().list_view, "tree");
        assert!(apply_patch(&cur, &serde_json::json!({"nope": 1})).is_err());
        assert!(apply_patch(&cur, &serde_json::json!({"roots": [{"name": "a", "path": "/no/such/dir"}]})).is_err());
        for (old, want) in [("code", ""), ("subl -n", "subl -n")] {
            let m: Config = serde_json::from_value(migrate(serde_json::json!({"code_cmd": old}))).unwrap();
            assert_eq!(m.open_cmd, want, "옛 편집기 명령");
        }
        let m: Config = serde_json::from_value(migrate(serde_json::json!({"open_cmd": "code"}))).unwrap();
        assert_eq!(m.open_cmd, "code", "새로 적은 것은 그대로");
        // 브라우저·폴더 명령은 비우면 OS 기본 동작(platform::launch) — 비워도 받는다
        let c = apply_patch(&cur, &serde_json::json!({"browser_cmd": "", "folder_cmd": " "})).unwrap();
        assert!(platform::launch::is_default_cmd(&c.browser_cmd) && platform::launch::is_default_cmd(&c.folder_cmd));
        assert!(platform::launch::is_default_cmd(&Config::default().browser_cmd));
        let c = apply_patch(&cur, &serde_json::json!({"exclude": [" a ", "", "b*"]})).unwrap();
        assert_eq!(c.exclude, vec!["a", "b*"]);
        // 빠진 키는 기본값
        let partial: Config = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(partial.max_size_mb, 20);
    }

    #[test]
    fn create_edit_and_guard() {
        let tmp = std::env::temp_dir().join(format!("letsview-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let _g = use_root(&tmp);
        // 새 문서: 폴더가 없으면 만들고, 확장자를 붙이고, 제목을 넣는다
        let p = create_doc("t".into(), "a/b".into(), "note".into(), "md".into(), "메모".into(), None, None).unwrap();
        assert!(Path::new(&p).ends_with("a/b/note.md"), "{p}");
        assert_eq!(fs::read_to_string(&p).unwrap(), "# 메모\n\n");
        assert!(create_doc("t".into(), "a/b".into(), "note".into(), "md".into(), "".into(), None, None).is_err(), "이미 있음");
        assert!(create_doc("t".into(), "../x".into(), "n".into(), "md".into(), "".into(), None, None).is_err(), "폴더 밖");
        assert!(create_doc("t".into(), "".into(), "a/b".into(), "md".into(), "".into(), None, None).is_err(), "이름에 /");
        assert!(create_doc("없음".into(), "".into(), "n".into(), "md".into(), "".into(), None, None).is_err(), "모르는 폴더");
        let h = create_doc("t".into(), "".into(), "page".into(), "html".into(), "".into(), None, None).unwrap();
        assert!(fs::read_to_string(&h).unwrap().contains("<meta charset=\"utf-8\">"));
        // 저장: 기준 시각이 맞으면 쓰고, 다르면 CONFLICT, force 면 덮어쓴다
        let m0 = mtime_of(Path::new(&p));
        let m1 = write_text_file(&p, "# 고침", m0, false).unwrap().1;
        assert_eq!(read_text(p.clone()).unwrap(), "# 고침");
        assert_eq!(write_text_file(&p, "x", m1 + 999, false).unwrap_err(), "CONFLICT");
        write_text_file(&p, "y", 0, true).unwrap();
        assert_eq!(read_text(p.clone()).unwrap(), "y");
        // 폴더 밖·편집 불가 형식 거부
        assert!(read_text("/etc/hostname".into()).is_err());
        fs::write(tmp.join("data.bin"), b"x").unwrap();
        assert!(read_text(tmp.join("data.bin").to_string_lossy().into()).is_err());
        assert!(!fs::read_dir(tmp.join("a/b")).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("letsview-tmp")));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sync_scope_filter() {
        let conf = Config::default();
        let mut sc = SyncConf { url: "http://x/".into(), user: "u".into(), interval_min: 0, enabled: true, scope: "docs".into(), extra: vec!["json".into()], max_mb: 50 };
        let k = |sc: &SyncConf, n: &str| sync_keep(&conf, sc, n);
        // 문서(기본): 문서 형식 + 딸린 웹 파일, 데이터·로그는 빼고, 제외 패턴은 언제나
        assert!(k(&sc, "a.md") && k(&sc, "r.html") && k(&sc, "chart.PNG") && k(&sc, "style.css") && k(&sc, "app.js") && k(&sc, "f.woff2"));
        assert!(!k(&sc, "data.json") && !k(&sc, "run.log") && !k(&sc, "bag.db3"));
        assert!(!k(&sc, ".hidden.md") && !k(&sc, "x.md.bak-1") && !k(&sc, "node_modules/") && k(&sc, "sub/"));
        // 직접 지정: 문서 + 웹 파일 + 적은 형식
        sc.scope = "custom".into();
        assert!(k(&sc, "data.json") && k(&sc, "a.md") && !k(&sc, "run.log"));
        // 폴더 전체: 제외 패턴만
        sc.scope = "all".into();
        assert!(k(&sc, "run.log") && k(&sc, "bag.db3") && k(&sc, "noext") && !k(&sc, ".git/") && !k(&sc, "x.bak2"));
    }

    #[test]
    fn sync_conf_validation() {
        let cur = test_config();
        let root = |sync: serde_json::Value| serde_json::json!({"roots": [{"name": "r", "path": "~", "enabled": true, "sync": sync}]});
        // 추가 형식은 점·공백 떼고 소문자, 이상한 글자·중복은 버림. 주소 끝에 / 를 붙인다
        let c = apply_patch(&cur, &root(serde_json::json!({"url": "https://h/dav", "user": "u", "scope": "custom", "extra": [" .JSON", "csv", "c s v", "json", ""], "max_mb": 100}))).unwrap();
        let sc = c.roots[0].sync.clone().unwrap();
        assert_eq!((sc.url.as_str(), sc.extra.clone(), sc.max_mb), ("https://h/dav/", vec!["json".to_string(), "csv".to_string()], 100));
        // 예전 설정(범위 없음)은 문서·50 MB
        let c = apply_patch(&cur, &root(serde_json::json!({"url": "https://h/", "user": "u"}))).unwrap();
        let sc = c.roots[0].sync.clone().unwrap();
        assert_eq!((sc.scope.as_str(), sc.max_mb, sc.interval_min, sc.enabled), ("docs", 50, 0, true));
        // 거부: 모르는 범위·크기 상한 범위 밖·http 아닌 주소·빈 사용자
        assert!(apply_patch(&cur, &root(serde_json::json!({"url": "https://h/", "user": "u", "scope": "x"}))).is_err());
        assert!(apply_patch(&cur, &root(serde_json::json!({"url": "https://h/", "user": "u", "max_mb": 0}))).is_err());
        assert!(apply_patch(&cur, &root(serde_json::json!({"url": "ftp://h/", "user": "u"}))).is_err());
        assert!(apply_patch(&cur, &root(serde_json::json!({"url": "https://h/", "user": " "}))).is_err());
    }

    #[test]
    fn blank_doc_move_and_discard() {
        let tmp = std::env::temp_dir().join(format!("letsview-test-blank-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let _g = use_root(&tmp);
        // 이름 없이 시각만 주면 NOTE_<시각>, 겹치면 -2
        let a = create_doc("t".into(), "".into(), "".into(), "md".into(), "".into(), Some(true), Some("2026-11-13_134001".into())).unwrap();
        let b = create_doc("t".into(), "".into(), "".into(), "md".into(), "".into(), Some(true), Some("2026-11-13_134001".into())).unwrap();
        assert!(a.ends_with("NOTE_2026-11-13_134001.md") && b.ends_with("NOTE_2026-11-13_134001-2.md"), "{a} {b}");
        assert!(create_doc("t".into(), "".into(), "".into(), "md".into(), "".into(), Some(true), Some("bad".into())).is_err(), "형식 틀린 시각");
        fs::remove_file(&a).ok();
        fs::remove_file(&b).ok();
        // 바로 시작: 제목 자리만 빈 문서
        let p = create_doc("t".into(), "".into(), "NOTE_x".into(), "md".into(), "".into(), Some(true), None).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "# \n\n");
        let h = create_doc("t".into(), "".into(), "NOTE_y".into(), "html".into(), "".into(), Some(true), None).unwrap();
        let ht = fs::read_to_string(&h).unwrap();
        assert!(ht.contains("<h1></h1>") && !ht.contains("<title>"), "빈 HTML 은 h1 이 제목");
        // 손대지 않았으면 지우고, 썼으면 남긴다
        assert!(discard_blank(h.clone()).unwrap());
        assert!(!Path::new(&h).exists());
        fs::write(&p, "# 회의\n\n내용").unwrap();
        assert!(!discard_blank(p.clone()).unwrap());
        assert!(Path::new(&p).exists());
        // 그림 폴더가 있으면 내용이 비어도 남긴다
        let q = create_doc("t".into(), "".into(), "NOTE_z".into(), "md".into(), "".into(), Some(true), None).unwrap();
        fs::create_dir_all(tmp.join("NOTE_z.assets")).unwrap();
        fs::write(tmp.join("NOTE_z.assets/a.png"), b"x").unwrap();
        assert!(!discard_blank(q.clone()).unwrap());
        // 이름·위치 정하기: 하위 폴더로 옮기며 이름 바꾸고 그림 폴더·문서 속 경로도 함께
        fs::write(&q, "# 그림\n\n![](NOTE_z.assets/a.png)\n").unwrap();
        let nq = move_doc(q.clone(), "t".into(), "회의/11월".into(), "그림 메모".into()).unwrap();
        assert!(Path::new(&nq).ends_with("회의/11월/그림 메모.md"), "{nq}");
        assert!(!Path::new(&q).exists());
        assert!(tmp.join("회의/11월/그림 메모.assets/a.png").exists());
        assert!(fs::read_to_string(&nq).unwrap().contains("그림%20메모.assets/a.png"));
        // 거부: 이미 있음·폴더 밖·모르는 문서 폴더
        assert!(move_doc(nq.clone(), "t".into(), "".into(), "NOTE_x".into()).is_err(), "이미 있음");
        assert!(move_doc(nq.clone(), "t".into(), "../x".into(), "a".into()).is_err(), "폴더 밖");
        assert!(move_doc(nq.clone(), "없음".into(), "".into(), "a".into()).is_err(), "모르는 폴더");
        // 같은 자리·같은 이름이면 그대로
        assert_eq!(move_doc(nq.clone(), "t".into(), "회의/11월".into(), "그림 메모".into()).unwrap(), nq);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rename_and_trash() {
        let tmp = std::env::temp_dir().join(format!("letsview-rn-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("a.md"), "# a").unwrap();
        fs::write(tmp.join("b.md"), "# b").unwrap();
        let _g = use_root(&tmp);
        let root = dunce::canonicalize(&tmp).unwrap();
        let a = root.join("a.md").to_string_lossy().into_owned();
        // 확장자를 안 쓰면 붙이고, 있는 이름·빈 이름·경로는 거부
        let n = rename_doc(a.clone(), "노트".into()).unwrap();
        assert!(Path::new(&n).ends_with("노트.md") && Path::new(&n).exists() && !Path::new(&a).exists(), "{n}");
        assert!(rename_doc(n.clone(), "b".into()).is_err(), "이미 있음");
        assert!(rename_doc(n.clone(), "x/y".into()).is_err(), "경로 거부");
        assert!(rename_doc(n.clone(), " ".into()).is_err(), "빈 이름");
        assert!(rename_doc("/etc/hostname".into(), "h".into()).is_err(), "폴더 밖");
        assert!(trash_doc("/etc/hostname".into()).is_err(), "폴더 밖은 휴지통도 거부");
        // 휴지통 확인 창용 딸린 그림 폴더 정보(.md·.html 만, 폴더가 있을 때만)
        fs::create_dir_all(root.join("b.assets/sub")).unwrap();
        fs::write(root.join("b.assets/a.png"), b"x").unwrap();
        fs::write(root.join("b.assets/sub/c.png"), b"x").unwrap();
        assert_eq!(doc_assets(root.join("b.md").to_string_lossy().into_owned()), Some(("b.assets".into(), 2)));
        assert_eq!(doc_assets(n.clone()), None, "그림 폴더 없음");
        // 딸린 그림 폴더도 함께 바뀌고 문서 속 경로가 고쳐진다
        fs::write(root.join("c.md"), "![x](c.assets/a.png)\n![y](<c.assets/b c.png>)\n<img src=\"./c.assets/d.png\">\nabc.assets/z 는 그대로").unwrap();
        fs::create_dir_all(root.join("c.assets")).unwrap();
        let c2 = rename_doc(root.join("c.md").to_string_lossy().into_owned(), "새 노트".into()).unwrap();
        assert!(root.join("새 노트.assets").is_dir() && !root.join("c.assets").exists());
        assert_eq!(fs::read_to_string(&c2).unwrap(), "![x](새%20노트.assets/a.png)\n![y](<새 노트.assets/b c.png>)\n<img src=\"./새 노트.assets/d.png\">\nabc.assets/z 는 그대로");
        // 되돌리기 — %20 으로 쓴 경로도 찾는다
        let c3 = rename_doc(c2, "c".into()).unwrap();
        assert_eq!(fs::read_to_string(&c3).unwrap(), "![x](c.assets/a.png)\n![y](<c.assets/b c.png>)\n<img src=\"./c.assets/d.png\">\nabc.assets/z 는 그대로");
        // 새 이름의 그림 폴더가 이미 있으면 거부하고 아무것도 안 바꾼다
        fs::create_dir_all(root.join("e.assets")).unwrap();
        assert!(rename_doc(c3.clone(), "e".into()).is_err() && Path::new(&c3).exists() && root.join("c.assets").is_dir());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn assets_saved_beside_doc_and_hidden_from_list() {
        let tmp = std::env::temp_dir().join(format!("letsview-asset-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("노트 1.md"), "# 노트").unwrap();
        fs::write(tmp.join("top.png"), b"x").unwrap();
        let _g = use_root(&tmp);
        let doc = tmp.join("노트 1.md").to_string_lossy().into_owned();
        assert_eq!(put_asset(&doc, "shot.png", b"aa").unwrap(), "노트 1.assets/shot.png");
        assert_eq!(put_asset(&doc, "shot.png", b"aa").unwrap(), "노트 1.assets/shot.png", "같은 내용이면 그대로");
        assert_eq!(put_asset(&doc, "../x/shot.png", b"bb").unwrap(), "노트 1.assets/shot-2.png", "경로는 떼고 다른 내용이면 번호");
        assert!(put_asset(&doc, "evil.sh", b"cc").is_err(), "그림만");
        assert!(put_asset(tmp.join("top.png").to_str().unwrap(), "a.png", b"dd").is_err(), "그림 문서에는 못 넣음");
        let names: Vec<String> = scan().into_iter().map(|d| d.rel).collect();
        assert!(names.contains(&"top.png".to_string()) && !names.iter().any(|n| n.contains(".assets/")), "{names:?}");
        // 띄어쓰기 든 경로는 <…> 로 넣는다 — 렌더 결과는 %20 으로 인코딩된 src
        let html = md_to_html("![a](<노트 1.assets/shot.png>)");
        assert!(html.contains(r#"src="%EB%85%B8%ED%8A%B8%201.assets/shot.png""#), "{html}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scan_and_search() {
        // 임시 문서 폴더 — HTML·MD·하위 폴더·제외 대상·목록에 안 넣는 형식
        let tmp = std::env::temp_dir().join(format!("letsview-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("sub")).unwrap();
        fs::create_dir_all(tmp.join(".hidden")).unwrap();
        fs::write(tmp.join("a.html"), "<html><head><title>첫 보고서</title></head><body><p>Markdown 과 HTML 문서 검색</p></body></html>").unwrap();
        fs::write(tmp.join("sub/b.md"), "# 둘째 노트\n\nLetsView 로 문서 검색하기").unwrap();
        fs::write(tmp.join(".hidden/c.md"), "# 숨김").unwrap();
        fs::write(tmp.join("d.bin"), "x").unwrap();
        let _g = use_root(&tmp);
        let docs = scan();
        let mut titles: Vec<&str> = docs.iter().map(|d| d.title.as_str()).collect();
        titles.sort();
        assert_eq!(titles, ["둘째 노트", "첫 보고서"], "숨김 폴더·모르는 형식은 빠진다");
        let idx = Index::in_memory();
        let hit = |q: &str| {
            let mut v: Vec<String> = search_inner(q, &idx).into_iter().map(|h| Path::new(&h.path).file_name().unwrap().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        };
        assert_eq!(hit("문서 검색"), ["a.html", "b.md"], "낱말이 모두 든 문서");
        assert_eq!(hit("letsview"), ["b.md"], "대소문자 무시");
        assert_eq!(hit("markdown html"), ["a.html"]);
        assert!(hit("없는낱말").is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    /// 색인 없이 문서를 모두 읽어 훑은 결과 — 색인 검색이 이것과 같아야 한다
    fn full_scan(texts: &[(String, String, String)], query: &str) -> Vec<(String, usize, String, Option<u32>)> {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        texts
            .iter()
            .filter(|(_, _, t)| !words.is_empty() && words.iter().all(|w| t.contains(w.as_str())))
            .map(|(p, k, t)| hit_of(p, k, t, &words[0]))
            .map(|h| (h.path, h.count, h.snippet, h.page))
            .collect()
    }
    fn all_texts() -> Vec<(String, String, String)> {
        let conf = cfg();
        let mut docs: Vec<Doc> = scan_with(&Index::in_memory());
        for d in &mut docs {
            let again = doc_for_path(Path::new(&d.path), &conf).unwrap();
            assert_eq!((&d.title, &d.info, &d.doc_tags), (&again.title, &again.info, &again.doc_tags));
        }
        docs.into_iter().map(|d| { let t = body_text(&d.path, &d.kind).unwrap_or_default().to_lowercase(); (d.path, d.kind, t) }).collect()
    }
    /// 본문에서 고루 뽑은 검색어(1~8 글자 조각, 두 조각 함께) — 난수 대신 고정 순서라 실패하면 그대로 재현된다
    fn sample_queries(texts: &[(String, String, String)], n: usize) -> Vec<String> {
        let mut x = 0x2545_f491_4f6c_dd1du64;
        let mut next = |m: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x % m.max(1) as u64) as usize };
        let full: Vec<Vec<char>> = texts.iter().filter(|t| !t.2.is_empty()).take(400).map(|t| t.2.chars().take(200_000).collect()).collect();
        let mut out = vec!["산책".into(), "the".into(), "a".into(), "없는낱말zz".into(), "  ".into()];
        while !full.is_empty() && out.len() < n {
            let mut piece = || { let t = &full[next(full.len())]; let a = next(t.len()); t[a..(a + 1 + next(8)).min(t.len())].iter().collect::<String>() };
            let q = if out.len() % 3 == 0 { format!("{} {}", piece(), piece()) } else { piece() };
            out.push(q);
        }
        out
    }
    fn hits(q: &str, i: &Index) -> Vec<(String, usize, String, Option<u32>)> {
        search_inner(q, i).into_iter().map(|h| (h.path, h.count, h.snippet, h.page)).collect()
    }

    #[test]
    fn index_search_equals_full_scan_and_follows_changes() {
        let tmp = std::env::temp_dir().join(format!("letsview-index-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("sub")).unwrap();
        for i in 0..40 {
            fs::write(tmp.join(format!("sub/{i}.md")), format!("# 문서 {i}\n봄날 산책 {} ver_{i} (#{}) İ ẞ 0.{i} 😀\n", ["독서", "여행", "요리"][i % 3], 1000 + i)).unwrap();
        }
        fs::write(tmp.join("p.html"), "<title>쪽</title><script>숨은글</script><p>산책 &amp; 독서</p>").unwrap();
        fs::write(tmp.join("bad.md"), [0x23, 0x20, 0xff, 0xfe]).unwrap(); // UTF-8 아님
        fs::write(tmp.join("산책.png"), b"x").unwrap();
        let _g = use_root(&tmp);
        let idx = Index::in_memory();
        let same = |what: &str| {
            let texts = all_texts();
            for q in sample_queries(&texts, 150) {
                assert_eq!(hits(&q, &idx), full_scan(&texts, &q), "{what}: {q:?}");
            }
        };
        same("처음");
        fs::write(tmp.join("sub/3.md"), "# 바뀐 제목\n새 본문 등산").unwrap();
        fs::remove_file(tmp.join("sub/4.md")).unwrap();
        fs::rename(tmp.join("sub/5.md"), tmp.join("옮김.md")).unwrap();
        same("바꾸고·지우고·옮긴 뒤");
        assert!(scan_with(&idx).iter().any(|d| d.title == "바뀐 제목"));
        assert!(!idx.metas().keys().any(|p| p.ends_with("4.md") && !p.ends_with("14.md") && !p.ends_with("24.md") && !p.ends_with("34.md")), "지운 문서는 색인에서도");
        // 못 읽는 폴더(빠진 디스크)·꺼 둔 폴더의 색인은 남기고, 설정에서 뺀 폴더의 것은 지운다
        let n = idx.metas().len();
        config_lock().write().unwrap().roots[0].enabled = false;
        assert!(scan_with(&idx).is_empty() && hits("산책", &idx).is_empty(), "꺼 두면 안 걸린다");
        assert_eq!(idx.metas().len(), n);
        config_lock().write().unwrap().roots.clear();
        scan_with(&idx);
        assert!(idx.metas().is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tags_follow_the_document_through_commands() {
        let tmp = std::env::temp_dir().join(format!("letsview-tagcmd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("sub")).unwrap();
        let _g = use_root(&tmp);
        let root = dunce::canonicalize(&tmp).unwrap();
        let s = |p: PathBuf| p.to_string_lossy().into_owned();
        fs::write(root.join("a.md"), "---\ntags: [초안]\n# 주석\n---\n# 제목\n본문").unwrap();
        fs::write(root.join("그림.png"), b"png").unwrap();
        let d = edit_tags(s(root.join("a.md")), vec!["보류".into()], vec![]).unwrap();
        assert_eq!((d.title.as_str(), d.tags, d.doc_tags), ("제목", vec!["보류".to_string()], vec!["초안".to_string()]));
        assert_eq!(edit_tags(s(root.join("그림.png")), vec!["#지도".into()], vec![]).unwrap().tags, ["지도"], "글이 아닌 파일도");
        assert!(edit_tags("/etc/hostname".into(), vec!["x".into()], vec![]).is_err());
        let html = md_to_html(&fs::read_to_string(root.join("a.md")).unwrap());
        assert!(html.starts_with("<h1>제목</h1>") && !html.contains("초안"), "{html}");
        let np = rename_doc(s(root.join("a.md")), "b".into()).unwrap();
        let tags_of = |p: &str| list_docs().into_iter().find(|d| d.path == p).unwrap().tags;
        assert_eq!(tags_of(&np), ["보류"], "앱에서 이름 바꾸기");
        // 앱 밖에서 옮김 — 감시기가 두 경로를 알려 준다
        let out = root.join("sub").join("c.md");
        fs::rename(&np, &out).unwrap();
        let got = docs_at(vec![np, s(out.clone())]);
        assert!(got[0].doc.is_none());
        assert_eq!(got[1].doc.as_ref().unwrap().tags, ["보류"]);
        assert_eq!(tags_of(&s(out)), ["보류"]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn broken_store_falls_back_to_reading_files() {
        let tmp = std::env::temp_dir().join(format!("letsview-broken-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("a.md"), "# 첫 문서\n봄날 산책").unwrap();
        fs::write(tmp.join("b.html"), "<title>둘째</title><p>산책 독서</p>").unwrap();
        let _g = use_root(&tmp);
        let store = index::tests::FakeStore::default();
        let idx = Index::new(store.clone());
        let titles = |i: &Index| { let mut v: Vec<String> = scan_with(i).into_iter().map(|d| d.title).collect(); v.sort(); v };
        let (list, found) = (titles(&idx), hits("산책", &idx));
        assert_eq!((list.len(), found.len()), (2, 2));
        store.broken.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(titles(&idx), list, "저장소가 고장 나도 목록은 같다");
        assert_eq!(hits("산책", &idx), found, "검색도 같다");
        let _ = fs::remove_dir_all(&tmp);
    }

    /// 실제 문서 폴더로 대조·시간 재기(읽기만 한다):
    /// LETSVIEW_BENCH_DIR=~/reports cargo test --release index_bench -- --ignored --nocapture
    #[test]
    #[ignore]
    fn index_bench() {
        let dir = PathBuf::from(std::env::var("LETSVIEW_BENCH_DIR").expect("LETSVIEW_BENCH_DIR"));
        let _g = use_root(&dir);
        let db = std::env::temp_dir().join(format!("letsview-bench-{}.sqlite3", std::process::id()));
        let conf = cfg();
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
        let texts = all_texts(); // 파일을 한 번 읽어 두어 모두 같은 조건(OS 캐시에 있음)으로 잰다
        let old_scan = || scan_with(&Index::in_memory()).len();
        let t = Instant::now(); let n = old_scan(); let old_list = ms(t);
        let t = Instant::now(); let _ = all_texts_only(&conf); let old_first = ms(t);
        let idx = Index::new(index::SqliteStore::open(&db));
        let t = Instant::now(); scan_with(&idx); let new_list0 = ms(t);
        let t = Instant::now(); hits("산책", &idx); let build = ms(t);
        drop(idx);
        let t = Instant::now(); let idx = Index::new(index::SqliteStore::open(&db)); let open = ms(t);
        let t = Instant::now(); scan_with(&idx); let new_list = ms(t);
        let t = Instant::now(); hits("산책", &idx); let new_first = ms(t);
        println!("문서 {n}개, 본문 {:.1} MB, DB {:.1} MB", texts.iter().map(|t| t.2.len()).sum::<usize>() as f64 / 1e6, fs::metadata(&db).unwrap().len() as f64 / 1e6);
        println!("목록: 제목 매번 읽기 {old_list:.0} ms | 색인 첫 회 {new_list0:.0} ms, 이후 {new_list:.0} ms (열기 {open:.1} ms)");
        println!("앱 켠 뒤 첫 검색: 전부 읽기 {old_first:.0} ms | 색인 {new_first:.0} ms (색인 처음 만들 때 {build:.0} ms)");
        for q in ["산책", "the", "e", "없는낱말zz", "산책 독서 요리"] {
            let t = Instant::now(); let a = hits(q, &idx); let new = ms(t);
            let t = Instant::now(); let _ = old_scan(); let b = full_scan(&texts, q); let old = ms(t);
            assert_eq!(a, b, "{q}");
            println!("검색 {q:<14} {:>5}건: 옛 방식 {old:.0} ms | 색인 {new:.0} ms", a.len());
        }
        let qs = sample_queries(&texts, 300);
        for q in &qs { assert_eq!(hits(q, &idx), full_scan(&texts, q), "{q:?}"); }
        println!("대조 {}개 검색어 모두 같음", qs.len());
        drop(idx);
        for e in ["", "-wal", "-shm"] { let _ = fs::remove_file(format!("{}{e}", db.display())); }
    }
    fn all_texts_only(conf: &Config) -> usize {
        scan_with(&Index::in_memory()).iter().filter(|d| conf.formats.contains(&d.kind)).filter_map(|d| body_text(&d.path, &d.kind)).map(|t| t.to_lowercase().len()).sum()
    }

    #[test]
    fn file_hash_matches_sha256sum() {
        let p = std::env::temp_dir().join(format!("lv_hash_{}", std::process::id()));
        for (data, want) in [
            (vec![], "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
            (b"abc".to_vec(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
            (vec![b'a'; 1_000_000], "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"), // 여러 번 나눠 읽는 크기
        ] {
            fs::write(&p, data).unwrap();
            assert_eq!(sha256_file(&p).unwrap(), want);
        }
        fs::remove_file(&p).unwrap();
        assert!(sha256_file(&p).is_err());
    }
}
