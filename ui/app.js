// Reports — 목록·검색(제목·경로 + 본문 전체)·탭 미리보기·메뉴·상태바·실시간 갱신.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

// 문서 URL — 앱의 rdoc 프로토콜(문자셋 보장, 상대 링크 유지). v 는 다시 불러오기용(서버는 무시)
const docUrl = (p, v) => "rdoc://localhost" + p.split("/").map(encodeURIComponent).join("/") + (v ? `?v=${v}` : "");

let DOCS = [];
let HITS = undefined; // 본문 검색 결과 {path: {count, snippet}}; null = 검색 중, undefined = 검색어 없음
let searchSeq = 0;
let TABS = []; // {path, doc, frame, gone}
let ACTIVE = null; // 활성 탭 path
let ZOOM = 1.0;
let lastChange = null;

const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const day = (t) => new Date(t * 1000).toLocaleString("ko-KR", { year: "2-digit", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" });
const size = (b) => (b < 1024 ? `${b} B` : b < 1048576 ? `${(b / 1024).toFixed(1)} KB` : `${(b / 1048576).toFixed(1)} MB`);
const LS = { tabs: "rb.tabs", active: "rb.active", side: "rb.side" };
const store = {
  get: (k) => { try { return JSON.parse(localStorage.getItem(k)); } catch { return null; } },
  set: (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch {} },
};

const MD_CSS = `<style>
body{margin:0;padding:24px 28px;font:15px/1.65 'Noto Sans CJK KR','Malgun Gothic',system-ui,sans-serif;color:#1d232b;background:#fff;max-width:980px}
h1{font-size:24px}h2{font-size:18px;border-bottom:1px solid #d9dee5;padding-bottom:4px;margin-top:28px}h3{font-size:15px}
table{border-collapse:collapse;margin:8px 0;font-size:14px}th,td{border:1px solid #d9dee5;padding:5px 8px;vertical-align:top}th{background:#f6f8fa}
code{font-family:ui-monospace,monospace;font-size:.9em;background:#f3f5f8;padding:1px 4px;border-radius:3px}
pre{background:#f3f5f8;border:1px solid #d9dee5;border-radius:6px;padding:10px 12px;overflow:auto}pre code{background:none;padding:0}
blockquote{border-left:3px solid #d9dee5;margin:8px 0;padding:2px 12px;color:#5d6773}a{color:#1d6fd1}
</style>`;

function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.classList.add("on");
  clearTimeout(toast.h);
  toast.h = setTimeout(() => t.classList.remove("on"), 1600);
}

// ── 목록·검색 ──────────────────────────────────────────────────────────────
function words() {
  return $("q").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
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
function renderList() {
  const ws = words();
  const k = $("kind").value;
  const metaHit = (d) => ws.every((w) => (d.title + " " + d.rel).toLowerCase().includes(w));
  ROWS = DOCS.filter((d) => (!k || d.kind === k) && (!ws.length || metaHit(d) || (HITS && HITS[d.path])));
  if (ws.length) ROWS.sort((a, b) => (metaHit(b) - metaHit(a)) || ((HITS?.[b.path]?.count || 0) - (HITS?.[a.path]?.count || 0)) || (b.mtime - a.mtime));
  const pending = ws.length && HITS === null ? " · 본문 검색 중…" : "";
  $("count").textContent = `${ROWS.length} / ${DOCS.length}개${pending}`;
  const open = new Set(TABS.map((t) => t.path));
  $("list").innerHTML = ROWS.map((d) => {
    const h = HITS && HITS[d.path];
    const snip = h ? `<div class="s">본문 ${h.count}회 · …${mark(h.snippet, ws)}…</div>` : "";
    const cls = (ACTIVE === d.path ? " on" : "") + (open.has(d.path) ? " open" : "");
    return `<div class="it${cls}" data-p="${esc(d.path)}"><div class="t">${mark(d.title, ws)}</div>
      <div class="m"><span class="tag ${d.kind}">${d.kind.toUpperCase()}</span>${esc(day(d.mtime))} · ${mark(d.rel, ws)}</div>${snip}</div>`;
  }).join("");
  renderStatus();
}
let qTimer = null;
function onQuery() {
  HITS = words().length ? null : undefined;
  renderList();
  clearTimeout(qTimer);
  if (!words().length) return;
  qTimer = setTimeout(async () => {
    const seq = ++searchSeq;
    const res = await invoke("search", { query: $("q").value });
    if (seq !== searchSeq) return;
    HITS = Object.fromEntries(res.map((h) => [h.path, h]));
    renderList();
  }, 250);
}

// ── 탭 ─────────────────────────────────────────────────────────────────────
const tabOf = (p) => TABS.find((t) => t.path === p);
const activeTab = () => tabOf(ACTIVE);

async function load(tab, bust) {
  const d = tab.doc;
  if (d.kind === "html") {
    tab.frame.removeAttribute("srcdoc");
    tab.frame.src = docUrl(d.path, bust ? Date.now() : 0);
  } else {
    try {
      const body = await invoke("render_md", { path: d.path });
      tab.frame.srcdoc = `<!doctype html><meta charset="utf-8">${MD_CSS}<body>${body}</body>`;
    } catch (e) {
      tab.frame.srcdoc = `<p style="color:#cf222e;font-family:sans-serif;padding:20px">열 수 없음: ${esc(e)}</p>`;
    }
  }
}

function openDoc(d) {
  let t = tabOf(d.path);
  if (!t) {
    const frame = document.createElement("iframe");
    frame.hidden = true;
    $("frames").appendChild(frame);
    t = { path: d.path, doc: d, frame, gone: false };
    TABS.push(t);
    load(t);
  }
  activate(d.path);
}

function activate(p) {
  ACTIVE = p && tabOf(p) ? p : null;
  for (const t of TABS) t.frame.hidden = t.path !== ACTIVE;
  const t = activeTab();
  $("empty").hidden = !!t;
  $("acts").hidden = !t || t.gone;
  $("ptitle").textContent = t ? t.doc.title : "문서를 고르세요";
  $("ptitle").title = t ? t.path : "";
  renderTabs();
  renderList();
  document.querySelector("#list .it.on")?.scrollIntoView({ block: "nearest" });
  document.querySelector("#tabs .tab.on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  persist();
}

function closeTab(p) {
  const i = TABS.findIndex((t) => t.path === p);
  if (i < 0) return;
  TABS[i].frame.remove();
  TABS.splice(i, 1);
  if (ACTIVE === p) ACTIVE = TABS.length ? TABS[Math.min(i, TABS.length - 1)].path : null;
  activate(ACTIVE);
}
function closeTabs(keep) {
  for (const t of [...TABS]) {
    if (t.path !== keep) {
      t.frame.remove();
      TABS.splice(TABS.indexOf(t), 1);
    }
  }
  activate(keep);
}
function cycle(dir) {
  if (!TABS.length) return;
  const i = Math.max(0, TABS.findIndex((t) => t.path === ACTIVE));
  activate(TABS[(i + dir + TABS.length) % TABS.length].path);
}

function renderTabs() {
  $("tabs").innerHTML = TABS.map((t) => `<div class="tab${t.path === ACTIVE ? " on" : ""}${t.gone ? " gone" : ""}" data-p="${esc(t.path)}" title="${esc(t.doc.rel)}${t.gone ? " (삭제됨)" : ""}">
    <span class="k ${t.doc.kind}"></span><span class="tt">${esc(t.doc.title)}</span><span class="x" title="닫기 (Ctrl+W)">×</span></div>`).join("");
}

function persist() {
  store.set(LS.tabs, TABS.map((t) => t.path));
  store.set(LS.active, ACTIVE);
}

// ── 상태바 ─────────────────────────────────────────────────────────────────
function renderStatus() {
  const nHtml = DOCS.filter((d) => d.kind === "html").length;
  $("st-docs").textContent = `문서 ${DOCS.length}개 (HTML ${nHtml} · MD ${DOCS.length - nHtml})` +
    (words().length ? ` · 검색 결과 ${ROWS.length}` : "") + (lastChange ? ` · 마지막 변경 ${lastChange}` : "");
  $("st-tabs").textContent = TABS.length ? `탭 ${TABS.length}` : "";
  const t = activeTab();
  $("st-doc").textContent = t ? `${t.doc.rel} · ${size(t.doc.size)} · 수정 ${day(t.doc.mtime)}${t.gone ? " · 삭제됨" : ""}` : "";
  $("st-doc").title = t ? t.path : "";
  $("st-zoom").textContent = ZOOM !== 1 ? `배율 ${Math.round(ZOOM * 100)}%` : "";
}
function setWatch(state) {
  const el = $("st-watch");
  const [cls, txt] = state === "ok" ? ["ok", "실시간 감시 중"] : state === "starting" ? ["", "감시 시작 중"] : ["bad", "감시 안 됨"];
  el.innerHTML = `<span class="dot ${cls}"></span>${txt}`;
  el.title = state.startsWith("error") ? state : "~/reports 의 HTML·MD 변화를 감시해 목록을 바로 갱신";
}

// ── 데이터 ─────────────────────────────────────────────────────────────────
async function reload(fromWatch) {
  DOCS = await invoke("list_docs");
  const byPath = new Map(DOCS.map((d) => [d.path, d]));
  for (const t of TABS) {
    const d = byPath.get(t.path);
    if (!d) {
      t.gone = true;
      continue;
    }
    const changed = d.mtime !== t.doc.mtime;
    t.gone = false;
    t.doc = d;
    if (changed) load(t, true); // 열린 문서가 바뀌었으면 다시 불러온다
  }
  if (fromWatch) lastChange = new Date().toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  if (words().length) onQuery();
  activate(ACTIVE);
}

// ── 이벤트 ─────────────────────────────────────────────────────────────────
$("list").addEventListener("click", (e) => {
  const it = e.target.closest(".it");
  const d = it && DOCS.find((x) => x.path === it.dataset.p);
  if (d) openDoc(d);
});
$("tabs").addEventListener("click", (e) => {
  const tab = e.target.closest(".tab");
  if (!tab) return;
  if (e.target.classList.contains("x")) closeTab(tab.dataset.p);
  else activate(tab.dataset.p);
});
$("tabs").addEventListener("auxclick", (e) => {
  const tab = e.target.closest(".tab");
  if (tab && e.button === 1) closeTab(tab.dataset.p);
});
$("q").addEventListener("input", onQuery);
$("q").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && ROWS.length) openDoc(ROWS[0]);
});
$("kind").addEventListener("change", renderList);
document.querySelectorAll("#acts button").forEach((b) => b.addEventListener("click", () => openWith(b.dataset.how)));

function openWith(how) {
  const t = activeTab();
  if (!t || t.gone) return;
  invoke("open_with", { path: t.path, how }).catch((e) => toast(String(e)));
}
async function copyPath() {
  const t = activeTab();
  if (!t) return;
  try {
    await navigator.clipboard.writeText(t.path);
  } catch {
    // 클립보드 API 가 막혀 있으면 숨은 입력란으로
    const ta = document.createElement("textarea");
    ta.value = t.path;
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    ta.remove();
  }
  toast("경로 복사됨");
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

const MENU = {
  reload: () => reload(false).then(() => toast("목록을 다시 읽었습니다")),
  close_tab: () => ACTIVE && closeTab(ACTIVE),
  close_others: () => closeTabs(ACTIVE),
  close_all: () => closeTabs(null),
  find: focusSearch,
  copy_path: copyPath,
  toggle_side: toggleSide,
  next_tab: () => cycle(1),
  prev_tab: () => cycle(-1),
  open_folder: () => openWith("folder"),
  open_code: () => openWith("code"),
  open_browser: () => openWith("browser"),
  reload_tab: () => { const t = activeTab(); if (t) load(t, true); },
  shortcuts: () => $("dlg-keys").showModal(),
  about: () => {
    $("about-path").textContent = DOCS.length ? DOCS[0].path.replace(/\/reports\/.*/, "/reports") : "";
    $("dlg-about").showModal();
  },
};
listen("menu", (e) => MENU[e.payload]?.());
listen("zoom", (e) => { ZOOM = e.payload; renderStatus(); });
listen("docs-changed", () => reload(true));
listen("watch-status", (e) => setWatch(e.payload ? "ok" : "error"));

// 앱 창에 초점이 있을 때의 보조 단축키(메뉴 가속기와 겹치지 않는 것만)
document.addEventListener("keydown", (e) => {
  if (e.key === "/" && document.activeElement !== $("q")) {
    e.preventDefault();
    focusSearch();
  } else if (e.key === "Escape" && document.activeElement === $("q")) {
    $("q").value = "";
    onQuery();
  } else if (e.ctrlKey && e.key === "Tab") {
    e.preventDefault();
    cycle(e.shiftKey ? -1 : 1);
  }
});

// ── 시작: 지난번 열어 둔 탭을 되살리고, 실행 인자로 받은 문서가 있으면 그것을 연다 ────────
(async () => {
  if (store.get(LS.side) === false) $("side").hidden = true;
  setWatch(await invoke("watch_status"));
  DOCS = await invoke("list_docs");
  const byPath = new Map(DOCS.map((d) => [d.path, d]));
  const prev = store.get(LS.active); // openDoc 가 저장값을 덮기 전에 읽는다
  for (const p of store.get(LS.tabs) || []) {
    const d = byPath.get(p);
    if (d) openDoc(d);
  }
  const first = await invoke("initial_path");
  const d0 = first && byPath.get(first);
  if (d0) openDoc(d0);
  else activate(prev && tabOf(prev) ? prev : TABS.length ? TABS[TABS.length - 1].path : null);
})();
