// Reports — 목록·검색(제목·경로 + 본문 전체)·미리보기·열기·실시간 갱신.
const { invoke } = window.__TAURI__.core;
// 문서 URL — 앱의 rdoc 프로토콜(문자셋 보장, 상대 링크 유지)
const docUrl = (p) => "rdoc://localhost" + p.split("/").map(encodeURIComponent).join("/");
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
let DOCS = [];
let CUR = null;
let HITS = null; // 본문 검색 결과 {path: {count, snippet}} — 검색어 없으면 null
let searchSeq = 0;

const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const day = (t) => new Date(t * 1000).toLocaleString("ko-KR", { year: "2-digit", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" });

const MD_CSS = `<style>
body{margin:0;padding:24px 28px;font:15px/1.65 'Noto Sans CJK KR','Malgun Gothic',system-ui,sans-serif;color:#1d232b;background:#fff;max-width:980px}
h1{font-size:24px}h2{font-size:18px;border-bottom:1px solid #d9dee5;padding-bottom:4px;margin-top:28px}h3{font-size:15px}
table{border-collapse:collapse;margin:8px 0;font-size:14px}th,td{border:1px solid #d9dee5;padding:5px 8px;vertical-align:top}th{background:#f6f8fa}
code{font-family:ui-monospace,monospace;font-size:.9em;background:#f3f5f8;padding:1px 4px;border-radius:3px}
pre{background:#f3f5f8;border:1px solid #d9dee5;border-radius:6px;padding:10px 12px;overflow:auto}pre code{background:none;padding:0}
blockquote{border-left:3px solid #d9dee5;margin:8px 0;padding:2px 12px;color:#5d6773}a{color:#1d6fd1}
</style>`;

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

function render() {
  const ws = words();
  const k = $("kind").value;
  const rows = DOCS.filter((d) => {
    if (k && d.kind !== k) return false;
    if (!ws.length) return true;
    const meta = (d.title + " " + d.rel).toLowerCase();
    return ws.every((w) => meta.includes(w)) || (HITS && HITS[d.path]);
  });
  // 제목·경로에 걸린 문서를 먼저, 그 다음 본문만 걸린 문서(많이 나온 순)
  if (ws.length) {
    const metaHit = (d) => ws.every((w) => (d.title + " " + d.rel).toLowerCase().includes(w));
    rows.sort((a, b) => (metaHit(b) - metaHit(a)) || ((HITS?.[b.path]?.count || 0) - (HITS?.[a.path]?.count || 0)) || (b.mtime - a.mtime));
  }
  const pending = ws.length && HITS === null ? " · 본문 검색 중…" : "";
  $("count").textContent = `${rows.length} / ${DOCS.length}개${pending}`;
  $("list").innerHTML = rows
    .map((d) => {
      const h = HITS && HITS[d.path];
      const snip = h ? `<div class="s">본문 ${h.count}회 · …${mark(h.snippet, ws)}…</div>` : "";
      return `<div class="it${CUR && CUR.path === d.path ? " on" : ""}" data-p="${esc(d.path)}">
      <div class="t">${mark(d.title, ws)}</div>
      <div class="m"><span class="tag ${d.kind}">${d.kind.toUpperCase()}</span>${esc(day(d.mtime))} · ${mark(d.rel, ws)}</div>${snip}</div>`;
    })
    .join("");
}

let timer = null;
function onQuery() {
  HITS = words().length ? null : undefined;
  render();
  clearTimeout(timer);
  if (!words().length) return;
  timer = setTimeout(async () => {
    const seq = ++searchSeq;
    const res = await invoke("search", { query: $("q").value });
    if (seq !== searchSeq) return; // 그 사이 검색어가 바뀌었다
    HITS = Object.fromEntries(res.map((h) => [h.path, h]));
    render();
  }, 250);
}

async function open(d) {
  CUR = d;
  $("ptitle").textContent = d.title;
  $("ptitle").title = d.path;
  $("acts").hidden = false;
  $("empty").hidden = true;
  const f = $("frame");
  f.hidden = false;
  if (d.kind === "html") {
    f.removeAttribute("srcdoc");
    f.src = docUrl(d.path);
  } else {
    try {
      const body = await invoke("render_md", { path: d.path });
      f.removeAttribute("src");
      f.srcdoc = `<!doctype html><meta charset="utf-8">${MD_CSS}<body>${body}</body>`;
    } catch (e) {
      f.srcdoc = `<p style="color:#cf222e;font-family:sans-serif">열 수 없음: ${esc(e)}</p>`;
    }
  }
  render();
  document.querySelector("#list .it.on")?.scrollIntoView({ block: "nearest" });
}

async function reload() {
  DOCS = await invoke("list_docs");
  if (CUR) {
    const same = DOCS.find((x) => x.path === CUR.path);
    if (same && same.mtime !== CUR.mtime) open(same); // 보고 있던 문서가 바뀌었으면 다시 연다
    else if (same) CUR = same;
  }
  if (words().length) onQuery();
  else render();
}

$("list").addEventListener("click", (e) => {
  const it = e.target.closest(".it");
  if (!it) return;
  const d = DOCS.find((x) => x.path === it.dataset.p);
  if (d) open(d);
});
$("q").addEventListener("input", onQuery);
$("kind").addEventListener("change", render);
document.querySelectorAll("#acts button").forEach((b) =>
  b.addEventListener("click", () => {
    if (!CUR) return;
    invoke("open_with", { path: CUR.path, how: b.dataset.how }).catch((e) => alert(e));
  }),
);
// 단축키: Ctrl+K 또는 / → 검색창, Esc → 검색어 지우기
document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey && e.key.toLowerCase() === "k") || (e.key === "/" && document.activeElement !== $("q"))) {
    e.preventDefault();
    $("q").focus();
    $("q").select();
  } else if (e.key === "Escape" && document.activeElement === $("q")) {
    $("q").value = "";
    onQuery();
  }
});

listen("docs-changed", () => reload());

(async () => {
  await reload();
  const first = await invoke("initial_path");
  const d = first && DOCS.find((x) => x.path === first);
  if (d) open(d);
})();
