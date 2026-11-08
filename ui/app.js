// LetsView — 목록·검색(제목·경로 + 본문 전체)·탭 미리보기·편집·새 문서·설정·메뉴·상태바·실시간 갱신.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

// 문서 URL — 앱의 rdoc 프로토콜(문자셋 보장, 상대 링크 유지). v 는 다시 불러오기용(서버는 무시)
const enc = (p) => p.split("/").map(encodeURIComponent).join("/");
const docUrl = (p, v) => "rdoc://localhost" + enc(p) + (v ? `?v=${v}` : "");
const dirUrl = (p) => "rdoc://localhost" + enc(p.slice(0, p.lastIndexOf("/") + 1));

let DOCS = [];
let ROOT = "";
let HITS = undefined; // 본문 검색 결과 {path: {count, snippet}}; null = 검색 중, undefined = 검색어 없음
let searchSeq = 0;
// 탭: {path, doc, frame, gone, mode:'view'|'edit', ed:{box, ta, pv}, base, dirty, conflict}
let TABS = [];
let ACTIVE = null;
let ZOOM = 1.0;
let lastChange = null;

const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const day = (t) => new Date(t * 1000).toLocaleString("ko-KR", { year: "2-digit", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" });
const size = (b) => (b < 1024 ? `${b} B` : b < 1048576 ? `${(b / 1024).toFixed(1)} KB` : `${(b / 1048576).toFixed(1)} MB`);
const LS = { tabs: "lv.tabs", active: "lv.active", side: "lv.side" };
const store = {
  get: (k) => { try { return JSON.parse(localStorage.getItem(k)); } catch { return null; } },
  set: (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch {} },
};
const tilde = (p) => p.replace(/^\/home\/[^/]+/, "~");

const MD_CSS = `<style>
body{margin:0;padding:24px 28px;font:15px/1.65 'Noto Sans CJK KR','Malgun Gothic',system-ui,sans-serif;color:#1d232b;background:#fff;max-width:980px}
h1{font-size:24px}h2{font-size:18px;border-bottom:1px solid #d9dee5;padding-bottom:4px;margin-top:28px}h3{font-size:15px}
table{border-collapse:collapse;margin:8px 0;font-size:14px}th,td{border:1px solid #d9dee5;padding:5px 8px;vertical-align:top}th{background:#f6f8fa}
code{font-family:ui-monospace,monospace;font-size:.9em;background:#f3f5f8;padding:1px 4px;border-radius:3px}
pre{background:#f3f5f8;border:1px solid #d9dee5;border-radius:6px;padding:10px 12px;overflow:auto}pre code{background:none;padding:0}
blockquote{border-left:3px solid #d9dee5;margin:8px 0;padding:2px 12px;color:#5d6773}a{color:#1d6fd1}
</style>`;
const mdPage = (body, base) => `<!doctype html><meta charset="utf-8">${base ? `<base href="${base}">` : ""}${MD_CSS}<body>${body}</body>`;

function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.classList.add("on");
  clearTimeout(toast.h);
  toast.h = setTimeout(() => t.classList.remove("on"), 1800);
}

// 확인 대화상자 → Promise<boolean>
function ask(msg, yes = "확인", title = "확인") {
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
      tab.frame.srcdoc = mdPage(await invoke("render_md", { path: d.path }), dirUrl(d.path));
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
    t = { path: d.path, doc: d, frame, gone: false, mode: "view", ed: null, base: 0, dirty: false, conflict: false };
    TABS.push(t);
    load(t);
  }
  activate(d.path);
  return t;
}

function showPane(t, on) {
  t.frame.hidden = !(on && t.mode === "view");
  if (t.ed) t.ed.box.hidden = !(on && t.mode === "edit");
}

function activate(p) {
  ACTIVE = p && tabOf(p) ? p : null;
  for (const t of TABS) showPane(t, t.path === ACTIVE);
  const t = activeTab();
  $("empty").hidden = !!t;
  $("acts").hidden = !t || t.gone;
  $("btn-edit").textContent = t && t.mode === "edit" ? "보기" : "편집";
  $("btn-edit").classList.toggle("on", !!t && t.mode === "edit");
  $("btn-save").hidden = !t || t.mode !== "edit";
  $("ptitle").textContent = t ? t.doc.title : "문서를 고르세요";
  $("ptitle").title = t ? t.path : "";
  renderTabs();
  renderList();
  document.querySelector("#list .it.on")?.scrollIntoView({ block: "nearest" });
  document.querySelector("#tabs .tab.on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  persist();
}

function dropTab(t) {
  t.frame.remove();
  t.ed?.box.remove();
  TABS.splice(TABS.indexOf(t), 1);
}
async function closeTab(p) {
  const t = tabOf(p);
  if (!t) return;
  if (t.dirty && !(await ask(`'${t.doc.title}' 의 저장하지 않은 변경을 버리고 닫을까요?`, "버리고 닫기", "저장 안 됨"))) return;
  const i = TABS.indexOf(t);
  dropTab(t);
  if (ACTIVE === p) ACTIVE = TABS.length ? TABS[Math.min(i, TABS.length - 1)].path : null;
  activate(ACTIVE);
}
async function closeTabs(keep) {
  const dirty = TABS.filter((t) => t.path !== keep && t.dirty);
  if (dirty.length && !(await ask(`저장하지 않은 문서 ${dirty.length}개의 변경을 버리고 닫을까요?`, "버리고 닫기", "저장 안 됨"))) return;
  for (const t of [...TABS]) if (t.path !== keep) dropTab(t);
  activate(keep);
}
function cycle(dir) {
  if (!TABS.length) return;
  const i = Math.max(0, TABS.findIndex((t) => t.path === ACTIVE));
  activate(TABS[(i + dir + TABS.length) % TABS.length].path);
}

function renderTabs() {
  $("tabs").innerHTML = TABS.map((t) => `<div class="tab${t.path === ACTIVE ? " on" : ""}${t.gone ? " gone" : ""}" data-p="${esc(t.path)}" title="${esc(t.doc.rel)}${t.gone ? " (삭제됨)" : ""}">
    <span class="k ${t.doc.kind}"></span><span class="tt">${t.mode === "edit" ? "✎ " : ""}${esc(t.doc.title)}</span>${t.dirty ? '<span class="dirty" title="저장 안 됨">●</span>' : ""}<span class="x" title="닫기 (Ctrl+W)">×</span></div>`).join("");
}

function persist() {
  store.set(LS.tabs, TABS.map((t) => t.path));
  store.set(LS.active, ACTIVE);
}

// ── 편집 ───────────────────────────────────────────────────────────────────
let pvTimer = null;
function preview(t) {
  clearTimeout(pvTimer);
  pvTimer = setTimeout(async () => {
    const text = t.ed.ta.value;
    if (t.doc.kind === "md") t.ed.pv.srcdoc = mdPage(await invoke("render_md_text", { text }), dirUrl(t.path));
    else {
      // HTML 원문 미리보기 — 상대 링크가 풀리게 <base> 를 넣는다
      const base = `<base href="${dirUrl(t.path)}">`;
      t.ed.pv.srcdoc = /<head[^>]*>/i.test(text) ? text.replace(/<head[^>]*>/i, (m) => m + base) : base + text;
    }
  }, 300);
}

async function enterEdit(t) {
  if (!t.ed) {
    const box = document.createElement("div");
    box.className = "ed";
    box.hidden = true;
    box.innerHTML = `<textarea spellcheck="false"></textarea><iframe></iframe>`;
    $("frames").appendChild(box);
    t.ed = { box, ta: box.querySelector("textarea"), pv: box.querySelector("iframe") };
    t.ed.ta.addEventListener("input", () => {
      if (!t.dirty) { t.dirty = true; renderTabs(); renderStatus(); }
      preview(t);
    });
    t.ed.ta.addEventListener("keydown", (e) => {
      if (e.key === "Tab" && !e.ctrlKey) {
        e.preventDefault();
        document.execCommand("insertText", false, "  ");
      }
    });
  }
  if (!t.dirty) {
    try {
      t.ed.ta.value = await invoke("read_text", { path: t.path });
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
  if (!t || t.gone) return;
  if (t.mode === "edit") {
    if (t.dirty && !(await ask("저장하지 않은 변경이 있습니다. 보기로 돌아가면 변경을 버립니다.", "버리고 보기", "저장 안 됨"))) return;
    t.dirty = false;
    t.mode = "view";
    load(t, true);
    activate(t.path);
  } else {
    enterEdit(t);
  }
}

async function save() {
  const t = activeTab();
  if (!t || t.mode !== "edit") return;
  const args = { path: t.path, text: t.ed.ta.value, baseMtime: t.base, force: false };
  try {
    t.base = await invoke("write_text", args);
  } catch (e) {
    if (String(e) !== "CONFLICT") return toast(String(e));
    if (!(await ask("편집을 시작한 뒤 이 파일이 디스크에서 바뀌었습니다(다른 프로그램·생성 스크립트). 덮어쓸까요?", "덮어쓰기", "충돌"))) return;
    t.base = await invoke("write_text", { ...args, force: true });
  }
  t.dirty = false;
  t.conflict = false;
  t.doc = { ...t.doc, mtime: t.base };
  toast("저장됨");
  renderTabs();
  renderStatus();
}

// ── 새 문서·설정 ───────────────────────────────────────────────────────────
async function newDoc() {
  const dirs = await invoke("list_dirs");
  $("new-dirs").innerHTML = dirs.map((d) => `<option value="${esc(d)}">`).join("");
  const t = activeTab();
  $("new-dir").value = t ? t.doc.rel.includes("/") ? t.doc.rel.slice(0, t.doc.rel.lastIndexOf("/")) : "" : "";
  $("new-name").value = "";
  $("new-title").value = "";
  $("new-err").textContent = "";
  $("dlg-new").showModal();
  $("new-name").focus();
}
$("new-cancel").onclick = () => $("dlg-new").close();
$("new-ok").onclick = async () => {
  try {
    const path = await invoke("create_doc", { dir: $("new-dir").value, name: $("new-name").value, kind: $("new-kind").value, title: $("new-title").value });
    $("dlg-new").close();
    DOCS = await invoke("list_docs");
    const d = DOCS.find((x) => x.path === path);
    if (d) enterEdit(openDoc(d));
    toast("만들었습니다");
  } catch (e) {
    $("new-err").textContent = String(e);
  }
};
$("new-name").addEventListener("keydown", (e) => { if (e.key === "Enter") $("new-ok").click(); });

async function openSettings() {
  const s = await invoke("get_settings");
  $("set-root").value = s.root;
  $("set-root").dataset.def = s.default_root;
  $("set-note").textContent = `설정 파일: ${tilde(s.config_path)} · 기본값: ${tilde(s.default_root)}`;
  $("set-err").textContent = "";
  $("dlg-set").showModal();
}
$("set-cancel").onclick = () => $("dlg-set").close();
$("set-default").onclick = () => { $("set-root").value = $("set-root").dataset.def; };
$("set-browse").onclick = async () => {
  const p = await window.__TAURI__.dialog.open({ directory: true, defaultPath: $("set-root").value });
  if (p) $("set-root").value = p;
};
$("set-ok").onclick = async () => {
  try {
    const root = await invoke("set_root", { root: $("set-root").value });
    $("dlg-set").close();
    // 새 폴더 밖 탭은 닫는다(저장 안 된 것은 남긴다)
    for (const t of [...TABS]) if (!t.path.startsWith(root + "/") && !t.dirty) dropTab(t);
    ROOT = root;
    await reload(false);
    toast(`문서 폴더: ${tilde(root)}`);
  } catch (e) {
    $("set-err").textContent = String(e);
  }
};

// ── 상태바 ─────────────────────────────────────────────────────────────────
function renderStatus() {
  $("st-root").textContent = ROOT ? `📁 ${tilde(ROOT)}` : "";
  const nHtml = DOCS.filter((d) => d.kind === "html").length;
  $("st-docs").textContent = `문서 ${DOCS.length}개 (HTML ${nHtml} · MD ${DOCS.length - nHtml})` +
    (words().length ? ` · 검색 결과 ${ROWS.length}` : "") + (lastChange ? ` · 마지막 변경 ${lastChange}` : "");
  const nDirty = TABS.filter((t) => t.dirty).length;
  $("st-tabs").textContent = TABS.length ? `탭 ${TABS.length}${nDirty ? ` · 저장 안 됨 ${nDirty}` : ""}` : "";
  const t = activeTab();
  const st = t ? (t.mode === "edit" ? (t.dirty ? " · 편집 중(수정됨)" : " · 편집 중") : "") + (t.conflict ? " · 디스크에서 바뀜" : "") + (t.gone ? " · 삭제됨" : "") : "";
  $("st-doc").textContent = t ? `${t.doc.rel} · ${size(t.doc.size)} · 수정 ${day(t.doc.mtime)}${st}` : "";
  $("st-doc").title = t ? t.path : "";
  $("st-zoom").textContent = ZOOM !== 1 ? `배율 ${Math.round(ZOOM * 100)}%` : "";
}
function setWatch(state) {
  const el = $("st-watch");
  const [cls, txt] = state === "ok" ? ["ok", "실시간 감시 중"] : state === "starting" ? ["", "감시 시작 중"] : ["bad", "감시 안 됨"];
  el.innerHTML = `<span class="dot ${cls}"></span>${txt}`;
  el.title = state.startsWith("error") ? state : "문서 폴더의 HTML·MD 변화를 감시해 목록을 바로 갱신";
}

// ── 데이터 ─────────────────────────────────────────────────────────────────
async function reload(fromWatch) {
  DOCS = await invoke("list_docs");
  const byPath = new Map(DOCS.map((d) => [d.path, d]));
  for (const t of TABS) {
    const d = byPath.get(t.path);
    if (!d) { t.gone = true; continue; }
    const changed = d.mtime !== t.doc.mtime;
    t.gone = false;
    if (!changed) { t.doc = d; continue; }
    if (t.mode === "edit") {
      if (d.mtime === t.base) { t.doc = d; continue; } // 내가 저장한 것
      if (t.dirty) { t.conflict = true; t.doc = d; toast(`'${d.title}' 이(가) 디스크에서 바뀌었습니다 — 저장하면 덮어씁니다`); continue; }
      t.doc = d;
      t.ed.ta.value = await invoke("read_text", { path: t.path }); // 고치지 않았으면 새 내용으로
      t.base = d.mtime;
      preview(t);
    } else {
      t.doc = d;
      load(t, true); // 열린 문서가 바뀌었으면 다시 불러온다
    }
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
$("q").addEventListener("keydown", (e) => { if (e.key === "Enter" && ROWS.length) openDoc(ROWS[0]); });
$("kind").addEventListener("change", renderList);
document.querySelectorAll("#acts button[data-how]").forEach((b) => b.addEventListener("click", () => openWith(b.dataset.how)));
$("btn-edit").onclick = toggleEdit;
$("btn-save").onclick = save;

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
  new_doc: newDoc,
  save,
  settings: openSettings,
  toggle_edit: toggleEdit,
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
  reload_tab: () => { const t = activeTab(); if (t && t.mode === "view") load(t, true); },
  shortcuts: () => $("dlg-keys").showModal(),
  about: () => { $("about-path").textContent = `문서 폴더: ${tilde(ROOT)}`; $("dlg-about").showModal(); },
};
listen("menu", (e) => MENU[e.payload]?.());
listen("zoom", (e) => { ZOOM = e.payload; renderStatus(); });
listen("docs-changed", () => reload(true));
listen("watch-status", (e) => setWatch(e.payload ? "ok" : "error"));

// 창 닫기 — 저장 안 된 문서가 있으면 묻는다
const win = window.__TAURI__.window.getCurrentWindow();
win.onCloseRequested(async (e) => {
  const n = TABS.filter((t) => t.dirty).length;
  if (!n) return;
  e.preventDefault();
  if (await ask(`저장하지 않은 문서 ${n}개가 있습니다. 변경을 버리고 끝낼까요?`, "버리고 끝내기", "저장 안 됨")) win.destroy();
});

// 앱 창에 초점이 있을 때의 보조 단축키(메뉴 가속기와 겹치지 않는 것만)
document.addEventListener("keydown", (e) => {
  if (e.key === "/" && !/^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName)) {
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
  ROOT = (await invoke("get_settings")).root;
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
