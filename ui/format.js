// LetsView 편집기 서식 도구 — textarea 에 Markdown 문법(또는 HTML 태그)을 넣는다.
// 글자는 document.execCommand("insertText") 로 넣어 브라우저 입력 기록에 남긴다(Ctrl+Z 로 되돌리기 가능, input 이벤트도 남).
import { tx } from "./i18n.js";
export const EditFormat = (() => {
  const I = (d) => `<svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
  // [동작, 표시, 설명(원문), 단축키]  · "|" = 구분선
  const TOOLS = [
    ["undo", I('<path d="M5.5 3.5 2.5 6.5l3 3"/><path d="M2.5 6.5h7a3.5 3.5 0 0 1 0 7H7"/>'), "되돌리기", "Ctrl+Z"],
    ["redo", I('<path d="m10.5 3.5 3 3-3 3"/><path d="M13.5 6.5h-7a3.5 3.5 0 0 0 0 7H9"/>'), "다시 하기", "Ctrl+Shift+Z"],
    "|",
    ["bold", "<b>B</b>", "굵게", "Ctrl+B"],
    ["italic", "<i>I</i>", "기울임", "Ctrl+I"],
    ["strike", "<s>S</s>", "취소선"],
    ["code", I('<path d="M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5"/>'), "인라인 코드"],
    ["link", I('<path d="M6.5 9.5a3 3 0 0 0 4.2 0l2-2a3 3 0 0 0-4.2-4.2l-.8.8M9.5 6.5a3 3 0 0 0-4.2 0l-2 2a3 3 0 0 0 4.2 4.2l.8-.8"/>'), "링크"],
    ["image", I('<rect x="1.8" y="2.5" width="12.4" height="11" rx="1.4"/><circle cx="5.6" cy="6.2" r="1.1"/><path d="m2.2 12.2 3.9-3.9 2.6 2.6 1.8-1.8 3.3 3.3"/>'), "그림 넣기"],
    "|",
    ["h1", "H1", "제목 1"],
    ["h2", "H2", "제목 2"],
    ["h3", "H3", "제목 3"],
    "|",
    ["ul", I('<circle cx="3" cy="4" r=".9" fill="currentColor"/><circle cx="3" cy="8" r=".9" fill="currentColor"/><circle cx="3" cy="12" r=".9" fill="currentColor"/><path d="M6.5 4H14M6.5 8H14M6.5 12H14"/>'), "글머리 목록"],
    ["ol", I('<path d="M2 3h1.2v3M2 6h2.2M2 9.6c.3-.5 1.8-.6 1.8.3 0 .8-1.8 1.2-1.8 2.1h2M6.5 4.5H14M6.5 10.5H14"/>'), "번호 목록"],
    ["task", I('<rect x="1.8" y="2.8" width="4" height="4" rx=".8"/><path d="m2.6 4.8.9.9 1.6-1.7"/><rect x="1.8" y="9.2" width="4" height="4" rx=".8"/><path d="M8 4.8h6M8 11.2h6"/>'), "체크 목록"],
    ["quote", I('<path d="M3 3.5v9M6.5 5H14M6.5 8H14M6.5 11h5"/>'), "인용"],
    "|",
    ["codeblock", I('<rect x="1.8" y="2.5" width="12.4" height="11" rx="1.6"/><path d="m5.5 6.5-1.8 1.5 1.8 1.5M10.5 6.5l1.8 1.5-1.8 1.5"/>'), "코드 블록"],
    ["table", I('<rect x="1.8" y="2.5" width="12.4" height="11" rx="1.2"/><path d="M1.8 6.2h12.4M1.8 9.8h12.4M6 6.2v7.3M10 6.2v7.3"/>'), "표"],
    ["hr", I('<path d="M2 8h12"/>'), "구분선"],
  ];

  // 앱이 넣는 고리 — pickImage(ta): 그림 고르기 창을 띄워 넣는다(파일 복사·경로 계산은 앱 일)
  const hooks = {};
  const init = (o) => Object.assign(hooks, o);

  // ── 선택 영역 다루기 ──
  function replace(ta, start, end, text, selStart, selEnd) {
    ta.focus();
    ta.setSelectionRange(start, end);
    if (!document.execCommand("insertText", false, text)) {
      ta.setRangeText(text, start, end, "end"); // execCommand 가 안 되는 환경 — 되돌리기 기록은 없음
      ta.dispatchEvent(new Event("input", { bubbles: true }));
    }
    ta.setSelectionRange(start + selStart, start + selEnd);
    ta._hist?.keepSelection(); // 되돌리기 기록의 선택 위치도 맞춘다
  }
  // 선택을 앞뒤 표시로 감싼다. 이미 감싸져 있으면 벗긴다. 선택이 없으면 자리표시 글자를 넣고 그것을 선택
  function wrap(ta, pre, post, placeholder) {
    const { selectionStart: s, selectionEnd: e, value: v } = ta;
    if (v.slice(s - pre.length, s) === pre && v.slice(e, e + post.length) === post) {
      return replace(ta, s - pre.length, e + post.length, v.slice(s, e), 0, e - s);
    }
    const sel = v.slice(s, e) || placeholder;
    replace(ta, s, e, pre + sel + post, pre.length, pre.length + sel.length);
  }
  // 선택이 걸친 줄 전체 [시작, 끝]
  function lineRange(ta) {
    const v = ta.value;
    const a = v.lastIndexOf("\n", ta.selectionStart - 1) + 1;
    let b = v.indexOf("\n", Math.max(ta.selectionEnd - (ta.selectionEnd > ta.selectionStart && v[ta.selectionEnd - 1] === "\n" ? 1 : 0), ta.selectionStart));
    if (b < 0) b = v.length;
    return [a, b];
  }
  // 줄마다 앞머리를 붙이거나(모든 줄에 이미 있으면) 뗀다. strip = 바꾸기 전에 지울 기존 앞머리
  function prefixLines(ta, make, strip, has) {
    const [a, b] = lineRange(ta);
    const lines = ta.value.slice(a, b).split("\n");
    const all = lines.every((l) => !l.trim() || has.test(l));
    const out = lines.map((l, i) => (!l.trim() && lines.length > 1 ? l : all ? l.replace(has, "") : make(i) + l.replace(strip, ""))).join("\n");
    replace(ta, a, b, out, 0, out.length);
  }
  // 빈 줄로 둘러싼 블록을 넣는다(앞뒤 줄이 비어 있지 않으면 빈 줄을 더함). caret = 넣은 글 안에서 선택할 [시작, 끝]
  function block(ta, text, caret) {
    const { selectionStart: s, selectionEnd: e, value: v } = ta;
    const before = s === 0 || v.slice(0, s).endsWith("\n\n") ? "" : v.slice(0, s).endsWith("\n") ? "\n" : "\n\n";
    const after = e >= v.length || v.slice(e).startsWith("\n\n") ? "" : v.slice(e).startsWith("\n") ? "\n" : "\n\n";
    const sel = caret || [text.length, text.length];
    replace(ta, s, e, before + text + after, before.length + sel[0], before.length + sel[1]);
  }

  const MD = {
    bold: (ta) => wrap(ta, "**", "**", tx("굵은 글자")),
    italic: (ta) => wrap(ta, "*", "*", tx("기울인 글자")),
    strike: (ta) => wrap(ta, "~~", "~~", tx("지운 글자")),
    code: (ta) => wrap(ta, "`", "`", "code"),
    link: (ta) => {
      const { selectionStart: s, selectionEnd: e, value: v } = ta;
      const text = v.slice(s, e) || tx("링크 글자");
      const url = /^https?:\/\//.test(text) ? text : "https://";
      const out = `[${text}](${url})`;
      replace(ta, s, e, out, text.length + 3, text.length + 3 + url.length); // 주소를 선택해 바로 고치게
    },
    h1: (ta) => heading(ta, 1), h2: (ta) => heading(ta, 2), h3: (ta) => heading(ta, 3),
    ul: (ta) => prefixLines(ta, () => "- ", /^\s*(?:[-*+]|\d+\.)\s+(?:\[[ xX]\]\s+)?/, /^- (?!\[[ xX]\])/),
    ol: (ta) => prefixLines(ta, (i) => `${i + 1}. `, /^\s*(?:[-*+]|\d+\.)\s+(?:\[[ xX]\]\s+)?/, /^\d+\. /),
    task: (ta) => prefixLines(ta, () => "- [ ] ", /^\s*(?:[-*+]|\d+\.)\s+(?:\[[ xX]\]\s+)?/, /^- \[[ xX]\] /),
    quote: (ta) => prefixLines(ta, () => "> ", /^/, /^> ?/),
    codeblock: (ta) => {
      const sel = ta.value.slice(ta.selectionStart, ta.selectionEnd) || "code";
      block(ta, "```\n" + sel + "\n```", [4, 4 + sel.length]);
    },
    table: (ta) => {
      const h = [tx("항목"), tx("내용"), tx("비고")];
      const t = `| ${h.join(" | ")} |\n|---|---|---|\n|  |  |  |\n|  |  |  |`;
      block(ta, t, [2, 2 + h[0].length]);
    },
    hr: (ta) => block(ta, "---"),
    image: (ta) => hooks.pickImage?.(ta),
  };
  // 제목: 같은 단계면 떼고, 다른 단계면 바꾼다
  function heading(ta, n) {
    const [a, b] = lineRange(ta);
    const line = ta.value.slice(a, b);
    const m = /^(#{1,6})\s+/.exec(line);
    const body = m ? line.slice(m[0].length) : line;
    const out = m && m[1].length === n ? body : "#".repeat(n) + " " + body;
    replace(ta, a, b, out, out.length - body.length, out.length);
  }

  // HTML 문서용 — 같은 동작을 태그로
  const tag = (name, attrs = "") => [`<${name}${attrs}>`, `</${name}>`];
  const HTML = {
    bold: (ta) => wrap(ta, ...tag("strong"), tx("굵은 글자")),
    italic: (ta) => wrap(ta, ...tag("em"), tx("기울인 글자")),
    strike: (ta) => wrap(ta, ...tag("del"), tx("지운 글자")),
    code: (ta) => wrap(ta, ...tag("code"), "code"),
    link: (ta) => {
      const { selectionStart: s, selectionEnd: e, value: v } = ta;
      const text = v.slice(s, e) || tx("링크 글자");
      const out = `<a href="https://">${text}</a>`;
      replace(ta, s, e, out, 9, 17);
    },
    h1: (ta) => wrapLine(ta, "h1"), h2: (ta) => wrapLine(ta, "h2"), h3: (ta) => wrapLine(ta, "h3"),
    ul: (ta) => list(ta, "ul"), ol: (ta) => list(ta, "ol"),
    task: (ta) => list(ta, "ul", '<input type="checkbox"> '),
    quote: (ta) => blockWrap(ta, "blockquote"),
    codeblock: (ta) => {
      const sel = ta.value.slice(ta.selectionStart, ta.selectionEnd) || "code";
      block(ta, `<pre><code>${sel}</code></pre>`, [11, 11 + sel.length]);
    },
    table: (ta) => {
      const h = [tx("항목"), tx("내용"), tx("비고")];
      const t = `<table>\n  <tr>${h.map((x) => `<th>${x}</th>`).join("")}</tr>\n  <tr><td></td><td></td><td></td></tr>\n</table>`;
      block(ta, t, [18, 18 + h[0].length]);
    },
    hr: (ta) => block(ta, "<hr>"),
    image: (ta) => hooks.pickImage?.(ta),
  };
  function wrapLine(ta, name) {
    const [a, b] = lineRange(ta);
    const line = ta.value.slice(a, b);
    const m = /^\s*<(h[1-6])>([\s\S]*)<\/\1>\s*$/.exec(line);
    const body = m ? m[2] : line;
    const out = m && m[1] === name ? body : `<${name}>${body}</${name}>`;
    replace(ta, a, b, out, out === body ? 0 : name.length + 2, out === body ? body.length : name.length + 2 + body.length);
  }
  function blockWrap(ta, name) {
    const [a, b] = lineRange(ta);
    const body = ta.value.slice(a, b);
    const out = `<${name}>\n${body}\n</${name}>`;
    replace(ta, a, b, out, name.length + 3, name.length + 3 + body.length);
  }
  function list(ta, name, before = "") {
    const [a, b] = lineRange(ta);
    const lines = ta.value.slice(a, b).split("\n").filter((l) => l.trim());
    const items = (lines.length ? lines : [""]).map((l) => `  <li>${before}${l.trim()}</li>`).join("\n");
    const out = `<${name}>\n${items}\n</${name}>`;
    replace(ta, a, b, out, 0, out.length);
  }

  // 도구 막대 HTML — 설명은 화면 언어로
  function toolbarHtml() {
    return TOOLS.map((x) => x === "|" ? `<span class="edsep"></span>` :
      `<button type="button" class="bare ib edb" data-fmt="${x[0]}" tabindex="-1" title="${esc2(tx(x[2]) + (x[3] ? ` (${x[3]})` : ""))}">${x[1]}</button>`).join("");
  }
  const esc2 = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  function apply(ta, kind, action) {
    if (action === "undo" || action === "redo") return ta._hist?.[action]();
    const set = kind === "html" ? HTML : MD;
    if (ta._hist) ta._hist.nextKind = "fmt"; // 서식 한 번 = 되돌리기 한 단계
    set[action]?.(ta);
  }

  // ── 되돌리기·다시 하기 기록 ──
  // 엔진의 textarea 기본 되돌리기는 엔진마다 다르고(WebKitGTK 는 Ctrl+Z 를 편집 명령에 잇지 않고 execCommand("undo") 도 false — 11-08 확인)
  // 서식 도구의 한 번 바꾸기를 한 단계로 묶을 수도 없어, 엔진과 무관하게 편집기 상태(글·선택)를 직접 쌓는다. 연속 타이핑·지우기는 1 s 안이면 한 단계로 묶고, 한글 조합 중에는 기록하지 않는다.
  // 단계마다 글 전체를 두지 않고 바뀐 부분만 둔다 — 지금 글(text) 하나 + 단계 k-1 → k 의 바뀜 ed[k] = { at, del, ins }(앞뒤 같은 부분을 뺀 가운데)
  // + 단계마다 선택 sel[k]. 되돌리기·다시 하기는 지금 글에 바뀜을 거꾸로·바로 적용해 그 단계 글을 만든다(전에는 큰 문서에서 글 전체 × 500 단계가 쌓였다).
  const diff = (a, b) => {
    const n = Math.min(a.length, b.length);
    let p = 0;
    while (p < n && a.charCodeAt(p) === b.charCodeAt(p)) p++;
    let q = 0;
    while (q < n - p && a.charCodeAt(a.length - 1 - q) === b.charCodeAt(b.length - 1 - q)) q++;
    return { at: p, del: a.slice(p, a.length - q), ins: b.slice(p, b.length - q) };
  };
  const fwd = (t, d) => t.slice(0, d.at) + d.ins + t.slice(d.at + d.del.length);
  const back = (t, d) => t.slice(0, d.at) + d.del + t.slice(d.at + d.ins.length);
  const MAX = 500; // 단계 상한
  function history(ta) {
    const H = { text: "", ed: [], sel: [], i: -1, at: 0, kind: "", busy: false, nextKind: null };
    const selNow = () => ({ s: ta.selectionStart, e: ta.selectionEnd });
    H.reset = () => { H.text = ta.value; H.ed = [null]; H.sel = [selNow()]; H.i = 0; H.kind = ""; H.nextKind = null; };
    H.keepSelection = () => { if (H.i >= 0 && H.text === ta.value) H.sel[H.i] = selNow(); };
    H.canUndo = () => H.i > 0;
    H.canRedo = () => H.i < H.sel.length - 1;
    H.record = (kind) => {
      if (H.busy) return;
      const now = performance.now();
      const v = ta.value;
      if (v === H.text) { H.keepSelection(); return; }
      H.ed.length = H.sel.length = H.i + 1; // 되돌린 뒤 새로 고치면 다시 하기 기록은 버린다
      const near = now - H.at < 1000 || (kind === "type" && H.join); // 한글 음절은 치기 시작한 때로 판정
      if (kind === H.kind && (kind === "type" || kind === "del") && near && H.i > 0) {
        H.ed[H.i] = diff(back(H.text, H.ed[H.i]), v); // 같은 묶음 — 앞 단계에서 지금까지를 한 바뀜으로
        H.sel[H.i] = selNow();
      } else {
        H.ed.push(diff(H.text, v));
        H.sel.push(selNow());
        H.i++;
        if (H.sel.length > MAX) { H.ed.shift(); H.sel.shift(); H.ed[0] = null; H.i--; }
      }
      H.text = v;
      H.kind = kind;
      // 확정이 늦게 온 한글 음절은 친 때를 묶음 시각으로 — 지금으로 하면 쉬었다 친 다음 글자까지 한 묶음이 된다
      H.at = kind === "type" && H.join ? H.compAt : now;
      H.join = false;
    };
    const go = (j) => {
      if (j < 0 || j >= H.sel.length) return false;
      let t = H.text;
      while (H.i > j) t = back(t, H.ed[H.i--]);
      while (H.i < j) t = fwd(t, H.ed[++H.i]);
      H.text = t;
      H.busy = true;
      ta.value = t;
      ta.setSelectionRange(H.sel[j].s, H.sel[j].e);
      ta.dispatchEvent(new Event("input", { bubbles: true })); // 미리보기·저장 안 됨 표시 갱신(기록은 안 함)
      H.busy = false;
      H.kind = "";
      return true;
    };
    H.undo = () => go(H.i - 1);
    H.redo = () => go(H.i + 1);
    ta.addEventListener("input", (e) => {
      const t = e.inputType || "";
      if (e.isComposing || t === "deleteCompositionText" || t === "insertCompositionText") return; // 한글 조합 중간 상태는 기록 안 함
      // 한글 확정(insertFromComposition)도 타이핑 — 음절마다 따로 쌓이지 않게 같은 묶음으로
      H.record(H.nextKind || (t.startsWith("delete") ? "del" : t === "insertText" || t === "insertFromComposition" ? "type" : "other"));
      H.nextKind = null;
    });
    ta.addEventListener("compositionend", () => setTimeout(() => H.record("type"), 0));
    // 한글 음절은 다음 키(또는 Ctrl+Z)를 누를 때 확정되므로, 확정 시각으로 묶으면 치기를 멈춘 뒤의 Ctrl+Z 가
    // 마지막 음절만 따로 지웠다 — 음절을 치기 시작한 때(compositionstart) 앞 묶음과 가까웠으면 같은 묶음으로 본다
    ta.addEventListener("compositionstart", () => {
      H.compAt = performance.now();
      H.join = H.kind === "type" && H.compAt - H.at < 1000;
    });
    ta._hist = H;
    H.reset();
    return H;
  }
  // 그림 넣기 — items = [{rel, alt}] (rel = 문서 기준 상대 경로). 선택한 글자가 있으면 첫 그림의 설명이 된다.
  // 한 그림 = 한 단락(앞뒤 빈 줄). 띄어쓰기·괄호가 든 경로는 Markdown 에서 <…> 로 감싼다.
  function insertImages(ta, kind, items) {
    if (!items.length) return;
    const sel = ta.value.slice(ta.selectionStart, ta.selectionEnd).trim();
    const one = (x, i) => {
      const alt = (i === 0 && sel) || x.alt;
      if (kind === "html") return `<img src="${esc2(x.rel)}" alt="${esc2(alt)}">`;
      const src = /[\s()<>]/.test(x.rel) ? `<${x.rel}>` : x.rel;
      return `![${alt.replace(/[[\]]/g, "\\$&")}](${src})`;
    };
    if (ta._hist) ta._hist.nextKind = "fmt";
    block(ta, items.map(one).join("\n\n"));
  }
  // 서식 항목(되돌리기·다시 하기 제외) — 편집기 오른쪽 클릭 메뉴의 '서식' 하위 항목. [동작, 설명(원문), 단축키] 또는 "|"
  const formatItems = () => TOOLS.filter((x) => x === "|" || (x[0] !== "undo" && x[0] !== "redo")).map((x) => (x === "|" ? x : [x[0], x[2], x[3] || ""]))
    .filter((x, i, a) => !(x === "|" && (i === 0 || a[i - 1] === "|")));
  return { init, toolbarHtml, apply, history, insertImages, formatItems };
})();
