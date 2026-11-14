//! LetsView 예제 플러그인 "Stats" — 플러그인 명령(docs/plugins.md "명령")의 가장 작은 쓰임.
//!
//! - `count`: 문서 파일을 읽어 글자·단어·줄 수와 읽기 시간을 알린다(도구 메뉴·문서·목록 문맥 메뉴, Ctrl+Alt+I).
//! - `countSelection`: 문서에서 고른 글자로 같은 것을 센다(문서 문맥 메뉴, 고른 글자가 있을 때만).
//!
//! 결과는 `{message}` 하나 — 본체가 알림으로 보인다. HTML 은 태그·스크립트·스타일을 빼고 센다.

use letsview_plugin::{run, Ctx, Error, Plugin};
use serde_json::{json, Value};
use std::sync::Arc;

/// 읽을 파일 상한(이보다 크면 세지 않는다)
const MAX_FILE: u64 = 32 << 20;

#[derive(Debug, PartialEq)]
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

struct StatsPlugin;

impl Plugin for StatsPlugin {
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
    run(StatsPlugin, &[])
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
    fn thousands() {
        assert_eq!((n(0), n(999), n(1000), n(1234567)), ("0".into(), "999".into(), "1,000".into(), "1,234,567".into()));
    }
}
