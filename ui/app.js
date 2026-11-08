// Reports — 최소 기능판: 목록·검색·미리보기.
const { invoke, convertFileSrc } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
let DOCS = [];
let CUR = null;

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

function render() {
  const q = $("q").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const k = $("kind").value;
  const rows = DOCS.filter((d) => (!k || d.kind === k) && q.every((w) => (d.title + " " + d.rel).toLowerCase().includes(w)));
  $("count").textContent = `${rows.length} / ${DOCS.length}개`;
  $("list").innerHTML = rows
    .map((d) => `<div class="it${CUR && CUR.path === d.path ? " on" : ""}" data-p="${esc(d.path)}">
      <div class="t">${esc(d.title)}</div>
      <div class="m"><span class="tag ${d.kind}">${d.kind.toUpperCase()}</span>${esc(day(d.mtime))} · ${esc(d.rel)}</div></div>`)
    .join("");
}

async function open(d) {
  CUR = d;
  $("ptitle").textContent = d.title;
  $("ptitle").title = d.path;
  $("ext").hidden = false;
  $("empty").hidden = true;
  const f = $("frame");
  f.hidden = false;
  if (d.kind === "html") {
    f.removeAttribute("srcdoc");
    f.src = convertFileSrc(d.path);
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
}

$("list").addEventListener("click", (e) => {
  const it = e.target.closest(".it");
  if (!it) return;
  const d = DOCS.find((x) => x.path === it.dataset.p);
  if (d) open(d);
});
$("q").addEventListener("input", render);
$("kind").addEventListener("change", render);
$("ext").addEventListener("click", () => CUR && invoke("open_external", { path: CUR.path }));

(async () => {
  DOCS = await invoke("list_docs");
  render();
  const first = await invoke("initial_path");
  const d = first && DOCS.find((x) => x.path === first);
  if (d) open(d);
})();
