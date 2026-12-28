// LetsView — 목록·검색(제목·경로 + 본문 전체)·탭 미리보기·편집·새 문서·설정·메뉴·상태바·실시간 갱신.
// ES 모듈 — 화면의 시작점(index.html 이 이 파일 하나만 부른다). 다른 모듈은 app.js 를 모르고, app.js 가 init·provide 로 고리를 넣는다.
import { I18N, tx, tMsg } from "./i18n.js";
import { invoke, listen, $, uiLog, esc, size, store, toast, koCompare } from "./util.js";
import { LVPath } from "./path.js";
import { LVWebview } from "./webview.js";
import { LVControls } from "./controls.js";
import { EditFormat } from "./format.js";
import { LVKeys } from "./keys.js";
import { LVPlugins } from "./plugins.js";
import { LVMenu } from "./menu.js";
import { LVShare } from "./share.js";
import "./pluginform.js"; // 플러그인 양식(알림을 받아 스스로 그린다)
const win = window.__TAURI__.window.getCurrentWindow();
// 버튼 SVG 아이콘(index.html 의 svg.i 와 같은 꼴)
const ICON = {
  x: '<svg class="i ix" viewBox="0 0 12 12" aria-hidden="true"><path d="M3 3l6 6M9 3L3 9"/></svg>',
  tabs: '<svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 5.5h11v8h-11zM4.5 2.5h7"/></svg>',
  pen: '<svg class="i ipen" viewBox="0 0 16 16" aria-hidden="true"><path d="M10.5 2.5l3 3-7.5 7.5H3v-3z"/><path d="M9 4l3 3"/></svg>',
};
// 탭의 편집 표시 — 편집 중이면 흐린 연필, 저장 안 된 변경이 있으면 강조색 연필(예전의 ✎ 접두·● 대신)
const penMark = (t) => (t.dirty || t.mode === "edit" ? `<span class="pen${t.dirty ? " dirty" : ""}" title="${t.dirty ? tx("저장 안 됨") : tx("편집 중")}">${ICON.pen}</span>` : "");
// ── 성능 기록(진단용, 기본 꺼짐) — Ctrl+Alt+Shift+P 로 켜고 끈다. 켜 있으면 화면 프레임이 40 ms 넘게 멈춘 때를
// 그 사이에 돈 작업(이름·걸린 시간)과 입력 지연과 함께 로그([ui] perf …)로 남기고, 10 초마다 요약한다
const PERF = { on: false, marks: [], last: 0, t0: 0, frames: 0, stalls: 0, worst: 0, lat: 0, latMax: 0 };
const perfMark = (name, ms) => { if (PERF.on) PERF.marks.push(ms == null ? name : `${name} ${Math.round(ms)}ms`); };
async function perfTime(name, fn) {
  if (!PERF.on) return fn();
  const a = performance.now();
  try { return await fn(); } finally { perfMark(name, performance.now() - a); }
}
function perfFrame(now) {
  if (!PERF.on) return;
  const gap = now - PERF.last;
  PERF.last = now;
  PERF.frames++;
  if (gap > 40) {
    PERF.stalls++;
    PERF.worst = Math.max(PERF.worst, gap);
    uiLog(`perf stall ${Math.round(gap)}ms inputLag=${Math.round(PERF.lat)}ms [${PERF.marks.join(", ")}] focus=${document.activeElement?.tagName} tab=${activeTab()?.mode || "-"}`);
  }
  PERF.marks.length = 0;
  PERF.latMax = Math.max(PERF.latMax, PERF.lat);
  PERF.lat = 0;
  if (now - PERF.t0 > 10000) {
    const t = activeTab();
    uiLog(`perf 10s frames=${PERF.frames} stalls=${PERF.stalls} worst=${Math.round(PERF.worst)}ms inputLagMax=${Math.round(PERF.latMax)}ms tabs=${TABS.length} edit=${t?.mode === "edit" ? t.ed.ta.value.length + "자" : "-"} docs=${DOCS.length}`);
    Object.assign(PERF, { t0: now, frames: 0, stalls: 0, worst: 0, latMax: 0 });
  }
  requestAnimationFrame(perfFrame);
}
// 입력 지연 = 이벤트가 생긴 때부터 처리기가 받을 때까지(그 사이 화면 스레드가 다른 일을 하고 있었음)
for (const ev of ["mousemove", "keydown", "input"]) document.addEventListener(ev, (e) => { if (PERF.on) PERF.lat = Math.max(PERF.lat, performance.now() - e.timeStamp); }, true);
function togglePerf() {
  PERF.on = !PERF.on;
  if (PERF.on) { PERF.last = PERF.t0 = performance.now(); requestAnimationFrame(perfFrame); }
  uiLog(`perf ${PERF.on ? "on" : "off"} ua=${navigator.userAgent}`);
  toast(PERF.on ? "성능 기록 켬 (Ctrl+Alt+Shift+P 로 끔)" : "성능 기록 끔");
}
window.addEventListener("keydown", (e) => { if (e.ctrlKey && e.altKey && e.shiftKey && e.code === "KeyP") { e.preventDefault(); e.stopImmediatePropagation(); togglePerf(); } }, true);

// 문서 URL — 앱의 rdoc 프로토콜(문자셋 보장, 상대 링크 유지). v 는 다시 불러오기용(서버는 무시)
// 문서·폴더 주소 — 경로 규칙은 path.js(LVPath)
const docUrl = (p, v) => LVPath.url(p) + (v ? `?v=${v}` : "");
const dirUrl = (p) => LVPath.dirUrl(p);

let DOCS = [];
let HITS = undefined; // 본문 검색 결과 {path: {count, snippet}}; null = 검색 중, undefined = 검색어 없음
let searchSeq = 0;
// 탭: {path, doc, frame, gone, mode:'view'|'edit', ed:{box, ta, pv}, base, dirty, conflict}
let TABS = [];
let ACTIVE = null;
let ZOOM = 1.0;
let lastChange = null;
let CONF = null; // 현재 설정(get_config/set_config)
let DEFAULTS = null;
let CONF_INFO = {};
const SETTINGS = "lv:settings"; // 설정 탭의 경로 자리 표시

const day = (t) => new Date(t * 1000).toLocaleString(I18N.locale(), { year: "2-digit", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" });
const LS = { tabs: "lv.tabs", active: "lv.active", side: "lv.side", sideW: "lv.sideW" };
// ── 실험실: 책갈피(문서 단위) — 경로 목록(최근 단 것이 앞)을 이 PC 의 localStorage 에 둔다 ──
const BM_KEY = "lv.bookmarks";
const labsBm = () => !!CONF?.labs_bookmarks;
const bmList = () => (Array.isArray(store.get(BM_KEY)) ? store.get(BM_KEY) : []);
const isBm = (p) => labsBm() && bmList().includes(p);
function setBm(p, on) {
  const rest = bmList().filter((x) => x !== p);
  store.set(BM_KEY, on ? [p, ...rest] : rest);
}
function toggleBm(p) {
  if (!labsBm() || !p) return;
  const on = !bmList().includes(p);
  setBm(p, on);
  toast(on ? tx("책갈피를 달았습니다") : tx("책갈피를 뗐습니다"));
  renderList();
}
const KIND_LABEL = { html: "HTML", md: "MD", pdf: "PDF", image: "IMG" };
const viewOnly = (d) => d.kind === "pdf" || d.kind === "image"; // 편집·문서 안 찾기(앱) 대상 아님
const tilde = (p) => LVPath.tilde(p);
// 확장자로 형식(목록 표시용 색) — 백엔드 doc_kind 와 같은 규칙
const KIND_OF = (p) => { const e = p.split(".").pop().toLowerCase(); return e === "htm" || e === "html" ? "html" : e === "md" ? "md" : e === "pdf" ? "pdf" : "image"; };

let FIND_JS = "";
// Markdown 보기 페이지(문서 CSS·글꼴·깨진 그림·그림 크게 보기·mermaid·KaTeX·highlight.js·찾기)는 Rust 가 조립한다(md_page, mdpage.rs).
// srcdoc 틀은 앱과 같은 출처라 앱 파일(ui/vendor)을 절대 주소로 부른다 — 그래서 출처를 넘긴다. 화면 언어 문구도 화면이 준다
const APP_ORIGIN = location.origin;
const mdLabels = () => ({ broken: tx("그림을 찾을 수 없음"), mermaid_load: tx("Mermaid 를 불러오지 못했습니다"), mermaid_error: tx("Mermaid 오류"), copy: tx("복사") });
const mdPage = (body, base) => invoke("md_page", { body, base: base || "", origin: APP_ORIGIN, labels: mdLabels() });
// 편집 미리보기에서 본문만 바꿔 끼울 수 있는지 — 새로 필요한 라이브러리가 없을 때만(페이지는 해당 블록이 있을 때만 부른다)
const hasMath = (b) => b.includes('class="math math-');
const hasCode = (b) => b.includes("<pre><code");


// 확인 대화상자 → Promise<boolean>
function ask(msg, yes = tx("확인"), title = tx("확인")) {
  return new Promise((res) => {
    $("ask-title").textContent = title;
    $("ask-msg").textContent = msg;
    $("ask-yes").textContent = yes;
    const d = $("dlg-ask");
    const done = (v) => { d.close(); $("ask-yes").onclick = $("ask-no").onclick = null; res(v); };
    $("ask-yes").onclick = () => done(true);
    $("ask-no").onclick = () => done(false);
    d.oncancel = () => done(false);
    d.showModal();
  });
}

// ── 목록·검색 ──────────────────────────────────────────────────────────────
// 검색 칸 = 낱말 + #태그. 지금 쓰는 태그와 이름이 같은 `#낱말` 만 태그로 본다 — 나머지(#1234 등)는 본문에서 찾는 글자 그대로
const qParts = () => $("q").value.trim().split(/\s+/).filter(Boolean);
const isTagWord = (w) => w.length > 1 && w[0] === "#" && allTags().has(w.slice(1).toLowerCase());
const rawWords = () => qParts().filter((w) => !isTagWord(w)); // 입력한 그대로(대소문자 유지)
const words = () => rawWords().map((w) => w.toLowerCase());
const qTags = () => qParts().filter(isTagWord).map((w) => w.slice(1).toLowerCase());

// ── 태그 — 직접 단 것(d.tags, 태그 DB)과 문서에 적힌 것(d.doc_tags, 읽기만)을 함께 보인다 ──
function tagsOf(d) {
  const own = d.tags || [];
  const keys = new Set(own.map((t) => t.toLowerCase()));
  return [...own, ...(d.doc_tags || []).filter((t) => !keys.has(t.toLowerCase()))];
}
// 목록의 모든 태그: 소문자 이름 → { name, n(문서 수) }. DOCS 가 바뀔 때만 다시 센다
let TAGS = { docs: null, map: new Map() };
function allTags() {
  if (TAGS.docs !== DOCS) {
    const map = new Map();
    for (const d of DOCS) for (const t of tagsOf(d)) {
      const k = t.toLowerCase();
      if (map.has(k)) map.get(k).n++;
      else map.set(k, { name: t, n: 1 });
    }
    TAGS = { docs: DOCS, map };
  }
  return TAGS.map;
}
const tagList = () => [...allTags().values()].sort((a, b) => b.n - a.n || koCompare(a.name, b.name)); // 많이 쓰는 것이 앞
// 검색 칸에 #태그를 넣거나 뺀다
function toggleTagFilter(name) {
  const w = "#" + name.toLowerCase();
  const ps = qParts(), rest = ps.filter((p) => p.toLowerCase() !== w);
  $("q").value = (rest.length < ps.length ? rest : ["#" + name, ...ps]).join(" ");
  if ($("side").hidden) toggleSide();
  onQuery();
}
// 파일 정보 창 — 아는 것부터 바로 보이고, 읽어야 하는 것(쓰기 가능·글자 수·그림 크기·해시)은 오는 대로 채운다
const KIND_NAME = { html: "HTML 문서", md: "Markdown 문서", pdf: "PDF 문서", image: "그림 파일" };
function showInfo(d) {
  if (!d) return;
  const dlg = $("dlg-info"), t = tabOf(d.path), name = LVPath.base(d.path);
  d = DOCS.find((x) => x.path === d.path) || d;
  const when = (s) => new Date(s * 1000).toLocaleString(I18N.locale(), { dateStyle: "long", timeStyle: "medium" });
  const bytes = (n) => (n < 1024 ? size(n) : `${size(n)} (${tx("{n}바이트", { n: n.toLocaleString() })})`);
  let i = null, dims = "", err = "", hash = "";
  const draw = () => {
    const wait = i || err ? "" : "…";
    const rows = [
      ["이름", name],
      ["제목", d.title !== name ? d.title : ""],
      ["종류", tx(KIND_NAME[d.kind] || d.kind)],
      ["위치", tilde(LVPath.dir(d.path))],
      ["실제 파일", i?.target ? tilde(i.target) : ""],
      ["크기", bytes(i?.size ?? d.size)],
      ["수정한 때", when(i?.mtime ?? d.mtime)],
      ["쓰기", i ? tx(i.readonly ? "읽기 전용" : "가능") : wait],
      ["쪽수", d.kind === "pdf" ? tMsg(d.info) : ""],
      ["그림 크기", dims],
      ["글자 수", i?.text ? tx("{a}자 (공백 빼고 {b}자)", { a: i.text.chars.toLocaleString(), b: i.text.solid.toLocaleString() }) : d.kind === "image" ? "" : wait],
      ["낱말 수", i?.text ? i.text.words.toLocaleString() : ""],
      ["딸린 그림", i?.assets ? tx("{name} — 파일 {n}개 · {s}", { name: i.assets[0], n: i.assets[1], s: size(i.assets[2]) }) : ""],
      ["태그", tagsOf(d).map((x) => "#" + x).join(" ")],
      ["SHA-256", hash || (err ? "" : tx("계산 중…"))],
    ];
    $("fi-rows").innerHTML = rows.filter((r) => r[1]).map(([k, v]) => `<tr><td>${esc(tx(k))}</td><td>${k === "SHA-256" && hash ? `<code>${esc(v)}</code> <button class="fcp">${esc(tx("복사"))}</button>` : esc(v)}</td></tr>`).join("");
    const note = err || (t?.dirty ? tx("저장하지 않은 내용은 빠져 있습니다 — 저장된 파일 기준") : "");
    $("fi-note").textContent = note;
    $("fi-note").hidden = !note;
  };
  let open = true;
  const done = () => { open = false; dlg.close(); $("fi-ok").onclick = $("fi-copy").onclick = $("fi-hist").onclick = $("fi-rows").onclick = dlg.oncancel = null; };
  $("fi-hist").hidden = !hasHistory(d);
  $("fi-hist").onclick = () => { done(); showHistory(d); };
  $("fi-ok").onclick = dlg.oncancel = done;
  $("fi-copy").onclick = () => copyText(d.path, tx("경로 복사됨"));
  $("fi-rows").onclick = (e) => { if (e.target.closest(".fcp")) copyText(hash, tx("해시 복사됨")); };
  draw();
  dlg.showModal();
  $("fi-ok").focus();
  invoke("file_info", { path: d.path }).then((x) => { i = x; }, (e) => { err = tMsg(String(e)); }).then(() => open && draw());
  invoke("file_hash", { path: d.path }).then((x) => { hash = x; }, (e) => { hash = ""; err ||= tMsg(String(e)); }).then(() => open && draw());
  if (d.kind === "image") {
    const im = new Image();
    im.onload = () => { if (im.naturalWidth) dims = `${im.naturalWidth} × ${im.naturalHeight}`; if (open) draw(); };
    im.src = LVPath.url(d.path);
  }
}
// ── 변경 이력 탭 — 왼쪽에서 고른 기록을 지금(또는 바로 전 기록)과 견주어 보고 되돌린다 ──
// 탭은 하나를 돌려 쓴다(다른 문서의 이력을 열면 내용이 바뀐다). 임시 탭이라 다음 실행에 되살리지 않는다.
// 보일 때마다(activate — 문서가 바뀌었을 때도 불린다) 목록을 다시 읽고, 보던 기록은 그대로 둔다.
const HISTORY = "lv:history";
const HIST_SRC = { first: "처음 기록", app: "저장", auto: "자동 저장", external: "다른 프로그램", sync: "동기화", restore: "되돌림" };
const hasHistory = (d) => d && (d.kind === "md" || d.kind === "html");
const histWhen = (s) => new Date(s * 1000).toLocaleString(I18N.locale(), { year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" });
let HIST = null; // 열린 이력 탭 { d: 문서, pane, view: history_list 의 답, id: 고른 기록, mode: "now"|"prev", seg, lang, asked, reading }

function showHistory(d) {
  if (!hasHistory(d)) return toast(tx("변경 이력은 Markdown·HTML 문서에만 남습니다"));
  if (!tabOf(HISTORY)) {
    const pane = document.createElement("div");
    pane.className = "history";
    pane.hidden = true;
    $("frames").appendChild(pane);
    HIST = { pane, mode: "now", asked: 0, reading: 0 };
    bindHistory(HIST);
    const at = TABS.findIndex((t) => t.path === d.path);
    TABS.splice(at < 0 ? TABS.length : at + 1, 0, {
      path: HISTORY, special: true, doc: { title: "변경 이력", kind: "hist", rel: "변경 이력", size: 0, mtime: 0 }, frame: pane, gone: false, mode: "view", ed: null, dirty: false,
      title: () => tx("이력: {n}", { n: LVPath.base(HIST.d.path) }), status: () => tx("변경 이력 — {p}", { p: docLabel(HIST.d) }),
    });
  }
  if (HIST.d?.path !== d.path) Object.assign(HIST, { d, view: null, id: null, lang: null }); // lang 을 비우면 틀부터 다시 그린다
  HIST.id = null; // 직접 열면 가장 최근 변경부터. 탭만 오갈 때는 보던 기록 그대로
  activate(HISTORY);
  HIST.pane.querySelector(".hlist").focus();
}
function drawHistoryShell(h) {
  h.lang = I18N.locale();
  h.pane.innerHTML = `<div class="hhead"><span class="note hnote"></span><span class="hbtns"><button data-act="open">${esc(tx("문서 열기"))}</button><button data-act="restore" disabled>${esc(tx("이 내용으로 되돌리기"))}</button><button data-act="forget" disabled>${esc(tx("이 문서의 이력 지우기…"))}</button></span></div>
    <div class="hbody"><div class="hlist" tabindex="0"></div><div class="hright"><div class="htop"><div class="seg"><button type="button" class="bare" data-value="now">${esc(tx("지금과 비교"))}</button><button type="button" class="bare" data-value="prev">${esc(tx("바로 전과 비교"))}</button></div><span class="note hlegend"></span></div><div class="hdiff"></div></div></div>`;
  h.seg = LVControls.segmented(h.pane.querySelector(".seg"), (v) => { h.mode = v; h.seg.set(v); drawHistoryDiff(h, true); });
  h.seg.set(h.mode, { animate: false });
}
async function refreshHistory() {
  const h = HIST, n = ++h.reading, path = h.d.path;
  if (h.lang !== I18N.locale()) drawHistoryShell(h);
  let v;
  try { v = await invoke("history_list", { path }); } catch (e) { v = { on: true, too_big: false, gone: false, revs: [], error: tMsg(String(e)) }; }
  if (h !== HIST || n !== h.reading || h.d.path !== path) return; // 그 사이 닫았거나 다른 문서·더 새로운 읽기
  h.view = v;
  const now = v.on && !v.too_big && !v.gone; // 맨 앞이 지금 내용인가
  if (!v.revs.some((r) => r.id === h.id)) h.id = (v.revs[1] || v.revs[0])?.id ?? null; // 처음이거나 보던 것이 정리됨 — 바로 전 기록을 고른다
  h.pane.querySelector(".hnote").title = path;
  h.pane.querySelector(".hnote").textContent = v.error || (v.gone ? tx("문서가 지워졌거나 옮겨졌습니다") : !v.on ? tx("이력 남기기가 꺼져 있습니다(설정 › 편집)") : v.too_big ? tx("5 MB 가 넘는 문서는 이력을 남기지 않습니다") : docLabel(h.d));
  h.pane.querySelector(".hlist").innerHTML = v.revs.map((r, i) => `<div class="hr" data-id="${r.id}">${esc(histWhen(r.at))}<small>${i === 0 && now ? esc(tx("지금")) + " · " : ""}${esc(tx(HIST_SRC[r.source] || r.source))}${r.delta ? ` · <b class="${r.delta > 0 ? "p" : "m"}">${esc(tx("{n}자", { n: (r.delta > 0 ? "+" : "−") + Math.abs(r.delta).toLocaleString() }))}</b>` : ""}</small></div>`).join("");
  h.pane.querySelector('[data-act="forget"]').disabled = !v.revs.length;
  h.pane.querySelector('[data-act="open"]').disabled = v.gone;
  h.seg.enable("now", !v.gone);
  if (v.gone && h.mode === "now") { h.mode = "prev"; h.seg.set("prev"); }
  markHistory(h);
  drawHistoryDiff(h, false);
}
function markHistory(h) {
  h.pane.querySelectorAll(".hr").forEach((e) => e.classList.toggle("sel", Number(e.dataset.id) === h.id));
}
function pickHistory(h, i) {
  const r = h.view?.revs[i];
  if (!r) return;
  h.id = r.id;
  markHistory(h);
  h.pane.querySelectorAll(".hr")[i].scrollIntoView({ block: "nearest" });
  drawHistoryDiff(h, true);
}
// top = 새로 고른 것이라 맨 위부터. 아니면(다시 읽음) 보던 자리 그대로
async function drawHistoryDiff(h, top) {
  if (!h.view) return; // 아직 읽는 중 — 읽고 나면 그린다
  const { view: v, d, mode } = h, i = v.revs.findIndex((r) => r.id === h.id), r = v.revs[i], n = ++h.asked;
  const box = h.pane.querySelector(".hdiff"), back = h.pane.querySelector('[data-act="restore"]'), dirty = !!tabOf(d.path)?.dirty;
  back.disabled = !r || dirty || v.gone || (i === 0 && v.on && !v.too_big);
  back.title = dirty ? tx("저장하지 않은 내용이 있습니다 — 먼저 저장하세요") : "";
  h.pane.querySelector(".hlegend").textContent = !r ? "" : mode === "now" ? tx("초록 = 그 뒤에 더한 줄 · 빨강 = 그 뒤에 없앤 줄") : tx("초록 = 이때 더한 줄 · 빨강 = 이때 없앤 줄");
  const none = (s) => `<div class="none">${esc(s)}</div>`;
  let html;
  if (!r) html = none(v.error || tx("남긴 이력이 없습니다"));
  else {
    try {
      const x = await invoke("history_diff", { path: d.path, ...(mode === "now" ? { id: r.id, to: null } : { id: v.revs[i + 1]?.id ?? null, to: r.id }) });
      const cls = { "+": "p", "-": "m", "@": "g", " ": "" };
      html = x.lines.map(([c, s]) => `<div class="${cls[c]}">${c === "@" ? "" : esc(c + " " + s)}</div>`).join("") + (x.cut ? none(tx("너무 길어 여기까지만 보입니다")) : "")
        || none(tx(mode === "now" && i === 0 ? "지금 내용입니다 — 왼쪽에서 지난 기록을 고르세요" : "다른 줄이 없습니다"));
    } catch (e) { html = none(tMsg(String(e))); }
  }
  if (h !== HIST || n !== h.asked) return; // 그 사이 다른 기록을 골랐다
  if (h.html !== html || !box.firstChild) box.innerHTML = h.html = html; // 그대로면 두어 고른 글자가 풀리지 않게
  if (top) box.scrollTop = 0;
}
function bindHistory(h) {
  h.pane.addEventListener("click", (e) => {
    const row = e.target.closest(".hr"), act = e.target.closest("[data-act]")?.dataset.act;
    if (row) pickHistory(h, h.view.revs.findIndex((r) => r.id === Number(row.dataset.id)));
    else if (act === "open") openDoc(DOCS.find((x) => x.path === h.d.path) || h.d);
    else if (act === "restore") restoreHistory(h);
    else if (act === "forget") forgetHistory(h);
  });
  h.pane.addEventListener("keydown", (e) => {
    const step = e.target.closest(".hlist") && { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) { e.preventDefault(); pickHistory(h, h.view.revs.findIndex((r) => r.id === h.id) + step); }
  });
}
async function restoreHistory(h) {
  const { d } = h, r = h.view.revs.find((x) => x.id === h.id);
  if (!r || !(await ask(tx("'{name}' 을(를) {t} 의 내용으로 되돌릴까요? 지금 내용도 이력에 남으므로 다시 돌아올 수 있습니다.", { name: LVPath.base(d.path), t: histWhen(r.at) }), tx("이 내용으로 되돌리기"), tx("변경 이력")))) return;
  const t = tabOf(d.path);
  if (t?.dirty) return toast(tx("저장하지 않은 내용이 있습니다 — 먼저 저장하세요"));
  try { await invoke("history_restore", { path: d.path, id: r.id }); } catch (e) { return toast(tMsg(String(e))); }
  // 열린 탭은 바로 다시 읽는다 — 수정 시각이 초 단위라 같은 초에 바뀌면 그대로인 줄 안다
  if (t) { t.doc = { ...t.doc, mtime: -1 }; if (t.mode === "edit") t.base = -1; }
  if (h === HIST) h.id = null; // 되돌린 뒤에는 되돌리기 직전 내용을 골라 무엇이 달라졌는지 보인다
  await reloadPaths([d.path]);
  toast(tx("되돌렸습니다"));
}
async function forgetHistory(h) {
  const { d } = h;
  if (!(await ask(tx("'{name}' 의 지난 내용을 모두 지울까요? 문서는 그대로이고, 지운 이력은 되살릴 수 없습니다.", { name: LVPath.base(d.path) }), tx("지우기"), tx("변경 이력")))) return;
  try { await invoke("history_forget", { path: d.path }); } catch (e) { return toast(tMsg(String(e))); }
  if (h === HIST) refreshHistory();
}
// 문서 머리 아래 태그 줄 — 열린 문서의 태그. 누르면 목록을 거르고, 끝의 단추로 고친다. 태그가 없으면 줄을 숨긴다
function renderDocTags() {
  const el = $("doctags"), t = docTab();
  const d = t && !t.gone ? DOCS.find((x) => x.path === t.path) || t.doc : null;
  const tags = d ? tagsOf(d) : [];
  el.hidden = !tags.length;
  const qt = qTags(), own = new Set((d?.tags || []).map((x) => x.toLowerCase()));
  const html = tags.map((x) => {
    const k = x.toLowerCase(), doc = !own.has(k);
    return `<span class="tg${qt.includes(k) ? " on" : ""}${doc ? " doc" : ""}" data-tag="${esc(x)}" title="${esc(doc ? tx("문서에 적힌 태그 — 누르면 목록 거르기") : tx("이 태그로 거르기"))}">#${esc(x)}</span>`;
  }).join("") + (d && !d.external ? `<button class="bare ib sm" id="dt-edit" title="${esc(cmdTip("태그 달기 / 떼기…", "tags_edit"))}"><svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 13l.6-2.8L10.8 3 13 5.2 5.8 12.4z"/></svg></button>` : "");
  if (el.dataset.html !== html) { el.innerHTML = html; el.dataset.html = html; } // 그대로면 다시 그리지 않는다
}
$("doctags").addEventListener("click", (e) => {
  const tg = e.target.closest(".tg");
  if (tg) return toggleTagFilter(tg.dataset.tag);
  if (e.target.closest("#dt-edit") && docTab()) editTags(docTab().doc);
});
// 태그 이름 입력 → 배열(쉼표·공백으로 나눔). 다듬기·검사는 Rust(tags::clean)
const splitTags = (s) => s.split(/[\s,]+/).map((t) => t.replace(/^#+/, "")).filter(Boolean);
// 태그 달기·떼기 창 — 처음과 달라진 것만 보낸다(다른 창에서 단 태그를 덮지 않게)
function editTags(d) {
  const inList = DOCS.find((x) => x.path === d.path);
  if (!inList) return toast(tx("문서 폴더의 문서에만 태그를 달 수 있습니다"));
  d = inList;
  const dlg = $("dlg-tags"), inp = $("tg-in"), key = (t) => t.toLowerCase();
  const before = [...(d.tags || [])];
  inp.value = before.join(" ") + (before.length ? " " : "");
  $("tg-doc").textContent = d.title;
  $("tg-err").textContent = "";
  $("tg-fixed").hidden = !d.doc_tags?.length;
  $("tg-fixed").textContent = d.doc_tags?.length ? tx("문서에 적힌 태그: {t} — 문서를 고쳐야 바뀝니다", { t: d.doc_tags.map((t) => "#" + t).join(" ") }) : "";
  const draw = () => {
    const on = new Set(splitTags(inp.value).map(key));
    $("tg-all").innerHTML = tagList().slice(0, 40).map((t) => `<button type="button" class="tg${on.has(key(t.name)) ? " on" : ""}" data-tag="${esc(t.name)}">#${esc(t.name)}</button>`).join("");
  };
  const done = () => { dlg.close(); $("tg-ok").onclick = $("tg-no").onclick = $("tg-all").onclick = inp.oninput = inp.onkeydown = dlg.oncancel = null; };
  const submit = async () => {
    const now = splitTags(inp.value), nowK = new Set(now.map(key)), beforeK = new Set(before.map(key));
    const add = now.filter((t) => !beforeK.has(key(t))), remove = before.filter((t) => !nowK.has(key(t)));
    if (add.length || remove.length) {
      let nd;
      try { nd = await invoke("edit_tags", { path: d.path, add, remove }); } catch (e) { $("tg-err").textContent = tMsg(String(e)); return; }
      DOCS = DOCS.map((x) => (x.path === d.path ? nd : x));
      const t = tabOf(d.path);
      if (t) Object.assign(t.doc, { tags: nd.tags, doc_tags: nd.doc_tags });
    }
    done();
    onQuery();
  };
  $("tg-all").onclick = (e) => {
    const b = e.target.closest("[data-tag]");
    if (!b) return;
    const now = splitTags(inp.value), rest = now.filter((t) => key(t) !== key(b.dataset.tag));
    inp.value = [...(rest.length < now.length ? rest : [...now, b.dataset.tag]), ""].join(" ").trimStart();
    draw();
    inp.focus();
  };
  $("tg-ok").onclick = submit;
  $("tg-no").onclick = dlg.oncancel = done;
  inp.oninput = draw;
  inp.onkeydown = (e) => { if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); submit(); } };
  draw();
  dlg.showModal();
  inp.focus();
  inp.setSelectionRange(inp.value.length, inp.value.length);
}
function mark(text, ws) {
  let h = esc(text);
  for (const w of ws) {
    const re = new RegExp(esc(w).replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi");
    h = h.replace(re, (m) => `<mark>${m}</mark>`);
  }
  return h;
}
let ROWS = [];
const enabledRoots = () => (CONF?.roots || []).filter((r) => r.enabled);
const multiRoot = () => enabledRoots().length > 1;
const docLabel = (d) => (d.external ? d.rel : multiRoot() ? `${d.root} › ${d.rel}` : d.rel); // 바깥 파일은 전체 경로(~)
const underRoots = (p) => enabledRoots().some((r) => LVPath.under(p, r.path));
function renderRootFilter() {
  const rs = enabledRoots();
  $("rootbar").hidden = rs.length < 2;
  const cur = $("rootf").value;
  $("rootf").innerHTML = `<option value="">${esc(tx("모든 문서 폴더 ({n})", { n: rs.length }))}</option>` + rs.map((r) => `<option value="${esc(r.name)}">${esc(r.name)} — ${esc(tilde(r.path))}</option>`).join("");
  $("rootf").value = rs.some((r) => r.name === cur) ? cur : "";
}
function renderList() {
  const a = PERF.on ? performance.now() : 0;
  renderListInner();
  if (PERF.on) perfMark("renderList", performance.now() - a);
}
function renderListInner() {
  const ws = words();
  const k = $("kind").value;
  const rf = $("rootf").value;
  const qt = qTags();
  const tagHit = (d) => { const ks = tagsOf(d).map((t) => t.toLowerCase()); return qt.every((k) => ks.includes(k)); };
  const metaHit = (d) => ws.every((w) => (d.title + " " + d.root + " " + d.rel).toLowerCase().includes(w));
  const bms = k === "bm" ? new Set(bmList()) : null;
  ROWS = DOCS.filter((d) => (!k || (bms ? bms.has(d.path) : d.kind === k)) && (!rf || d.root === rf) && (!qt.length || tagHit(d)) && (!ws.length || metaHit(d) || (HITS && HITS[d.path])));
  if (ws.length) ROWS.sort((a, b) => (metaHit(b) - metaHit(a)) || ((HITS?.[b.path]?.count || 0) - (HITS?.[a.path]?.count || 0)) || (b.mtime - a.mtime));
  else if (CONF?.sort === "name") ROWS.sort((a, b) => koCompare(a.title, b.title));
  const pending = ws.length && HITS === null ? tx(" · 본문 검색 중…") : "";
  $("countn").textContent = tx("{shown} / {total}개", { shown: ROWS.length, total: DOCS.length }) + pending;
  const tree = CONF?.list_view === "tree";
  $("viewtog").classList.toggle("on", tree);
  $("foldall").hidden = $("unfoldall").hidden = !tree;
  $("viewtog").title = tree ? tx("목록으로 보기") : tx("폴더 구조로 보기");
  const byName = CONF?.sort === "name";
  $("sorttog").classList.toggle("name", byName);
  $("sorttog").title = byName ? tx("제목순 — 누르면 최신순") : tx("최신순 — 누르면 제목순");
  const open = new Set(TABS.map((t) => t.path));
  // 문서 한 줄 — 폴더 구조에서는 들여 쓰고(depth), 아래 줄에 경로 대신 파일 이름
  const item = (d, depth) => {
    const h = HITS && HITS[d.path];
    const snip = h ? `<div class="s">${tx("본문 {n}회", { n: h.count })} · …${mark(h.snippet, ws)}…</div>` : "";
    const cls = (ACTIVE === d.path ? " on" : "") + (open.has(d.path) ? " open" : "") + (depth != null ? " tr" : "");
    const where = depth != null ? mark(LVPath.base(d.rel), ws) : `${multiRoot() ? `<span class="rt">${mark(d.root, ws)}</span> › ` : ""}${mark(d.rel, ws)}`;
    return `<div class="it${cls}" data-p="${esc(d.path)}"${depth != null ? ` style="--d:${depth}"` : ""}><div class="t">${isBm(d.path) ? `<span class="bm" title="${esc(tx("책갈피"))}">★</span>` : ""}${mark(d.title, ws)}</div>
      <div class="m"><span class="tag ${d.kind}">${KIND_LABEL[d.kind] || d.kind}</span>${tagsOf(d).map((t) => `<span class="tg${qt.includes(t.toLowerCase()) ? " on" : ""}" data-tag="${esc(t)}" title="${esc(tx("이 태그로 거르기"))}">#${esc(t)}</span>`).join("")}${esc(day(d.mtime))} · ${where}</div>${snip}</div>`;
  };
  const kindOf = (d) => (HITS && HITS[d.path] ? "its" : "it");
  VL.rows = tree ? treeRows(ROWS, item, ws.length > 0 || qt.length > 0, kindOf) : ROWS.map((d) => ({ k: kindOf(d), p: d.path, html: () => item(d) }));
  vlLayout();
  vlDraw(true);
  renderStatus();
  renderDocTags();
}
// ── 목록 가상 스크롤 — 보이는 줄(+위아래 여유)만 DOM 에 둔다(문서 5,000개에서 목록 다시 그리기 450~570 ms → 보이는 줄만) ──
// 줄 = { k: 종류, p?: 문서 경로, html(): 그 줄 HTML }. 높이는 종류마다 일정하다(CSS: 한 줄 말줄임·본문 일치 2줄 고정) —
// 그린 줄에서 재어 기억하고(VL.h), 달라지면(목록 글꼴 설정 등) 위치를 다시 계산한다. 줄 사이 위치는 앞뒤 빈 칸(.vlpad)으로 맞춘다
const VL = { rows: [], tops: [], total: 0, h: { fd: 30, it: 52, its: 92 }, from: -1, to: -1 };
const VL_MORE = 20; // 보이는 줄 위아래로 더 그려 둘 줄 수
const VL_KEEP = 3; // 보이는 줄이 그려 둔 끝에서 이만큼 안쪽에 있는 동안은 다시 그리지 않는다(굴릴 때 줄을 매번 새로 만들지 않게)
function vlLayout() {
  let y = 0;
  VL.tops = VL.rows.map((r) => { const t = y; y += VL.h[r.k]; return t; });
  VL.total = y;
}
// 위치 y 가 들어 있는 줄 번호(이분 탐색)
function vlAt(y) {
  let lo = 0, hi = VL.rows.length - 1;
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (VL.tops[m] <= y) lo = m; else hi = m - 1; }
  return lo;
}
function vlDraw(force, measure = true) {
  const el = $("list"), n = VL.rows.length;
  const vh = el.clientHeight, st = Math.min(el.scrollTop, Math.max(0, VL.total - vh));
  const first = n ? vlAt(st) : 0, last = n ? vlAt(st + vh) : -1;
  if (!force && VL.to >= 0 && first >= Math.min(VL.from + VL_KEEP, VL.from === 0 ? 0 : Infinity) && last <= Math.max(VL.to - VL_KEEP, VL.to === n - 1 ? n - 1 : -Infinity)) return;
  const from = n ? Math.max(0, first - VL_MORE) : 0, to = n ? Math.min(n - 1, last + VL_MORE) : -1;
  VL.from = from;
  VL.to = to;
  const end = to >= 0 ? VL.tops[to] + VL.h[VL.rows[to].k] : 0;
  el.innerHTML = `<div class="vlpad" style="height:${n ? VL.tops[from] : 0}px"></div>` + VL.rows.slice(from, to + 1).map((r) => r.html()).join("") + `<div class="vlpad" style="height:${VL.total - end}px"></div>`;
  // 그린 줄로 종류별 높이를 잰다(종류마다 가장 큰 값) — 달라졌으면 위치를 다시 계산해 한 번만 더 그린다
  if (!measure) return;
  const seen = {};
  for (const row of el.children) {
    const k = row.classList.contains("fd") ? "fd" : row.classList.contains("it") ? (row.querySelector(".s") ? "its" : "it") : null;
    if (k) seen[k] = Math.max(seen[k] || 0, row.getBoundingClientRect().height);
  }
  let changed = false;
  for (const k in seen) if (seen[k] && Math.abs(seen[k] - VL.h[k]) > 0.01) { VL.h[k] = seen[k]; changed = true; }
  if (changed) { vlLayout(); vlDraw(true, false); }
}
// 그 문서 줄이 보이게 굴린다 — block "nearest"(이미 보이면 그대로) | "center"
function listReveal(path, block = "nearest") {
  const i = VL.rows.findIndex((r) => r.p === path);
  if (i < 0) return;
  const el = $("list"), top = VL.tops[i], h = VL.h[VL.rows[i].k], vh = el.clientHeight;
  if (block === "center") el.scrollTop = top - (vh - h) / 2;
  else if (top < el.scrollTop) el.scrollTop = top;
  else if (top + h > el.scrollTop + vh) el.scrollTop = top + h - vh;
  vlDraw(false);
}
let vlFrame = 0;
$("list").addEventListener("scroll", () => { if (!vlFrame) vlFrame = requestAnimationFrame(() => { vlFrame = 0; vlDraw(false); }); }, { passive: true });
new ResizeObserver(() => vlDraw(false)).observe($("list")); // 창·목록 크기가 바뀌면(목록 숨김 → 보임 포함)
// ── 폴더 구조 보기(설정 list_view = tree) — 문서 폴더 › 하위 폴더 › 문서. 폴더는 접고 편다(이 PC 에 기억) ──
// 검색 중에는 맞는 문서가 든 폴더를 모두 펼쳐 보인다. 폴더가 먼저, 문서는 목록 정렬 그대로.
// 폴더 순서: 검색어가 없고 목록 정렬이 최신순이면 그 안(하위 포함) 가장 최근 문서 시각순, 그 밖에는 이름순
const TREE_SHUT = "lv.treeShut";
const treeShut = () => new Set(Array.isArray(store.get(TREE_SHUT)) ? store.get(TREE_SHUT) : []);
function treeRows(rows, item, searching, kindOf) {
  const node = (name, key, dir) => ({ name, key, dir, dirs: new Map(), files: [], n: 0, t: 0 }); // t = 안의 가장 최근 수정 시각
  const roots = new Map();
  for (const d of rows) {
    if (!roots.has(d.root)) {
      const rp = d.path.slice(0, d.path.length - d.rel.length - 1); // 문서 폴더 경로(rel 은 / 로 나뉜다)
      roots.set(d.root, node(d.root, d.root, rp));
    }
    let nd = roots.get(d.root);
    nd.n++;
    nd.t = Math.max(nd.t, d.mtime);
    const sep = nd.dir.includes("\\") && !nd.dir.includes("/") ? "\\" : "/";
    const parts = d.rel.split("/");
    parts.pop();
    for (const p of parts) {
      if (!nd.dirs.has(p)) nd.dirs.set(p, node(p, nd.key + "/" + p, nd.dir + sep + p));
      nd = nd.dirs.get(p);
      nd.n++;
      nd.t = Math.max(nd.t, d.mtime);
    }
    nd.files.push(d);
  }
  const shut = searching ? new Set() : treeShut();
  const byName = (a, b) => koCompare(a.name, b.name);
  const order = !searching && CONF?.sort !== "name" ? (a, b) => b.t - a.t || byName(a, b) : byName;
  const out = [];
  const walk = (nd, depth) => {
    for (const c of [...nd.dirs.values()].sort(order)) {
      const closed = shut.has(c.key);
      out.push({ k: "fd", html: () => `<div class="fd${closed ? " shut" : ""}" data-k="${esc(c.key)}" data-dir="${esc(c.dir)}" style="--d:${depth}" title="${esc(c.key)}"><svg class="tw" viewBox="0 0 10 10" aria-hidden="true"><path d="M3.5 2 7 5l-3.5 3"/></svg>${FOLDER_IC}<span class="fn">${esc(c.name)}</span><span class="n">${c.n}</span></div>` });
      if (!closed) walk(c, depth + 1);
    }
    for (const d of nd.files) out.push({ k: kindOf(d), p: d.path, html: () => item(d, depth) });
  };
  if (roots.size === 1 && !multiRoot()) walk([...roots.values()][0], 0);
  else for (const r of roots.values()) {
    const closed = shut.has(r.key);
    out.push({ k: "fd", html: () => `<div class="fd rt${closed ? " shut" : ""}" data-k="${esc(r.key)}" data-dir="${esc(r.dir)}" style="--d:0"><svg class="tw" viewBox="0 0 10 10" aria-hidden="true"><path d="M3.5 2 7 5l-3.5 3"/></svg>${FOLDER_IC}<span class="fn">${esc(r.name)}</span><span class="n">${r.n}</span></div>` });
    if (!closed) walk(r, 1);
  }
  return out;
}
const FOLDER_IC = '<svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M2 3.5h4l1.5 1.5H14v7.5H2z"/></svg>';
function toggleFolder(key, open) {
  const s = treeShut();
  if (open ?? s.has(key)) s.delete(key); else s.add(key);
  store.set(TREE_SHUT, [...s]);
  renderList();
}
// 모든 폴더 열쇠(문서 폴더 전체 기준 — 거름·검색과 상관없이) — prefix 를 주면 그 폴더와 그 아래만
function allFolderKeys(prefix) {
  const keys = new Set();
  for (const d of DOCS) {
    if (d.external) continue;
    let key = d.root;
    keys.add(key);
    const parts = d.rel.split("/");
    parts.pop();
    for (const p of parts) { key += "/" + p; keys.add(key); }
  }
  return [...keys].filter((k) => !prefix || k === prefix || k.startsWith(prefix + "/"));
}
// 모두 접기·펴기(prefix 가 있으면 그 폴더와 하위 폴더만). 모두 접기라도 하나뿐인 문서 폴더(맨 위 단계가 안 보일 때)는 접지 않는다
function foldAll(open, prefix) {
  const s = treeShut();
  const keys = allFolderKeys(prefix);
  const single = !multiRoot();
  for (const k of keys) {
    if (open) s.delete(k);
    else if (!(single && !k.includes("/"))) s.add(k);
  }
  store.set(TREE_SHUT, [...s]);
  renderList();
}
// 그 문서가 든 폴더들을 편다(목록에서 보기)
function expandTo(d) {
  const s = treeShut();
  const parts = d.rel.split("/");
  parts.pop();
  let key = d.root;
  s.delete(key);
  for (const p of parts) { key += "/" + p; s.delete(key); }
  store.set(TREE_SHUT, [...s]);
}
let qTimer = null;
function onQuery() {
  HITS = words().length ? null : undefined;
  renderList();
  clearTimeout(qTimer);
  searchSeq++; // 앞서 보낸 검색의 결과는 버린다
  if (!words().length) return;
  qTimer = setTimeout(async () => {
    const seq = ++searchSeq;
    const res = await invoke("search", { query: words().join(" ") });
    if (seq !== searchSeq) return;
    HITS = Object.fromEntries(res.map((h) => [h.path, h]));
    renderList();
  }, 250);
}

// ── 탭 ─────────────────────────────────────────────────────────────────────
const tabOf = (p) => TABS.find((t) => t.path === p);
const activeTab = () => tabOf(ACTIVE);
const tabTitle = (t) => (t.special ? t.title() : t.doc.title); // 특수 탭(설정·변경 이력)은 화면 언어로

// 이미지 보기 — 화면 맞춤 ↔ 원본 크기(클릭), 해상도는 부모에 알린다
const imgPage = (url) => `<!doctype html><meta charset="utf-8"><style>
html,body{margin:0;height:100%;background:#1e2227}body{display:flex;align-items:center;justify-content:center;overflow:auto}
img{max-width:100%;max-height:100%;object-fit:contain;cursor:zoom-in;background:repeating-conic-gradient(#d0d4da 0 25%,#fff 0 50%) 0 0/16px 16px;-webkit-user-drag:none;user-select:none}
body.full{align-items:flex-start;justify-content:flex-start}body.full img{max-width:none;max-height:none;margin:auto;flex:none;cursor:grab}body.drag,body.drag img{cursor:grabbing!important}</style>
<body><img src="${url}" draggable="false" title="${tx("클릭: 화면 맞춤 ↔ 원본 크기 · 원본 크기에서 끌어 이동")}"><script>var i=document.querySelector('img'),b=document.body,sc=document.scrollingElement||document.documentElement;
i.onload=function(){parent.postMessage({lvImg:1,w:i.naturalWidth,h:i.naturalHeight},'*')};
i.onerror=function(){b.innerHTML='<p style="color:#f85149;font-family:sans-serif">${tx("이미지를 열 수 없음")}</p>'};
// 원본 크기에서 끌어 이동(4 px 넘게 움직이면 끌기 — 그때는 맞춤 전환을 하지 않는다). 스크롤되는 것은 body 가 아니라 문서(body 의 overflow 는 뷰포트로 넘어간다)
var down=null,moved=false;
i.addEventListener('mousedown',function(e){if(e.button!==0)return;down={x:e.clientX,y:e.clientY};moved=false;e.preventDefault();});
addEventListener('mousemove',function(e){if(!down)return;if(!(e.buttons&1)){down=null;b.classList.remove('drag');return;}
var dx=e.clientX-down.x,dy=e.clientY-down.y;if(!moved&&Math.abs(dx)+Math.abs(dy)<4)return;
if(!b.classList.contains('full'))return;moved=true;b.classList.add('drag');sc.scrollLeft-=dx;sc.scrollTop-=dy;down={x:e.clientX,y:e.clientY};});
addEventListener('mouseup',function(){down=null;b.classList.remove('drag');});
// 클릭: 맞춤 ↔ 원본. 원본으로 갈 때는 누른 자리가 포인터 밑에 오게
i.addEventListener('click',function(e){if(moved){moved=false;return;}var r=i.getBoundingClientRect(),fx=(e.clientX-r.left)/r.width,fy=(e.clientY-r.top)/r.height;
var full=b.classList.toggle('full');if(full){sc.scrollLeft=fx*i.naturalWidth-e.clientX;sc.scrollTop=fy*i.naturalHeight-e.clientY;}});<\/script><script>${FIND_JS}<\/script></body>`;

// ── 보이지 않는 탭은 읽지 않는다 — 문서마다 화면 메모리를 수~50 MB 쓴다(11-10 측정: 탭 8 개 복원 249 MB, 탭 0 개 92 MB).
// 숨은 탭의 load 는 '읽을 것'으로 표시만 하고 틀을 비운다. 탭을 보일 때(showPane) 읽고, 보던 스크롤 자리로 돌려놓는다.
function unloadFrame(tab) {
  tab.loaded = false;
  tab.frame.removeAttribute("srcdoc");
  tab.frame.src = "about:blank";
}
async function load(tab, bust) {
  if (tab.special) return;
  if (tab.path !== ACTIVE || tab.mode !== "view") {
    tab.pending = { bust: !!(bust || tab.pending?.bust) };
    if (tab.loaded) unloadFrame(tab);
    return;
  }
  tab.pending = null;
  tab.loaded = true;
  const d = tab.doc;
  if (d.kind === "image") {
    tab.frame.removeAttribute("src");
    tab.frame.srcdoc = imgPage(docUrl(d.path, bust ? Date.now() : 0));
  } else if (d.kind === "pdf") {
    tab.frame.removeAttribute("srcdoc");
    tab.frame.src = docUrl(d.path, bust ? Date.now() : 0);
  } else if (d.kind === "html") {
    tab.frame.removeAttribute("srcdoc");
    tab.frame.src = docUrl(d.path, bust ? Date.now() : 0);
  } else {
    try {
      tab.frame.srcdoc = await mdPage(await invoke("render_md", { path: d.path }), dirUrl(d.path));
    } catch (e) {
      tab.frame.srcdoc = `<p style="color:#cf222e;font-family:sans-serif;padding:20px">${esc(tx("열 수 없음: {e}", { e: tMsg(String(e)) }))}</p>`;
    }
  }
}

// 미리보기 탭 — 목록에서 한 번 누르면 미리보기 탭 하나에 열고(다음 한 번 누름은 그 탭 내용을 바꿈),
// 두 번 누르면(또는 탭을 두 번 누름·편집 시작·'계속 열어 두기') 일반 탭으로 확정한다. 제목은 기울임꼴.
function pinTab(t) {
  if (!t?.preview) return;
  t.preview = false;
  renderTabs();
  persist();
}
function openDoc(d, preview = false, background = false) {
  let t = tabOf(d.path);
  if (t) {
    if (!preview) pinTab(t);
    activate(d.path);
    return t;
  }
  const pv = preview && TABS.find((x) => x.preview);
  if (pv && !pv.dirty && pv.mode === "view" && !pv.ed) {
    // 지금 미리보기 탭의 내용을 바꾼다(같은 자리·같은 틀)
    Object.assign(pv, { path: d.path, doc: d, gone: false, conflict: false, base: 0, imgDims: null, find: null, scroll: null, loaded: false, pending: null });
    load(pv);
    pluginEvent("doc.opened", pcDocCtx(d).doc);
    activate(d.path);
    return pv;
  }
  if (pv) pinTab(pv); // 고치는 중인 미리보기는 확정해 두고 새 미리보기를 연다
  {
    const frame = document.createElement("iframe");
    frame.hidden = true;
    frame.addEventListener("load", () => {
      frame.dataset.loaded = "1";
      const t = TABS.find((x) => x.frame === frame);
      if (t?.loaded && t.scroll) { try { frame.contentWindow.postMessage({ lvDo: "scrollTo", x: t.scroll[0], y: t.scroll[1] }, "*"); } catch {} }
      if (t && t.mode === "view") refindOnLoad(t); // 다시 불러오면 칠이 사라진다
      if (t?.jump != null) { try { frame.contentWindow.postMessage({ lvDo: "jump", id: t.jump }, "*"); } catch {} t.jump = null; } // 링크로 연 문서의 #섹션
    });
    $("frames").appendChild(frame);
    t = { path: d.path, doc: d, frame, gone: false, mode: "view", ed: null, base: 0, dirty: false, conflict: false, preview };
    TABS.push(t);
    load(t); // 보이지 않으면(배경 열기) 읽기를 미룬다
    pluginEvent("doc.opened", pcDocCtx(d).doc);
  }
  if (!background) activate(d.path);
  else { renderTabs(); persist(); } // 뒤에 연 탭도 탭 줄·복원 목록에
  return t;
}

function showPane(t, on) {
  const show = on && t.mode === "view";
  if (show && (t.pending || !t.loaded) && !t.special) { load(t, t.pending?.bust); }
  const wasHidden = t.frame.hidden;
  t.frame.hidden = !show;
  if (t.ed) t.ed.box.hidden = !(on && t.mode === "edit");
  if (show && wasHidden) repaintFrame(t.frame);
  if (on && t.mode === "edit" && t.ed) repaintFrame(t.ed.pv);
}
// 숨겨 두었던 문서를 다시 보일 때 다시 그리기를 재촉한다(엔진 특성 staleHiddenFrame 일 때만) — 오래 안 본 탭으로 오면 흰 화면으로 있다가
// 스크롤 등 이벤트가 있어야 그려지던 것(사용자 보고, 11-08 시험 환경에선 재현 안 됨). 문서 안 1 px 스크롤 왕복 +
// 틀 불투명도를 한 프레임 바꿨다 되돌림(스크립트를 못 넣는 PDF 도 다시 합성되게)
function repaintFrame(f) {
  if (!f || !LVWebview.has("staleHiddenFrame")) return;
  try { f.contentWindow?.postMessage({ lvDo: "repaint" }, "*"); } catch {}
  f.style.opacity = "0.999";
  requestAnimationFrame(() => requestAnimationFrame(() => { f.style.opacity = ""; }));
}

function activate(p) {
  perfMark("activate");
  ACTIVE = p && tabOf(p) ? p : null;
  if (ACTIVE) { tabOf(ACTIVE).seen = Date.now(); enforceTabLimit(); }
  for (const t of TABS) showPane(t, t.path === ACTIVE);
  const t = activeTab();
  $("empty").hidden = !!t;
  $("acts").hidden = !t || t.gone || !!t.special;
  $("btn-edit").hidden = !!t && !t.special && viewOnly(t.doc);
  $("btn-edit").title = cmdTip(t && t.mode === "edit" ? "보기로 전환" : "편집", "toggle_edit");
  $("btn-edit").classList.toggle("on", !!t && t.mode === "edit");
  $("btn-save").hidden = !t || t.mode !== "edit";
  renderPtitle(t);
  setTitle(t);
  // 문서 머리 제목에는 툴팁을 달지 않는다 — 경로는 상태바(st-doc)에 있고, 머리 위를 지날 때마다 떠서 걸리적거렸다
  renderTabs();
  renderList();
  showFindFor(t);
  pluginActiveChanged(t);
  if (ACTIVE === HISTORY) refreshHistory();
  listReveal(ACTIVE);
  document.querySelector("#tabs .tab.on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  persist();
}

// 닫은 탭 기록 — "닫은 탭 다시 열기"(Ctrl+Shift+T)용, 최근 30개
const CLOSED = [];
function dropTab(t) {
  if (!t.special) {
    const i = CLOSED.findIndex((c) => c.path === t.path);
    if (i >= 0) CLOSED.splice(i, 1);
    CLOSED.push({ path: t.path, at: TABS.indexOf(t) }); // 다시 열 때 같은 자리로
    if (CLOSED.length > 30) CLOSED.shift();
  }
  t.frame.remove();
  t.ed?.box.remove();
  if (t.path === HISTORY) HIST = null;
  TABS.splice(TABS.indexOf(t), 1);
  discardIfBlank(t);
}
async function closeTab(p) {
  const t = tabOf(p);
  if (!t) return;
  if (t.dirty && !(await ask(tx("'{title}' 의 저장하지 않은 변경을 버리고 닫을까요?", { title: t.doc.title }), tx("버리고 닫기"), tx("저장 안 됨")))) return;
  const i = TABS.indexOf(t);
  dropTab(t);
  if (ACTIVE === p) ACTIVE = TABS.length ? TABS[Math.min(i, TABS.length - 1)].path : null;
  activate(ACTIVE);
}
async function closeTabs(keep) {
  await closeSet(TABS.filter((t) => t.path !== keep), keep);
}
// 탭 여러 개 닫기 — 저장 안 된 것이 있으면 한 번만 묻는다. next: 닫은 뒤 볼 탭(없으면 지금 탭, 그것도 닫혔으면 가까운 탭)
async function closeSet(list, next) {
  if (!list.length) return;
  const dirty = list.filter((t) => t.dirty);
  if (dirty.length && !(await ask(tx("저장하지 않은 문서 {n}개의 변경을 버리고 닫을까요?", { n: dirty.length }), tx("버리고 닫기"), tx("저장 안 됨")))) return;
  const i = TABS.findIndex((t) => t.path === ACTIVE);
  for (const t of list) dropTab(t);
  if (next === undefined) next = tabOf(ACTIVE) ? ACTIVE : TABS.length ? TABS[Math.max(0, Math.min(i, TABS.length - 1))].path : null;
  activate(next);
}
async function reopenClosed() {
  while (CLOSED.length) {
    const { path, at } = CLOSED.pop();
    if (tabOf(path)) { activate(path); return; }
    const d = await docAt(path);
    if (!d) continue;
    const t = openDoc(d);
    TABS.splice(TABS.indexOf(t), 1);
    TABS.splice(Math.min(at, TABS.length), 0, t);
    activate(path);
    return;
  }
  toast(tx("다시 열 탭이 없습니다"));
}
function moveTab(t, dir) {
  const i = TABS.indexOf(t), j = i + dir;
  if (i < 0 || j < 0 || j >= TABS.length) return;
  [TABS[i], TABS[j]] = [TABS[j], TABS[i]];
  renderTabs();
  persist();
}
function cycle(dir) {
  if (!TABS.length) return;
  const i = Math.max(0, TABS.findIndex((t) => t.path === ACTIVE));
  activate(TABS[(i + dir + TABS.length) % TABS.length].path);
}

function renderTabs() {
  requestAnimationFrame(updateTabOverflow);
  if (!$("tablist").hidden) renderTabList();
  $("tabs").innerHTML = TABS.map((t) => `<div class="tab${t.path === ACTIVE ? " on" : ""}${t.gone ? " gone" : ""}${t.preview ? " preview" : ""}" data-p="${esc(t.path)}" title="${esc(t.special ? t.title() : docLabel(t.doc))}${t.gone ? tx(" (삭제됨)") : ""}${t.preview ? esc(tx(" (미리보기 — 두 번 눌러 계속 열어 두기)")) : ""}">
    <span class="k ${t.doc.kind}"></span><span class="tt">${esc(tabTitle(t))}</span>${penMark(t)}<span class="x ib xs" title="${tx("닫기 (Ctrl+W)")}">${ICON.x}</span></div>`).join("");
}

// ── 탭 막대 넘침: 스크롤 막대는 숨기고, 양끝 흐림·화살표와 "▾ 개수" 버튼으로 보여 준다 ─────────
function updateTabOverflow() {
  const el = $("tabs");
  const over = el.scrollWidth > el.clientWidth + 1;
  $("tfl").hidden = !(over && el.scrollLeft > 2);
  $("tfr").hidden = !(over && el.scrollLeft < el.scrollWidth - el.clientWidth - 2);
  $("tabmore").hidden = !over && $("tablist").hidden;
  $("tabmore").innerHTML = `${ICON.tabs}<span>${TABS.length}</span>`;
}
$("tabs").addEventListener("scroll", updateTabOverflow);
window.addEventListener("resize", updateTabOverflow);
// 세로 휠로 가로 넘기기
$("tabs").addEventListener("wheel", (e) => {
  const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
  if (!d) return;
  e.preventDefault();
  $("tabs").scrollLeft += d * (e.deltaMode === 1 ? 40 : 1);
}, { passive: false });
$("tfl").onclick = () => { $("tabs").scrollLeft -= $("tabs").clientWidth * 0.8; };
$("tfr").onclick = () => { $("tabs").scrollLeft += $("tabs").clientWidth * 0.8; };

// 열린 탭 목록(찾기·고르기·닫기)
let tlSel = 0;
function renderTabList() {
  const q = $("tlq").value.trim().toLowerCase();
  const rows = TABS.filter((t) => !q || (tabTitle(t) + " " + (t.special ? "" : docLabel(t.doc))).toLowerCase().includes(q));
  tlSel = Math.min(tlSel, Math.max(0, rows.length - 1));
  $("tlitems").innerHTML = rows.map((t, i) => `<div class="tli${t.path === ACTIVE ? " on" : ""}${i === tlSel ? " sel" : ""}" data-p="${esc(t.path)}">
    <span class="k ${t.doc.kind}"></span><span class="tt">${esc(tabTitle(t))}</span>${penMark(t)}
    <span class="tp">${esc(t.special ? "" : docLabel(t.doc))}</span><span class="x ib xs" title="${tx("닫기")}">${ICON.x}</span></div>`).join("") ||
    `<div class="tli" style="color:var(--mut)">${tx("일치하는 탭 없음")}</div>`;
  return rows;
}
function openTabList() {
  $("tablist").hidden = false;
  $("tabmore").hidden = false;
  $("tlq").value = "";
  tlSel = Math.max(0, TABS.findIndex((t) => t.path === ACTIVE));
  renderTabList();
  $("tlq").focus();
  $("tlitems").querySelector(".sel")?.scrollIntoView({ block: "nearest" });
}
function closeTabList() {
  $("tablist").hidden = true;
  updateTabOverflow();
}
$("tabnew").onclick = () => newDoc();
$("tabmore").onclick = () => ($("tablist").hidden ? openTabList() : closeTabList());
$("tlq").addEventListener("input", () => { tlSel = 0; renderTabList(); });
$("tlq").addEventListener("keydown", (e) => {
  const rows = renderTabList();
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    tlSel = (tlSel + (e.key === "ArrowDown" ? 1 : -1) + rows.length) % Math.max(1, rows.length);
    renderTabList();
    $("tlitems").querySelector(".sel")?.scrollIntoView({ block: "nearest" });
  } else if (e.key === "Enter" && rows[tlSel]) {
    closeTabList();
    activate(rows[tlSel].path);
  } else if (e.key === "Escape") {
    closeTabList();
  }
});
$("tlitems").addEventListener("click", (e) => {
  const it = e.target.closest(".tli[data-p]");
  if (!it) return;
  if (e.target.classList.contains("x")) { closeTab(it.dataset.p); setTimeout(() => !$("tablist").hidden && renderTabList(), 0); return; }
  closeTabList();
  activate(it.dataset.p);
});
document.addEventListener("mousedown", (e) => {
  if (!$("tablist").hidden && !e.target.closest("#tablist,#tabmore")) closeTabList();
});

// 탭 개수 상한 — 넘으면 가장 오래 안 본 탭부터 닫는다(저장 안 된 탭·설정 탭·지금 탭 제외)
function enforceTabLimit() {
  const max = CONF?.max_tabs || 0;
  if (!max) return;
  const cands = TABS.filter((t) => !t.special && !t.dirty && t.path !== ACTIVE).sort((a, b) => (a.seen || 0) - (b.seen || 0));
  let n = TABS.filter((t) => !t.special).length;
  for (const t of cands) {
    if (n <= max) break;
    dropTab(t);
    n--;
  }
}

function persist() {
  store.set(LS.tabs, TABS.filter((t) => t.path !== HISTORY).map((t) => t.path)); // 이력 탭은 임시 — 되살리지 않는다
  store.set("lv.preview", TABS.find((t) => t.preview)?.path || null);
  store.set(LS.active, ACTIVE === HISTORY ? HIST.d.path : ACTIVE);
}

// ── 편집 ───────────────────────────────────────────────────────────────────
let pvTimer = null;
// 미리보기 부분 갱신 — 문서를 통째로 다시 만들면(srcdoc) 스크립트·스타일을 매번 다시 읽어 54~200 ms 화면이 멈췄다(11-10 측정).
// 같은 바탕(기준 주소·글꼴·설정·불러온 라이브러리)이면 본문(#lvmd)만 바꿔 끼우고 수식·색칠·도표를 그 부분에만 다시 입힌다.
// 새 본문이 아직 안 불러온 라이브러리(수식·코드·도표)를 쓰기 시작하면 통째로 다시 만든다.
function pvKey(t, html) {
  const need = (html.includes('class="language-mermaid"') ? "M" : "") + (hasMath(html) ? "K" : "") + (hasCode(html) ? "C" : "");
  return { base: dirUrl(t.path), style: JSON.stringify([CONF?.body_font, CONF?.body_font_size, CONF?.code_autodetect, CONF?.code_wrap, mdLabels()]), need };
}
function patchPreview(t, html) {
  const k = t.ed.pvKey, n = pvKey(t, html);
  let doc, root;
  try { doc = t.ed.pv.contentDocument; root = doc?.getElementById("lvmd"); } catch { return false; }
  if (!root || !k || k.base !== n.base || k.style !== n.style || [...n.need].some((c) => !k.need.includes(c))) return false;
  const a = performance.now();
  root.innerHTML = html;
  const w = t.ed.pv.contentWindow;
  w.__lvMer?.(root);
  w.__lvKatex?.(root);
  w.__lvHljs?.(root);
  perfMark("preview patch", performance.now() - a);
  if (t.mode === "edit") refindOnLoad(t); // 바꿔 끼우며 사라진 찾기 표시를 다시
  return true;
}
function preview(t) {
  clearTimeout(pvTimer);
  pvTimer = setTimeout(async () => {
    const text = t.ed.ta.value;
    t.ed.pvAt = performance.now();
    if (t.doc.kind === "md") {
      const html = await perfTime("render_md_text", () => invoke("render_md_text", { text }));
      if (!patchPreview(t, html)) {
        t.ed.pvKey = pvKey(t, html);
        t.ed.pv.srcdoc = await mdPage(html, dirUrl(t.path));
      }
    }
    else {
      // HTML 원문 미리보기 — 상대 링크가 풀리게 <base> 를 넣는다
      const base = `<base href="${dirUrl(t.path)}">`;
      const page = /<head[^>]*>/i.test(text) ? text.replace(/<head[^>]*>/i, (m) => m + base) : base + text;
      t.ed.pv.srcdoc = page + `<script>${FIND_JS}<\/script>`;
    }
  }, 300);
}

// ── 편집기 그림 넣기: 그림은 문서 옆 `<문서 이름>.assets/` 에 저장하고 상대 경로로 넣는다 ──
const IMG_RE = /\.(png|jpe?g|gif|svg|webp)$/i;
const IMG_TYPE_EXT = { "image/png": "png", "image/jpeg": "jpg", "image/gif": "gif", "image/webp": "webp", "image/svg+xml": "svg" };
const stamp = () => { const d = new Date(), z = (n) => String(n).padStart(2, "0"); return `${d.getFullYear()}${z(d.getMonth() + 1)}${z(d.getDate())}-${z(d.getHours())}${z(d.getMinutes())}${z(d.getSeconds())}`; };
const altOf = (rel) => rel.split("/").pop().replace(/\.[^.]+$/, "");
async function copyImages(t, paths) {
  const items = [];
  for (const src of paths) {
    try { const rel = await invoke("copy_asset", { doc: t.path, src }); items.push({ rel, alt: altOf(rel) }); }
    catch (e) { toast(String(e)); }
  }
  return items;
}
function insertImages(t, items) {
  if (!items.length) return;
  EditFormat.insertImages(t.ed.ta, t.doc.kind, items);
  toast(tx("그림 {n}개를 넣었습니다", { n: items.length }));
}
// 도구 막대 '그림 넣기' — 파일을 골라 복사
EditFormat.init({ pickImage: async (ta) => {
  const t = TABS.find((x) => x.ed?.ta === ta);
  if (!t) return;
  const ps = await window.__TAURI__.dialog.open({
    multiple: true,
    defaultPath: LVPath.dir(t.path),
    filters: [{ name: tx("그림"), extensions: ["png", "jpg", "jpeg", "gif", "svg", "webp"] }],
  });
  const list = (ps == null ? [] : Array.isArray(ps) ? ps : [ps]).map((p) => (typeof p === "string" ? p : p.path));
  ta.focus();
  insertImages(t, await copyImages(t, list));
} });
// 붙여넣기 — 스크린샷(그림 바이트) 또는 파일 관리자에서 복사한 그림 파일
async function pasteImages(t, e) {
  const cd = e.clipboardData;
  if (!cd) return;
  const files = [...cd.files].filter((f) => IMG_TYPE_EXT[f.type]);
  const uris = files.length ? [] : (cd.getData("text/uri-list") || "").split(/\r?\n/).filter((u) => u.startsWith("file://") && IMG_RE.test(u));
  if (!files.length && !uris.length) return;
  e.preventDefault();
  const items = [];
  for (const f of files) {
    const name = f.name && !/^image\.\w+$/i.test(f.name) && IMG_RE.test(f.name) ? f.name : `image-${stamp()}.${IMG_TYPE_EXT[f.type]}`;
    try {
      const rel = await invoke("save_asset", new Uint8Array(await f.arrayBuffer()), { headers: { "x-doc": encodeURIComponent(t.path), "x-name": encodeURIComponent(name) } });
      items.push({ rel, alt: altOf(rel) });
    } catch (err) { toast(String(err)); }
  }
  items.push(...(await copyImages(t, uris.map((u) => LVPath.fromUrl(u)).filter(Boolean))));
  insertImages(t, items);
}
// 끌어 놓기 — 창에 떨군 파일은 Tauri 가 경로로 넘긴다.
// 편집 중인 탭에 그림만 떨구면 커서 자리에 넣고, 그 밖에는 문서를 탭으로 연다(문서 폴더 밖이면 바깥 파일로).
// 폴더를 떨구면 문서 폴더로 추가할지 묻는다. 끄는 동안은 창 위에 안내를 띄운다
const dropInsertsImages = (paths) => { const t = activeTab(); return !!(t && !t.special && t.mode === "edit" && paths.length && paths.every((p) => IMG_RE.test(p))); };
function dropHint(paths) {
  let el = $("drophint");
  if (!paths) { if (el) el.hidden = true; return; }
  if (!el) { el = document.createElement("div"); el.id = "drophint"; document.body.appendChild(el); }
  el.textContent = dropInsertsImages(paths) ? tx("놓으면 그림 넣기") : tx("놓으면 열기");
  el.hidden = false;
}
listen("tauri://drag-enter", (e) => dropHint(e.payload?.paths || []));
listen("tauri://drag-leave", () => dropHint(null));
listen("tauri://drag-drop", async (e) => {
  dropHint(null);
  const paths = e.payload?.paths || [];
  if (!paths.length) return;
  if (dropInsertsImages(paths)) {
    const t = activeTab();
    t.ed.ta.focus();
    return insertImages(t, await copyImages(t, paths));
  }
  openDropped(paths).catch((err) => toast(tMsg(String(err))));
});
async function openDropped(paths) {
  const kinds = await invoke("classify_paths", { paths });
  const docs = kinds.filter(([, k]) => k !== "dir" && k !== "other").map(([p]) => p);
  const dirs = kinds.filter(([, k]) => k === "dir").map(([p]) => p);
  const other = kinds.filter(([, k]) => k === "other").map(([p]) => LVPath.base(p));
  for (const p of docs.slice(0, 20)) await openPath(p); // 마지막 것이 보인다
  if (docs.length > 20) toast(tx("앞의 문서 {n}개만 열었습니다", { n: 20 }));
  for (const d of dirs) {
    if (CONF.roots.some((r) => r.path === d)) { toast(tx("이미 문서 폴더입니다: {p}", { p: tilde(d) })); continue; }
    if (!(await ask(tx("'{p}' 를 문서 폴더로 추가할까요?", { p: tilde(d) }), tx("추가"), tx("문서 폴더 추가")))) continue;
    await setConf({ roots: [...CONF.roots, { name: "", path: d, enabled: true }] }, null, null);
    const st = tabOf(SETTINGS);
    if (st) renderSettings(st.frame);
  }
  if (other.length) toast(tx("열 수 없는 형식: {n}", { n: other.slice(0, 3).join(", ") + (other.length > 3 ? " …" : "") }), 4000);
}

async function enterEdit(t) {
  pinTab(t); // 편집하면 탭 확정
  if (!t.ed) {
    const box = document.createElement("div");
    box.className = "ed";
    box.hidden = true;
    box.innerHTML = `<div class="edl"><div class="edbar" role="toolbar">${EditFormat.toolbarHtml()}</div><div class="edw"><div class="edhl" aria-hidden="true" hidden></div><textarea spellcheck="false"></textarea></div></div><iframe></iframe>`;
    $("frames").appendChild(box);
    t.ed = { box, ta: box.querySelector("textarea"), pv: box.querySelector("iframe"), bar: box.querySelector(".edbar"), hl: box.querySelector(".edhl") };
    // 편집창 찾기 표시 — 겹판을 편집창 스크롤·크기에 맞춘다
    t.ed.ta.addEventListener("scroll", () => { if (!t.ed.hl.hidden) t.ed.hl.scrollTop = t.ed.ta.scrollTop; }, { passive: true });
    new ResizeObserver(() => { if (!t.ed.hl.hidden) { edHlFit(t); t.ed.hl.scrollTop = t.ed.ta.scrollTop; } }).observe(t.ed.ta);
    t.ed.hist = EditFormat.history(t.ed.ta); // 되돌리기 기록(입력 처리기보다 먼저 붙인다)
    // 서식 도구 — 누르는 동안 편집기 초점·선택을 잃지 않게(mousedown 기본 동작 막음)
    t.ed.bar.addEventListener("mousedown", (e) => { if (e.target.closest(".edb")) e.preventDefault(); });
    t.ed.bar.addEventListener("click", (e) => {
      const b = e.target.closest(".edb");
      if (b) EditFormat.apply(t.ed.ta, t.doc.kind, b.dataset.fmt);
    });
    t.ed.pv.addEventListener("load", () => { perfMark("preview load", performance.now() - (t.ed.pvAt || 0)); if (t.mode === "edit") refindOnLoad(t); }); // 미리보기를 다시 그리면 다시 찾기
    applyEditorStyle(t);
    t.ed.ta.addEventListener("input", () => {
      if (!t.dirty) { t.dirty = true; renderTabs(); renderStatus(); }
      preview(t);
      if (t.find?.open && t.find.q) { clearTimeout(t.ed.fT); t.ed.fT = setTimeout(() => t.mode === "edit" && edFind(t, 0), 120); } // 고친 글로 찾기 표시 다시
      if (CONF?.autosave) {
        clearTimeout(t.autosave);
        t.autosave = setTimeout(() => t.dirty && save(t, true), 1500);
      }
    });
    t.ed.ta.addEventListener("paste", (e) => pasteImages(t, e));
  }
  if (!t.dirty) {
    try {
      t.ed.ta.value = await invoke("read_text", { path: t.path });
      t.ed.hist.reset(); // 파일에서 새로 읽은 글이 되돌리기의 출발점
    } catch (e) {
      toast(String(e));
      return;
    }
    t.base = t.doc.mtime;
    t.conflict = false;
  }
  t.mode = "edit";
  preview(t);
  activate(t.path);
  t.ed.ta.focus();
}

async function toggleEdit() {
  const t = activeTab();
  if (!t || t.gone || t.special) return;
  if (viewOnly(t.doc)) return toast(tx("{kind} 는 보기만 됩니다", { kind: KIND_LABEL[t.doc.kind] }));
  if (t.mode === "edit") {
    if (t.dirty && !(await ask(tx("저장하지 않은 변경이 있습니다. 보기로 돌아가면 변경을 버립니다."), tx("버리고 보기"), tx("저장 안 됨")))) return;
    t.dirty = false;
    t.mode = "view";
    load(t, true);
    activate(t.path);
  } else {
    enterEdit(t);
  }
}

function applyEditorStyle(t) {
  if (!t.ed || !CONF) return;
  t.ed.ta.style.fontSize = CONF.editor_font_size + "px";
  t.ed.ta.style.tabSize = CONF.tab_size;
}

async function save(t = activeTab(), auto = false) {
  perfMark(auto ? "autosave" : "save");
  if (!t || !TABS.includes(t)) t = activeTab(); // 탭이 아닌 값(클릭 이벤트 등)이 오면 지금 탭
  if (!t || t.mode !== "edit") return;
  const args = { path: t.path, text: t.ed.ta.value, baseMtime: t.base, force: false, auto };
  try {
    t.base = await invoke("write_text", args);
  } catch (e) {
    if (String(e) !== "CONFLICT") return toast(String(e));
    if (!(await ask(tx("편집을 시작한 뒤 이 파일이 디스크에서 바뀌었습니다(다른 프로그램·생성 스크립트). 덮어쓸까요?"), tx("덮어쓰기"), tx("충돌")))) return;
    t.base = await invoke("write_text", { ...args, force: true });
  }
  t.dirty = false;
  t.conflict = false;
  t.doc = { ...t.doc, mtime: t.base };
  if (!auto) toast(tx("저장됨"));
  renderTabs();
  renderStatus();
}

// ── 새 문서·설정 ───────────────────────────────────────────────────────────
async function fillDirs() {
  const dirs = await invoke("list_dirs", { root: $("new-root").value });
  NEW_DIRS = dirs;
}
let NEW_DIRS = [];
LVControls.attachSuggest($("new-dir"), () => NEW_DIRS);
$("new-root").addEventListener("change", fillDirs);
// 글 입력 대화상자 → Promise<string|null>. check(값) 이 오류 문구를 돌려주면 닫지 않고 보여 준다(비동기 가능)
function prompt2(title, label, value, { ok = tx("확인"), select = null, check = null } = {}) {
  return new Promise((res) => {
    const d = $("dlg-prompt");
    $("pr-title").textContent = title;
    $("pr-label").textContent = label;
    $("pr-ok").textContent = ok;
    $("pr-err").textContent = "";
    const inp = $("pr-in");
    inp.value = value;
    const done = (v) => { d.close(); $("pr-ok").onclick = $("pr-no").onclick = inp.onkeydown = null; res(v); };
    const submit = async () => {
      const v = inp.value;
      const err = check ? await check(v) : "";
      if (err) { $("pr-err").textContent = tMsg(err); return; }
      done(v);
    };
    $("pr-ok").onclick = submit;
    $("pr-no").onclick = () => done(null);
    inp.onkeydown = (e) => { if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); submit(); } };
    d.oncancel = () => done(null);
    d.showModal();
    inp.focus();
    if (select) inp.setSelectionRange(...select);
    else inp.select();
  });
}

// 새 문서 — 묻지 않고 바로 만든다(NOTE_날짜_시각). 위치는 지금 문서의 폴더(near = 목록에서 고른 문서의 폴더), 없으면 첫 문서 폴더 맨 위.
// 이름·위치는 나중에 '이름·위치 정하기'(F2)로. 아무것도 안 쓰고 닫으면 지운다(discard_blank)
const NEW_KIND = "lv.newKind";
// 바로 시작한 문서 판정·이름 형식은 Rust(is_auto_name·create_doc stamp) — 화면은 Doc.auto 만 본다
function newPlace(near) {
  const rs = enabledRoots();
  const t = activeTab();
  const cur = near || (t && !t.special ? t.doc : null);
  const root = cur && rs.some((r) => r.name === cur.root) ? cur.root : rs[0].name;
  const dir = cur && cur.root === root && cur.rel?.includes("/") ? cur.rel.slice(0, cur.rel.lastIndexOf("/")) : "";
  return { root, dir };
}
async function newDoc(near) {
  if (!enabledRoots().length) return toast(tx("켜 둔 문서 폴더가 없습니다 — 설정에서 켜세요"));
  const { root, dir } = newPlace(near);
  const kind = store.get(NEW_KIND) === "html" ? "html" : "md";
  const n = new Date(), pad = (x) => String(x).padStart(2, "0");
  const stamp = `${n.getFullYear()}-${pad(n.getMonth() + 1)}-${pad(n.getDate())}_${pad(n.getHours())}${pad(n.getMinutes())}${pad(n.getSeconds())}`;
  let path;
  try { path = await invoke("create_doc", { root, dir, name: "", kind, title: "", blank: true, stamp }); } catch (e) { return toast(tMsg(String(e))); }
  DOCS = await invoke("list_docs");
  const d = DOCS.find((x) => x.path === path);
  if (!d) return;
  const t = openDoc(d);
  t.fresh = true;
  await enterEdit(t);
  // 제목 자리에 커서 — md 는 '# ' 뒤, html 은 <h1> 안
  const ta = t.ed?.ta;
  if (ta) {
    const v = ta.value;
    const at = kind === "md" ? 2 : v.indexOf("<h1>") >= 0 ? v.indexOf("<h1>") + 4 : v.length;
    ta.focus();
    ta.setSelectionRange(at, at);
  }
}
// 바로 시작한 문서를 닫을 때 — 아무것도 안 썼으면 파일을 지운다(닫은 탭 기록에서도 뺀다)
function discardIfBlank(t) {
  if (!t.fresh) return;
  invoke("discard_blank", { path: t.path }).then((gone) => {
    if (!gone) return;
    const i = CLOSED.findIndex((c) => c.path === t.path);
    if (i >= 0) CLOSED.splice(i, 1);
  }).catch(uiLog);
}

// 이름·위치 대화상자 — 새로 만들기(위치·이름을 먼저 정해서) 와 정하기(이미 있는 문서 옮기기) 둘 다
let NEW_MOVE = null; // 정하기 대상 문서(null = 새로 만들기)
async function openPlaceDlg(move, near) {
  const rs = enabledRoots();
  if (!rs.length) return toast(tx("켜 둔 문서 폴더가 없습니다 — 설정에서 켜세요"));
  NEW_MOVE = move || null;
  const { root, dir } = newPlace(move || near);
  $("new-root").innerHTML = rs.map((r) => `<option value="${esc(r.name)}">${esc(r.name)} — ${esc(tilde(r.path))}</option>`).join("");
  $("new-root").value = root;
  await fillDirs();
  $("new-dir").value = dir;
  $("new-title").value = "";
  $("new-err").textContent = "";
  $("new-kind").value = store.get(NEW_KIND) === "html" ? "html" : "md";
  $("new-h").textContent = move ? tx("이름·위치 정하기") : tx("새 문서");
  $("new-ok").textContent = move ? tx("옮기기") : tx("만들고 편집");
  $("new-more").hidden = !!move;
  const name = move ? LVPath.base(move.path) : "";
  const dot = name.lastIndexOf(".");
  $("new-name").value = move ? (move.auto ? (await nameFromTitle(move)) || name.slice(0, dot) : name.slice(0, dot > 0 ? dot : name.length)) : "";
  $("dlg-new").showModal();
  $("new-name").focus();
  $("new-name").select();
}
// 제목 → 파일 이름 후보 — 추출·정리 규칙은 Rust(suggest_name, 목록 제목과 같은 규칙). 편집 중이면 편집기의 글을 넘긴다
async function nameFromTitle(d) {
  const t = tabOf(d.path);
  try { return await invoke("suggest_name", { path: d.path, text: t?.ed ? t.ed.ta.value : null }); } catch { return ""; }
}
$("new-cancel").onclick = () => $("dlg-new").close();
$("new-ok").onclick = async () => {
  const where = { root: $("new-root").value, dir: $("new-dir").value, name: $("new-name").value };
  try {
    if (NEW_MOVE) {
      const d = NEW_MOVE, t = tabOf(d.path);
      if (t?.dirty) await save(t, true);
      const np = await invoke("move_doc", { path: d.path, ...where });
      $("dlg-new").close();
      if (np !== d.path) await afterMove(d, np, tx("옮겼습니다"));
      return;
    }
    store.set(NEW_KIND, $("new-kind").value);
    const path = await invoke("create_doc", { ...where, kind: $("new-kind").value, title: $("new-title").value });
    $("dlg-new").close();
    DOCS = await invoke("list_docs");
    const d = DOCS.find((x) => x.path === path);
    if (d) enterEdit(openDoc(d));
    toast(tx("만들었습니다"));
  } catch (e) {
    $("new-err").textContent = tMsg(String(e));
  }
};
$("new-name").addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) $("new-ok").click(); });

// 설정 탭 — 항목을 바꾸면 바로 저장·적용된다(set_config). 바꾼 키 하나만 보낸다.
const FIELDS = [
  ["일반", [
    { k: "roots", t: "roots", l: "문서 폴더", h: "목록·검색·감시 대상. 위에서부터 훑고, 겹친 폴더의 문서는 앞 폴더에 한 번만. 경로에 ~ 사용 가능" },
    { k: "restore_tabs", t: "bool", l: "지난 탭 복원", h: "시작할 때 지난번 열어 둔 탭을 다시 연다" },
    { k: "max_tabs", t: "num", l: "탭 개수 상한", h: "0 = 끔. 넘으면 가장 오래 안 본 탭부터 닫는다(저장 안 된 탭·설정 탭 제외)", min: 0, max: 200 },
    { k: "update_check", t: "bool", l: "새 버전 확인", h: "켤 때와 하루에 한 번 GitHub 에서 새 버전이 있는지 보고 상태바에 알린다. 설치는 누를 때만 한다" },
    { k: "unload_after_min", t: "num", l: "안 본 탭 내리기(분)", h: "0 = 끔. 이만큼 안 본 탭은 문서를 내려 메모리를 돌려준다. 다시 누르면 읽고 보던 자리로 간다(편집 중인 탭 제외)", min: 0, max: 1440 },
  ]],
  ["목록·검색", [
    { k: "exclude", t: "lines", l: "제외 패턴", h: "한 줄에 하나. 파일·폴더 이름에 맞춘다(* ? 와일드카드, 대소문자 무시)" },
    { k: "formats", t: "checks", l: "목록에 넣을 형식", h: "끈 형식은 목록·검색에서 빠진다", o: [["html", "HTML"], ["md", "Markdown"], ["pdf", "PDF"], ["image", "이미지 (png·jpg·gif·svg·webp)"]] },
    { k: "max_size_mb", t: "num", l: "최대 크기 (MB)", h: "이보다 큰 파일은 목록에서 뺀다(1–500). PDF 는 아래 값", min: 1, max: 500 },
    { k: "max_pdf_mb", t: "num", l: "PDF 최대 크기 (MB)", h: "1–2000", min: 1, max: 2000 },
    { k: "sort", t: "sel", l: "목록 정렬", h: "검색어가 없을 때. 폴더 구조에서는 폴더도 — 최신순이면 안의 가장 최근 문서 기준", o: [["mtime", "최신순"], ["name", "제목순"]] },
    { k: "list_view", t: "sel", l: "목록 보기", h: "폴더 구조는 폴더를 접고 편다. 검색 중에는 맞는 문서가 든 폴더를 모두 펼친다. 목록 위 단추로도 바꾼다", o: [["flat", "목록"], ["tree", "폴더 구조"]] },
  ]],
  ["편집", [
    { k: "editor_font_size", t: "num", l: "글꼴 크기 (px)", min: 9, max: 32 },
    { k: "tab_size", t: "num", l: "탭 크기 (칸)", h: "Tab 키로 넣는 공백 수", min: 1, max: 8 },
    { k: "autosave", t: "bool", l: "자동 저장", h: "입력이 멈추고 1.5 초 뒤 저장. 디스크에서 바뀐 파일은 확인을 받는다" },
    { k: "history", t: "bool", l: "변경 이력 남기기", h: "Markdown·HTML 문서의 지난 내용을 이 PC 에 남겨 비교하고 되돌린다(문서마다 최대 50개, 오래된 것은 하루에 하나). 끄면 새로 남기지 않는다" },
  ]],
  ["외부 프로그램", [
    { k: "open_cmd", t: "text", l: "사용자 지정 명령", h: "'다른 앱으로 열기' 에 더할 명령. 비우면 안 보인다. {path} 자리에 경로, 없으면 맨 뒤. 공백 든 경로는 따옴표로 묶는다" },
    { k: "browser_cmd", t: "text", l: "브라우저 명령", h: "'브라우저' 버튼·웹 링크. 비우면 시스템 기본 앱. 예: google-chrome --new-window" },
    { k: "folder_cmd", t: "text", l: "폴더 열기 명령", h: "'폴더 열기' 버튼. 비우면 시스템 파일 관리자(macOS·Windows 는 그 파일을 골라 둔다). 예: nautilus" },
  ]],
  ["화면", [
    { k: "theme", t: "sel", l: "테마", o: [["system", "시스템 설정 따르기"], ["light", "밝게"], ["dark", "어둡게"]] },
    // 언어 이름은 번역하지 않는다(그 언어로 써서 누구나 알아보게)
    { k: "code_autodetect", t: "bool", l: "언어 없는 코드 블록 색칠", h: "Markdown 에서 언어를 적지 않은 코드 블록도 내용을 보고 언어를 짐작해 색칠한다(로그·출력이 엉뚱하게 칠해질 수 있음)" },
    { k: "code_wrap", t: "bool", l: "코드 블록 줄바꿈", h: "Markdown 코드 블록의 긴 줄을 블록 폭에서 접어 보인다. 끄면 가로로 스크롤한다" },
    { k: "lang", t: "sel", l: "언어", h: "Language", o: [["system", "시스템 언어 따르기"], ["ko", "한국어"], ["en", "English"]] },
    { k: "list_font", t: "font", l: "목록 글꼴", h: "왼쪽 문서 목록. 비우면 앱 기본 글꼴" },
    { k: "list_font_size", t: "num", l: "목록 글꼴 크기 (px)", h: "제목 줄 기준(10–24). 경로·요약 줄은 비율대로 따라간다", min: 10, max: 24 },
    { k: "body_font", t: "font", l: "본문 글꼴", h: "Markdown 문서 본문. HTML 문서는 문서에 정한 글꼴을 그대로 쓴다. 비우면 기본 글꼴" },
    { k: "body_font_size", t: "num", l: "본문 글꼴 크기 (px)", h: "본문 기준(10–32). 제목·표는 비율대로 따라간다", min: 10, max: 32 },
  ]],
  ["플러그인", [
    { k: "plugins", t: "plugins", l: "플러그인", h: "본체 밖에서 기능을 더하는 프로그램. 직접 설치한 플러그인은 처음 켤 때 확인을 받는다" },
  ]],
  ["실험실", [
    { k: "labs_bookmarks", t: "bool", l: "책갈피 (실험)", h: "다시 볼 문서에 ★ 를 달아 빨리 찾는다. Ctrl+D 달기/떼기, 목록 형식 칸 '★ 책갈피' 또는 Ctrl+Shift+D 로 모아 보기. 문서 안 위치는 기억하지 않는다. 이 PC 에만 저장" },
  ]],
];

// 설정 검색 — 항목마다 라벨·설명·선택지(모든 언어)와 키 이름을 소문자로 붙여 두고, 검색어 낱말이 모두 들어간 항목만 남긴다
const searchText = (...ko) => ko.filter(Boolean).flatMap((s) => I18N.all(s)).join(" ").toLowerCase();
let SETTINGS_Q = "";
function filterSettings(pane) {
  const words = SETTINGS_Q.trim().toLowerCase().split(/\s+/).filter(Boolean);
  let shown = 0;
  for (const sec of pane.querySelectorAll("section[data-s]")) {
    let n = 0;
    for (const f of sec.querySelectorAll(".f[data-s]")) {
      const hit = words.every((w) => (sec.dataset.s + " " + f.dataset.s).includes(w));
      f.hidden = !hit;
      if (hit) n++;
    }
    sec.hidden = !n;
    shown += n;
  }
  pane.querySelector(".snone").hidden = shown > 0;
}

function fieldHtml(f) {
  const v = CONF[f.k];
  let input;
  if (f.t === "bool") input = `<input type="checkbox" class="sw" role="switch" data-k="${f.k}" ${v ? "checked" : ""} title="${tx("켜기/끄기")}">`;
  else if (f.t === "num") input = `<span class="num"><button type="button" data-step="-1" tabindex="-1" title="${tx("줄이기")}">−</button><input type="number" data-k="${f.k}" value="${v}" min="${f.min}" max="${f.max}"><button type="button" data-step="1" tabindex="-1" title="${tx("늘리기")}">+</button></span>`;
  else if (f.t === "sel") input = `<select data-k="${f.k}">${f.o.map(([x, y]) => `<option value="${x}" ${x === v ? "selected" : ""}>${esc(tx(y))}</option>`).join("")}</select>`;
  else if (f.t === "checks") input = `<div class="checks" data-k="${f.k}">${f.o.map(([x, y]) => `<label class="ck"><input type="checkbox" value="${x}" ${v.includes(x) ? "checked" : ""}>${esc(tx(y))}</label>`).join("")}</div>`;
  else if (f.t === "lines") input = `<textarea data-k="${f.k}" spellcheck="false">${esc(v.join("\n"))}</textarea>`;
  else if (f.t === "roots") input = rootsHtml(v);
  else if (f.t === "plugins") input = pluginsHtml(PLUGINS);
  else if (f.t === "font") input = `<input type="text" class="font" data-k="${f.k}" value="${esc(v)}" list="font-list" spellcheck="false" placeholder="${tx("기본 글꼴")}" style="${v ? `font-family:${esc(cssFont(v))}` : ""}">`;
  else input = `<input type="text" data-k="${f.k}" value="${esc(v)}" spellcheck="false">`;
  const s = searchText(f.l, f.h, ...(f.o || []).map((o) => o[1])) + " " + f.k.replace(/_/g, " ");
  return `<div class="f" data-s="${esc(s)}"><div class="lb">${tx(f.l)}${f.h && tx(f.h) !== tx(f.l) ? `<small>${esc(tx(f.h))}</small>` : ""}</div><div>${input}</div><div class="msg" data-m="${f.k}"></div></div>`;
}

function rootsHtml(rs) {
  const rows = rs.map((r, i) => `<tr data-i="${i}">
    <td class="c"><input type="checkbox" class="sw" role="switch" data-r="enabled" ${r.enabled ? "checked" : ""} title="${tx("켜기/끄기")}"></td>
    <td class="n"><input type="text" data-r="name" value="${esc(r.name)}" spellcheck="false" placeholder="${tx("이름")}"></td>
    <td><input type="text" data-r="path" value="${esc(r.path)}" spellcheck="false"></td>
    <td class="s fit"><button class="sm" data-act="r-sync" title="${tx("WebDAV 동기화 설정")}">${r.sync?.enabled ? esc(syncLabel(r.sync)) : tx("동기화…")}</button></td>
    <td class="b fit"><button class="sm ic" data-act="r-up" title="${tx("위로")}" ${i ? "" : "disabled"}>↑</button> <button class="sm ic" data-act="r-down" title="${tx("아래로")}" ${i < rs.length - 1 ? "" : "disabled"}>↓</button> <button class="sm" data-act="r-del" title="${tx("빼기")}" ${rs.length > 1 ? "" : "disabled"}>${tx("빼기")}</button></td></tr>`).join("");
  return `<div data-k="roots"><table class="tbl roots"><thead><tr><th>${tx("켬")}</th><th>${tx("이름")}</th><th>${tx("경로")}</th><th>${tx("동기화")}</th><th></th></tr></thead><tbody>${rows}</tbody></table>
    <div class="addrow"><button data-act="r-add">${tx("폴더 추가…")}</button><button data-act="r-add-default" title="${esc(tilde(CONF_INFO.default_root || ""))}">${tx("기본 폴더 추가")}</button></div></div>`;
}

// ── 플러그인 표(설정) — 목록은 LVPlugins(ui/plugins.js)로 읽고 바꾼다 ──
let PLUGINS = [];
const PLUGIN_SOURCE = { bundled: "함께 배포", user: "직접 설치", dev: "개발용" };
const PLUGIN_STATE = { running: "실행 중", idle: "대기", off: "꺼짐", broken: "오류", benched: "멈춤" };
function pluginsHtml(list) {
  const rows = list.map((p) => `<tr data-id="${esc(p.id)}">
    <td class="c"><input type="checkbox" class="sw" role="switch" data-p="enabled" ${p.enabled && p.state !== "broken" ? "checked" : ""} ${p.state === "broken" ? "disabled" : ""} title="${tx("켜기/끄기")}"></td>
    <td>${p.icon ? `<img class="ico s18" src="${esc(p.icon)}" alt="">` : ""}<b>${esc(p.name)}</b> ${p.version ? `<span class="mut">${esc(p.version)}</span>` : ""}${p.description ? `<small>${esc(p.description)}</small>` : ""}<small class="path">${esc(tilde(p.dir))}</small></td>
    <td class="fit">${esc(p.provides.join(", "))}</td>
    <td class="fit">${tx(PLUGIN_SOURCE[p.source] || p.source)}</td>
    <td class="st"><span class="st-${p.state}">${tx(PLUGIN_STATE[p.state] || p.state)}</span>${p.error ? `<small class="err">${esc(tMsg(p.error))}</small>` : ""}</td>
    <td class="fit">${p.settings?.length && p.state !== "broken" ? `<button class="bare ib" data-act="p-settings" title="${tx("설정")}">${IC_SLIDERS}</button>` : ""}</td></tr>`).join("");
  return `<div data-k="plugins">${list.length ? `<table class="tbl plugins"><thead><tr><th>${tx("켬")}</th><th>${tx("이름")}</th><th>${tx("제공")}</th><th>${tx("출처")}</th><th>${tx("상태")}</th><th></th></tr></thead><tbody>${rows}</tbody></table>` : `<p class="pnone">${tx("설치된 플러그인이 없습니다")}</p>`}
    <div class="addrow"><button data-act="p-open">${tx("플러그인 폴더 열기")}</button><button data-act="p-rescan">${tx("다시 찾기")}</button></div></div>`;
}
const IC_SLIDERS = '<svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 4.5h2M7.6 4.5h5.9M2.5 11.5h5.9M11.6 11.5h1.9"/><circle cx="6" cy="4.5" r="1.6"/><circle cx="10" cy="11.5" r="1.6"/></svg>';
// 플러그인 설정 창 — 선언(schema)을 공통 양식(LVControls.form)으로 그리고, 검사·저장은 본체가 한다
async function openPluginSettings(id) {
  const p = PLUGINS.find((x) => x.id === id);
  let view;
  try { view = await LVPlugins.settings(id); } catch (e) { return toast(tMsg(String(e))); }
  const d = $("dlg-psettings"), err = $("ps-err");
  $("ps-title").textContent = tx("{name} 설정", { name: p?.name || id });
  err.textContent = "";
  const f = LVControls.form($("ps-form"), view.schema, view.values);
  const close = () => { d.close(); $("ps-save").onclick = $("ps-cancel").onclick = $("ps-reset").onclick = null; };
  const save = async (values) => {
    try {
      const v = await LVPlugins.setSettings(id, values);
      f.set(v.values);
      close();
      toast(tx("저장됨"));
    } catch (e) { err.textContent = tMsg(String(e)); }
  };
  $("ps-save").onclick = () => save(f.values());
  $("ps-cancel").onclick = close;
  $("ps-reset").onclick = () => save({});
  d.oncancel = close;
  d.showModal();
}
function redrawPlugins(pane) {
  const el = (pane || document).querySelector('[data-k="plugins"]');
  if (el) el.outerHTML = pluginsHtml(PLUGINS);
}
async function togglePlugin(pane, input) {
  const p = PLUGINS.find((x) => x.id === input.closest("tr")?.dataset.id);
  if (!p) return;
  const m = pane.querySelector('[data-m="plugins"]');
  if (input.checked && p.source === "user") {
    const perms = p.permissions.length ? p.permissions.join(", ") : tx("(선언 없음)");
    const evs = p.events?.length ? "\n" + tx("받는 이벤트: {e}", { e: p.events.join(", ") }) : "";
    const ok = await ask(tx("직접 설치한 플러그인 '{name}' 을 켤까요? 이 프로그램은 앱과 같은 권한으로 실행됩니다.\n\n위치: {dir}\n선언한 권한: {perms}", { name: p.name, dir: tilde(p.dir), perms }) + evs, tx("켜기"));
    if (!ok) { input.checked = false; return; }
  }
  try {
    PLUGINS = await LVPlugins.setEnabled(p.id, input.checked);
    if (m) { m.className = "msg ok"; m.textContent = tx("저장됨"); setTimeout(() => { if (m.textContent === tx("저장됨")) m.textContent = ""; }, 1500); }
  } catch (e) {
    if (m) { m.className = "msg err"; m.textContent = tMsg(String(e)); }
  }
  redrawPlugins(pane);
}
// 실행·종료·켜고 끔이 바뀌면 열린 설정 탭의 표를 다시 그린다
LVPlugins.onChanged(() => {
  clearTimeout(redrawPlugins.h);
  redrawPlugins.h = setTimeout(async () => {
    if (!document.querySelector('[data-k="plugins"]')) return;
    PLUGINS = await LVPlugins.list().catch(() => PLUGINS);
    redrawPlugins();
  }, 150);
});

// 표의 지금 값으로 폴더 목록을 만든다
function readRoots(pane) {
  // 문서 폴더 표 안만 — 플러그인 표도 같은 모양(class roots)을 쓰므로 범위를 좁힌다
  return [...pane.querySelectorAll('[data-k="roots"] table.roots tbody tr')].map((tr) => ({
    enabled: tr.querySelector('[data-r="enabled"]').checked,
    name: tr.querySelector('[data-r="name"]').value,
    path: tr.querySelector('[data-r="path"]').value,
    sync: CONF.roots[Number(tr.dataset.i)]?.sync, // 표에 칸이 없는 동기화 설정은 그대로 넘긴다
  }));
}
async function saveRoots(pane, roots) {
  const ok = await setConf({ roots }, "roots", pane);
  // 정리된 값(~ 풀기·빈 이름 채우기)으로 다시 그리거나, 실패하면 저장된 값으로 되돌린다
  pane.querySelector('[data-k="roots"]').outerHTML = rootsHtml(CONF.roots);
  return ok;
}

// 글꼴 고르기 목록(설치된 글꼴) — 설정 탭을 처음 그릴 때 한 번 읽는다. 목록에 없는 이름도 직접 입력할 수 있다
let FONTS = null;
async function fontList() {
  if (!FONTS) FONTS = await invoke("list_fonts").catch(() => []);
  return `<datalist id="font-list">${FONTS.map((f) => `<option value="${esc(f)}">`).join("")}</datalist>`;
}
// CSS font-family 값 — 고른 글꼴 다음에 앱 기본 글꼴 묶음(없는 글자·없는 글꼴일 때)
const cssFont = (name) => `"${name}",'Noto Sans CJK KR','Malgun Gothic',system-ui,sans-serif`;

async function renderSettings(pane) {
  const fonts = await fontList();
  PLUGINS = await LVPlugins.list().catch(() => []);
  pane.innerHTML = `${fonts}<div class="in"><h2>${tx("설정")}</h2><p class="lead">${tx("바꾸면 바로 저장되고 적용됩니다.")}</p>
    <div class="sfind"><input type="search" class="sq" value="${esc(SETTINGS_Q)}" placeholder="${tx("설정 검색 (Ctrl+F)")}" autocomplete="off" spellcheck="false"></div>
    <p class="snone" hidden>${tx("일치하는 설정이 없습니다")}</p>
    ${FIELDS.map(([title, fs]) => `<section data-s="${esc(searchText(title))}"><h3>${tx(title)}</h3>${fs.map(fieldHtml).join("")}</section>`).join("")}
    <div class="foot"><span>${esc(tx("설정 파일: {p}", { p: tilde(CONF_INFO.config_path || "") }))}</span><button data-act="reset">${tx("모두 기본값으로")}</button></div></div>`;
  filterSettings(pane); // 다시 그려도(언어 바꿈·기본값) 검색어 유지
}

async function setConf(patch, key, pane) {
  const m = key && pane.querySelector(`[data-m="${key}"]`);
  try {
    const prevRoots = JSON.stringify(CONF.roots);
    CONF = await invoke("set_config", { patch });
    applyConf();
    if (["code_autodetect", "code_wrap", "body_font", "body_font_size"].some((k) => k in patch)) for (const t of TABS) if (!t.special && t.doc.kind === "md") t.mode === "edit" ? preview(t) : load(t, true); // 코드 색칠 다시
    if (JSON.stringify(CONF.roots) !== prevRoots) {
      for (const t of [...TABS]) if (!t.special && !t.doc.external && !underRoots(t.path) && !t.dirty) dropTab(t);
      await reload(false);
    } else renderList();
    if (m) { m.className = "msg ok"; m.textContent = tx("저장됨"); setTimeout(() => { if (m.textContent === tx("저장됨")) m.textContent = ""; }, 1500); }
    return true;
  } catch (e) {
    if (m) { m.className = "msg err"; m.textContent = tMsg(String(e)); }
    else toast(String(e));
    return false;
  }
}

function bindSettings(pane) {
  pane.addEventListener("input", (e) => {
    if (!e.target.classList.contains("sq")) return;
    SETTINGS_Q = e.target.value;
    filterSettings(pane);
  });
  pane.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && e.target.classList.contains("sq") && e.target.value) { e.preventDefault(); e.stopPropagation(); e.target.value = ""; SETTINGS_Q = ""; filterSettings(pane); }
  });
  pane.addEventListener("change", async (e) => {
    if (e.target.classList.contains("sq")) return;
    if (e.target.closest('[data-k="roots"]')) return saveRoots(pane, readRoots(pane));
    if (e.target.closest('[data-k="plugins"]')) return togglePlugin(pane, e.target);
    const chk = e.target.closest(".checks[data-k]");
    if (chk) {
      const k = chk.dataset.k;
      const v = [...chk.querySelectorAll("input:checked")].map((x) => x.value);
      if (!(await setConf({ [k]: v }, k, pane))) chk.querySelectorAll("input").forEach((x) => (x.checked = CONF[k].includes(x.value)));
      return;
    }
    const el = e.target.closest("[data-k]");
    if (!el) return;
    const k = el.dataset.k;
    const v = el.type === "checkbox" ? el.checked : el.type === "number" ? Number(el.value) : el.tagName === "TEXTAREA" ? el.value.split("\n") : el.value;
    const ok = await setConf({ [k]: v }, k, pane);
    if (ok && k === "exclude") pane.querySelector('[data-k="exclude"]').value = CONF.exclude.join("\n"); // 빈 줄 제거된 값으로
    if (el.classList.contains("font")) { el.value = CONF[k]; el.style.fontFamily = CONF[k] ? cssFont(CONF[k]) : ""; } // 다듬은 이름·그 글꼴로 보이기
  });
  pane.addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-act]");
    const act = btn?.dataset.act;
    const i = Number(btn?.closest("tr")?.dataset.i);
    const rs = readRoots(pane);
    if (act === "p-settings") return openPluginSettings(btn.closest("tr")?.dataset.id);
    if (act === "r-add") {
      const p = await window.__TAURI__.dialog.open({ directory: true, defaultPath: enabledRoots()[0]?.path });
      if (p) await saveRoots(pane, [...rs, { name: "", path: p, enabled: true }]);
    } else if (act === "r-add-default") {
      await saveRoots(pane, [...rs, { name: "", path: CONF_INFO.default_root, enabled: true }]);
    } else if (act === "r-sync") {
      openSyncDialog(i, pane);
    } else if (act === "r-del") {
      rs.splice(i, 1);
      await saveRoots(pane, rs);
    } else if (act === "r-up" || act === "r-down") {
      const j = act === "r-up" ? i - 1 : i + 1;
      [rs[i], rs[j]] = [rs[j], rs[i]];
      await saveRoots(pane, rs);
    } else if (act === "p-open") {
      LVPlugins.openDir().catch((err) => toast(String(err)));
    } else if (act === "p-rescan") {
      PLUGINS = await LVPlugins.rescan().catch(() => PLUGINS);
      redrawPlugins(pane);
    } else if (act === "reset") {
      if (!(await ask(tx("모든 설정을 기본값으로 되돌릴까요?"), tx("되돌리기")))) return;
      if (await setConf({ ...DEFAULTS }, null, pane)) { renderSettings(pane); toast(tx("기본값으로 되돌렸습니다")); }
    }
  });
}

function openSettings() {
  let t = tabOf(SETTINGS);
  if (!t) {
    const pane = document.createElement("div");
    pane.className = "settings";
    pane.hidden = true;
    $("frames").appendChild(pane);
    renderSettings(pane);
    bindSettings(pane);
    t = { path: SETTINGS, special: true, doc: { title: "설정", kind: "set", rel: "설정", size: 0, mtime: 0 }, frame: pane, gone: false, mode: "view", ed: null, dirty: false,
      title: () => tx("설정"), status: () => tx("설정 — 바꾸면 바로 저장됩니다") };
    TABS.push(t);
  }
  activate(SETTINGS);
}

// 설정을 화면에 반영(테마·편집기)
// 단축키 표 — 언어마다 다시 그린다(설명 안의 키 이름은 <kbd> 로)
// ── 단축키 표(F1) — 명령 등록부(메뉴바 순서)·편집기 키 표에서 만든다. 단축키를 바꾸면 여기도 따라 바뀐다 ──
// 명령이 아닌 키(검색창 Enter·가운데 클릭 등)만 아래 KEYS_OTHER 에 적는다
const KEYS_EDITOR = { undo: "되돌리기", redo: "다시 하기", bold: "굵게", italic: "기울임", indent: "들여쓰기 (공백)", wrapCode: "고른 글자를 코드로 감싸기 (Markdown)" };
const KEYS_OTHER = [ // [키(공백으로 나눔) 또는 "", 설명, 키 대신 보일 글]
  ["/", "목록 검색 (입력칸 밖에서)"],
  ["Enter", "(검색창에서) 첫 결과 열기"],
  ["Esc", "검색어 지우기 · 찾기 막대·팔레트·메뉴 닫기"],
  ["Alt F10", "메뉴바 열기(방향키로 이동)"],
  ["", "탭 닫기", "가운데 클릭"],
  ["", "탭 넘기기", "탭 막대 위 마우스 휠"],
  ["", "탭·목록·문서 메뉴", "오른쪽 클릭"],
];
function renderKeys() {
  const kb = (keys) => keys.map((k) => `<kbd>${esc(k)}</kbd>`).join(" ");
  const sec = (title, rows) => (rows.length ? `<table><tr><th colspan="2">${esc(title)}</th></tr>${rows.join("")}</table>` : "");
  const row = (keys, label) => `<tr><td>${esc(label)}</td><td>${keys}</td></tr>`; // 메뉴처럼 이름 왼쪽·키 오른쪽
  const seen = new Set();
  const cmdRow = (id) => {
    const c = CMDS.get(id);
    if (!c || seen.has(id)) return null;
    seen.add(id);
    return c.accel && !c.hidden?.() ? row(kb([c.accel, ...(c.keys || [])]), cmdLabel(c)) : null;
  };
  const ids = (e) => (e === "-" ? [] : typeof e === "string" ? [e] : e.children);
  const parts = MENUS.filter((m) => Array.isArray(m[1])).map(([t, items]) => sec(tx(t), items.flatMap(ids).map(cmdRow).filter(Boolean)));
  parts.push(sec(tx("도구"), [...CMDS.keys()].map(cmdRow).filter(Boolean))); // 메뉴바 표에 없는 명령 = 플러그인 명령
  const ed = new Map();
  for (const [a, act] of LVKeys.list("editor")) ed.set(act, [...(ed.get(act) || []), a]);
  parts.push(sec(tx("편집기"), [...ed].map(([act, keys]) => row(kb(keys), tx(KEYS_EDITOR[act] || act)))));
  parts.push(sec(tx("그 밖"), KEYS_OTHER.map(([k, d, alt]) => row(alt ? esc(tx(alt)) : kb(k.split(" ")), tx(d)))));
  $("keys-tbl").innerHTML = parts.join("");
}
// 언어가 바뀌면 화면 전체를 다시 그린다
function applyLang() {
  I18N.applyStatic();
  applyCmdTips();
  LVMenu.renderBar();
  renderRootFilter();
  renderList();
  activate(ACTIVE); // 탭·머리·찾기 막대·상태바
  const st = tabOf(SETTINGS);
  if (st) renderSettings(st.frame);
  updateMem();
  setWatch(WATCH_STATE);
  if ($("dlg-keys").open) renderKeys();
}

function applyConf() {
  if (!CONF) return;
  if (I18N.setLang(CONF.lang) && DOCS.length + TABS.length) applyLang();
  if (CONF.theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = CONF.theme;
  renderRootFilter();
  for (const t of TABS) applyEditorStyle(t);
  const rs = document.documentElement.style;
  if (CONF.list_font) rs.setProperty("--list-font", cssFont(CONF.list_font));
  else rs.removeProperty("--list-font");
  rs.setProperty("--list-fs", (CONF.list_font_size || 14) + "px");
  // 실험실 책갈피 — 켜면 목록 형식 칸에 '★ 책갈피', 끄면 빼고 그 필터도 푼다
  const kind = $("kind"), bmOpt = kind.querySelector('option[value="bm"]');
  if (labsBm() && !bmOpt) kind.insertAdjacentHTML("beforeend", `<option value="bm">★ ${esc(tx("책갈피"))}</option>`);
  if (!labsBm() && bmOpt) { if (kind.value === "bm") kind.value = ""; bmOpt.remove(); }
  renderList();
}

// ── 문서 안 찾기(Ctrl+F) ─────────────────────────────────────────────────────
// 미리보기 iframe 안의 찾기 스크립트(서버가 HTML 에 넣고, MD 는 mdPage 가 넣는다)에 postMessage 로 부탁한다.
// 편집 중이면 왼쪽 편집창(원문)에서 찾아 옮겨 다니고(edFind), 오른쪽 미리보기는 같은 검색어로 칠만 한다.
// 탭마다 따로: t.find = { open, q, count, none } — 탭을 바꾸면 그 탭의 찾기 막대·검색어·결과가 돌아온다.
// 표시(노란 칠)는 각 탭 문서 안에 남아 있으므로 바꿀 때 다시 찾지 않고 개수만 다시 물어본다(dir 0).
const findTarget = (t) => (!t || t.special ? null : t.mode === "edit" ? t.ed?.pv : t.frame);
const findState = (t) => (t.find ||= { open: false, q: "", count: "", none: false });
const canFind = (t) => t && !t.special && !viewOnly(t.doc);
let fTimer = null;
function findSend(dir, t = activeTab()) {
  const editing = t?.mode === "edit" && t.ed;
  if (editing) edFind(t, dir);
  const f = findTarget(t);
  if (!f?.contentWindow) return;
  const q = findState(t).q;
  if (!q) { f.contentWindow.postMessage({ lvFind: "clear" }, "*"); setFindResult(t, "", false); return; }
  f.contentWindow.postMessage({ lvFind: "find", q, dir: editing ? 0 : dir }, "*");
}
// ── 편집창(원문) 안 찾기 ──
// textarea 는 글자 일부에 색을 못 칠한다 — 같은 글꼴·여백·줄바꿈의 투명 겹판(.edhl)에 <mark> 를 그려 위에 얹는다.
// 다음·이전은 편집창 일치 기준. 옮길 때 선택도 그 자리로 옮겨 Esc 로 닫으면 바로 고칠 수 있다.
// 글을 고치는 중(dir 0)에는 선택·스크롤을 건드리지 않고 표시만 다시 그린다.
const ED_HL_COPY = ["fontFamily", "fontSize", "fontWeight", "fontStyle", "lineHeight", "letterSpacing", "wordSpacing", "tabSize", "paddingTop", "paddingRight", "paddingBottom", "paddingLeft", "textIndent"];
function edHlFit(t) {
  const { ta, hl } = t.ed, cs = getComputedStyle(ta);
  for (const k of ED_HL_COPY) hl.style[k] = cs[k];
  hl.style.width = ta.clientWidth + "px"; // 세로 스크롤 막대 폭을 뺀 글 영역(줄바꿈 위치가 같아야 한다)
  hl.style.height = ta.clientHeight + "px";
}
function edFindClear(t) {
  if (!t.ed) return;
  t.ed.hl.hidden = true;
  t.ed.hl.textContent = "";
  if (t.ed.fm) t.ed.fm.q = null;
}
function edFind(t, dir) {
  const { ta, hl } = t.ed, q = findState(t).q;
  if (!q) return edFindClear(t);
  const fm = (t.ed.fm ||= { q: null, text: null, at: [], cur: -1 });
  const text = ta.value, fresh = fm.q !== q;
  if (fresh || fm.text !== text) {
    const l = text.toLowerCase(), ql = q.toLowerCase(), at = [];
    for (let i = l.indexOf(ql); i >= 0; i = l.indexOf(ql, i + ql.length)) at.push(i);
    if (fresh) { const c = ta.selectionStart; fm.cur = at.findIndex((i) => i >= c); if (fm.cur < 0) fm.cur = at.length ? 0 : -1; } // 커서 뒤 첫 일치부터
    else fm.cur = Math.min(Math.max(fm.cur, 0), at.length - 1);
    Object.assign(fm, { q, text, at });
  }
  const n = fm.at.length;
  if (!n) { hl.hidden = true; hl.textContent = ""; setFindResult(t, tx("없음"), true); return; }
  if (dir) fm.cur = (fm.cur + dir + n) % n;
  const L = q.length;
  let h = "", p = 0;
  fm.at.forEach((s, k) => { h += esc(text.slice(p, s)) + (k === fm.cur ? '<mark class="cur">' : "<mark>") + esc(text.slice(s, s + L)) + "</mark>"; p = s + L; });
  hl.innerHTML = h + esc(text.slice(p)) + "\n"; // 끝 줄바꿈도 textarea 처럼 한 줄을 차지하게
  edHlFit(t);
  hl.hidden = false;
  if (dir || fresh) {
    const s = fm.at[fm.cur], m = hl.querySelector("mark.cur");
    ta.setSelectionRange(s, s + L);
    if (m && (m.offsetTop < ta.scrollTop || m.offsetTop + m.offsetHeight > ta.scrollTop + ta.clientHeight)) ta.scrollTop = Math.max(0, m.offsetTop - ta.clientHeight / 3);
  }
  hl.scrollTop = ta.scrollTop;
  setFindResult(t, `${fm.cur + 1} / ${n}`, false);
}
function setFindResult(t, count, none) {
  const st = findState(t);
  st.count = count;
  st.none = none;
  if (t === activeTab()) { $("fcount").textContent = count; $("fq").classList.toggle("none", none); }
}
// 지금 탭의 찾기 상태를 막대에 그린다(탭 전환·열기·닫기 때)
function showFindFor(t) {
  const st = t && canFind(t) ? findState(t) : null;
  const on = !!st?.open;
  if (!on && document.activeElement === $("fq")) $("fq").blur();
  $("findbar").hidden = !on;
  if (!on) return;
  $("fq").value = st.q;
  $("fcount").textContent = st.count;
  $("fq").classList.toggle("none", st.none);
  if (st.q) findSend(0, t); // 개수·현재 위치 다시 받기(문서가 다시 불러와졌으면 다시 칠함)
}
function openFind(q) {
  const t = activeTab();
  if (t?.path === SETTINGS) { const sq = t.frame.querySelector(".sq"); sq?.focus(); sq?.select(); return; } // 설정 탭은 설정 검색칸으로
  if (!t || t.special) return;
  if (t.doc.kind === "pdf") return toast(tx("PDF 는 뷰어 왼쪽 위 돋보기(찾기)를 쓰세요"));
  if (t.doc.kind === "image") return;
  const st = findState(t);
  st.open = true;
  if (q != null) st.q = q;
  showFindFor(t);
  $("fq").focus();
  $("fq").select();
}
// 지금 탭의 찾기만 닫는다(다른 탭의 찾기는 그대로)
function closeFind() {
  const t = activeTab();
  if (t && !t.special) {
    const st = findState(t);
    st.open = false;
    st.count = "";
    st.none = false;
    findTarget(t)?.contentWindow?.postMessage({ lvFind: "clear" }, "*");
    edFindClear(t);
  }
  showFindFor(t);
  if (t?.mode === "edit" && t.ed) t.ed.ta.focus(); // 선택이 마지막 일치에 있다 — 바로 고칠 수 있게
}
function findStep(dir) {
  if ($("findbar").hidden) return openFind();
  findSend(dir);
}
// 문서(또는 편집 미리보기)를 다시 불러오면 칠이 사라진다 — 그 탭 찾기가 열려 있으면 다시 찾는다
function refindOnLoad(t) {
  const st = t.find;
  if (st?.open && st.q && canFind(t)) findSend(0, t);
}
// 문서가 알려 주는 스크롤 자리(탭을 내렸다 다시 읽을 때 돌아갈 곳)
window.addEventListener("message", (e) => {
  if (!e.data?.lvScroll) return;
  const t = TABS.find((x) => x.frame.contentWindow === e.source);
  if (t) t.scroll = [e.data.x, e.data.y];
});
// 오래 안 본 탭 내리기 — 1 분마다 본다. 편집 중·미리보기 고치는 중·설정 탭은 두고, 보기 탭의 문서만 내린다
setInterval(() => {
  const min = CONF?.unload_after_min || 0;
  if (!min) return;
  const old = Date.now() - min * 60000;
  for (const t of TABS) {
    if (t.special || t.path === ACTIVE || t.mode !== "view" || !t.loaded || (t.seen || 0) > old) continue;
    unloadFrame(t);
    t.pending = { bust: false };
    uiLog(`탭 내림: ${t.path}`);
  }
}, 60000);
window.addEventListener("message", (e) => {
  const d = e.data;
  if (d && d.lvImg) {
    const t = TABS.find((x) => x.frame.contentWindow === e.source);
    if (t) { t.imgDims = `${d.w}×${d.h}`; renderStatus(); }
    return;
  }
  if (!d || !d.lvFound) return;
  // 답한 문서의 탭에 기록한다(다른 탭의 답도 그 탭 상태로)
  const t = TABS.find((x) => findTarget(x)?.contentWindow === e.source);
  if (!t || d.q !== findState(t).q) return; // 그 사이 검색어가 바뀌었다
  if (t === activeTab()) clearInterval(findRetry); // 답이 왔다 — 다시 보내기 멈춤
  if (t.mode === "edit") return; // 편집 중에는 개수·위치를 편집창(원문) 기준으로 보인다(edFind)
  setFindResult(t, d.n ? `${d.i} / ${d.n}` : tx("없음"), !d.n);
});
// 검색어가 바뀌면 첫 일치로(dir 0 = 같은 검색어면 움직이지 않음 — 입력 이벤트가 겹쳐 와도 건너뛰지 않게)
$("fq").addEventListener("input", () => {
  const t = activeTab();
  if (t && !t.special) findState(t).q = $("fq").value;
  clearTimeout(fTimer);
  fTimer = setTimeout(() => findSend(0, t), 200);
});
$("fq").addEventListener("keydown", (e) => {
  if (e.key === "Enter") { e.preventDefault(); findSend(e.shiftKey ? -1 : 1); }
  else if (e.key === "Escape") { e.preventDefault(); closeFind(); }
});
$("fnext").onclick = () => findSend(1);
$("fprev").onclick = () => findSend(-1);
$("fclose").onclick = closeFind;
// 문서가 다 불러와진 뒤 찾기(목록 본문 검색으로 열었을 때). 새로 만든 iframe 은 빈 문서의 load 가 먼저 와서
// 그때 보낸 부탁은 사라진다 — 문서 안 스크립트가 답할 때까지 0.3 s 마다 다시 보낸다(최대 6 s).
let findRetry = null;
function findWhenLoaded(t, q) {
  clearInterval(findRetry);
  let n = 0;
  findRetry = setInterval(() => {
    if (ACTIVE !== t.path || ++n > 20) return clearInterval(findRetry);
    const st = findState(t);
    if (!st.open || st.q !== q) { st.open = true; st.q = q; showFindFor(t); }
    findSend(0, t);
  }, 300);
}

// ── WebDAV 동기화 ──────────────────────────────────────────────────────────
// 엔진은 Rust(sync.rs). 화면은 설정 창·주기 실행·상태바·충돌 알림만 맡는다. 비밀번호는 시스템 키링에.
const syncLabel = (sc) => (sc.interval_min ? tx("{n}분마다", { n: sc.interval_min }) : tx("수동")) + (sc.scope === "all" ? " · " + tx("전체") : sc.scope === "custom" ? " · " + tx("지정") : "");
const SYNC = { last: {}, running: false, lastErr: {}, conflicts: 0, asking: new Set() }; // last[폴더] = 끝난 시각(ms)
const pad2 = (n) => String(n).padStart(2, "0");
const stampNow = () => { const d = new Date(); return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}${pad2(d.getMinutes())}`; };

async function openSyncDialog(i, pane) {
  const r = CONF.roots[i];
  const sc = { scope: "docs", extra: [], max_mb: 50, ...(r.sync || { url: "", user: "", interval_min: 15, enabled: true }) };
  $("sy-title").textContent = tx("WebDAV 동기화 — {name}", { name: r.name });
  $("sy-url").value = sc.url;
  $("sy-user").value = sc.user;
  $("sy-pass").value = "";
  $("sy-pass").placeholder = sc.url && (await invoke("sync_has_password", { url: sc.url, user: sc.user })) ? tx("키링에 저장됨 — 바꿀 때만 입력") : "";
  $("sy-int").value = String(sc.interval_min);
  $("sy-on").checked = r.sync ? sc.enabled : true;
  $("sy-off").hidden = !r.sync;
  $("sy-scope").value = sc.scope;
  $("sy-extra").value = sc.extra.join(", ");
  $("sy-max").value = sc.max_mb;
  // 범위에 따라 칸·안내 — 폴더 전체는 데이터·로그까지 올라가므로 지금 맞출 대상의 규모를 보여 준다
  const showScope = () => {
    const v = $("sy-scope").value;
    $("sy-more").hidden = v === "docs";
    $("sy-extra-box").style.visibility = v === "custom" ? "" : "hidden";
    $("sy-scope-note").textContent = v === "all" ? tx("폴더 안 모든 파일(로그·데이터 포함, 상한 넘는 파일 제외)을 맞춥니다. 처음 동기화는 오래 걸리고 서버 용량을 많이 쓸 수 있습니다.")
      : v === "custom" ? tx("문서와 딸린 웹 파일에 더해, 적은 형식도 맞춥니다.") : tx("목록에 보이는 문서와, HTML 이 쓰는 CSS·JS·글꼴을 맞춥니다.");
  };
  $("sy-scope").onchange = showScope;
  showScope();
  $("sy-msg").textContent = "";
  $("sy-msg").className = "note";
  const d = $("dlg-sync");
  const val = () => ({
    url: $("sy-url").value.trim(), user: $("sy-user").value.trim(), interval_min: Number($("sy-int").value), enabled: $("sy-on").checked,
    scope: $("sy-scope").value, extra: $("sy-extra").value.split(/[\s,]+/).filter(Boolean), max_mb: Math.max(1, Math.min(2000, Number($("sy-max").value) || 50)),
  });
  const say = (m, bad) => { $("sy-msg").textContent = m; $("sy-msg").className = bad ? "err" : "note"; };
  const saveRoot = async (sync) => {
    const roots = CONF.roots.map((x, j) => (j === i ? { ...x, sync } : x));
    return saveRoots(pane, roots);
  };
  $("sy-test").onclick = async () => {
    say(tx("연결 확인 중…"));
    try {
      const exists = await invoke("sync_test", { url: val().url, user: val().user, password: $("sy-pass").value });
      say(exists ? tx("연결됨") : tx("연결됨 — 서버에 이 폴더가 없어 첫 동기화 때 만듭니다"));
    }
    catch (e) { say(tMsg(String(e)), true); }
  };
  $("sy-save").onclick = async () => {
    const v = val();
    if (!v.url || !v.user) return say(tx("서버 주소와 사용자를 넣으세요"), true);
    try {
      if ($("sy-pass").value) await invoke("sync_set_password", { url: v.url.endsWith("/") ? v.url : v.url + "/", user: v.user, password: $("sy-pass").value });
    } catch (e) { return say(tMsg(String(e)), true); }
    if (!(await saveRoot(v))) return say(tx("저장하지 못했습니다 — 설정 화면의 오류를 보세요"), true);
    d.close();
    toast(tx("동기화 설정을 저장했습니다"));
    renderStatus();
  };
  $("sy-off").onclick = async () => {
    if (!(await saveRoot(undefined))) return;
    d.close();
    toast(tx("이 폴더의 동기화를 껐습니다(서버·로컬 파일은 그대로)"));
    renderStatus();
  };
  $("sy-cancel").onclick = () => d.close();
  d.showModal();
  (sc.url ? $("sy-pass") : $("sy-url")).focus();
}

// 한 폴더 동기화. 많이 지우게 되면 묻고, 편집 중 저장 안 된 문서는 건너뛴다
// 동기화 결과 처리 — 손으로 한 것(syncRoot)과 Rust 주기 실행(sync-result 이벤트)이 같이 쓴다. 다시 시도하면 true
async function onSyncResult(r, rep, err, manual) {
  if (rep) {
    SYNC.last[r.name] = Date.now();
    delete SYNC.lastErr[r.name];
    SYNC.conflicts += rep.conflicts.length;
    if (rep.conflicts.length) toast(tx("동기화 충돌 {n}건 — 서버 판을 '(충돌 …)' 사본으로 남겼습니다", { n: rep.conflicts.length }));
    else if (rep.errors.length) { SYNC.lastErr[r.name] = rep.errors.join("\n"); toast(tx("동기화 중 오류 {n}건", { n: rep.errors.length })); }
    else if (manual) toast(tx("동기화했습니다 — 올림 {u} · 받음 {d} · 지움 {x}", { u: rep.uploaded.length, d: rep.downloaded.length, x: rep.deleted_local.length + rep.deleted_remote.length }));
    if (rep.downloaded.length + rep.deleted_local.length + rep.conflicts.length || rep.tags) await reload(false); // tags = 다른 PC 에서 바꾼 태그를 받음
    return false;
  }
  const m = String(err);
  if (m === "BUSY") return false;
  const many = /^MANY_DELETES:(\d+)$/.exec(m);
  if (many) {
    if (SYNC.asking.has(r.name)) return false; // 이미 묻는 중(주기 실행이 다시 알려 와도 겹쳐 묻지 않는다)
    SYNC.asking.add(r.name);
    try {
      if (await ask(tx("동기화가 '{name}' 에서 파일 {n}개를 지우려 합니다(로컬은 휴지통으로). 진행할까요?", { name: r.name, n: many[1] }), tx("진행"), tx("동기화 확인"))) return true;
    } finally { SYNC.asking.delete(r.name); }
    SYNC.lastErr[r.name] = tx("많은 삭제를 보류함");
    return false;
  }
  SYNC.lastErr[r.name] = tMsg(m);
  if (manual) toast(tx("동기화 실패: {e}", { e: tMsg(m) }));
  return false;
}
async function syncRoot(r, manual, force = false) {
  const skip = TABS.filter((t) => t.dirty).map((t) => t.path);
  let rep = null, err = null;
  try { rep = await invoke("sync_now", { root: r.name, force, skip, stamp: stampNow() }); } catch (e) { err = e; }
  if (await onSyncResult(r, rep, err, manual) && !force) await syncRoot(r, manual, true);
}
async function syncAll(manual) {
  const rs = (CONF?.roots || []).filter((r) => r.enabled && r.sync?.enabled);
  if (!rs.length) { if (manual) toast(tx("동기화를 설정한 문서 폴더가 없습니다 — 설정의 문서 폴더 표에서 '동기화…'")); return; }
  if (SYNC.running) return;
  SYNC.running = true;
  renderStatus();
  try { for (const r of rs) await syncRoot(r, manual); }
  finally { SYNC.running = false; renderStatus(); }
}
// 주기 실행은 Rust(start_sync_scheduler) — 결과·진행만 받는다
listen("sync-running", (e) => { SYNC.running = !!e.payload; renderStatus(); });
listen("sync-result", async (e) => {
  const { root, report, error } = e.payload || {};
  const r = (CONF?.roots || []).find((x) => x.name === root);
  if (!r) return;
  if (await onSyncResult(r, report || null, report ? null : error, false)) await syncRoot(r, false, true);
  renderStatus();
});
// 저장 안 된 문서(동기화에서 건너뛸 것)·시간대를 Rust 에 — 바뀔 때만
let syncUiKey = null;
function pushSyncUi() {
  const dirty = TABS.filter((t) => t.dirty).map((t) => t.path);
  const tzOffsetMin = -new Date().getTimezoneOffset();
  const key = dirty.join("\n") + "|" + tzOffsetMin;
  if (key === syncUiKey) return;
  syncUiKey = key;
  invoke("sync_ui_state", { dirty, tzOffsetMin }).catch(() => { syncUiKey = null; });
}
function renderSync() {
  const el = $("st-sync");
  const rs = (CONF?.roots || []).filter((r) => r.enabled && r.sync?.enabled);
  el.hidden = !rs.length;
  if (!rs.length) return;
  const errs = Object.entries(SYNC.lastErr);
  const last = Math.max(0, ...rs.map((r) => SYNC.last[r.name] || 0));
  const t = last ? new Date(last).toLocaleTimeString(I18N.locale(), { hour: "2-digit", minute: "2-digit" }) : "";
  el.className = errs.length ? "bad" : "";
  el.textContent = SYNC.running ? tx("⟳ 동기화 중…") : errs.length ? tx("⟳ 동기화 오류") : last ? tx("⟳ 동기화 {t}", { t }) : tx("⟳ 동기화 대기");
  el.title = rs.map((r) => `${r.name} → ${r.sync.url} (${syncLabel(r.sync)})`).join("\n") +
    (errs.length ? "\n\n" + errs.map(([n, e]) => `${n}: ${e}`).join("\n") : "") + "\n" + tx("클릭: 지금 동기화");
}
$("st-sync").onclick = () => syncAll(true);

// ── 상태바 ─────────────────────────────────────────────────────────────────
function renderStatus() {
  const rs = enabledRoots();
  $("st-root").textContent = rs.length === 1 ? `📁 ${tilde(rs[0].path)}` : tx("📁 문서 폴더 {n}개", { n: rs.length });
  $("st-root").title = rs.map((r) => `${r.name}: ${r.path}`).join("\n") + tx("\n— 설정 탭(Ctrl+,)에서 바꾼다");
  const cnt = {};
  for (const d of DOCS) cnt[d.kind] = (cnt[d.kind] || 0) + 1;
  const parts = Object.keys(KIND_LABEL).filter((k) => cnt[k]).map((k) => `${KIND_LABEL[k]} ${cnt[k]}`).join(" · ");
  $("st-docs").textContent = tx("문서 {n}개 ({parts})", { n: DOCS.length, parts }) +
    (qParts().length ? tx(" · 검색 결과 {n}", { n: ROWS.length }) : "") + (lastChange ? tx(" · 마지막 변경 {t}", { t: lastChange }) : "");
  const nDirty = TABS.filter((t) => t.dirty).length;
  pushSyncUi();
  renderSync();
  $("st-tabs").textContent = TABS.length ? tx("탭 {n}", { n: TABS.length }) + (nDirty ? tx(" · 저장 안 됨 {n}", { n: nDirty }) : "") : "";
  const t = activeTab();
  if (t?.special) {
    $("st-doc").textContent = t.status();
    $("st-zoom").textContent = ZOOM !== 1 ? tx("배율 {p}%", { p: Math.round(ZOOM * 100) }) : "";
    return;
  }
  const st = t ? (t.mode === "edit" ? (t.dirty ? tx(" · 편집 중(수정됨)") : tx(" · 편집 중")) : "") + (t.conflict ? tx(" · 디스크에서 바뀜") : "") + (t.gone ? tx(" · 삭제됨") : "") : "";
  const extra = t ? [tMsg(t.doc.info), t.imgDims].filter(Boolean).map((x) => ` · ${x}`).join("") : "";
  $("st-doc").textContent = t ? `${docLabel(t.doc)} · ${size(t.doc.size)}${extra} · ${tx("수정 {d}", { d: day(t.doc.mtime) })}${st}` : "";
  $("st-doc").title = t ? t.path : "";
  $("st-zoom").textContent = ZOOM !== 1 ? tx("배율 {p}%", { p: Math.round(ZOOM * 100) }) : "";
}
// 상태바 오른쪽 — 앱 메모리(본체 + 웹뷰 화면·네트워크 프로세스, platform::memory), 5 초마다. 빈 목록이면(미지원 OS) 숨긴다
const fmtMB = (kb) => (kb >= 1024 * 1024 ? (kb / 1024 / 1024).toFixed(2) + " GB" : Math.round(kb / 1024) + " MB");
async function updateMem() {
  let parts;
  try { parts = await perfTime("mem_usage", () => invoke("mem_usage")); } catch { parts = []; }
  const el = $("st-mem");
  if (!parts.length) { el.hidden = true; return; }
  // 같은 이름(화면 프로세스가 여럿일 때)은 합친다
  const by = new Map();
  for (const [n, kb] of parts) by.set(n, (by.get(n) || 0) + kb);
  const total = [...by.values()].reduce((a, b) => a + b, 0);
  el.hidden = false;
  el.textContent = tx("메모리 {m}", { m: fmtMB(total) });
  el.classList.toggle("warn", total > 1536 * 1024);
  el.title = tx("앱 메모리 (PSS — 공유 메모리를 나눠 센 값, 5 초마다)") + "\n" +
    [...by].map(([n, kb]) => `${tx(n)}  ${fmtMB(kb)}`).join("\n") + "\n" + tx("클릭: 지금 다시 재기");
}
$("st-mem").onclick = updateMem;
updateMem();
setInterval(updateMem, 5000);

let WATCH_STATE = "starting";
function setWatch(state) {
  WATCH_STATE = state;
  const el = $("st-watch");
  const [cls, txt] = state === "ok" ? ["ok", tx("실시간 감시 중")] : state === "starting" ? ["", tx("감시 시작 중")] : ["bad", tx("감시 안 됨")];
  el.innerHTML = `<span class="dot ${cls}"></span>${txt}`;
  el.title = state.startsWith("error") ? tMsg(state) : tx("문서 폴더의 HTML·MD 변화를 감시해 목록을 바로 갱신");
  el.hidden = state === "ok" || state === "starting"; // 잘 될 때는 보이지 않는다 — 감시가 안 될 때(목록이 저절로 안 바뀜)만 알린다
}

// ── 데이터 ─────────────────────────────────────────────────────────────────
// 열린 탭 하나를 새 목록 항목(d, 없으면 사라짐)에 맞춘다 — 바뀌었으면 다시 불러오거나 편집 글을 새로 읽는다
async function syncTab(t, d) {
  if (!d) { t.gone = true; return; }
  const changed = d.mtime !== t.doc.mtime;
  t.gone = false;
  if (!changed) { t.doc = d; return; }
  if (t.mode === "edit") {
    if (d.mtime === t.base) { t.doc = d; return; } // 내가 저장한 것
    if (t.dirty) { t.conflict = true; t.doc = d; toast(tx("'{title}' 이(가) 디스크에서 바뀌었습니다 — 저장하면 덮어씁니다", { title: d.title })); return; }
    t.doc = d;
    t.ed.ta.value = await invoke("read_text", { path: t.path }); // 고치지 않았으면 새 내용으로
    t.ed.hist?.reset();
    t.base = d.mtime;
    preview(t);
  } else {
    t.doc = d;
    load(t, true); // 열린 문서가 바뀌었으면 다시 불러온다
  }
}
function afterReload(fromWatch) {
  if (fromWatch) lastChange = new Date().toLocaleTimeString(I18N.locale(), { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  if (qParts().length) onQuery();
  activate(ACTIVE);
}
// 전체 다시 읽기 — 시작·설정 변경·감시 묶음이 너무 클 때
async function reload(fromWatch) {
  perfMark("reload(watch=" + !!fromWatch + ")");
  DOCS = await perfTime("list_docs", () => invoke("list_docs"));
  const byPath = new Map(DOCS.map((d) => [d.path, d]));
  for (const t of TABS) {
    if (t.special) continue;
    await syncTab(t, byPath.get(t.path) || (t.doc.external ? await docAt(t.path) : null)); // 바깥 파일은 목록에 없으니 직접 다시 본다
  }
  afterReload(fromWatch);
}
// 감시기가 알려 준 경로만 — 목록에서 그 항목만 바꿔 끼우고(Rust docs_at, 목록과 같은 규칙) 그 탭만 맞춘다
async function reloadPaths(paths) {
  perfMark(`reloadPaths(${paths.length})`);
  const res = await perfTime("docs_at", () => invoke("docs_at", { paths }));
  const changed = new Set(res.map((r) => r.path));
  DOCS = DOCS.filter((d) => !changed.has(d.path)).concat(res.filter((r) => r.doc).map((r) => r.doc));
  DOCS.sort((a, b) => b.mtime - a.mtime); // list_docs 와 같은 순서(최근 수정 먼저)
  const byPath = new Map(res.map((r) => [r.path, r.doc]));
  for (const t of TABS) {
    if (t.special || !changed.has(t.path)) continue;
    await syncTab(t, byPath.get(t.path) || (t.doc.external ? await docAt(t.path) : null));
  }
  afterReload(true);
}

// ── 이벤트 ─────────────────────────────────────────────────────────────────
$("list").addEventListener("click", (e) => {
  const tg = e.target.closest(".tg");
  if (tg) return toggleTagFilter(tg.dataset.tag);
  const fd = e.target.closest(".fd");
  if (fd) return toggleFolder(fd.dataset.k);
  const it = e.target.closest(".it");
  const d = it && DOCS.find((x) => x.path === it.dataset.p);
  if (!d) return;
  // 두 번 누름 = 탭 확정. 첫 누름에 목록을 다시 그려 항목 요소가 바뀌므로 dblclick 이벤트가 오지 않는다 —
  // 같은 문서를 0.45 s 안에 다시 누르면(또는 브라우저가 센 누름 수 e.detail ≥ 2) 두 번 누름으로 본다
  const now = performance.now();
  const second = e.detail >= 2 || (listClick.path === d.path && now - listClick.at < 450);
  listClick.path = second ? null : d.path;
  listClick.at = now;
  if (second) { const t = tabOf(d.path); if (t) return pinTab(t); }
  openFromList(d, !second); // 한 번 누름 = 미리보기
});
const listClick = { path: null, at: 0 };
$("foldall").addEventListener("click", () => foldAll(false));
$("unfoldall").addEventListener("click", () => foldAll(true));
// 목록 위 단추: 정렬(최신순 ↔ 제목순) · 보기(목록 ↔ 폴더 구조) — 설정 값을 바꾸고, 열린 설정 탭도 다시 그린다
async function listConf(patch) {
  if (!(await setConf(patch, null, null))) return;
  const st = tabOf(SETTINGS);
  if (st) renderSettings(st.frame);
  renderList();
}
$("sorttog").addEventListener("click", () => listConf({ sort: CONF.sort === "name" ? "mtime" : "name" }));
$("viewtog").addEventListener("click", () => listConf({ list_view: CONF.list_view === "tree" ? "flat" : "tree" }));

// ── 파일 목록 오른쪽 클릭 메뉴 ─────────────────────────────────────────────
$("list").addEventListener("contextmenu", (e) => {
  const fd = e.target.closest(".fd");
  if (fd) {
    e.preventDefault();
    const k = fd.dataset.k, shut = fd.classList.contains("shut");
    return LVMenu.popup(e.clientX, e.clientY, [
      { label: shut ? tx("펴기") : tx("접기"), run: () => toggleFolder(k) },
      { label: tx("하위 폴더까지 모두 펴기"), run: () => foldAll(true, k) },
      { label: tx("하위 폴더까지 모두 접기"), run: () => foldAll(false, k) },
      "-",
      { label: tx("모두 펴기"), run: () => foldAll(true) },
      { label: tx("모두 접기"), run: () => foldAll(false) },
      "-",
      { label: tx("폴더 열기"), run: () => invoke("open_with", { path: fd.dataset.dir, how: "dir" }).catch((err) => toast(tMsg(String(err)))) },
      { label: tx("경로 복사"), run: () => copyText(fd.dataset.dir, tx("경로 복사됨")) },
    ]);
  }
  const it = e.target.closest(".it");
  const d = it && DOCS.find((x) => x.path === it.dataset.p);
  if (!d) return;
  e.preventDefault();
  LVMenu.popup(e.clientX, e.clientY, listMenuItems(d));
});
function listMenuItems(d) {
  const t = tabOf(d.path);
  const name = LVPath.base(d.path);
  const fake = { path: d.path, doc: d, special: false, gone: false }; // openWith·openWithItems 용
  return [
    { label: tx("열기"), run: () => openFromList(d, true) },
    { label: tx("새 탭으로 열기"), run: () => openFromList(d, false) },
    { label: tx("편집"), run: () => enterEdit(openDoc(d)), disabled: viewOnly(d) },
    cmdItem("bm_toggle", { label: isBm(d.path) ? tx("책갈피 떼기") : tx("책갈피 달기"), run: () => toggleBm(d.path) }),
    cmdItem("tags_edit", { run: () => editTags(d) }),
    cmdItem("file_info", { run: () => showInfo(d) }),
    cmdItem("file_history", { run: () => showHistory(d), hidden: !hasHistory(d) }),
    "-",
    { label: tx("경로 복사"), run: () => copyText(d.path, tx("경로 복사됨")) },
    { label: tx("파일 이름 복사"), run: () => copyText(name, tx("파일 이름 복사됨")) },
    "-",
    { label: tx("담긴 폴더 열기"), run: () => openWith("folder", fake) },
    { label: tx("다른 앱으로 열기"), children: () => openWithItems(fake, false) },
    cmdItem("share", { label: tx("공유…"), run: () => LVShare.open(d), children: undefined }),
    "-",
    cmdItem("rename_cur", { run: () => renameDoc(d), disabled: !!t?.dirty }),
    { label: tx("이름·위치 정하기…"), run: () => openPlaceDlg(d), disabled: !!d.external },
    { label: tx("휴지통으로 옮기기…"), accel: "Delete", run: () => trashDoc(d) },
    "-",
    { label: tx("이 폴더에 새 문서"), run: () => newDoc(d) },
    ...(pcMenuItems("list", d).length ? ["-", ...pcMenuItems("list", d)] : []),
  ];
}
// 이름 바꾸기 — 같은 폴더 안, 확장자는 그대로(안 쓰면 붙임). 열린 탭·닫은 탭 기록의 경로도 바꾼다
async function renameDoc(d) {
  if (d.auto) return openPlaceDlg(d); // 바로 시작한 문서는 이름과 위치를 함께 정한다
  const name = LVPath.base(d.path);
  const dot = name.lastIndexOf(".");
  let newPath = null;
  const v = await prompt2(tx("이름 바꾸기"), tx("새 파일 이름"), name, {
    ok: tx("바꾸기"),
    select: [0, dot > 0 ? dot : name.length], // 확장자 앞까지 선택
    check: async (x) => {
      if (x.trim() === name) return "";
      try { newPath = await invoke("rename_doc", { path: d.path, name: x }); return ""; } catch (e) { return String(e); }
    },
  });
  if (v == null || !newPath || newPath === d.path) return;
  await afterMove(d, newPath, tx("이름을 바꿨습니다"));
}
// 문서 머리 제목 = 파일 이름(확장자 빼고 — 종류는 탭·목록 표시가 알려 준다). 눌러서 그 자리에서 고치면 실제 파일 이름이 바뀐다
let ptEdit = null; // 제목 고치는 중 { tab, finish }
function renderPtitle(t = activeTab()) {
  const el = $("ptitle");
  if (el.querySelector("input")) {
    // 같은 탭이면 고치는 중 그대로. 다른 탭으로 바뀌었으면(탭 누름·단축키·닫기) 바깥 누름과 같이 끝낸다 —
    // 고친 이름이면 그 문서에 적용, 안 고쳤으면 취소. finish 가 비우고 지금 탭 제목을 다시 그린다.
    if (!ptEdit || ptEdit.tab === t) return;
    ptEdit.finish(true, true);
    return;
  }
  el.classList.remove("ren");
  if (!t) return void (el.textContent = tx("문서를 고르세요"));
  if (t.special) return void (el.textContent = t.title());
  el.textContent = LVPath.stem(t.path);
  el.classList.toggle("ren", !t.gone);
}
$("ptitle").addEventListener("click", async () => {
  const t = docTab();
  const el = $("ptitle");
  if (!t || t.gone || el.querySelector("input")) return;
  const name = LVPath.base(t.path);
  const dot = name.lastIndexOf(".");
  const stem = dot > 0 ? name.slice(0, dot) : name;
  // 칸은 제목 영역 전체 — 고치는 중 다시 누르면 칸 안이라 그 자리에 커서가 놓인다(다시 전체 선택하지 않음)
  // 제안 이름을 먼저 받아 둔다(칸을 연 뒤 값이 바뀌면 고치던 글자가 덮인다)
  const suggested = t.doc.auto ? await nameFromTitle(t.doc) : "";
  if (el.querySelector("input") || docTab() !== t) return; // 기다리는 사이 다시 눌렀거나 탭이 바뀌었으면 그만
  el.innerHTML = `<input spellcheck="false" autocomplete="off">`;
  const inp = el.querySelector("input");
  // 칸에는 지금 파일 이름(머리에 보이던 그대로)을 넣는다. 바로 시작한 문서(NOTE_날짜_시각)는 문서 안 제목에서 뽑은
  // 이름을 Tab 으로 넣을 수 있다(칸 툴팁에 보인다). 폴더는 그대로 — 위치까지 옮기려면 메뉴 '이름·위치 정하기…'.
  const initial = stem;
  inp.value = initial;
  const hint = suggested && suggested !== stem ? suggested : "";
  if (hint) inp.title = tx("Tab: 문서 제목에서 뽑은 이름 — {n}", { n: hint });
  inp.focus();
  inp.select();
  let done = false;
  const finish = async (commit, byBlur = false) => {
    if (done) return;
    done = true;
    ptEdit = null;
    const v = inp.value.trim();
    el.innerHTML = "";
    renderPtitle(); // 먼저 원래 이름으로 되돌려 놓는다
    if (!commit || !v || v === stem) return;
    if (byBlur && hint && v === hint) return; // Tab 으로 넣은 제안 이름은 Enter 로만 — 넣고 바깥만 눌러도 바뀌지 않게
    if (t.dirty) await save(t, true); // 이름을 바꾸기 전에 저장(메뉴 '이름 바꾸기'와 같음)
    if (t.dirty) return;
    let np;
    try { np = await invoke("rename_doc", { path: t.path, name: v }); } catch (e) { return toast(String(e)); }
    if (np && np !== t.path) await afterMove(t.doc, np, tx("이름을 바꿨습니다"));
  };
  ptEdit = { tab: t, finish };
  inp.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Enter") { e.preventDefault(); finish(true); }
    else if (e.key === "Escape") { e.preventDefault(); finish(false); }
    else if (e.key === "Tab" && hint) { e.preventDefault(); inp.value = hint; inp.select(); }
  });
  inp.addEventListener("blur", () => finish(true, true));
});
// 이름 바꾸기·옮기기 뒤 — 열린 탭·닫은 탭 기록·책갈피의 경로를 바꾸고 다시 읽는다
async function afterMove(d, newPath, msg) {
  const t = tabOf(d.path);
  for (const c of CLOSED) if (c.path === d.path) c.path = newPath;
  if (bmList().includes(d.path)) store.set(BM_KEY, bmList().map((x) => (x === d.path ? newPath : x)));
  DOCS = await invoke("list_docs");
  const nd = d.external ? await docAt(newPath) : DOCS.find((x) => x.path === newPath);
  if (d.external) store.set(EXT_RECENT, extRecent().filter((y) => y !== d.path));
  if (nd && HIST?.d.path === d.path) HIST.d = nd; // 이력 탭도 따라간다
  if (t && nd) {
    const wasActive = ACTIVE === t.path;
    t.path = newPath;
    t.doc = nd;
    if (wasActive) ACTIVE = newPath;
    if (t.mode === "view") load(t, true);
    else if (!t.dirty) {
      // 그림 폴더(.assets)를 함께 옮기며 문서 속 경로가 바뀌었을 수 있다 — 편집기 글을 파일에서 다시 읽는다
      try {
        t.ed.ta.value = await invoke("read_text", { path: newPath });
        t.ed.hist.reset();
        t.base = nd.mtime;
        preview(t);
      } catch (e) { toast(String(e)); }
    }
  }
  activate(ACTIVE);
  toast(msg);
}
// 휴지통으로 — 영구 삭제가 아니라 시스템 휴지통(되살릴 수 있음). 열린 탭은 닫는다
async function trashDoc(d) {
  const t = tabOf(d.path);
  const msg = t?.dirty
    ? tx("'{title}' 에 저장하지 않은 변경이 있습니다. 변경을 버리고 휴지통으로 옮길까요?", { title: d.title })
    : tx("'{title}' 을(를) 휴지통으로 옮길까요?", { title: d.title });
  const as = await invoke("doc_assets", { path: d.path }).catch(() => null);
  const more = as ? " " + tx("딸린 그림 폴더 '{f}' (파일 {n}개)도 함께 옮깁니다.", { f: as[0], n: as[1] }) : "";
  if (!(await ask(msg + more, tx("휴지통으로"), tx("휴지통으로 옮기기")))) return;
  let warn = null;
  try {
    warn = await invoke("trash_doc", { path: d.path });
  } catch (e) {
    return toast(String(e));
  }
  if (t) {
    const i = TABS.indexOf(t);
    dropTab(t);
    if (ACTIVE === d.path) ACTIVE = TABS.length ? TABS[Math.min(i, TABS.length - 1)].path : null;
  }
  const ci = CLOSED.findIndex((c) => c.path === d.path);
  if (ci >= 0) CLOSED.splice(ci, 1); // 지운 문서는 '닫은 탭 다시 열기'에서 빼기
  setBm(d.path, false);
  DOCS = await invoke("list_docs");
  if (qParts().length) onQuery();
  activate(ACTIVE);
  toast(warn || tx("휴지통으로 옮겼습니다"));
}
// 목록에 초점이 있을 때 F2 = 이름 바꾸기, Delete = 휴지통 (목록에서 지금 고른 문서)
$("list").tabIndex = -1;
$("list").addEventListener("keydown", (e) => {
  const cur = DOCS.find((x) => x.path === ACTIVE);
  if (!cur || e.ctrlKey || e.altKey) return;
  if (e.key === "F2") { e.preventDefault(); e.stopPropagation(); renameDoc(cur); }
  else if (e.key === "Delete") { e.preventDefault(); trashDoc(cur); }
});
// 목록에서 열기 — 본문 검색 결과에서 열었으면 그 검색어(첫 낱말)를 문서 안에서 바로 찾아 보여 준다
function openFromList(d, preview = false) {
  const t = openDoc(d, preview);
  const first = rawWords()[0]; // 입력한 그대로(대소문자 유지)
  if (!(HITS && HITS[d.path] && first)) return;
  if (d.kind === "pdf") {
    // 내장 PDF 뷰어가 #page= 를 따르면(엔진 특성 pdfPageFragment) 첫 일치 쪽으로 연다. 아니면(WebKitGTK) 쪽 번호만 알려 준다
    const pg = HITS[d.path].page;
    if (pg && LVWebview.has("pdfPageFragment")) {
      t.frame.src = docUrl(d.path) + `#page=${pg}`;
      toast(tx("'{q}' 첫 일치 {p}쪽으로 열었습니다", { q: first, p: pg }));
    } else toast(tx("'{q}' 첫 일치 {p}쪽 — 뷰어 돋보기(왼쪽 위)로 찾기", { q: first, p: pg || "?" }));
  }
  else if (d.kind !== "image") findWhenLoaded(t, first);
}
$("tabs").addEventListener("click", (e) => {
  const tab = e.target.closest(".tab");
  if (!tab) return;
  if (e.target.classList.contains("x")) return closeTab(tab.dataset.p);
  // 탭을 두 번 누르면 미리보기 탭 확정(누를 때 탭 막대를 다시 그려 dblclick 이 오지 않아 간격으로 판정)
  const now = performance.now();
  if (e.detail >= 2 || (tabClick.path === tab.dataset.p && now - tabClick.at < 450)) pinTab(tabOf(tab.dataset.p));
  tabClick.path = tab.dataset.p;
  tabClick.at = now;
  activate(tab.dataset.p);
});
const tabClick = { path: null, at: 0 };

// ── 탭 끌어서 옮기기 ─────────────────────────────────────────────────────────
// 5px 넘게 움직이면 끌기(그 전엔 보통 클릭). 끄는 탭은 포인터를 따라가고, 놓일 자리에 세로선. 놓으면 그 자리로 옮기고 활성화·저장.
// 포인터 캡처로 문서(iframe) 위를 지나도 끊기지 않는다. 탭이 넘치면 양끝 근처에서 막대를 굴린다. Esc 는 취소.
let tabDrag = null;
const dropMarks = () => $("tabs").querySelectorAll(".tab.ins-before,.tab.ins-after").forEach((x) => x.classList.remove("ins-before", "ins-after"));
// 포인터 x 에서 끌던 탭이 들어갈 자리(끌던 탭을 뺀 목록 기준)와 표시할 탭
function tabDropAt(x, dragged) {
  const others = [...$("tabs").querySelectorAll(".tab")].filter((el) => el !== dragged);
  let i = others.findIndex((el) => { const r = el.getBoundingClientRect(); return x < r.left + r.width / 2; });
  if (i < 0) i = others.length;
  return { i, el: others[i] || others[others.length - 1], after: i >= others.length };
}
$("tabs").addEventListener("pointerdown", (e) => {
  const el = e.target.closest(".tab");
  if (!el || e.button !== 0 || e.target.classList.contains("x")) return;
  e.preventDefault(); // 글자 선택 끌기가 시작되면 포인터 이벤트를 가져가 놓기가 안 된다(클릭은 그대로 온다)
  tabDrag = { p: el.dataset.p, el, x0: e.clientX, id: e.pointerId, on: false };
});
$("tabs").addEventListener("pointermove", (e) => {
  const d = tabDrag;
  if (!d || e.pointerId !== d.id) return;
  const dx = e.clientX - d.x0;
  if (!d.on) {
    if (Math.abs(dx) < 5) return;
    d.on = true;
    d.el.setPointerCapture(e.pointerId);
    d.el.classList.add("drag");
    document.body.classList.add("tabdrag");
    LVMenu.close();
  }
  const bar = $("tabs"), r = bar.getBoundingClientRect();
  if (e.clientX < r.left + 30) bar.scrollLeft -= 12;
  else if (e.clientX > r.right - 30) bar.scrollLeft += 12;
  d.el.style.transform = `translateX(${e.clientX - d.x0}px)`;
  dropMarks();
  const at = tabDropAt(e.clientX, d.el);
  if (at.el) at.el.classList.add(at.after ? "ins-after" : "ins-before");
});
function endTabDrag(e, cancel) {
  const d = tabDrag;
  tabDrag = null;
  if (!d || !d.on) return;
  dropMarks();
  d.el.classList.remove("drag");
  d.el.style.transform = "";
  document.body.classList.remove("tabdrag");
  tabClick.path = null; // 끌기 뒤의 클릭은 두 번 누르기(고정)로 세지 않는다
  suppressTabClick = true;
  setTimeout(() => (suppressTabClick = false), 0);
  if (cancel) return;
  const t = tabOf(d.p);
  const at = tabDropAt(e.clientX, d.el);
  TABS.splice(TABS.indexOf(t), 1);
  TABS.splice(at.i, 0, t);
  activate(d.p); // 다시 그리고(renderTabs) 지금 탭으로
  persist();
}
let suppressTabClick = false;
$("tabs").addEventListener("pointerup", (e) => { if (tabDrag && e.pointerId === tabDrag.id) endTabDrag(e, false); });
$("tabs").addEventListener("pointercancel", (e) => endTabDrag(e, true));
$("tabs").addEventListener("click", (e) => { if (suppressTabClick) { e.stopPropagation(); e.preventDefault(); } }, true);
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && tabDrag?.on) { e.stopPropagation(); endTabDrag(e, true); } }, true);
$("tabs").addEventListener("auxclick", (e) => {
  const tab = e.target.closest(".tab");
  if (tab && e.button === 1) closeTab(tab.dataset.p);
});
// ── 탭 오른쪽 클릭 메뉴 ───────────────────────────────────────────────────
// 항목 형식은 ui/menu.js. 누른 탭에 대해 동작한다(지금 탭이 아니어도).
function tabMenuItems(t) {
  const i = TABS.indexOf(t);
  const doc = !t.special, live = doc && !t.gone;
  const name = LVPath.base(t.path);
  const withTab = (fn) => () => { activate(t.path); fn(); };
  return [
    ...(t.preview ? [{ label: tx("계속 열어 두기"), run: () => pinTab(t) }, "-"] : []),
    cmdItem("close_tab", { label: tx("닫기"), run: () => closeTab(t.path) }),
    { label: tx("다른 탭 모두 닫기"), run: () => closeTabs(t.path), disabled: TABS.length < 2 },
    { label: tx("왼쪽 탭 모두 닫기"), run: () => closeSet(TABS.slice(0, i)), disabled: i === 0 },
    { label: tx("오른쪽 탭 모두 닫기"), run: () => closeSet(TABS.slice(i + 1)), disabled: i === TABS.length - 1 },
    { label: tx("저장된 탭 모두 닫기"), run: () => closeSet(TABS.filter((x) => !x.dirty)), disabled: !TABS.some((x) => !x.dirty) },
    cmdItem("close_all"),
    cmdItem("reopen_tab", { disabled: !CLOSED.length }),
    "-",
    cmdItem("toggle_edit", { label: t.mode === "edit" ? tx("보기로 전환") : tx("편집"), run: withTab(toggleEdit), disabled: !live || viewOnly(t.doc) }),
    cmdItem("reload_tab", { label: tx("다시 불러오기"), run: () => load(t, true), disabled: !live || t.mode !== "view" }),
    "-",
    { label: tx("경로 복사"), run: () => copyText(t.path, tx("경로 복사됨")), disabled: !doc },
    { label: tx("파일 이름 복사"), run: () => copyText(name, tx("파일 이름 복사됨")), disabled: !doc },
    { label: tx("목록에서 보기"), run: () => revealInList(t), disabled: !live },
    cmdItem("file_info", { run: () => showInfo(t.doc), disabled: !live }),
    cmdItem("file_history", { run: () => showHistory(t.doc), disabled: !live, hidden: !hasHistory(t.doc) }),
    "-",
    { label: tx("담긴 폴더 열기"), run: () => openWith("folder", t), disabled: !live },
    { label: tx("다른 앱으로 열기"), disabled: !live, children: () => openWithItems(t, false) },
    cmdItem("share", { label: tx("공유…"), run: () => LVShare.open(t.doc), disabled: !live, children: undefined }),
    "-",
    { label: tx("왼쪽으로 옮기기"), run: () => moveTab(t, -1), disabled: i === 0 },
    { label: tx("오른쪽으로 옮기기"), run: () => moveTab(t, 1), disabled: i === TABS.length - 1 },
  ];
}
// ── 편집기(원문) 오른쪽 클릭 메뉴 — 엔진 기본 메뉴(Undo·Cut·Paste·Input Methods…)는 앱 모양·언어와 따로 놀아 앱 메뉴로 바꾼다 ──
// 고친 내용은 모두 insertText·delete 편집 명령으로 넣어 입력 이벤트(되돌리기 기록·미리보기·저장 안 됨 표시)를 그대로 탄다
document.addEventListener("contextmenu", (e) => {
  const c = edCtx(e.target);
  if (!c || e.target !== c.ta) return;
  e.preventDefault();
  LVMenu.popup(e.clientX, e.clientY, editorMenuItems(c.t, c.ta));
});
async function readClipboard() {
  try {
    const s = await invoke("clipboard_text");
    if (s != null) return s;
  } catch {}
  return navigator.clipboard.readText(); // 리눅스 밖(웹뷰가 허락하는 엔진)
}
function editorMenuItems(t, ta) {
  const H = t.ed.hist;
  const a = ta.selectionStart, b = ta.selectionEnd;
  const sel = ta.value.slice(a, b);
  const one = sel.trim().replace(/\s+/g, " ");
  const short = one.length > 18 ? one.slice(0, 18) + "…" : one;
  // 메뉴를 여는 동안 선택이 바뀌지 않았어도, 실행 전에 초점·선택을 되돌려 놓는다
  const at = (fn) => () => { ta.focus(); ta.setSelectionRange(a, b); fn(); };
  const fmt = EditFormat.formatItems().map((x) => (x === "|" ? "-" : { label: tx(x[1]), accel: x[2], run: at(() => EditFormat.apply(ta, t.doc.kind, x[0])) }));
  return [
    { label: tx("되돌리기"), accel: "Ctrl+Z", run: () => { ta.focus(); H?.undo(); }, disabled: !H?.canUndo() },
    { label: tx("다시 하기"), accel: "Ctrl+Shift+Z", run: () => { ta.focus(); H?.redo(); }, disabled: !H?.canRedo() },
    "-",
    { label: tx("잘라내기"), accel: "Ctrl+X", run: async () => { await copyText(sel); at(() => document.execCommand("delete"))(); }, disabled: !sel },
    { label: tx("복사"), accel: "Ctrl+C", run: async () => { await copyText(sel); at(() => {})(); }, disabled: !sel },
    { label: tx("붙여넣기"), accel: "Ctrl+V", run: async () => {
      let text;
      try { text = await readClipboard(); } catch { return toast(tx("클립보드를 읽을 수 없습니다 — Ctrl+V 로 붙여 넣으세요")); }
      if (!text) return toast(tx("클립보드에 글이 없습니다 — 그림은 Ctrl+V 로 붙여 넣으세요"));
      at(() => document.execCommand("insertText", false, text))();
    } },
    { label: tx("삭제"), accel: "Delete", run: at(() => document.execCommand("delete")), disabled: !sel },
    "-",
    { label: tx("모두 선택"), accel: "Ctrl+A", run: () => { ta.focus(); ta.select(); }, disabled: !ta.value },
    "-",
    { label: tx("서식"), children: fmt },
    ...(one && one.length <= 200 ? ["-",
      { label: tx("'{s}' 목록에서 검색", { s: short }), run: () => { if ($("side").hidden) toggleSide(); $("q").value = one; onQuery(); } },
      { label: tx("'{s}' 웹에서 검색", { s: short }), run: () => webSearch(one) },
    ] : []),
  ];
}
// ── 본문(문서) 오른쪽 클릭 메뉴 — 문서에 넣은 스크립트가 누른 자리·선택 글자·링크·그림을 알려 준다 ──
// (PDF 는 내장 뷰어라 스크립트를 넣을 수 없어 뷰어 자체 메뉴가 뜬다)
const rdocPath = (u) => (LVPath.isDocUrl(u) ? LVPath.fromUrl(u) : null);
function openDocCtx(src, d) {
  const fr = [...document.querySelectorAll("iframe")].find((f) => f.contentWindow === src);
  const t = fr && TABS.find((x) => x.frame === fr || x.ed?.pv === fr);
  if (!t) return;
  const r = fr.getBoundingClientRect();
  LVMenu.popup(r.left + d.x, r.top + d.y, docMenuItems(t, fr, d));
}
// ── 문서 속 링크(문서 스크립트가 가로채 알려 준다) ──
// http·https·mailto → 기본 브라우저·메일 앱 / 다른 문서(md·html·pdf·그림) → LetsView 탭(Ctrl·가운데 클릭 = 뒤에 새 탭), #섹션이면 거기로 / 그 밖 → 안내만
async function onDocLink(src, d) {
  showLinkHint("");
  const fr = [...document.querySelectorAll("iframe")].find((f) => f.contentWindow === src);
  const from = fr && TABS.find((x) => x.frame === fr || x.ed?.pv === fr);
  let u;
  try { u = new URL(d.href); } catch { return toast(tx("열 수 없는 링크: {p}", { p: d.href })); }
  // 문서 주소를 먼저 본다 — Windows 에서는 문서 주소도 http://rdoc.localhost 다
  if (!LVPath.isDocUrl(d.href)) {
    if (/^(https?|mailto):$/.test(u.protocol)) return invoke("open_url", { url: d.href }).catch((e) => toast(tMsg(String(e))));
    return toast(tx("열 수 없는 링크: {p}", { p: d.href }));
  }
  const p = LVPath.fromUrl(d.href);
  let id = null;
  if (u.hash) { id = u.hash.slice(1); try { id = decodeURIComponent(id); } catch {} }
  if (from && p === from.path) { if (id != null) src.postMessage({ lvDo: "jump", id }, "*"); return; } // 같은 문서
  const doc = await docAt(p, false);
  if (!doc) return toast(tx("열 수 없는 링크: {p}", { p: shortPath(p) }));
  const had = tabOf(doc.path);
  const t = openDoc(doc, false, !!d.nt);
  if (id == null) return;
  if (had && t.frame.dataset.loaded && !t.pending) { try { t.frame.contentWindow.postMessage({ lvDo: "jump", id }, "*"); } catch {} }
  else t.jump = id;
}
// 경로를 짧게 — 문서 폴더 안이면 "폴더이름/나머지", 아니면 ~ 경로
function shortPath(p) {
  for (const r of enabledRoots()) {
    const rel = LVPath.rel(p, r.path);
    if (rel != null) return r.name + "/" + rel;
  }
  return tilde(p);
}
// 링크 위에 마우스를 올리면 문서 영역 왼쪽 아래에 주소를 보여 준다(브라우저처럼)
function showLinkHint(href) {
  let el = $("linkhint");
  if (!href) { if (el) el.hidden = true; return; }
  if (!el) { el = document.createElement("div"); el.id = "linkhint"; $("frames").appendChild(el); }
  let s = href;
  try {
    if (href.startsWith("#")) s = decodeURIComponent(href); // 같은 문서 안 이동(문서가 보낸 href 그대로)
    else if (LVPath.isDocUrl(href)) s = shortPath(LVPath.fromUrl(href)) + (new URL(href).hash ? decodeURIComponent(new URL(href).hash) : "");
  } catch {}
  el.textContent = s;
  el.hidden = false;
}
// 고른 글자를 기본 브라우저의 Google 검색으로 연다(너무 길면 앞 500 자만)
function webSearch(q) {
  const url = "https://www.google.com/search?q=" + encodeURIComponent(q.slice(0, 500));
  invoke("open_url", { url }).catch((e) => toast(String(e)));
}
// ── 문서 속 <svg> 내보내기(오른쪽 클릭 메뉴) — 문서 스크립트가 페이지 CSS 로 칠한 색·선·글꼴을 svg 안에 넣어 직렬화해 준다 ──
function svgFromDoc(fr) {
  return new Promise((res) => {
    const on = (e) => {
      if (e.source !== fr.contentWindow || !e.data?.lvSvg) return;
      window.removeEventListener("message", on);
      clearTimeout(to);
      res(e.data.svg);
    };
    const to = setTimeout(() => { window.removeEventListener("message", on); res(null); }, 3000);
    window.addEventListener("message", on);
    fr.contentWindow.postMessage({ lvDo: "svgGet" }, "*");
  });
}
// PNG = 화면 크기의 2배 해상도, 바탕은 문서 바탕색(투명이면 흰색) — 메신저 어두운 화면에서도 글자가 보이게
async function svgToPng(o, scale = 2) {
  const url = URL.createObjectURL(new Blob([o.text], { type: "image/svg+xml" }));
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    const c = document.createElement("canvas");
    c.width = Math.max(1, Math.round(o.w * scale));
    c.height = Math.max(1, Math.round(o.h * scale));
    const g = c.getContext("2d");
    g.fillStyle = o.bg;
    g.fillRect(0, 0, c.width, c.height);
    g.drawImage(img, 0, 0, c.width, c.height);
    const blob = await new Promise((ok, no) => c.toBlob((b) => (b ? ok(b) : no(new Error("toBlob"))), "image/png"));
    return new Uint8Array(await blob.arrayBuffer());
  } finally {
    URL.revokeObjectURL(url);
  }
}
// PDF 배치 고르기 → "paper" | "screen" | null(취소). 마지막 선택을 기억한다.
// 종이에 맞춤 = A4 폭에 맞춰 다시 배치(글자 크기 그대로) · 화면 그대로 = 지금 틀 폭으로 배치한 긴 한 장(1:1)
const PDF_LAYOUT = "lv.pdfLayout";
let pdfSeg = null;
function askPdfLayout(width) {
  return new Promise((res) => {
    const d = $("dlg-pdf");
    const note = (v) => {
      $("pdf-note").textContent = v === "screen"
        ? tx("지금 화면 폭({w} px) 그대로 긴 한 장으로 — 쪽 나눔 없이 화면을 위에서 아래로 옮깁니다. 글자 크기도 화면과 같습니다(인쇄용은 '종이에 맞춤')", { w: width })
        : tx("A4 폭에 맞춰 다시 배치합니다 — 글자 크기 그대로, 긴 코드 줄은 접습니다");
    };
    let cur = store.get(PDF_LAYOUT) === "screen" ? "screen" : "paper";
    if (!pdfSeg) pdfSeg = LVControls.segmented($("pdf-layout"), (v) => pdfSeg.pick(v));
    pdfSeg.pick = (v) => { cur = v; pdfSeg.set(v); note(v); };
    pdfSeg.set(cur, { animate: false });
    note(cur);
    const done = (v) => { d.close(); $("pdf-ok").onclick = $("pdf-no").onclick = null; if (v) store.set(PDF_LAYOUT, v); res(v); };
    $("pdf-ok").onclick = () => done(cur);
    $("pdf-no").onclick = () => done(null);
    d.oncancel = () => done(null);
    d.showModal();
    $("pdf-ok").focus();
  });
}
// PDF 로 내보내기 — 저장 위치를 묻고, 백엔드가 문서를 화면 밖에서 다시 그려 찍는다(src-tauri pdfexport·platform/pdf).
// 편집 중 저장 안 된 변경이 있으면 먼저 저장한다(디스크의 문서를 찍으므로). PDF 문서는 대상이 아니다.
const canPdf = (t) => !!t && !t.gone && t.doc.kind !== "pdf";
let pdfBusy = false;
async function exportPdf(t = docTab()) {
  if (!canPdf(t)) return toast(tx("PDF로 내보낼 수 있는 문서가 아닙니다"));
  if (pdfBusy) return toast(tx("PDF로 내보내는 중입니다"));
  if (t.dirty) await save(t, true);
  if (t.dirty) return;
  // 배치 고르기(그림은 늘 한 쪽에 맞추므로 묻지 않는다) — '화면 그대로'는 지금 보이는 문서 틀 폭으로 배치해 줄인다
  let screenWidth = null;
  if (t.doc.kind !== "image") {
    const w = Math.round(t.frame.clientWidth || t.ed?.pv?.clientWidth || 0) || 1000;
    const layout = await askPdfLayout(w);
    if (!layout) return;
    if (layout === "screen") screenWidth = w;
  }
  const base = LVPath.stem(t.path).replace(/[\/\\:*?"<>|\x00-\x1f]/g, "_");
  const picked = await window.__TAURI__.dialog.save({ defaultPath: LVPath.join(LVPath.dir(t.path), `${base}.pdf`), filters: [{ name: "PDF", extensions: ["pdf"] }] });
  if (!picked) return;
  const file = picked.toLowerCase().endsWith(".pdf") ? picked : `${picked}.pdf`;
  pdfBusy = true;
  toast(tx("PDF로 내보내는 중…"));
  try {
    await invoke("export_pdf", { path: t.path, out: file, title: (t.doc.kind !== "image" && t.doc.title) || LVPath.stem(t.path), labels: mdLabels(), screenWidth });
    toast(tx("PDF로 저장했습니다: {p}", { p: tilde(file) }));
  } catch (e) {
    toast(tx("PDF로 내보내지 못했습니다: {e}", { e: tMsg(String(e)) }));
  } finally {
    pdfBusy = false;
  }
}
async function exportSvg(t, fr, fmt) {
  const o = await svgFromDoc(fr);
  if (!o) return toast(tx("SVG를 읽지 못했습니다"));
  const stem = LVPath.stem(t.path);
  const base = (o.name || `${stem}-svg`).replace(/[\/\\:*?"<>|\x00-\x1f]/g, "_").slice(0, 80);
  const dir = LVPath.dir(t.path);
  const picked = await window.__TAURI__.dialog.save({ defaultPath: LVPath.join(dir, `${base}.${fmt}`), filters: [{ name: fmt.toUpperCase(), extensions: [fmt] }] });
  if (!picked) return;
  const file = picked.toLowerCase().endsWith("." + fmt) ? picked : `${picked}.${fmt}`;
  let bytes;
  try {
    bytes = fmt === "svg" ? new TextEncoder().encode(o.text) : await svgToPng(o);
  } catch (e) {
    return toast(tx("PNG로 바꾸지 못했습니다: {e}", { e: String(e?.message || e) }));
  }
  try {
    await invoke("export_file", bytes, { headers: { "x-path": encodeURIComponent(file) } });
    toast(tx("저장했습니다: {p}", { p: tilde(file) }));
  } catch (e) {
    toast(String(e));
  }
}
function docMenuItems(t, fr, d) {
  const live = !t.gone, img = t.doc.kind === "image", inEdit = t.mode === "edit";
  const sel = d.sel.trim().replace(/\s+/g, " ");
  const short = sel.length > 18 ? sel.slice(0, 18) + "…" : sel;
  const items = [];
  // 링크·그림 위에서 누른 경우
  if (d.link) {
    const lp = rdocPath(d.link.split("#")[0].split("?")[0]);
    const ld = lp && DOCS.find((x) => x.path === lp);
    if (ld) items.push({ label: tx("링크 문서를 새 탭으로 열기"), run: () => openDoc(ld) });
    if (/^https?:/.test(d.link) && !LVPath.isDocUrl(d.link)) items.push({ label: tx("링크를 브라우저로 열기"), run: () => invoke("open_url", { url: d.link }).catch((e) => toast(String(e))) });
    items.push({ label: tx("링크 주소 복사"), run: () => copyText(lp || d.link, tx("링크 주소 복사됨")) });
    items.push("-");
  }
  if (d.img && !img) {
    const ip = rdocPath(d.img.split("?")[0]);
    const idoc = ip && DOCS.find((x) => x.path === ip);
    if (idoc) items.push({ label: tx("그림을 새 탭으로 열기"), run: () => openDoc(idoc) });
    items.push({ label: tx("그림 경로 복사"), run: () => copyText(ip || d.img, tx("그림 경로 복사됨")) });
    items.push("-");
  }
  if (d.svg && !img) {
    items.push({ label: tx("SVG로 저장…"), run: () => exportSvg(t, fr, "svg") });
    items.push({ label: tx("PNG로 저장…"), run: () => exportSvg(t, fr, "png") });
    items.push("-");
  }
  if (img) {
    items.push({ label: tx("원본 크기 / 화면 맞춤"), run: () => fr.contentWindow.postMessage({ lvDo: "imgToggle" }, "*") });
    items.push("-");
  } else {
    items.push({ label: tx("복사"), accel: "Ctrl+C", run: () => copyText(d.sel, tx("복사됨")), disabled: !sel });
    items.push({ label: tx("모두 선택"), accel: "Ctrl+A", run: () => fr.contentWindow.postMessage({ lvDo: "selectAll" }, "*") });
    items.push("-");
    if (sel && sel.length <= 200) {
      items.push({ label: tx("'{s}' 문서에서 찾기", { s: short }), run: () => openFind(sel), disabled: inEdit });
      items.push({ label: tx("'{s}' 목록에서 검색", { s: short }), run: () => { if ($("side").hidden) toggleSide(); $("q").value = sel; onQuery(); } });
    } else items.push(cmdItem("find_in_doc", { disabled: inEdit }));
    if (sel) items.push({ label: tx("'{s}' 웹에서 검색", { s: short }), run: () => webSearch(sel) });
    items.push("-");
  }
  items.push(
    cmdItem("reload_tab", { label: tx("다시 불러오기"), run: () => load(t, true), disabled: !live || inEdit }),
    cmdItem("toggle_edit", { label: inEdit ? tx("보기로 전환") : tx("편집"), disabled: !live || viewOnly(t.doc) }),
    "-",
    cmdItem("export_pdf", { run: () => exportPdf(t), disabled: !canPdf(t) }),
    cmdItem("copy_path", { label: tx("경로 복사"), run: () => copyText(t.path, tx("경로 복사됨")) }),
    cmdItem("file_info", { run: () => showInfo(t.doc), disabled: !live }),
    cmdItem("file_history", { run: () => showHistory(t.doc), disabled: !live, hidden: !hasHistory(t.doc) }),
    cmdItem("open_folder", { run: () => openWith("folder", t), disabled: !live }),
    { label: tx("다른 앱으로 열기"), disabled: !live, children: () => openWithItems(t, true) },
    "-",
    cmdItem("zoom_in"),
    cmdItem("zoom_out"),
    cmdItem("zoom_reset"),
  );
  const pc = pcMenuItems("doc", t.doc, d.sel);
  if (pc.length) items.push("-", ...pc);
  return items;
}
// 옆 목록에서 그 문서를 보이게 — 검색·종류·폴더 거름을 풀고 그 줄로 굴린다
function revealInList(t) {
  if ($("side").hidden) toggleSide();
  $("q").value = "";
  $("kind").value = "";
  $("rootf").value = "";
  if (t.doc && !t.doc.external) expandTo(t.doc); // 폴더 구조 보기면 그 문서의 폴더를 편다
  onQuery();
  renderList();
  activate(t.path);
  listReveal(t.path, "center");
}

// '다른 앱으로 열기' 하위 항목 — 단축키는 지금 탭에만 듣으므로 본문 메뉴(지금 탭)에서만 보인다
// 앱 목록은 열 때마다 시스템에서 읽는다(새로 깔거나 지운 앱이 바로 반영된다). 못 찾는 OS 면 '시스템 기본 앱' 만
async function openWithItems(t, accel) {
  if (!t || t.special || t.gone) return [];
  const ac = accel ? {} : { accel: "" };
  const apps = await appsFor(t), next = nextApp(t, apps);
  const list = apps
    ? apps.map((a) => ({ label: a.name + (a.default ? ` (${tx("기본")})` : ""), icon: a.icon || NO_ICON, run: () => openApp(a, t), accel: accel && a === next ? CMDS.get("open_app").accel : "" }))
    : [cmdItem("open_app", { label: tx("시스템 기본 앱"), run: () => openWith("default", t), ...ac })];
  return [
    ...list,
    cmdItem("open_custom", { run: () => openWith("custom", t), ...ac }),
    "-",
    cmdItem("open_browser", { run: () => openWith("browser", t), ...ac }),
    cmdItem("open_app_pick", { run: () => palOpen("app", t), hidden: !apps }),
  ];
}
// 앱으로 열기 — 형식(kind)마다 최근에 고른 앱을 기억한다(최근 것이 앞). Ctrl+Shift+E 는 그 첫째, 없으면 시스템 기본 앱
const APP_RECENT = "lv.apps";
const NO_ICON = "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="2.5" y="2.5" width="11" height="11" rx="2" fill="none" stroke="#888"/></svg>');
const appRecent = (t) => { const v = store.get(APP_RECENT)?.[KIND_OF(t.path)]; return Array.isArray(v) ? v : []; };
const appsFor = (t, all = false) => invoke("list_apps", { path: t.path, extra: appRecent(t), all }).catch((e) => { uiLog(e); return null; });
const nextApp = (t, apps) => appRecent(t).map((id) => apps?.find((a) => a.id === id)).find(Boolean) || apps?.[0];
async function openApp(a, t) {
  try { await invoke("open_with_app", { path: t.path, id: a.id }); } catch (e) { return toast(tMsg(String(e))); }
  store.set(APP_RECENT, { ...store.get(APP_RECENT), [KIND_OF(t.path)]: [a.id, ...appRecent(t).filter((x) => x !== a.id)].slice(0, 3) });
}
async function openLastApp(t = activeTab()) {
  if (!t || t.special || t.gone) return;
  const a = nextApp(t, await appsFor(t));
  return a ? openApp(a, t) : openWith("default", t);
}

$("tabs").addEventListener("contextmenu", (e) => {
  const tab = e.target.closest(".tab");
  if (!tab) return;
  e.preventDefault();
  const t = tabOf(tab.dataset.p);
  if (t) LVMenu.popup(e.clientX, e.clientY, tabMenuItems(t));
});
$("tabs").addEventListener("scroll", () => LVMenu.close());

$("q").addEventListener("input", onQuery);
// 검색어 지우기 × — 누르는 동안 검색칸 초점 유지, 지운 뒤 목록 복귀
$("qclear").addEventListener("mousedown", (e) => e.preventDefault());
$("qclear").onclick = () => { $("q").value = ""; onQuery(); $("q").focus(); };
$("q").addEventListener("keydown", (e) => { if (e.key === "Enter" && ROWS.length) openFromList(ROWS[0]); });
$("kind").addEventListener("change", renderList);
$("rootf").addEventListener("change", renderList);
document.querySelectorAll("#acts button[data-how]").forEach((b) => b.addEventListener("click", () => openWith(b.dataset.how)));
// 머리의 '다른 앱으로 열기 ▾' — 버튼 아래에 같은 하위 항목을 띄운다(다시 누르면 닫기)
$("btn-openwith").addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  e.preventDefault();
  e.stopPropagation();
  if (LVMenu.isOpen()) return void LVMenu.close();
  const t = activeTab();
  if (!t || t.special || t.gone) return;
  openWithItems(t, true).then((items) => {
    if (activeTab() !== t) return; // 읽는 사이 탭이 바뀜
    const r = $("btn-openwith").getBoundingClientRect();
    LVMenu.popup(r.left, r.bottom + 3, items);
  });
});
$("btn-edit").onclick = toggleEdit;
$("btn-save").onclick = () => save(); // save(이벤트)로 부르면 이벤트가 탭 자리로 들어가 아무것도 안 했다

// 정보 창 버전 줄 — "버전 0.1.0 · 267cfab (2026-11-10)"
function showVersion() {
  invoke("app_info").then((v) => {
    $("about-ver").textContent = `${tx("버전")} ${v.version}` + (v.git ? ` · ${v.git}${v.date ? ` (${v.date})` : ""}` : "");
    const tr = LVWebview.active(); // 지금 켜진 엔진 특성(webview.js)
    $("about-ver").textContent += ` · ${tx("웹뷰 {e}", { e: LVWebview.engine() })}` + (tr.length ? ` · ${tx("엔진 우회: {t}", { t: tr.join(", ") })}` : "");
  }).catch(uiLog);
}

function openWith(how, t = activeTab()) {
  if (!t || t.gone) return;
  invoke("open_with", { path: t.path, how }).catch((e) => toast(String(e)));
}
async function copyPath(t = activeTab()) {
  if (t && !t.special) copyText(t.path, tx("경로 복사됨"));
}
async function copyText(text, msg) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    ta.remove();
  }
  if (msg) toast(msg);
}
// ── 목록 폭 조절: 경계 손잡이를 끌어 바꾸고 이 PC 에 기억한다(더블클릭 = 기본 380px) ──
const SIDE_W0 = 380;
const clampSideW = (w) => Math.round(Math.max(200, Math.min(w, window.innerWidth * 0.7)));
function setSideW(w, save) {
  $("side").style.width = clampSideW(w) + "px";
  if (save) store.set(LS.sideW, w === SIDE_W0 ? null : clampSideW(w));
}
{
  const g = $("sgrip"), saved = store.get(LS.sideW);
  if (typeof saved === "number") setSideW(saved, false);
  g.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    g.setPointerCapture(e.pointerId);
    const x0 = e.clientX, w0 = $("side").getBoundingClientRect().width;
    document.body.classList.add("sdrag");
    const move = (ev) => setSideW(w0 + ev.clientX - x0, false);
    const up = () => {
      g.removeEventListener("pointermove", move);
      document.body.classList.remove("sdrag");
      setSideW($("side").getBoundingClientRect().width, true);
    };
    g.addEventListener("pointermove", move);
    g.addEventListener("pointerup", up, { once: true });
    g.addEventListener("pointercancel", up, { once: true });
  });
  g.addEventListener("dblclick", () => setSideW(SIDE_W0, true));
  // 창을 줄였을 때 목록이 화면을 다 먹지 않게
  window.addEventListener("resize", () => { const w = store.get(LS.sideW); if (typeof w === "number") setSideW(w, false); });
}
function toggleSide() {
  $("side").hidden = !$("side").hidden;
  store.set(LS.side, !$("side").hidden);
}
function focusSearch() {
  if ($("side").hidden) toggleSide();
  $("q").focus();
  $("q").select();
}

// ── 명령 등록부 ─────────────────────────────────────────────────────────────
// 명령 하나가 이름·단축키·실행·보이는 조건을 모두 가진다. 메뉴바(MENUS)·문맥 메뉴(cmdItem)·단축키(keys.js app 범위)·
// 명령 팔레트가 모두 여기서 읽는다 — 이름이나 단축키를 바꾸려면 여기 한 곳만 고친다.
//   label   이름(원문 — 화면 언어로 바꿔 보인다) 또는 그것을 돌려주는 함수(플러그인 제목처럼 이미 번역된 글)
//   accel   단축키(메뉴에 보이고 키로 묶인다) · keys 같은 동작의 다른 단축키(보이지 않음)
//   run     실행 · hidden() 참이면 메뉴·팔레트에서 뺀다(실험실·공유 플러그인 없음 등 — 단축키는 run 이 스스로 막는다)
//   needsDoc 문서 탭에서만 팔레트에 · when() 팔레트에 보일 조건 · pal 팔레트에서 쓸 이름 · palette:false 팔레트에서 뺌
//   children() 메뉴바에서 펼칠 하위 항목(ui/menu.js 형식) · icon 그림 주소
const CMDS = new Map();
function cmd(id, o) {
  CMDS.set(id, { id, ...o });
  for (const a of [o.accel, ...(o.keys || [])]) if (a) LVKeys.bind("app", a, id);
}
function uncmd(id) {
  const c = CMDS.get(id);
  if (!c) return;
  for (const a of [c.accel, ...(c.keys || [])]) if (a) LVKeys.unbind("app", a);
  CMDS.delete(id);
}
const cmdLabel = (c) => (typeof c.label === "function" ? c.label() : tx(c.label));
// 명령 → 메뉴 항목. over 로 이름·실행·흐림 등을 바꾼다(예: 탭 메뉴는 누른 탭에 대해 실행) — 단축키 표시는 명령 것을 그대로
function cmdItem(id, over = {}) {
  const c = CMDS.get(id);
  return { label: cmdLabel(c), accel: c.accel, run: c.run, hidden: !!c.hidden?.(), children: c.children, icon: c.icon, ...over };
}
const noBm = () => !labsBm();
const noShare = () => !LVShare.available();
// 파일
cmd("new_doc", { label: "새 문서", accel: "Ctrl+N", run: () => newDoc() });
cmd("new_doc_at", { label: "새 문서 (이름·위치 지정)…", accel: "Ctrl+Shift+N", run: () => openPlaceDlg(null) });
cmd("open_file", { label: "파일 열기…", accel: "Ctrl+O", run: () => openFiles() });
cmd("open_doc", { label: "문서 열기…", run: () => palOpen("doc") }); // 팔레트 전용(문서 찾기로 바뀐다)
cmd("save", { label: "저장", accel: "Ctrl+S", run: () => save(), needsDoc: true });
// 지난번 플러그인 — 문서 탭이면 보내기, 아니면 받기(ui/share.js). 메뉴바에서는 제공자를 펼친다
cmd("export_pdf", { label: "PDF로 내보내기…", accel: "Ctrl+P", run: () => exportPdf(), needsDoc: true, when: () => canPdf(docTab()) });
cmd("share", { label: "공유", pal: "공유…", accel: "Ctrl+Shift+S", run: () => LVShare.available() && LVShare.openFor(), hidden: noShare, children: () => LVShare.menuEntries() });
cmd("trash_cur", { label: "현재 문서 휴지통으로 옮기기…", run: () => docTab() && trashDoc(docTab().doc), needsDoc: true });
cmd("settings", { label: "설정…", accel: "Ctrl+,", run: () => openSettings() });
cmd("reload", { label: "목록 다시 읽기", accel: "F5", run: () => reload(false).then(() => toast(tx("목록을 다시 읽었습니다"))) });
cmd("sync_now", { label: "지금 동기화", run: () => syncAll(true) });
cmd("close_tab", { label: "탭 닫기", accel: "Ctrl+W", run: () => ACTIVE && closeTab(ACTIVE) });
cmd("close_others", { label: "다른 탭 모두 닫기", run: () => closeTabs(ACTIVE) });
cmd("close_all", { label: "모든 탭 닫기", accel: "Ctrl+Shift+W", run: () => closeTabs(null) });
cmd("reopen_tab", { label: "닫은 탭 다시 열기", accel: "Ctrl+Shift+T", run: () => reopenClosed() });
cmd("quit", { label: "끝내기", accel: "Ctrl+Q", run: () => win.close() }); // 저장 안 된 문서가 있으면 onCloseRequested 가 묻는다
// 편집
cmd("find", { label: "목록 검색", accel: "Ctrl+K", run: () => focusSearch() });
cmd("find_in_doc", { label: "문서에서 찾기", accel: "Ctrl+F", run: () => openFind() });
cmd("find_next", { label: "다음 찾기", accel: "F3", run: () => findStep(1), needsDoc: true });
cmd("find_prev", { label: "이전 찾기", accel: "Shift+F3", run: () => findStep(-1), needsDoc: true });
cmd("copy_path", { label: "문서 경로 복사", accel: "Ctrl+Shift+C", run: () => copyPath(), needsDoc: true });
// 보기
cmd("palette", { label: "명령 팔레트…", accel: "Ctrl+Shift+P", run: () => ($("palette").hidden ? palOpen("cmd") : palClose()), palette: false });
cmd("toggle_side", { label: "목록 보이기/숨기기", accel: "Ctrl+B", run: () => toggleSide() });
cmd("tab_list", { label: "열린 탭 목록…", accel: "Ctrl+Shift+A", run: () => ($("tablist").hidden ? openTabList() : closeTabList()) });
cmd("next_tab", { label: "다음 탭", accel: "Ctrl+PageDown", keys: ["Ctrl+Tab"], run: () => cycle(1) });
cmd("prev_tab", { label: "이전 탭", accel: "Ctrl+PageUp", keys: ["Ctrl+Shift+Tab"], run: () => cycle(-1) });
cmd("zoom_in", { label: "확대", accel: "Ctrl+=", keys: ["Ctrl+Shift+="], run: () => doZoom("in") }); // Ctrl++ 로 누른 경우
cmd("zoom_out", { label: "축소", accel: "Ctrl+-", run: () => doZoom("out") });
cmd("zoom_reset", { label: "원래 크기", accel: "Ctrl+0", run: () => doZoom("reset") });
// 문서
cmd("toggle_edit", { label: "편집 / 보기 전환", accel: "Ctrl+E", run: () => toggleEdit(), needsDoc: true });
cmd("rename_cur", { label: "이름 바꾸기…", accel: "F2", needsDoc: true, run: async () => { const t = docTab(); if (!t) return; if (t.dirty) await save(t, true); if (!t.dirty) renameDoc(t.doc); } });
cmd("move_cur", { label: "이름·위치 정하기…", run: () => docTab() && !docTab().doc.external && openPlaceDlg(docTab().doc), needsDoc: true });
cmd("file_info", { label: "파일 정보…", accel: "Alt+Enter", run: () => { const t = docTab(); if (t && !t.gone) showInfo(t.doc); }, needsDoc: true });
cmd("file_history", { label: "변경 이력…", accel: "Ctrl+Shift+H", run: () => { const t = docTab(); if (t && !t.gone) showHistory(t.doc); }, needsDoc: true, hidden: () => !!docTab() && !hasHistory(docTab().doc) });
cmd("tags_edit", { label: "태그 달기 / 떼기…", accel: "Ctrl+Shift+G", run: () => docTab() && editTags(docTab().doc), needsDoc: true });
cmd("tags_find", { label: "태그로 찾기…", run: () => palOpen("tag") });
cmd("bm_toggle", { label: "책갈피 달기 / 떼기", accel: "Ctrl+D", run: () => labsBm() && docTab() && toggleBm(docTab().path), hidden: noBm, needsDoc: true });
cmd("bm_open", { label: "책갈피 모아 보기…", accel: "Ctrl+Shift+D", run: () => labsBm() && palOpen("bm"), hidden: noBm });
cmd("open_folder", { label: "담긴 폴더 열기", accel: "Ctrl+Shift+O", run: () => openWith("folder"), needsDoc: true });
cmd("open_app", { label: "최근 쓴 앱으로 열기", accel: "Ctrl+Shift+E", run: () => openLastApp(), needsDoc: true });
cmd("open_app_pick", { label: "다른 앱 고르기…", run: () => palOpen("app", activeTab()), needsDoc: true });
cmd("open_custom", { label: "사용자 지정 명령", run: () => openWith("custom"), needsDoc: true, hidden: () => !CONF?.open_cmd?.trim() });
cmd("open_browser", { label: "기본 브라우저", accel: "Ctrl+Shift+B", run: () => openWith("browser"), needsDoc: true });
cmd("reload_tab", { label: "문서 다시 불러오기", accel: "Ctrl+R", run: () => { const t = activeTab(); if (t && t.mode === "view") load(t, true); }, needsDoc: true });
// 도움말
cmd("shortcuts", { label: "단축키", accel: "F1", run: () => { renderKeys(); $("dlg-keys").showModal(); requestAnimationFrame(() => { $("dlg-keys").scrollTop = 0; }); } }); // 닫기 단추로 초점이 가며 아래로 굴러간 것을 맨 위로
cmd("update", { label: "업데이트 확인…", run: () => checkUpdate(true) });
cmd("about", { label: "LetsView 정보", run: () => { showVersion(); $("about-path").textContent = tx("문서 폴더: {p}", { p: enabledRoots().map((r) => `${r.name}(${tilde(r.path)})`).join(", ") }); $("dlg-about").showModal(); } });
async function doZoom(action) {
  ZOOM = await invoke("zoom", { action });
  renderStatus();
  toast(tx("배율 {p}%", { p: Math.round(ZOOM * 100) }));
}
listen("docs-changed", (e) => (Array.isArray(e.payload?.paths) ? reloadPaths(e.payload.paths) : reload(true))); // paths 없음 = 전체
// 이미 떠 있을 때 다시 실행하면(파일 관리자에서 문서 열기 등) 그 파일을 이 창의 탭으로 연다
listen("open-path", (e) => openPath(e.payload));
async function openPath(p) {
  let d = DOCS.find((x) => x.path === p);
  if (!d) { DOCS = await invoke("list_docs"); d = DOCS.find((x) => x.path === p); renderList(); } // 막 만든 파일일 수 있다
  if (!d) d = await docAt(p, true); // 문서 폴더 밖 파일 — 바깥 파일로 연다
  if (d) openDoc(d);
}
// ── 다른 경로의 파일 열기 ─────────────────────────────────────────────────────
// 문서 폴더 밖 파일은 목록에 넣지 않고 탭으로만 연다. 백엔드(external_doc)가 그 파일을 허용 목록에 올린다.
// 최근 연 바깥 파일(20개)은 팔레트 '문서 열기' 에도 나온다.
const EXT_RECENT = "lv.extRecent";
const extRecent = () => (Array.isArray(store.get(EXT_RECENT)) ? store.get(EXT_RECENT) : []);
async function docAt(p, loud) {
  const d = DOCS.find((x) => x.path === p);
  if (d) return d;
  try {
    const x = await invoke("external_doc", { path: p });
    if (x.external) store.set(EXT_RECENT, [x.path, ...extRecent().filter((y) => y !== x.path)].slice(0, 20));
    return x;
  } catch (e) {
    if (loud) toast(tMsg(String(e)));
    return null;
  }
}
async function openFiles() {
  const cur = activeTab();
  const at = cur && !cur.special ? LVPath.dir(cur.path) : enabledRoots()[0]?.path;
  const ps = await window.__TAURI__.dialog.open({
    multiple: true,
    defaultPath: at,
    filters: [{ name: tx("문서"), extensions: ["html", "htm", "md", "pdf", "png", "jpg", "jpeg", "gif", "svg", "webp"] }, { name: tx("모든 파일"), extensions: ["*"] }],
  });
  for (const p of ps == null ? [] : Array.isArray(ps) ? ps : [ps]) {
    const d = await docAt(typeof p === "string" ? p : p.path, true);
    if (d) openDoc(d);
  }
}
listen("watch-status", (e) => setWatch(e.payload ? "ok" : "error"));

// 창 닫기 — 저장 안 된 문서가 있으면 묻는다
win.onCloseRequested(async (e) => {
  const n = TABS.filter((t) => t.dirty).length;
  if (!n) return;
  e.preventDefault();
  if (await ask(tx("저장하지 않은 문서 {n}개가 있습니다. 변경을 버리고 끝낼까요?", { n }), tx("버리고 끝내기"), tx("저장 안 됨"))) {
    await invoke("save_window_state").catch(uiLog);
    win.destroy();
  }
});

// ── 앱 업데이트(update.rs) — 켤 때와 하루에 한 번 확인해 상태바에 알리고, 설치는 누를 때만 ──
let NEW_VERSION = null; // { version, notes, can_install, page }
async function checkUpdate(byUser) {
  let v;
  if (byUser) toast(tx("업데이트를 확인하는 중…"));
  try { v = await invoke("update_check"); } catch (e) {
    if (byUser) toast(tMsg(String(e)));
    else uiLog(`업데이트 확인: ${e}`); // 인터넷이 없을 때마다 알리지 않는다
    return;
  }
  NEW_VERSION = v;
  drawUpdate();
  if (!byUser) return;
  if (v) showUpdate();
  else toast(tx("지금이 최신 버전입니다"));
}
function drawUpdate() {
  $("st-update").hidden = !NEW_VERSION;
  $("st-update").textContent = NEW_VERSION ? tx("새 버전 {v}", { v: NEW_VERSION.version }) : "";
}
$("st-update").onclick = () => showUpdate();
function showUpdate() {
  const v = NEW_VERSION, dlg = $("dlg-update"), go = $("up-go"), later = $("up-later");
  if (!v || dlg.open) return;
  let busy = false, done = false;
  const msg = (s) => { $("up-msg").textContent = s; };
  const err = (s) => { $("up-err").textContent = s; };
  $("up-title").textContent = tx("새 버전 {v}", { v: v.version });
  $("up-notes").textContent = v.notes.trim();
  msg(v.can_install ? "" : tx("이 설치본은 앱 안에서 업데이트할 수 없습니다. 받는 곳에서 새 설치 파일을 받거나 설치한 방법으로 다시 설치하세요."));
  err("");
  go.textContent = tx("업데이트");
  go.hidden = !v.can_install;
  later.textContent = tx(v.can_install ? "나중에" : "닫기");
  $("up-bar").hidden = true;
  const lock = (on) => { busy = on; go.disabled = later.disabled = $("up-page").disabled = on; };
  lock(false);
  const close = () => { if (!busy) dlg.close(); };
  later.onclick = close;
  dlg.oncancel = (e) => { e.preventDefault(); close(); };
  $("up-page").onclick = () => invoke("open_url", { url: v.page }).catch((e) => err(tMsg(String(e))));
  // 다시 켜면 편집 중인 내용이 사라진다 — 저장하지 않은 것이 있으면 시작하지 않는다
  const unsaved = () => { const n = TABS.filter((t) => t.dirty).length; if (n) err(tx("저장하지 않은 문서 {n}개가 있습니다 — 먼저 저장하세요", { n })); return n > 0; };
  go.onclick = async () => {
    err("");
    if (unsaved()) return;
    if (done) return void invoke("update_restart");
    lock(true);
    const bar = $("up-bar");
    bar.hidden = false;
    bar.removeAttribute("value");
    msg(tx("내려받는 중…"));
    const off = await listen("update-progress", ({ payload: [got, all] }) => {
      if (all) bar.value = got / all;
      msg(all && got >= all ? tx("설치하는 중… 관리자 비밀번호를 물을 수 있습니다") : tx("내려받는 중… {a} / {b}", { a: size(got), b: all ? size(all) : "?" }));
    });
    try {
      await invoke("update_install"); // Windows 는 여기서 앱이 꺼지고 설치 뒤 다시 켜진다
      done = true;
      NEW_VERSION = null;
      drawUpdate();
      msg(tx("설치했습니다. 다시 켜면 새 버전입니다."));
      go.textContent = tx("지금 다시 켜기");
    } catch (e) {
      msg("");
      err(tMsg(String(e)));
    } finally {
      off();
      bar.hidden = true;
      lock(false);
    }
  };
  dlg.showModal();
}
// 켜고 10 초 뒤(시작을 늦추지 않게), 그다음은 한 시간마다 보고 하루가 지났으면
let updateAt = 0;
function autoUpdateCheck() {
  if (!CONF?.update_check || Date.now() - updateAt < 24 * 3600e3) return;
  updateAt = Date.now();
  checkUpdate(false);
}
setTimeout(autoUpdateCheck, 10e3);
setInterval(autoUpdateCheck, 3600e3);

// ── 메뉴바(HTML) · 단축키 ─────────────────────────────────────────────────────
// 메뉴와 단축키를 이 표 하나로 정의한다. 문서(iframe) 안에서 누른 키는 문서에 넣은 스크립트가 넘겨 준다.
// ── 플러그인 명령(docs/plugins.md "명령") — 선언(commands)을 메뉴·문맥 메뉴·팔레트·단축키에 붙인다 ──
// 실행은 본체가 선언·조건을 검사한 뒤 command/run. 결과는 {message?, copy?} 뿐(알림·클립보드)
let PCMDS = []; // {key: "pc:<플러그인>:<명령>", pid, def, icon, accel?}
const pcTitle = (c) => LVControls.text(c.def.title);
const pcDocCtx = (doc) => (doc ? { doc: { path: doc.path, kind: doc.kind, title: doc.title || "" } } : {});
// 이 문서·고른 글자로 쓸 수 있는 명령인지(본체가 실행 때 한 번 더 검사한다)
function pcFits(c, doc, sel) {
  const d = c.def;
  if (d.needs === "none") return true;
  if (!doc?.path) return false;
  if (d.kinds?.length && !d.kinds.includes(doc.kind)) return false;
  return d.needs !== "selection" || !!(sel && sel.trim());
}
async function loadPluginCommands() {
  const list = await LVPlugins.list().catch(() => []);
  for (const c of PCMDS) uncmd(c.key);
  PCMDS = [];
  PSUBS = new Set(list.filter((p) => p.enabled && p.state === "running").flatMap((p) => p.events || []));
  for (const p of list) {
    if (!p.enabled || p.state === "broken" || p.state === "benched") continue;
    for (const def of p.commands || []) {
      const c = { key: `pc:${p.id}:${def.id}`, pid: p.id, def, icon: p.icon };
      if (def.key) {
        if (LVKeys.has("app", def.key)) uiLog(`플러그인 단축키가 겹쳐 붙이지 않음: ${def.key} (${p.id}/${def.id})`);
        else c.accel = def.key;
      }
      // 고른 글자가 필요한 명령은 문서 문맥 메뉴에서만(팔레트·도구 메뉴에서 뺀다)
      cmd(c.key, { label: () => pcTitle(c), accel: c.accel, icon: c.icon, run: () => runPluginCommand(c, pcDocCtx(docTab()?.doc)),
        when: () => pcFits(c, docTab()?.doc, ""), palette: def.needs !== "selection" });
      PCMDS.push(c);
    }
  }
  if (LVMenu.barOpen() < 0) LVMenu.renderBar();
}
// 플러그인 이벤트(docs/plugins.md "이벤트") — 실행 중인 플러그인이 구독한 것만 본체로 넘긴다(본체가 다시 거른다)
let PSUBS = new Set();
let PEV_ACTIVE; // 마지막으로 알린 활성 문서(같은 것을 거듭 알리지 않게)
function pluginEvent(name, data) {
  if (PSUBS.has(name)) invoke("plugins_emit", { name, data }).catch(uiLog);
}
function pluginActiveChanged(t) {
  const key = t && !t.special ? t.path : null;
  if (key === PEV_ACTIVE) return;
  PEV_ACTIVE = key;
  pluginEvent("doc.activeChanged", key ? pcDocCtx(t.doc).doc : { path: null });
}
async function runPluginCommand(c, ctx) {
  try {
    const r = await invoke("plugin_command", { id: c.pid, command: c.def.id, context: ctx });
    if (r.copy != null) await copyText(r.copy, r.message || tx("복사됨"));
    else if (r.message) toast(r.message, Math.min(8000, 2500 + r.message.length * 40));
  } catch (e) {
    toast(tMsg(String(e)), 4000);
  }
}
// 메뉴 자리(doc·list)에 붙일 문맥 메뉴 항목(ui/menu.js 형식)
const pcMenuItems = (where, doc, sel = "") =>
  PCMDS.filter((c) => c.def.menus?.includes(where) && pcFits(c, doc, sel))
    .map((c) => cmdItem(c.key, { run: () => runPluginCommand(c, { ...pcDocCtx(doc), ...(sel ? { selection: sel } : {}) }) }));
// 도구 메뉴(메뉴바) 명령 — 고른 글자가 필요한 명령은 문서 문맥 메뉴에서만
const pcToolIds = () => PCMDS.filter((c) => c.def.menus?.includes("tools") && c.def.needs !== "selection" && pcFits(c, docTab()?.doc, "")).map((c) => c.key);
LVPlugins.onChanged(() => { clearTimeout(loadPluginCommands.h); loadPluginCommands.h = setTimeout(loadPluginCommands, 200); });

// 메뉴바 — 명령 id, "-"(구분선), 또는 { label, children: () => 항목 }(하위 메뉴). 이름·단축키는 명령 등록부에서
const MENUS = [
  ["파일", ["new_doc", "new_doc_at", "open_file", "save", "export_pdf", "share", "-", "settings", "reload", "sync_now", "-", "close_tab", "close_others", "close_all", "reopen_tab", "-", "quit"]],
  ["편집", ["find", "find_in_doc", "find_next", "find_prev", "-", "copy_path"]],
  ["보기", ["palette", "-", "toggle_side", "-", "tab_list", "next_tab", "prev_tab", "-", "zoom_in", "zoom_out", "zoom_reset"]],
  ["문서", ["toggle_edit", "rename_cur", "move_cur", "file_info", "file_history", "-", "tags_edit", "tags_find", "-", "bm_toggle", "bm_open", "-", "open_folder", { label: "다른 앱으로 열기", children: () => openWithItems(activeTab(), true) }, "-", "reload_tab"]],
  ["도구", () => pcToolIds()], // 플러그인 명령 — 없으면 메뉴바에서 빠진다
  ["도움말", ["shortcuts", "update", "about"]],
];
// 메뉴 항목 목록(함수면 열 때마다 만든다) · 메뉴바에 보이는 메뉴(항목이 없는 동적 메뉴는 뺀다)
const itemsOf = (m) => (typeof m[1] === "function" ? m[1]() : m[1]);
const menuList = () => MENUS.filter((m) => typeof m[1] !== "function" || m[1]().length);
const menuEntry = (e) => (e === "-" ? e : typeof e === "string" ? cmdItem(e) : { label: tx(e.label), children: e.children });
LVMenu.init({
  bar: $("menubar"), barPop: $("menupop"), ctxPop: $("ctxpop"), subPop: $("subpop"),
  menus: () => menuList().map((m) => ({ label: tx(m[0]), items: () => itemsOf(m).map(menuEntry) })),
  beforeOpen: () => { LVControls.closeDrop(); takeFocus(); },
});
// 단추 툴팁 = 이름 + 명령 단축키(등록부) — <button data-tip="저장" data-cmd="save">, 명령이 여럿이면 " / " 로 잇는다.
// 화면 언어가 바뀌면 다시 붙인다(I18N.applyStatic 은 data-cmd 단추를 건너뛴다)
function cmdTip(tip, ids) {
  const keys = ids.split(" ").map((id) => CMDS.get(id)?.accel).filter(Boolean);
  return tx(tip) + (keys.length ? ` (${keys.join(" / ")})` : "");
}
const applyCmdTips = () => document.querySelectorAll("[data-cmd]").forEach((el) => { el.title = cmdTip(el.dataset.tip, el.dataset.cmd); });
applyCmdTips();
LVShare.init({ currentDoc: () => { const t = activeTab(); return t && !t.special && !t.gone ? t.doc : null; } });

// ── 명령 팔레트(Ctrl+Shift+P) ────────────────────────────────────────────────
// 명령 = 자주 쓰는 것(PAL_TOP 순서)을 위에, 나머지는 명령 등록부 순서대로. 문서가 있어야 하는 명령은 문서 탭일 때만 보인다.
// "문서 열기…" 는 팔레트를 문서 찾기로 바꾼다(빈 칸에서 Backspace 면 명령으로 돌아옴).
const docTab = () => { const t = activeTab(); return t && !t.special ? t : null; };
const PAL_TOP = ["new_doc", "open_doc", "open_file", "save", "trash_cur", "rename_cur", "toggle_edit", "close_tab", "reopen_tab", "find", "find_in_doc", "settings"];
function palCommands() {
  const byId = new Map();
  // 명령 등록부(플러그인 명령 포함) — 감춘 것·문서가 있어야 하는데 없는 것·조건(when)이 안 맞는 것은 뺀다
  for (const c of CMDS.values())
    if (c.palette !== false)
      byId.set(c.id, { id: c.id, l: c.pal || (typeof c.label === "function" ? c.label() : c.label), ac: c.accel || "", run: c.run, ok: () => !c.hidden?.() && (!c.needsDoc || !!docTab()) && (c.when?.() ?? true) });
  // 설정 항목 — 켜기/끄기는 바로 바꾸고, 나머지는 설정 탭의 그 항목으로 간다
  for (const [title, fs] of FIELDS)
    for (const f of fs)
      byId.set("set:" + f.k, { id: "set:" + f.k, l: f.l, set: f, sec: title, run: f.t === "bool" ? () => toggleSetting(f) : () => jumpToSetting(f.k) });
  const top = [...PAL_TOP, ...[...byId.keys()].filter((id) => !PAL_TOP.includes(id))];
  const recent = palRecent().filter((id) => byId.has(id));
  const ids = [...recent, ...top.filter((id) => !recent.includes(id))];
  return ids.map((id) => ({ ...byId.get(id), recent: recent.includes(id) })).filter((c) => !c.ok || c.ok());
}
// 최근에 쓴 명령(최대 8개, 최근 것이 앞) — 팔레트 맨 위에 '최근' 표시와 함께
const PAL_RECENT = "lv.palRecent";
const palRecent = () => (Array.isArray(store.get(PAL_RECENT)) ? store.get(PAL_RECENT) : []);
const palRemember = (id) => store.set(PAL_RECENT, [id, ...palRecent().filter((x) => x !== id)].slice(0, 8));
const palLabel = (c) => (c.set ? `${tx("설정")}: ${tx(c.l)}` : tx(c.l));
// 설정 항목의 지금 값 — 팔레트 오른쪽에 보인다
function palValue(f) {
  const v = CONF?.[f.k];
  if (f.t === "bool") return v ? tx("켬") : tx("끔");
  if (f.t === "sel") return tx(f.o.find((o) => o[0] === v)?.[1] || "");
  if (f.t === "num") return String(v);
  if (f.t === "font") return v || tx("기본 글꼴");
  return "";
}
async function toggleSetting(f) {
  if (!(await setConf({ [f.k]: !CONF[f.k] }, null, null))) return;
  const st = tabOf(SETTINGS);
  if (st) renderSettings(st.frame);
  toast(`${tx(f.l)}: ${CONF[f.k] ? tx("켬") : tx("끔")}`);
}
// 설정 탭을 열고 그 항목으로 — 처음 여는 설정 탭은 그리는 데 잠깐 걸려(글꼴 목록) 나타날 때까지 기다린다
function jumpToSetting(k) {
  openSettings();
  const pane = tabOf(SETTINGS).frame;
  let tries = 0;
  const go = () => {
    const el = pane.querySelector(`[data-k="${k}"]`);
    if (!el) { if (++tries < 40) setTimeout(go, 50); return; }
    if (SETTINGS_Q) { SETTINGS_Q = ""; pane.querySelector(".sq").value = ""; filterSettings(pane); }
    const f = el.closest(".f");
    f.scrollIntoView({ block: "center" });
    f.classList.remove("flash"); void f.offsetWidth; f.classList.add("flash");
    (el.matches("input,select,textarea") ? el : el.querySelector("input,select,textarea,button"))?.focus();
  };
  go();
}
let PAL = { mode: "cmd", sel: 0, rows: [] };
function palOpen(mode, t = null) {
  if (mode === "app" && (!t || t.special || t.gone)) return;
  PAL = { mode, sel: 0, rows: [], t, apps: null }; // t·apps = 앱 고르기의 문서와 앱 목록
  closeTabList();
  $("palette").hidden = false;
  $("pq").value = "";
  $("pq").placeholder = mode === "doc" ? tx("문서 찾기 — Enter 열기 · 빈 칸에서 Backspace 는 명령 목록")
    : mode === "bm" ? tx("책갈피 찾기 — Enter 열기 · Delete 떼기 · 빈 칸에서 Backspace 는 명령 목록")
    : mode === "tag" ? tx("태그 찾기 — Enter 로 목록 거르기 · 빈 칸에서 Backspace 는 명령 목록")
    : mode === "app" ? tx("앱 찾기 — Enter 로 '{name}' 열기", { name: LVPath.base(t.path) })
    : tx("명령 찾기 — Enter 실행 · Esc 닫기");
  if (mode === "app") {
    const p = PAL;
    appsFor(t, true).then((a) => { p.apps = a || []; if (PAL === p) palRender(); });
  }
  palRender();
  $("pq").focus();
}
function palClose() { $("palette").hidden = true; }
function palRender() {
  const words = $("pq").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const hit = (s) => words.every((w) => s.includes(w));
  if (PAL.mode === "bm") {
    // 단 순서(최근 것이 앞). 목록에 없는 경로(지워졌거나 문서 폴더 밖)는 '목록에 없음' — Enter 로 다시 확인해 열고, 없으면 뗀다
    const byPath = new Map(DOCS.map((d) => [d.path, d]));
    PAL.rows = bmList().map((p) => byPath.get(p) || tabOf(p)?.doc || { path: p, title: LVPath.base(p), rel: tilde(p), kind: KIND_OF(p), external: true, missing: true })
      .filter((d) => hit(`${d.title} ${d.rel}`.toLowerCase()));
    $("palitems").innerHTML = PAL.rows.map((d, i) => `<div class="tli${i === PAL.sel ? " sel" : ""}" data-i="${i}"><span class="k ${d.kind}"></span><span class="tt">★ ${esc(d.title)}</span>${d.missing ? `<span class="rc">${tx("목록에 없음")}</span>` : ""}<span class="tp">${esc(d.rel)}</span></div>`).join("")
      || `<div class="pnone">${tx(bmList().length ? "일치하는 책갈피가 없습니다" : "책갈피가 없습니다 — 문서에서 Ctrl+D 로 단다")}</div>`;
  } else if (PAL.mode === "tag") {
    PAL.rows = tagList().filter((t) => hit("#" + t.name.toLowerCase()));
    $("palitems").innerHTML = PAL.rows.map((t, i) => `<div class="tli${i === PAL.sel ? " sel" : ""}" data-i="${i}"><span class="tt">#${esc(t.name)}</span><span class="rc">${tx("문서 {n}개", { n: t.n })}</span></div>`).join("")
      || `<div class="pnone">${tx(allTags().size ? "일치하는 태그가 없습니다" : "태그가 없습니다 — 문서에서 Ctrl+Shift+G 로 단다")}</div>`;
  } else if (PAL.mode === "app") {
    PAL.rows = (PAL.apps || []).filter((a) => hit(`${a.name} ${a.id}`.toLowerCase()));
    $("palitems").innerHTML = PAL.rows.map((a, i) => `<div class="tli${i === PAL.sel ? " sel" : ""}" data-i="${i}"><img class="ico s16" src="${esc(a.icon || NO_ICON)}" alt=""><span class="tt">${esc(a.name)}</span>${a.default ? `<span class="rc">${tx("기본")}</span>` : ""}</div>`).join("")
      || `<div class="pnone">${tx(!PAL.apps ? "앱을 찾는 중…" : PAL.apps.length ? "일치하는 앱이 없습니다" : "앱을 찾지 못했습니다")}</div>`;
  } else if (PAL.mode === "doc") {
    // 최근 연 바깥 파일(목록에 없는 것)도 — 열린 탭의 정보가 있으면 그것을, 없으면 경로만으로(열 때 다시 확인)
    const inList = new Set(DOCS.map((d) => d.path));
    const ext = extRecent().filter((p) => !inList.has(p)).map((p) => tabOf(p)?.doc || { path: p, title: LVPath.base(p), rel: tilde(p), kind: KIND_OF(p), external: true });
    PAL.rows = [...DOCS, ...ext].filter((d) => hit(`${d.title} ${d.rel}`.toLowerCase())).slice(0, 200);
    $("palitems").innerHTML = PAL.rows.map((d, i) => `<div class="tli${i === PAL.sel ? " sel" : ""}" data-i="${i}"><span class="k ${d.kind}"></span><span class="tt">${esc(d.title)}</span>${d.external ? `<span class="rc">${tx("바깥")}</span>` : ""}<span class="tp">${esc(d.rel)}</span></div>`).join("")
      || `<div class="pnone">${tx("일치하는 문서가 없습니다")}</div>`;
  } else {
    PAL.rows = palCommands().filter((c) => hit(c.set ? searchText("설정", c.sec, c.l, c.set.h, ...(c.set.o || []).map((o) => o[1])) + " " + c.set.k.replace(/_/g, " ") : searchText(c.l) + " " + c.id.replace(/_/g, " ")));
    $("palitems").innerHTML = PAL.rows.map((c, i) => `<div class="tli${i === PAL.sel ? " sel" : ""}" data-i="${i}"><span class="tt">${esc(palLabel(c))}</span>${c.recent ? `<span class="rc">${tx("최근")}</span>` : ""}<span class="ac">${esc(c.set ? palValue(c.set) : c.ac || "")}</span></div>`).join("")
      || `<div class="pnone">${tx("일치하는 명령이 없습니다")}</div>`;
  }
  $("palitems").querySelector(".sel")?.scrollIntoView({ block: "nearest" });
}
function palRun(i) {
  const r = PAL.rows[i];
  if (!r) return;
  if (PAL.mode === "bm") {
    palClose();
    if (!r.external) return openDoc(r);
    docAt(r.path, true).then((d) => {
      if (d) openDoc(d);
      else { setBm(r.path, false); renderList(); toast(tx("문서를 찾을 수 없어 책갈피를 뗐습니다")); }
    });
    return;
  }
  if (PAL.mode === "app") {
    palClose();
    openApp(r, PAL.t);
    return;
  }
  if (PAL.mode === "tag") {
    palClose();
    if (!qTags().includes(r.name.toLowerCase())) toggleTagFilter(r.name);
    return;
  }
  if (PAL.mode === "doc") {
    palClose();
    if (!r.external) return openDoc(r);
    docAt(r.path, true).then((d) => {
      if (d) openDoc(d);
      else store.set(EXT_RECENT, extRecent().filter((y) => y !== r.path)); // 없어진 파일은 최근 목록에서 뺀다
    });
    return;
  }
  palRemember(r.id);
  if (!["open_doc", "tags_find"].includes(r.id)) palClose();
  setTimeout(() => r.run(), 0); // 팔레트가 닫힌 뒤 — 대화상자·찾기칸이 초점을 받게
}
$("pq").addEventListener("input", () => { PAL.sel = 0; palRender(); });
$("pq").addEventListener("keydown", (e) => {
  const n = PAL.rows.length;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    if (n) PAL.sel = (PAL.sel + (e.key === "ArrowDown" ? 1 : -1) + n) % n;
    palRender();
  } else if (e.key === "Enter") { e.preventDefault(); palRun(PAL.sel); }
  else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); palClose(); }
  else if (e.key === "Backspace" && PAL.mode !== "cmd" && !$("pq").value) { e.preventDefault(); palOpen("cmd"); }
  else if (e.key === "Delete" && PAL.mode === "bm" && PAL.rows[PAL.sel]) {
    e.preventDefault();
    setBm(PAL.rows[PAL.sel].path, false);
    PAL.sel = Math.max(0, Math.min(PAL.sel, PAL.rows.length - 2));
    palRender();
    renderList();
  }
});
$("palitems").addEventListener("click", (e) => { const it = e.target.closest(".tli[data-i]"); if (it) palRun(Number(it.dataset.i)); });
document.addEventListener("mousedown", (e) => { if (!$("palette").hidden && !e.target.closest("#palette")) palClose(); });
// 앱 범위 구현 — 동작 이름 = 명령 id
LVKeys.provide("app", (id) => {
  const c = CMDS.get(id);
  if (!c) return false;
  LVMenu.close();
  c.run();
});

// 떠 있는 메뉴(메뉴바·탭 메뉴·열린 탭 목록)는 그 밖을 누르면 닫는다.
// 문서(iframe) 안 클릭은 이 문서의 mousedown 에 안 잡혀서 두 길로 받는다:
//  ① 문서에 넣은 스크립트가 알려 줌(lvClick) ② 그 스크립트가 없는 PDF·이미지는 초점이 iframe 으로 옮겨 가는 blur
function closePopups() {
  LVControls.closeDrop();
  LVMenu.close();
  if (!$("tablist").hidden) closeTabList();
  if (!$("palette").hidden) palClose(); // 문서(iframe) 안을 누르거나 창이 초점을 잃을 때도 — mousedown 은 iframe 안에서 안 온다
}
window.addEventListener("blur", () => setTimeout(() => {
  if (!document.hasFocus() || document.activeElement?.tagName === "IFRAME") closePopups();
}, 0));
// 메뉴를 열 때 초점이 문서(iframe)에 있으면 거둬 온다 — 그래야 다음 문서 클릭이 blur 로 잡힌다
// (iframe.blur() 만으로는 초점이 문서 안에 남을 때가 있어(WebKitGTK 확인) 엔진과 무관하게 초점 받는 빈 요소로 옮긴다)
function takeFocus() {
  if (document.activeElement?.tagName === "IFRAME") $("focussink").focus({ preventScroll: true });
}
// ── 한글 조합 중 다른 곳을 눌렀을 때 마지막 글자 지키기 — 엔진 특성 imeLosesCompositionOnPointer 일 때만 ──
// (WebKitGTK + ibus-hangul) 누르는 순간 WebKit 이 조합 글자를 지우고 조합을 빈 값으로 끝낸 뒤(→ mousedown) 초점을
// 옮기고, 그다음 입력기가 그 글자를 확정해 보낸다. 그래서 마지막 글자가 새로 누른 칸·자리에 들어가거나
// (insertFromComposition), 입력칸이 아닌 곳을 눌렀으면 사라졌다(11-08 확인 — 앱 없는 WebKitGTK 창도 같음).
// **마우스 누름이 뒤따른 경우에만** 끼어든다: 빈 값 종료는 Backspace 로 마지막 자모를 지울 때·음절이 넘어갈
// 때도 나서, 그때 끼어들면 지운 자모가 되살아나고 다음 조합이 깨졌다(11-08 사용자 보고 "완성이 안 됨").
const IME = { el: null, text: "", lost: null };
const isField = (el) => el && (el.tagName === "TEXTAREA" || (el.tagName === "INPUT" && /^(text|search|)$/.test(el.type || "")));
const imeGuard = () => LVWebview.has("imeLosesCompositionOnPointer");
document.addEventListener("compositionstart", (e) => { if (!imeGuard()) return; IME.el = e.target; IME.text = ""; IME.lost = null; }, true);
document.addEventListener("compositionupdate", (e) => { if (imeGuard()) IME.text = e.data || ""; }, true);
document.addEventListener("compositionend", (e) => {
  if (!imeGuard()) return;
  const el = IME.el;
  // 빈 값 종료 = 조합 글자가 지워짐. 바로 뒤에 누름이 오는지 mousedown 에서 판단한다
  IME.lost = !e.data && IME.text && isField(el) ? { el, text: IME.text, at: el.selectionStart, t: performance.now(), click: false } : null;
  IME.el = null;
  IME.text = "";
}, true);
document.addEventListener("keydown", () => { if (IME.lost && !IME.lost.click) IME.lost = null; }, true);
document.addEventListener("mousedown", () => {
  const lost = IME.lost;
  if (!lost || lost.click || performance.now() - lost.t > 100) { if (lost && !lost.click) IME.lost = null; return; }
  lost.click = true;
  // 확정이 0.3 s 안에 아무 데도 안 오면(입력칸 아닌 곳을 누름) 친 자리에 되돌려 넣는다
  setTimeout(() => { if (IME.lost === lost) { IME.lost = null; putBack(lost); } }, 300);
}, true);
document.addEventListener("beforeinput", (e) => {
  const lost = IME.lost;
  if (!lost || !lost.click || e.inputType !== "insertFromComposition" || e.data !== lost.text) return;
  IME.lost = null;
  e.preventDefault(); // 누른 칸·자리로 새는 것을 막고
  putBack(lost); // 친 자리에
}, true);
function putBack({ el, text, at }) {
  if (!el.isConnected || IME.el === el) return; // 그 칸에서 새 조합이 진행 중이면 값을 건드리지 않는다
  const pos = Math.min(at ?? el.value.length, el.value.length);
  // 커서가 친 자리에 그대로면 글자 뒤로, 같은 칸 다른 자리를 눌렀으면 그 커서를 지킨다(뒤쪽이면 글자 수만큼 밀림)
  const stay = document.activeElement === el && el.selectionStart === pos && el.selectionEnd === pos;
  el.setRangeText(text, pos, pos, stay ? "end" : "preserve");
  el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text }));
}

// ── 툴팁: 앱이 직접 그린다 — 엔진·OS 기본 툴팁은 모양·지연이 제각각이고(WebKitGTK 는 떠 있는 채 옆 버튼으로 옮기면 새 글자를 옛 자리에 띄웠다) ──
// 마우스가 올라간 요소의 title 을 잠시 data-lvtip 으로 옮겨 기본 툴팁을 막고, 요소 바로 아래에 직접 그린다.
// 이미 툴팁이 떠 있던 중이면(또는 막 닫혔으면) 옆 요소로 옮길 때 기다리지 않고 그 요소 자리에 바로 띄운다.
{
  const tip = document.createElement("div");
  tip.id = "tip";
  tip.hidden = true;
  document.body.append(tip);
  let cur = null, timer = 0, lastHide = 0;
  // 포인터 아래 title 요소 사슬 전부(예: 탭과 그 안의 닫기 X)의 title 을 붙잡아 둔다 —
  // 안쪽 요소로 옮겨 갈 때 바깥 요소 title 을 되돌리면 그 기본 툴팁이 겹쳐 뜬다
  const held = new Set();
  // 붙잡은 동안 코드가 title 을 바꾸면(예: 편집↔보기 버튼) 기본 툴팁이 다시 끼어들지 않게 다시 옮긴다
  const mo = new MutationObserver(() => {
    for (const el of held) {
      const t = el.getAttribute("title");
      if (t == null) continue;
      el.dataset.lvtip = t;
      el.removeAttribute("title");
      if (el === cur && !tip.hidden) show();
    }
  });
  const hold = (el) => {
    if (held.has(el)) return;
    held.add(el);
    el.dataset.lvtip = el.getAttribute("title");
    el.removeAttribute("title");
    mo.observe(el, { attributes: true, attributeFilter: ["title"] });
  };
  const releaseAll = (keep = []) => {
    for (const el of [...held]) {
      if (keep.includes(el)) continue;
      held.delete(el);
      if (!el.hasAttribute("title")) el.setAttribute("title", el.dataset.lvtip ?? "");
      delete el.dataset.lvtip;
    }
    mo.disconnect();
    for (const el of held) mo.observe(el, { attributes: true, attributeFilter: ["title"] });
  };
  const hide = () => {
    clearTimeout(timer);
    if (!tip.hidden) lastHide = Date.now();
    tip.hidden = true;
  };
  const show = () => {
    if (!cur?.isConnected) return hide();
    const text = cur.getAttribute("title") || cur.dataset.lvtip;
    if (!text) return hide();
    tip.textContent = text;
    tip.hidden = false;
    const r = cur.getBoundingClientRect(), tw = tip.offsetWidth, th = tip.offsetHeight;
    const x = Math.max(4, Math.min(r.left + r.width / 2 - tw / 2, innerWidth - tw - 4));
    let y = r.bottom + 6;
    if (y + th > innerHeight - 4) y = Math.max(4, r.top - th - 6);
    tip.style.left = x + "px";
    tip.style.top = y + "px";
  };
  const SEL = "[title]:not([title='']),[data-lvtip]";
  document.addEventListener("mouseover", (e) => {
    const chain = [];
    for (let n = e.target.closest?.(SEL); n; n = n.parentElement?.closest(SEL)) chain.push(n);
    releaseAll(chain);
    chain.forEach(hold);
    const el = chain[0] || null;
    if (el === cur) return;
    const warm = !tip.hidden || Date.now() - lastHide < 400;
    hide();
    cur = el;
    if (!el) return;
    if (warm) show();
    else timer = setTimeout(show, 600);
  });
  const leave = () => { releaseAll(); cur = null; hide(); };
  document.addEventListener("mouseout", (e) => { if (!e.relatedTarget) leave(); }); // 창 밖·본문 iframe 으로 나감
  for (const ev of ["mousedown", "wheel", "keydown"]) document.addEventListener(ev, () => { hide(); lastHide = 0; }, true);
  window.addEventListener("blur", leave);
}

// 앱 화면(입력칸 밖)에서는 브라우저 기본 오른쪽 메뉴(Back·Reload…)를 띄우지 않는다
document.addEventListener("contextmenu", (e) => {
  if (!e.target.closest("input,textarea,[contenteditable]")) e.preventDefault();
});


// 전역 키 — 받는 길·순서는 keys.js(install), 여기는 앱 쪽 구현만
const edCtx = (el) => {
  const ed = el?.closest?.(".ed");
  const t = ed && TABS.find((x) => x.ed?.box === ed);
  return t ? { t, ta: t.ed.ta } : null;
};
// 편집기 범위 구현 — 표(키 → 동작)는 keys.js. false = 해당 없음(키는 원래대로)
LVKeys.provide("editor", (action, { t, ta }, e) => {
  switch (action) {
    case "undo": return void t.ed.hist?.undo();
    case "redo": return void t.ed.hist?.redo();
    case "bold": case "italic": return void EditFormat.apply(ta, t.doc.kind, action);
    case "indent":
      if (e.target !== ta) return false;
      return void document.execCommand("insertText", false, " ".repeat(CONF?.tab_size || 2));
    case "wrapCode": {
      // 마크다운에서 글자를 고른 채 ` 를 치면 바꾸지 않고 감싼다 — 한 줄은 `인라인 코드`, 여러 줄은 ``` 코드 블록.
      // 서식 도구와 같은 동작이라 Ctrl+Z 한 번에 되돌아가고, 이미 ` 로 감싼 한 줄을 다시 치면 벗긴다
      if (e.target !== ta || t.doc.kind !== "md" || e.isComposing || ta.selectionStart === ta.selectionEnd) return false;
      const multi = ta.value.slice(ta.selectionStart, ta.selectionEnd).includes("\n");
      return void EditFormat.apply(ta, t.doc.kind, multi ? "codeblock" : "code");
    }
  }
  return false;
});
LVKeys.install({
  before: (e) => {
    if (LVMenu.key(e)) return true;
    if (e.key === "F10" && !e.ctrlKey && !e.shiftKey) { LVMenu.openBar(0, 0); return true; }
    return false;
  },
  editorAt: edCtx,
  after: (e) => {
    if (e.key === "/" && !/^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName)) {
      e.preventDefault();
      focusSearch();
    } else if (e.key === "Escape" && !$("palette").hidden) {
      palClose(); // 초점이 팔레트 입력칸 밖(목록 등)에 있을 때
    } else if (e.key === "Escape" && document.activeElement === $("q")) {
      $("q").value = "";
      onQuery();
    } else if (e.key === "Escape" && !$("findbar").hidden && !document.querySelector("dialog[open]") && $("tablist").hidden && !LVControls.isOpen()) {
      closeFind(); // 초점이 어디 있든 지금 탭의 찾기를 닫는다
    }
  },
  // Alt 만 눌렀다 떼면 메뉴바(Windows·VS Code 와 같은 동작)
  altAlone: () => (LVMenu.barOpen() >= 0 ? LVMenu.close() : LVMenu.openBar(0, 0)),
});
// 문서(iframe) 안에서 누른 단축키 — 문서에 넣은 스크립트가 넘겨 준다(PDF 뷰어 안은 불가)
// ── 그림 크게 보기(앱 창 전체) — 문서 속 그림 자리에서 커지며 열리고, 닫을 때 그 자리로 돌아간다 ──
// 그림 누르기 = 화면 맞춤 ↔ 원본 크기(스크롤), 배경·Esc·(맞춤일 때) 휠 = 닫기
const LB = { el: null, img: null, from: null };
function lbAnimate(img, from, dur = 260) {
  // FLIP: 새 자리에서 옛 자리(from)로 되돌린 변환을 주고, 다음 틀에 변환을 풀어 미끄러지게
  const to = img.getBoundingClientRect();
  if (!from || !to.width || !to.height) return;
  img.style.transition = "none";
  img.style.transform = `translate(${from.left - to.left}px,${from.top - to.top}px) scale(${from.width / to.width},${from.height / to.height})`;
  img.getBoundingClientRect();
  img.style.transition = `transform ${dur}ms cubic-bezier(.2,.8,.2,1)`;
  img.style.transform = "";
}
function openLightbox(src, d) {
  const fr = [...document.querySelectorAll("iframe")].find((f) => f.contentWindow === src);
  if (!fr || LB.el) return;
  closePopups();
  const r = fr.getBoundingClientRect();
  LB.from = new DOMRect(r.left + d.x, r.top + d.y, d.rw, d.rh);
  const el = document.createElement("div");
  el.id = "lightbox";
  el.tabIndex = -1;
  const img = new Image();
  img.src = d.src;
  img.alt = d.alt || "";
  img.style.visibility = "hidden"; // 크기를 알기 전(디코드 전)에는 숨겨 두었다가 제자리에서 커지게
  el.append(img);
  document.body.append(el);
  LB.el = el;
  LB.img = img;
  el.focus(); // 문서(iframe)에 있던 초점을 가져와 Esc 를 앱이 받는다
  requestAnimationFrame(() => el.classList.add("on"));
  img.decode().catch(() => {}).then(() => {
    if (LB.img !== img) return;
    img.style.visibility = "";
    lbAnimate(img, LB.from);
  });
  // 원본 크기에서 끌어 이동(4 px 넘게 움직이면 끌기 — 그때는 맞춤 전환·닫기를 하지 않는다)
  let down = null, moved = false;
  img.draggable = false;
  img.addEventListener("mousedown", (e) => { if (e.button === 0) { down = { x: e.clientX, y: e.clientY }; moved = false; e.preventDefault(); } });
  const onMove = (e) => {
    if (!down) return;
    if (!(e.buttons & 1)) { down = null; el.classList.remove("drag"); return; }
    const dx = e.clientX - down.x, dy = e.clientY - down.y;
    if ((!moved && Math.abs(dx) + Math.abs(dy) < 4) || !el.classList.contains("full")) return;
    moved = true;
    el.classList.add("drag");
    el.scrollLeft -= dx;
    el.scrollTop -= dy;
    down = { x: e.clientX, y: e.clientY };
  };
  const onUp = () => { down = null; el.classList.remove("drag"); };
  window.addEventListener("mousemove", onMove);
  window.addEventListener("mouseup", onUp);
  LB.off = () => { window.removeEventListener("mousemove", onMove); window.removeEventListener("mouseup", onUp); };
  el.addEventListener("click", (e) => {
    if (moved) { moved = false; return; }
    if (e.target !== img) return closeLightbox();
    const from = img.getBoundingClientRect();
    const fx = (e.clientX - from.left) / from.width, fy = (e.clientY - from.top) / from.height;
    // 원본 크기로 갈 때는 누른 자리가 포인터 밑에 오게(넘치는 쪽은 0 에서 시작, 좁은 쪽은 가운데)
    if (el.classList.toggle("full")) {
      el.scrollLeft = fx * img.naturalWidth - e.clientX;
      el.scrollTop = fy * img.naturalHeight - e.clientY;
    }
    lbAnimate(img, from, 220);
  });
  el.addEventListener("wheel", (e) => { if (!el.classList.contains("full")) { e.preventDefault(); closeLightbox(); } }, { passive: false });
}
function closeLightbox() {
  const { el, img, from } = LB;
  if (!el) return;
  LB.off?.();
  LB.el = LB.img = LB.off = null;
  el.classList.remove("on");
  const to = img.getBoundingClientRect();
  img.style.transition = "transform 220ms cubic-bezier(.4,0,.2,1)";
  img.style.transformOrigin = "0 0";
  img.style.transform = `translate(${from.left - to.left}px,${from.top - to.top}px) scale(${from.width / to.width},${from.height / to.height})`;
  setTimeout(() => el.remove(), 230);
}
window.addEventListener("keydown", (e) => { if (LB.el && e.key === "Escape") { e.preventDefault(); e.stopImmediatePropagation(); closeLightbox(); } }, true);

window.addEventListener("message", (e) => {
  const d = e.data;
  if (d && d.lvClick) { showLinkHint(""); return closePopups(); }
  if (d && typeof d.lvCopy === "string") return copyText(d.lvCopy, tx("복사됨")); // 코드 블록 복사 버튼
  if (d && d.lvCtx) return openDocCtx(e.source, d);
  if (d && d.lvZoom) return openLightbox(e.source, d);
  if (d && d.lvLink) return onDocLink(e.source, d).catch(uiLog);
  if (d && typeof d.lvHover === "string") return showLinkHint(d.lvHover);
  if (d && ("lvPress" in d || d.lvScrolling)) return docEdge(d);
  if (!d || !d.lvKey) return;
  if (LB.el && d.key === "Escape") return closeLightbox();
  if (LVMenu.key(d)) return;
  if (d.key === "Escape") {
    if (!$("palette").hidden) palClose(); // 초점이 문서 안에 있을 때의 Esc
    else if (!$("findbar").hidden) closeFind();
    else if (!$("tablist").hidden) closeTabList();
    return;
  }
  if (d.key === "F10") return LVMenu.openBar(0, 0);
  LVKeys.run("app", d);
});
LVMenu.renderBar();
loadPluginCommands(); // 플러그인 명령(도구 메뉴·문맥 메뉴·단축키)

// ── 창 버튼·크기 조절·제목 ──────────────────────────────────────────────────
$("wmin").onclick = () => win.minimize().catch(uiLog);
$("wmax").onclick = () => win.toggleMaximize().catch(uiLog);
$("wclose").onclick = () => win.close().catch(uiLog);
document.querySelectorAll(".rz").forEach((el) => el.addEventListener("mousedown", (e) => {
  if (e.button === 0) { e.preventDefault(); win.startResizeDragging(el.dataset.d); }
}));
// 문서 안(스크롤바 포함)에서 누르고 있는 동안·스크롤 중에는 가장자리 손잡이를 끈다
// (스크롤바를 끌다 포인터가 창 가장자리에 닿으면 크기 조절 표시가 뜨던 것)
const EDGE = { press: 0, scroll: 0 };
function edgeSync() { document.documentElement.classList.toggle("nozr", !!(EDGE.press || EDGE.scroll)); }
function docEdge(d) {
  if ("lvPress" in d) EDGE.press = d.lvPress ? 1 : 0;
  if (d.lvScrolling) { clearTimeout(EDGE.scroll); EDGE.scroll = setTimeout(() => { EDGE.scroll = 0; edgeSync(); }, 600); }
  edgeSync();
}
// 버튼을 놓은 채 앱 화면 위에서 움직이면 누름은 끝난 것(문서에서 놓친 mouseup 대비).
// 누른 채 움직이는 건 스크롤바를 끌다 문서·창 밖으로 나간 것이라 그대로 둔다.
document.addEventListener("mousemove", (e) => { if (EDGE.press && !e.buttons) { EDGE.press = 0; edgeSync(); } });
const MAX_ICON = '<svg viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9"/></svg>';
const RESTORE_ICON = '<svg viewBox="0 0 10 10"><rect x=".5" y="2.5" width="7" height="7"/><path d="M2.5 2.5V.5h7v7h-2"/></svg>';
async function syncMax() {
  const m = await win.isMaximized();
  document.documentElement.classList.toggle("framed", !m);
  $("wmax").innerHTML = m ? RESTORE_ICON : MAX_ICON;
  $("wmax").title = m ? tx("이전 크기로") : tx("최대화");
}
win.onResized(() => syncMax());
syncMax();
function setTitle(t) {
  const title = t ? `${tabTitle(t)} — LetsView` : "LetsView";
  $("ttl").textContent = title;
  win.setTitle(title).catch(() => {});
}

// ── 시작: 지난번 열어 둔 탭을 되살리고, 실행 인자로 받은 문서가 있으면 그것을 연다 ────────
(async () => {
  if (store.get(LS.side) === false) $("side").hidden = true;
  const PI = await invoke("platform_info").catch(() => null);
  LVPath.init(PI); // 경로 규칙(OS·구분자·홈)부터
  LVWebview.init(PI); // 웹뷰 엔진 특성(webview.js)
  FIND_JS = await invoke("find_js");
  CONF_INFO = await invoke("get_config");
  CONF = CONF_INFO.config;
  DEFAULTS = CONF_INFO.defaults;
  applyConf();
  I18N.applyStatic(); // 정적 화면을 설정 언어로
  applyCmdTips();
  LVMenu.renderBar();
  setWatch(await invoke("watch_status"));
  DOCS = await invoke("list_docs");
  renderList();
  // 창은 숨긴 채 시작한다 — 테마·글자·목록까지 그린 지금 보인다(시작 때 흰·검은 화면이 번쩍이던 것). 탭은 뒤이어 복원
  invoke("app_ready").catch(uiLog);
  const byPath = new Map(DOCS.map((d) => [d.path, d]));
  const prev = store.get(LS.active); // openDoc 가 저장값을 덮기 전에 읽는다
  const prevPreview = store.get("lv.preview");
  for (const p of CONF.restore_tabs ? store.get(LS.tabs) || [] : []) {
    if (p === SETTINGS) { openSettings(); continue; }
    const d = byPath.get(p) || (await docAt(p));
    if (d) openDoc(d, p === prevPreview, true); // 복원은 배경으로 — 지금 볼 탭만 읽는다
  }
  const first = await invoke("initial_path");
  const d0 = first && byPath.get(first);
  if (d0) openDoc(d0);
  else if (first) { activate(CONF.restore_tabs && prev && tabOf(prev) ? prev : TABS.length ? TABS[TABS.length - 1].path : null); openPath(first); }
  else activate(CONF.restore_tabs && prev && tabOf(prev) ? prev : TABS.length ? TABS[TABS.length - 1].path : null);
})();
