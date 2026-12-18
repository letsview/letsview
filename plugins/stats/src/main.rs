//! LetsView 예제 플러그인 "Stats" — 플러그인 명령(docs/plugins.md "명령")의 가장 작은 쓰임.
//!
//! - `count`: 문서 파일을 읽어 글자·단어·줄 수와 읽기 시간을 알린다(도구 메뉴·문서·목록 문맥 메뉴, Ctrl+Alt+I).
//! - `countSelection`: 문서에서 고른 글자로 같은 것을 센다(문서 문맥 메뉴, 고른 글자가 있을 때만).
//! - `folderStats`: 양식(docs/plugins.md "양식")을 열어 폴더·하위 폴더 포함을 고르게 하고, 그 폴더의 MD·HTML 을 세며
//!   진행 막대·결과를 양식 안에 보인다(도구 메뉴). 세는 동안 닫으면 멈춘다.
//!
//! 명령 결과는 `{message}` — 본체가 알림으로 보인다. HTML 은 태그·스크립트·스타일을 빼고 센다.

use letsview_plugin::{run, Ctx, Error, Plugin};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 읽을 파일 상한(이보다 크면 세지 않는다)
const MAX_FILE: u64 = 32 << 20;

#[derive(Debug, PartialEq, Default)]
struct Stats {
    chars: usize,
    no_space: usize,
    words: usize,
    lines: usize,
    /// 한중일 글자 수(읽기 시간 셈)
    cjk: usize,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0xAC00..=0xD7A3 | 0x1100..=0x11FF | 0x3130..=0x318F | 0x3040..=0x30FF | 0x4E00..=0x9FFF)
}

fn count(text: &str) -> Stats {
    Stats {
        chars: text.chars().filter(|c| *c != '\n' && *c != '\r').count(),
        no_space: text.chars().filter(|c| !c.is_whitespace()).count(),
        words: text.split_whitespace().count(),
        lines: if text.is_empty() { 0 } else { text.lines().count() },
        cjk: text.chars().filter(|c| is_cjk(*c)).count(),
    }
}

/// 읽기 시간(분) — 한중일 글자는 분당 500자, 그 밖은 분당 200단어. 둘 중 큰 쪽, 최소 1분
fn minutes(s: &Stats) -> usize {
    let other_words = s.words.saturating_sub(s.cjk / 3); // 한글 낱말(평균 3글자 안팎)은 글자로 이미 셌다
    ((s.cjk as f64 / 500.0).max(other_words as f64 / 200.0)).ceil().max(1.0) as usize
}

/// HTML → 보이는 글자(스크립트·스타일 블록·태그를 빼고 흔한 엔티티만 바꾼다)
fn html_text(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let lower = src.to_ascii_lowercase();
    let mut i = 0;
    while i < src.len() {
        let rest = &lower[i..];
        if let Some(tag) = ["<script", "<style"].iter().find(|t| rest.starts_with(**t)) {
            let close = format!("</{}", &tag[1..]);
            i = rest.find(&close).map(|j| i + j + close.len()).unwrap_or(src.len());
            i = lower[i..].find('>').map(|j| i + j + 1).unwrap_or(src.len());
            continue;
        }
        if rest.starts_with('<') {
            let block = ["<p", "<br", "<div", "<li", "<h", "<tr", "</p", "</div", "</li", "</h", "</tr"].iter().any(|t| rest.starts_with(t));
            i = rest.find('>').map(|j| i + j + 1).unwrap_or(src.len());
            out.push(if block { '\n' } else { ' ' });
            continue;
        }
        let c = src[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

fn n(v: usize) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn message(ctx: &Ctx, what: &str, s: &Stats) -> String {
    if ctx.locale() == "en" {
        format!("{what}: {} characters ({} without spaces) · {} words · {} lines · about {} min to read", n(s.chars), n(s.no_space), n(s.words), n(s.lines), minutes(s))
    } else {
        format!("{what}: 글자 {}(공백 제외 {}) · 단어 {} · 줄 {} · 읽기 약 {}분", n(s.chars), n(s.no_space), n(s.words), n(s.lines), minutes(s))
    }
}

impl Stats {
    fn add(&mut self, o: &Stats) {
        self.chars += o.chars;
        self.no_space += o.no_space;
        self.words += o.words;
        self.lines += o.lines;
        self.cjk += o.cjk;
    }
}

/// 파일 하나 읽어 세기(크면 건너뜀)
fn count_file(path: &Path, html: bool) -> std::io::Result<Stats> {
    if std::fs::metadata(path)?.len() > MAX_FILE {
        return Err(std::io::Error::other("too large"));
    }
    let raw = std::fs::read_to_string(path)?;
    Ok(count(if html { html_text(&raw) } else { raw }.trim()))
}

/// 폴더에서 셀 문서(md·markdown·html·htm) — 숨은 폴더·파일은 뺀다. 너무 많으면 상한에서 자른다
const MAX_FILES: usize = 20_000;
fn doc_files(dir: &Path, deep: bool, out: &mut Vec<(PathBuf, bool)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<_> = rd.flatten().collect();
    ents.sort_by_key(|e| e.file_name());
    for e in ents {
        if out.len() >= MAX_FILES {
            return;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            if deep {
                doc_files(&e.path(), deep, out);
            }
        } else if ft.is_file() {
            let l = name.to_lowercase();
            if l.ends_with(".md") || l.ends_with(".markdown") {
                out.push((e.path(), false));
            } else if l.ends_with(".html") || l.ends_with(".htm") {
                out.push((e.path(), true));
            }
        }
    }
}

/// 열린 폴더 통계 양식과 세는 일의 멈춤 깃발
#[derive(Default)]
struct FolderJob {
    form: Option<u64>,
    stop: Option<Arc<AtomicBool>>,
}

#[derive(Default)]
struct StatsPlugin {
    job: Arc<Mutex<FolderJob>>,
}

impl StatsPlugin {
    fn open_folder_form(&self, ctx: &Arc<Ctx>, c: &Value) -> Result<Value, Error> {
        let en = ctx.locale() == "en";
        let t = |ko: &str, e: &str| if en { e.to_string() } else { ko.to_string() };
        // 처음 폴더 = 지금 문서가 담긴 폴더
        let dir = c["doc"]["path"].as_str().and_then(|p| Path::new(p).parent()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let id = ctx.form_open(json!({
            "title": {"ko": "폴더 통계", "en": "Folder statistics"},
            "description": {"ko": "폴더의 Markdown·HTML 문서를 모두 셉니다.", "en": "Counts every Markdown and HTML document in a folder."},
            "fields": [
                {"key": "dir", "type": "folder", "title": {"ko": "폴더", "en": "Folder"}},
                {"key": "deep", "type": "bool", "title": {"ko": "하위 폴더 포함", "en": "Include subfolders"}, "default": true},
                {"key": "bar", "type": "progress", "title": "", "max": 1000},
                {"key": "out", "type": "text", "title": ""}
            ],
            "buttons": [
                {"id": "run", "title": {"ko": "세기", "en": "Count"}, "primary": true},
                {"id": "close", "title": {"ko": "닫기", "en": "Close"}, "close": true}
            ],
            "values": {"dir": dir, "out": t("폴더를 고르고 세기를 누르세요.", "Pick a folder and press Count.")}
        }))?;
        let mut j = self.job.lock().unwrap();
        j.form = Some(id);
        Ok(json!({}))
    }

    fn run_folder(&self, ctx: &Arc<Ctx>, fid: u64, vals: Map<String, Value>) {
        let en = ctx.locale() == "en";
        let dir = vals.get("dir").and_then(Value::as_str).unwrap_or("").to_string();
        if dir.is_empty() || !Path::new(&dir).is_dir() {
            return ctx.form_update(fid, json!({"error": if en { "Pick an existing folder." } else { "있는 폴더를 고르세요." }}));
        }
        let deep = vals.get("deep").and_then(Value::as_bool).unwrap_or(true);
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut j = self.job.lock().unwrap();
            if let Some(s) = j.stop.replace(stop.clone()) {
                s.store(true, Ordering::SeqCst);
            }
        }
        let (ctx, job) = (ctx.clone(), self.job.clone());
        std::thread::spawn(move || {
            ctx.form_update(fid, json!({"busy": true, "error": "", "values": {"bar": 0, "out": if en { "Looking for documents…" } else { "문서를 찾는 중…" }}}));
            let mut files = Vec::new();
            doc_files(Path::new(&dir), deep, &mut files);
            let (mut sum, mut md, mut html, mut skipped) = (Stats::default(), 0, 0, 0);
            let mut last = Instant::now();
            for (i, (p, is_html)) in files.iter().enumerate() {
                if stop.load(Ordering::SeqCst) {
                    return eprintln!("폴더 통계 멈춤");
                }
                match count_file(p, *is_html) {
                    Ok(s) => {
                        sum.add(&s);
                        if *is_html { html += 1 } else { md += 1 }
                    }
                    Err(_) => skipped += 1,
                }
                if last.elapsed() > Duration::from_millis(100) {
                    last = Instant::now();
                    let bar = (i + 1) * 1000 / files.len().max(1);
                    let msg = if en { format!("{} / {} documents", i + 1, files.len()) } else { format!("문서 {} / {}", i + 1, files.len()) };
                    ctx.form_update(fid, json!({"values": {"bar": bar, "out": msg}}));
                }
            }
            let docs = md + html;
            let out = if en {
                format!("{} documents (Markdown {md} · HTML {html}){}\n{} characters ({} without spaces) · {} words · {} lines\nabout {} min to read{}",
                    n(docs), if files.len() >= MAX_FILES { " — stopped at the limit" } else { "" }, n(sum.chars), n(sum.no_space), n(sum.words), n(sum.lines), minutes(&sum),
                    if skipped > 0 { format!("\n{skipped} skipped (too large or unreadable)") } else { String::new() })
            } else {
                format!("문서 {}개(Markdown {md} · HTML {html}){}\n글자 {}(공백 제외 {}) · 단어 {} · 줄 {}\n읽기 약 {}분{}",
                    n(docs), if files.len() >= MAX_FILES { " — 상한에서 멈춤" } else { "" }, n(sum.chars), n(sum.no_space), n(sum.words), n(sum.lines), minutes(&sum),
                    if skipped > 0 { format!("\n건너뜀 {skipped}개(너무 크거나 읽지 못함)") } else { String::new() })
            };
            ctx.form_update(fid, json!({"busy": false, "values": {"bar": 1000, "out": out}}));
            let mut j = job.lock().unwrap();
            if j.stop.as_ref().is_some_and(|s| Arc::ptr_eq(s, &stop)) {
                j.stop = None;
            }
        });
    }
}


impl Plugin for StatsPlugin {
    fn form_action(&self, ctx: &Arc<Ctx>, form_id: u64, button: Option<&str>, values: Map<String, Value>) {
        if self.job.lock().unwrap().form != Some(form_id) {
            return;
        }
        match button {
            Some("run") => self.run_folder(ctx, form_id, values),
            _ => {
                // 닫힘 — 세는 중이면 멈춘다
                let mut j = self.job.lock().unwrap();
                j.form = None;
                if let Some(s) = j.stop.take() {
                    s.store(true, Ordering::SeqCst);
                }
            }
        }
    }

    fn call(&self, ctx: &Arc<Ctx>, method: &str, params: Value) -> Result<Value, Error> {
        if method != "command/run" {
            return Err(Error::not_found(method));
        }
        let c = &params["context"];
        let en = ctx.locale() == "en";
        match params["command"].as_str() {
            Some("count") => {
                let path = c["doc"]["path"].as_str().ok_or_else(|| Error::invalid("문서 경로가 없음"))?;
                let len = std::fs::metadata(path)?.len();
                if len > MAX_FILE {
                    return Err(Error::new(format!("파일이 너무 큼: {len} B")));
                }
                let raw = std::fs::read_to_string(path)?;
                let text = if c["doc"]["kind"] == "html" { html_text(&raw) } else { raw };
                let title = c["doc"]["title"].as_str().filter(|t| !t.is_empty()).unwrap_or(if en { "Document" } else { "문서" });
                Ok(json!({"message": message(ctx, title, &count(text.trim()))}))
            }
            Some("folderStats") => self.open_folder_form(ctx, c),
            Some("countSelection") => {
                let sel = c["selection"].as_str().unwrap_or("");
                Ok(json!({"message": message(ctx, if en { "Selection" } else { "고른 글자" }, &count(sel))}))
            }
            Some(other) => Err(Error::invalid(format!("모르는 명령: {other}"))),
            None => Err(Error::invalid("command 가 없음")),
        }
    }
}

fn main() {
    run(StatsPlugin::default(), &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_mixed_text() {
        let s = count("안녕 세상\nhello world foo");
        assert_eq!(s, Stats { chars: 20, no_space: 17, words: 5, lines: 2, cjk: 4 });
        assert_eq!(minutes(&s), 1);
        assert_eq!(count(""), Stats { chars: 0, no_space: 0, words: 0, lines: 0, cjk: 0 });
        assert_eq!(minutes(&count(&"가".repeat(1200))), 3, "한글 1200자 = 약 3분");
        assert_eq!(minutes(&count(&"word ".repeat(450))), 3, "영어 450단어 = 약 3분");
    }

    #[test]
    fn html_visible_text_only() {
        let t = html_text("<html><head><style>p{color:red}</style><script>var x = '<p>';</script></head><body><h1>제목</h1><p>본문 &amp; <b>굵게</b></p></body></html>");
        assert_eq!(t.split_whitespace().collect::<Vec<_>>(), ["제목", "본문", "&", "굵게"]);
    }

    #[test]
    fn folder_walk() {
        let d = std::env::temp_dir().join(format!("lv-stats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        for (p, t) in [("a.md", "가 나"), ("sub/b.html", "<p>x y</p>"), ("c.txt", "no"), (".git/d.md", "hidden"), ("sub/e.MD", "z")] {
            std::fs::write(d.join(p), t).unwrap();
        }
        let mut v = Vec::new();
        doc_files(&d, true, &mut v);
        // 상대 경로를 '/' 로 이어 비교한다 — Windows 는 '\\' 로 표시한다
        let rel = |p: &Path| p.strip_prefix(&d).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        let names: Vec<String> = v.iter().map(|(p, h)| format!("{}:{h}", rel(p))).collect();
        assert_eq!(names, ["a.md:false", "sub/b.html:true", "sub/e.MD:false"]);
        let mut shallow = Vec::new();
        doc_files(&d, false, &mut shallow);
        assert_eq!(shallow.len(), 1);
        let s = count_file(&d.join("sub/b.html"), true).unwrap();
        assert_eq!(s.words, 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn thousands() {
        assert_eq!((n(0), n(999), n(1000), n(1234567)), ("0".into(), "999".into(), "1,000".into(), "1,234,567".into()));
    }
}
