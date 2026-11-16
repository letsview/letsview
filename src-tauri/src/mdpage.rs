//! Markdown 보기 페이지 조립 — 본문(render_md·render_md_text 결과)에 문서 CSS·글꼴·깨진 그림 표시·그림 크게 보기·
//! mermaid·KaTeX·highlight.js(본문에 해당 블록이 있을 때만)·문서 안 찾기 스크립트를 붙인다.
//! 화면은 이 페이지를 srcdoc 틀에 넣는다(앱과 같은 출처라 앱에 든 ui/vendor 를 `<origin>/vendor/…` 로 부른다).
//! 편집 미리보기는 처음 한 번 이 페이지를 넣고, 그다음은 #lvmd 본문만 바꿔 끼운 뒤 __lvMer·__lvKatex·__lvHljs 를 다시 부른다.
//! 조각 문자열은 종전 화면(app.js mdPage) 출력과 바이트 단위로 같다(옮길 때 대조).

/// 화면 언어로 옮긴 문구(언어 설정 'system' 은 화면만 안다)
#[derive(serde::Deserialize, Default)]
pub struct Labels {
    pub broken: String,
    pub mermaid_load: String,
    pub mermaid_error: String,
    pub copy: String,
}

pub struct Opts<'a> {
    /// 상대 링크·그림이 풀릴 문서 폴더 주소(<base>), 빈 문자열이면 넣지 않는다
    pub base: &'a str,
    /// 앱 출처(location.origin) — vendor 스크립트 주소
    pub origin: &'a str,
    pub labels: &'a Labels,
    /// 설정 '본문 글꼴'(빈 문자열 = 기본)·크기(px)
    pub body_font: &'a str,
    pub body_font_size: u32,
    /// 언어를 적지 않은 코드 블록도 짐작해 칠하기
    pub code_autodetect: bool,
    /// 코드 블록 긴 줄을 블록 폭에서 접어 보이기(끄면 가로 스크롤)
    pub code_wrap: bool,
    /// 문서 안 찾기 스크립트
    pub find_js: &'a str,
}

/// 기본 문서 모양
const MD_CSS: &str = r####"<style>
:focus,:focus-visible{outline:none}
body{margin:0;padding:24px 28px;font:15px/1.65 'Noto Sans CJK KR','Malgun Gothic',system-ui,sans-serif;color:#1d232b;background:#fff;max-width:980px}
img{max-width:100%;height:auto;cursor:zoom-in}a img{cursor:pointer}/* 그림 크게 보기는 앱 창 전체(#lightbox)에서 */.lv-broken{display:inline-block;margin:4px 0;padding:6px 10px;border:1px dashed currentColor;border-radius:4px;opacity:.65;font-size:.88em;overflow-wrap:anywhere} /* 넓은 그림은 본문 폭에 맞춰 줄인다 · 못 찾은 그림 자리 */
h1{font-size:1.6em;border-bottom:1px solid #d9dee5;padding-bottom:6px}h2{font-size:1.2em;border-bottom:1px solid #d9dee5;padding-bottom:4px;margin-top:28px}h3{font-size:1em} /* GitHub 처럼 제목 1·2 에 밑줄 */
table{border-collapse:collapse;margin:8px 0;font-size:.93em}th,td{border:1px solid #d9dee5;padding:5px 8px;vertical-align:top}th{background:#f6f8fa}
code{font-family:ui-monospace,monospace;font-size:.9em;background:#f3f5f8;padding:1px 4px;border-radius:3px}
pre{background:#f3f5f8;border:1px solid #d9dee5;border-radius:6px;padding:10px 12px;overflow:auto}pre code{background:none;padding:0}
blockquote{border-left:3px solid #d9dee5;margin:8px 0;padding:2px 12px;color:#5d6773}a{color:#1d6fd1}
</style>"####;

/// mermaid 도표 자리
const MERMAID_CSS: &str = r####"<style>.lv-mermaid{margin:14px 0;text-align:center;overflow-x:auto}.lv-mermaid svg{max-width:100%;height:auto}
.lv-merr{color:#cf222e;font-size:13px;text-align:left;margin-bottom:4px}.lv-mermaid.err pre{text-align:left}</style>"####;

/// mermaid 그리기(@@ORIGIN@@·"@@L_MERLOAD@@"·"@@L_MERERR@@")
const MERMAID_RUN: &str = r####"<script src="@@ORIGIN@@/vendor/mermaid.min.js"></script><script>(function(){
var inited=false,n=0,C={};
window.__lvMer=function(root){
var blocks=root.querySelectorAll('pre > code.language-mermaid');
if(!blocks.length)return;
if(!window.mermaid){blocks.forEach(function(c){c.parentNode.insertAdjacentHTML('beforebegin','<div class="lv-merr">'+"@@L_MERLOAD@@"+'</div>');});return;}
if(!inited){inited=true;mermaid.initialize({startOnLoad:false,securityLevel:'strict',theme:'default',suppressErrorRendering:true,fontFamily:"'Noto Sans CJK KR','Malgun Gothic',system-ui,sans-serif"});}
blocks.forEach(function(code){
var pre=code.parentNode,src=code.textContent,box=document.createElement('div');box.className='lv-mermaid';pre.replaceWith(box);
if(C[src]){box.innerHTML=C[src];return;}
mermaid.render('lvm'+(n++)+'_'+Date.now(),src).then(function(r){C[src]=r.svg;box.innerHTML=r.svg;}).catch(function(e){
box.className='lv-mermaid err';var m=document.createElement('div');m.className='lv-merr';
m.textContent="@@L_MERERR@@"+': '+String(e&&e.message||e).split('\n')[0];
var p=document.createElement('pre');var c=document.createElement('code');c.textContent=src;p.appendChild(c);box.replaceChildren(m,p);});});};
__lvMer(document);
})();</script>"####;

/// KaTeX 모양
const KATEX_HEAD: &str = r####"<link rel="stylesheet" href="@@ORIGIN@@/vendor/katex/katex.min.css"><style>.math-display{display:block;margin:12px 0;overflow-x:auto;overflow-y:hidden}</style>"####;

/// KaTeX 그리기
const KATEX_RUN: &str = r####"<script src="@@ORIGIN@@/vendor/katex/katex.min.js"></script><script>
window.__lvKatex=function(root){if(!window.katex)return;
root.querySelectorAll('span.math').forEach(function(el){
try{katex.render(el.textContent,el,{displayMode:el.classList.contains('math-display'),throwOnError:false,output:'html'});}catch(e){el.title=String(e);}
});};__lvKatex(document);</script>"####;

/// 코드 색칠 모양·복사 단추
const HLJS_HEAD: &str = r####"<link rel="stylesheet" href="@@ORIGIN@@/vendor/hljs/github.min.css"><style>.lv-pre{position:relative}pre code.hljs{background:transparent;padding:0}
.lv-copy{position:absolute;top:6px;right:6px;padding:2px 8px;font:12px system-ui,sans-serif;color:#5d6773;background:#fff;border:1px solid #d9dee5;border-radius:5px;cursor:pointer;opacity:0;transition:opacity .12s}
.lv-pre:hover .lv-copy,.lv-copy:focus{opacity:1}.lv-copy:hover{color:#1d232b;border-color:#1d6fd1}</style>"####;

/// 코드 색칠·복사 단추(@@AUTO@@·"@@L_COPY@@") — 단추는 pre 밖 감싸개(.lv-pre)에 붙인다:
/// pre 는 가로로 스크롤되므로 그 안에 두면 스크롤할 때 단추가 함께 밀려간다(11-16). 다시 불려도 감싸개가 있으면 건너뛴다
const HLJS_RUN: &str = r####"<script src="@@ORIGIN@@/vendor/hljs/highlight.min.js"></script><script>(function(){
var auto=@@AUTO@@,label="@@L_COPY@@";
window.__lvHljs=function(root){root.querySelectorAll('pre > code').forEach(function(c){
if(c.classList.contains('language-mermaid'))return;
var m=/language-([\w+#.-]+)/.exec(c.className);
if(window.hljs){if(m){if(hljs.getLanguage(m[1]))hljs.highlightElement(c);}else if(auto){hljs.highlightElement(c);}}
var pre=c.parentNode;if(pre.parentNode&&pre.parentNode.classList&&pre.parentNode.classList.contains('lv-pre'))return;
var w=document.createElement('div');w.className='lv-pre';pre.parentNode.insertBefore(w,pre);w.appendChild(pre);
var b=document.createElement('button');b.className='lv-copy';b.type='button';b.textContent=label;
b.onclick=function(){parent.postMessage({lvCopy:c.textContent},'*');};w.appendChild(b);
});};__lvHljs(document);})();</script>"####;

/// 그림 누르면 앱에 크게 보기 요청
const LIGHTBOX_JS: &str = r####"<script>document.addEventListener('click',function(e){var i=e.target;if(i.tagName!=='IMG'||i.closest('a[href]')||e.button!==0||!i.naturalWidth)return;e.preventDefault();
var r=i.getBoundingClientRect();parent.postMessage({lvZoom:1,src:i.currentSrc||i.src,alt:i.alt,w:i.naturalWidth,h:i.naturalHeight,x:r.left,y:r.top,rw:r.width,rh:r.height},'*');});</script>"####;

/// 못 찾은 그림 → 설명·경로 자리("@@L_BROKEN@@")
const BROKEN_IMG_JS: &str = r####"<script>(function(){var L="@@L_BROKEN@@";function b(i){if(i.dataset.lvBroken||!i.getAttribute('src'))return;i.dataset.lvBroken=1;var s=document.createElement('span');s.className='lv-broken';s.textContent=L+': '+(i.alt?i.alt+' — ':'')+(function(u){try{return decodeURIComponent(u)}catch(_){return u}})(i.getAttribute('src'));i.replaceWith(s);}
document.addEventListener('error',function(e){if(e.target.tagName==='IMG')b(e.target)},true);document.addEventListener('DOMContentLoaded',function(){for(var i of [].slice.call(document.images))if(i.complete&&!i.naturalWidth)b(i)})})()</script>"####;

fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// 설정 글꼴 이름 → CSS font-family(뒤에 한글 기본 글꼴들)
fn css_font(name: &str) -> String {
    format!("\"{name}\",'Noto Sans CJK KR','Malgun Gothic',system-ui,sans-serif")
}

pub fn has_mermaid(body: &str) -> bool {
    body.contains("class=\"language-mermaid\"")
}
pub fn has_math(body: &str) -> bool {
    body.contains("class=\"math math-")
}
pub fn has_code(body: &str) -> bool {
    body.contains("<pre><code")
}

/// 본문 → 완성 페이지
pub fn page(body: &str, o: &Opts) -> String {
    let (mer, math, code) = (has_mermaid(body), has_math(body), has_code(body));
    let origin = |s: &str| s.replace("@@ORIGIN@@", o.origin);
    let mut p = String::with_capacity(body.len() + 8 * 1024);
    p.push_str("<!doctype html><meta charset=\"utf-8\">");
    if !o.base.is_empty() {
        p.push_str(&format!("<base href=\"{}\">", o.base));
    }
    p.push_str(MD_CSS);
    p.push_str(&BROKEN_IMG_JS.replace("\"@@L_BROKEN@@\"", &js_str(&o.labels.broken)));
    p.push_str(LIGHTBOX_JS);
    let family = if o.body_font.is_empty() { String::new() } else { format!("font-family:{};", css_font(o.body_font)) };
    p.push_str(&format!("<style>body{{{family}font-size:{}px}}</style>", if o.body_font_size == 0 { 15 } else { o.body_font_size }));
    if o.code_wrap {
        // 코드 색칠 CSS(pre code.hljs)보다 뒤·강하게 — 띄어쓰기 없는 긴 낱말도 블록 폭에서 접는다
        p.push_str("<style>pre,pre code,pre code.hljs{white-space:pre-wrap!important;overflow-wrap:anywhere}</style>");
    }
    if mer {
        p.push_str(MERMAID_CSS);
    }
    if math {
        p.push_str(&origin(KATEX_HEAD));
    }
    if code {
        p.push_str(&origin(HLJS_HEAD));
    }
    p.push_str("<body><div id=\"lvmd\">");
    p.push_str(body);
    p.push_str("</div>");
    if mer {
        p.push_str(&origin(MERMAID_RUN).replace("\"@@L_MERLOAD@@\"", &js_str(&o.labels.mermaid_load)).replace("\"@@L_MERERR@@\"", &js_str(&o.labels.mermaid_error)));
    }
    if math {
        p.push_str(&origin(KATEX_RUN));
    }
    if code {
        p.push_str(&origin(HLJS_RUN).replace("@@AUTO@@", if o.code_autodetect { "true" } else { "false" }).replace("\"@@L_COPY@@\"", &js_str(&o.labels.copy)));
    }
    p.push_str("<script>");
    p.push_str(o.find_js);
    p.push_str("</script></body>");
    p
}


#[cfg(test)]
mod tests {
    use super::*;

    fn opts<'a>(labels: &'a Labels, font: &'a str, auto: bool) -> Opts<'a> {
        Opts { base: "rdoc://localhost/d/", origin: "http://o", labels, body_font: font, body_font_size: 18, code_autodetect: auto, code_wrap: false, find_js: "/*F*/" }
    }

    #[test]
    fn code_wrap_option() {
        let l = Labels { broken: "b".into(), mermaid_load: "m".into(), mermaid_error: "e".into(), copy: "c".into() };
        let md = "<pre><code>a</code></pre>";
        assert!(!page(md, &opts(&l, "", false)).contains("pre-wrap"), "기본 = 가로 스크롤");
        let mut o = opts(&l, "", false);
        o.code_wrap = true;
        assert!(page(md, &o).contains("white-space:pre-wrap!important"));
    }

    #[test]
    fn page_parts() {
        let l = Labels { broken: "그림 \"없음\"".into(), mermaid_load: "못 읽음".into(), mermaid_error: "오류".into(), copy: "복사".into() };
        let plain = page("<p>a</p>", &opts(&l, "", false));
        assert!(plain.starts_with("<!doctype html><meta charset=\"utf-8\"><base href=\"rdoc://localhost/d/\"><style>"));
        assert!(plain.contains("<div id=\"lvmd\"><p>a</p></div>") && plain.ends_with("<script>/*F*/</script></body>"));
        assert!(plain.contains(r#"var L="그림 \"없음\"";"#), "문구는 JS 문자열로 이스케이프");
        assert!(plain.contains("<style>body{font-size:18px}</style>"), "글꼴 이름 없으면 크기만");
        assert!(!plain.contains("/vendor/"), "도표·수식·코드 없으면 라이브러리 안 부름");
        let rich = page("<pre><code class=\"language-mermaid\">g</code></pre><span class=\"math math-inline\">x</span>", &opts(&l, "나눔 고딕", true));
        assert!(rich.contains("http://o/vendor/mermaid.min.js") && rich.contains("http://o/vendor/katex/katex.min.js") && rich.contains("http://o/vendor/hljs/highlight.min.js"));
        assert!(rich.contains("var auto=true,") && rich.contains(r#"label="복사""#) && rich.contains(r#""못 읽음""#));
        assert!(rich.contains(r#"font-family:"나눔 고딕",'Noto Sans CJK KR'"#));
        assert!(!rich.contains("@@"), "자리표시 남지 않음");
        assert!(!page("<p>a</p>", &Opts { base: "", ..opts(&l, "", false) }).contains("<base"), "base 없으면 안 넣음");
    }
}
