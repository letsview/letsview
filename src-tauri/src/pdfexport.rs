//! PDF 내보내기 — 문서 하나를 인쇄용 페이지로 조립해 platform::pdf 에 넘긴다.
//!
//! - Markdown: 보기와 같은 조립(mdpage)에 인쇄용 모양([`PRINT_MD_CSS`])을 더한다. 코드 블록은 설정과 관계없이 접는다
//!   (종이에는 가로 스크롤이 없다). 도구 스크립트(Mermaid·KaTeX·highlight.js)는 앱에 든 ui/vendor 를 앱 데이터 폴더에
//!   풀어 `file://` 로 부른다 — 화면 밖 웹뷰에는 앱 주소(tauri://)가 없다.
//! - HTML: 원본 그대로, 긴 코드 줄 접기·넓은 그림 줄이기만 더한다([`PRINT_HTML_CSS`]). 원본 CSS 가 뒤에서 이긴다
//!   (접기만 !important). 문자 집합은 rdoc 제공과 같이 UTF-8 로 읽는다(meta charset 없는 보고서가 깨지지 않게).
//! - 그림: 한 쪽에 맞춰 넣는다. PDF 는 내보낼 것이 없다.

use crate::mdpage;
use crate::platform;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Markdown 인쇄 모양 — 화면 폭 제한·여백은 종이 여백이 대신하고, 표·코드·도표·그림이 쪽 경계에서 갈리지 않게,
/// 복사 단추는 숨기고, 코드 바탕색은 인쇄에도 남긴다
const PRINT_MD_CSS: &str = r#"<style>
body{max-width:none;padding:0;margin:0}
pre,pre code,pre code.hljs{white-space:pre-wrap!important;overflow-wrap:anywhere;overflow:visible!important}
pre,table,blockquote,img,svg,.lv-mermaid,.math-display{break-inside:avoid}
h1,h2,h3,h4{break-after:avoid}
.lv-copy{display:none!important}
.lv-mermaid,.math-display{overflow:visible!important}
img{cursor:auto}
*{-webkit-print-color-adjust:exact;print-color-adjust:exact}
</style>"#;

/// '화면 그대로' 의 Markdown — 화면 모양(폭 제한·여백·코드 줄 설정)을 두고 종이에 필요한 것만
const SCREEN_MD_CSS: &str = r#"<style>
pre,table,blockquote,img,svg,.lv-mermaid,.math-display{break-inside:avoid}
h1,h2,h3,h4{break-after:avoid}
.lv-copy{display:none!important}
img{cursor:auto}
*{-webkit-print-color-adjust:exact;print-color-adjust:exact}
</style>"#;

/// '화면 그대로' 의 HTML — 원본 그대로, 배경색만 남긴다
const SCREEN_HTML_CSS: &str = r#"<style>@media print{*{-webkit-print-color-adjust:exact;print-color-adjust:exact}}</style>"#;

/// HTML 인쇄 보정 — 원본 모양을 바꾸지 않는 선에서 종이 밖으로 잘리는 것만 막는다
const PRINT_HTML_CSS: &str = r#"<style>@media print{
pre,pre code{white-space:pre-wrap!important;overflow-wrap:anywhere}
img,svg{max-width:100%}
*{-webkit-print-color-adjust:exact;print-color-adjust:exact}
}</style>"#;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// 앱에 든 ui/vendor(Mermaid·KaTeX·highlight.js)를 앱 데이터 폴더에 풀어 둔 곳 — 실행마다 처음 한 번 다시 쓴다
/// (판이 바뀌어도 옛 파일을 쓰지 않게). 반환값은 `vendor/` 를 담은 폴더.
fn vendor_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    if let Some(r) = ROOT.get() {
        return Ok(r.clone());
    }
    let root = platform::paths::data_dir().join("pdf-export");
    let resolver = app.asset_resolver();
    let keys: Vec<String> = resolver.iter().map(|(k, _)| k.to_string()).filter(|k| k.trim_start_matches('/').starts_with("vendor/")).collect();
    for key in keys {
        let rel = key.trim_start_matches('/');
        if rel.split('/').any(|s| s == ".." || s.is_empty()) {
            continue;
        }
        let Some(asset) = resolver.get(key.clone()) else { continue };
        let dest = root.join(rel);
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        fs::write(&dest, &asset.bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    Ok(ROOT.get_or_init(|| root).clone())
}

/// 배치 방식 — `screen_width` 가 있으면 '화면 그대로': 그 폭(화면 문서 틀의 CSS px)으로 배치한 채 A4 본문 폭에 맞게 줄인다.
/// 화면 틀이 본문 폭보다 좁으면 늘리지 않는다(비율 1). 없으면 '종이에 맞춤'.
/// 줄이기는 인쇄 때만 `html{zoom}` — 배치 폭이 '본문 폭 ÷ 비율' = 화면 폭이 된다. GTK 인쇄 배율(set_scale)은 배치 폭을
/// 넓히지 않고 결과만 줄여 쪽의 일부만 채웠다(11-27 시험).
pub fn scale_for(screen_width: Option<u32>) -> f64 {
    match screen_width {
        Some(w) if w > 0 => (platform::pdf::A4_CONTENT_PX / f64::from(w.clamp(320, 6000))).min(1.0),
        _ => 1.0,
    }
}

/// 문서 → 인쇄 페이지. `title` 은 PDF 제목(문서 정보)이 된다.
pub fn job(app: &tauri::AppHandle, path: &str, out: &str, title: &str, labels: &mdpage::Labels, screen_width: Option<u32>) -> Result<platform::pdf::Job, String> {
    let screen = screen_width.is_some();
    let zoom = if screen { format!("<style>@media print{{html{{zoom:{:.4}}}}}</style>", scale_for(screen_width)) } else { String::new() };
    let p = crate::in_reports(path)?;
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let kind = crate::doc_kind(&name).ok_or_else(|| format!("열 수 없는 형식(HTML·Markdown·PDF·이미지만): {name}"))?;
    let out = PathBuf::from(out);
    if !out.is_absolute() || out.extension().map(|e| e.to_string_lossy().to_lowercase()) != Some("pdf".into()) {
        return Err(format!("PDF 파일로만 저장할 수 있음: {}", out.display()));
    }
    if out == p {
        return Err("원본 문서 위에 저장할 수 없음".into());
    }
    let dir = p.parent().unwrap_or(Path::new("/"));
    let base_uri = platform::pdf::file_uri(dir, true)?;
    let head = format!("<title>{}</title>", esc(title));
    let html = match kind {
        "md" => {
            let text = fs::read_to_string(&p).map_err(|e| e.to_string())?;
            let vendor = platform::pdf::file_uri(&vendor_root(app)?, false)?;
            let c = crate::cfg();
            let page = mdpage::page(&crate::md_to_html(&text), &mdpage::Opts {
                base: &base_uri,
                origin: vendor.trim_end_matches('/'),
                labels,
                body_font: &c.body_font,
                body_font_size: c.body_font_size,
                code_autodetect: c.code_autodetect,
                // 종이에 맞춤은 늘 접는다(종이에 가로 스크롤 없음), 화면 그대로는 화면 설정대로
                code_wrap: !screen || c.code_wrap,
                find_js: "",
            });
            insert_head(&page, &format!("{head}{}{zoom}", if screen { SCREEN_MD_CSS } else { PRINT_MD_CSS }))
        }
        "html" => {
            let bytes = fs::read(&p).map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&bytes);
            // 원본에 제목이 있으면 그것을 쓴다(목록 제목도 <title> 먼저)
            let has_title = text.to_ascii_lowercase().contains("<title");
            insert_head(&text, &format!("{}{}{zoom}", if has_title { "" } else { head.as_str() }, if screen { SCREEN_HTML_CSS } else { PRINT_HTML_CSS }))
        }
        "image" => format!(
            "<!doctype html><meta charset=\"utf-8\">{head}<style>body{{margin:0}}img{{display:block;margin:0 auto;max-width:100%;max-height:260mm;object-fit:contain}}</style><img src=\"{}\">",
            esc(&platform::pdf::file_uri(&p, false)?)
        ),
        _ => return Err("PDF 문서는 내보낼 것이 없음".into()),
    };
    // 남아 있던 파일이면 지운다 — 인쇄가 조용히 실패해도 옛 파일을 성공으로 보지 않게(덮어쓰기는 저장 창에서 확인받았다)
    if out.exists() {
        fs::remove_file(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    Ok(platform::pdf::Job { html, base_uri, out })
}

/// `<head>` 자리(첫 `<meta charset>` 뒤 · 없으면 `<head>` 뒤 · 그것도 없으면 맨 앞)에 끼워 넣는다
fn insert_head(page: &str, add: &str) -> String {
    let lower = page.to_ascii_lowercase();
    let at = lower
        .find("<meta charset")
        .and_then(|i| lower[i..].find('>').map(|j| i + j + 1))
        .or_else(|| lower.find("<head").and_then(|i| lower[i..].find('>').map(|j| i + j + 1)))
        .unwrap_or_else(|| if lower.starts_with("<!doctype") { lower.find('>').map(|j| j + 1).unwrap_or(0) } else { 0 });
    format!("{}{}{}", &page[..at], add, &page[at..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_goes_after_charset_or_head() {
        assert_eq!(insert_head("<!doctype html><meta charset=\"utf-8\"><body>x", "@"), "<!doctype html><meta charset=\"utf-8\">@<body>x");
        assert_eq!(insert_head("<html><HEAD><title>t</title>", "@"), "<html><HEAD>@<title>t</title>");
        assert_eq!(insert_head("<!DOCTYPE html><p>x", "@"), "<!DOCTYPE html>@<p>x");
        assert_eq!(insert_head("<p>x", "@"), "@<p>x");
    }

    #[test]
    fn screen_scale_shrinks_only() {
        assert_eq!(scale_for(None), 1.0);
        assert_eq!(scale_for(Some(500)), 1.0, "본문 폭보다 좁은 화면은 늘리지 않는다");
        let s = scale_for(Some(1376));
        assert!((s - 0.5).abs() < 0.01, "{s}");
        assert!(scale_for(Some(1)) > 0.0 && scale_for(Some(100_000)) > 0.1);
    }

    #[test]
    fn title_is_escaped() {
        assert_eq!(esc("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
    }
}
