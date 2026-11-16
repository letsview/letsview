// LetsView 공통 컨트롤 — 콤보박스(드롭다운) · 입력 제안 목록 · 숫자 증감 버튼 · 세그먼트 · 파일 목록 · 양식.
// 모양은 index.html 의 "공통 컨트롤" 절 한 곳에서만 정한다 — 쓰는 곳은 배치(여백·너비·정렬)만 정하고 모양을 덮어쓰지 않는다.
// 엔진·OS 의 네이티브 팝업(select 펼침 목록·datalist — 리눅스 GTK, Windows·macOS 각자)은 CSS 로 못 꾸미고 모양이 제각각이라, 앱이 직접 그린다.
// 원래 <select> 는 숨겨서 값 보관용으로 남긴다 — 기존 코드가 .value 를 읽고 쓰고 change 를 받는 방식은 그대로.
import { I18N, tx } from "./i18n.js";
export const LVControls = (() => {
  const CHEV = '<svg class="chev" viewBox="0 0 10 6" width="10" height="6"><path d="M1 1l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>';
  const escH = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const VALUE = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value");
  const INDEX = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "selectedIndex");

  // ── 펼침 목록(하나만 열린다) ─────────────────────────────────────────────
  let open = null; // { pop, items, anchor, onPick, sel, typed, typedAt }

  function closeDrop() {
    if (!open) return false;
    open.pop.remove();
    open.anchor.setAttribute("aria-expanded", "false");
    open = null;
    return true;
  }

  function showList(anchor, items, cur, onPick, opts = {}) {
    closeDrop();
    const pop = document.createElement("div");
    pop.className = "ddpop";
    pop.setAttribute("role", "listbox");
    pop.innerHTML = items.length
      ? items.map((it, i) => `<div class="opt${it.v === cur ? " cur" : ""}${it.dis ? " dis" : ""}" data-i="${i}" role="option">${escH(it.t)}</div>`).join("")
      : `<div class="opt empty">${escH(opts.empty || "항목 없음")}</div>`;
    // 모달 대화상자 안이면 그 안에 붙인다(대화상자는 맨 위 층이라 body 에 붙이면 가려진다)
    (anchor.closest("dialog") || document.body).appendChild(pop);
    const r = anchor.getBoundingClientRect();
    pop.style.minWidth = r.width + "px";
    const h = pop.offsetHeight;
    let top = r.bottom + 3;
    if (top + h > innerHeight - 6 && r.top - h - 3 > 6) top = r.top - h - 3; // 아래 자리가 없으면 위로
    pop.style.top = top + "px";
    pop.style.left = Math.max(6, Math.min(r.left, innerWidth - pop.offsetWidth - 6)) + "px";
    open = { pop, items, anchor, onPick, sel: -1, typed: "", typedAt: 0 };
    anchor.setAttribute("aria-expanded", "true");
    const ci = items.findIndex((it) => it.v === cur);
    hl(ci >= 0 ? ci : opts.noAutoSel ? -1 : 0);
    pop.addEventListener("mousedown", (e) => e.preventDefault()); // 초점은 상자에 그대로
    pop.addEventListener("mousemove", (e) => {
      const o = e.target.closest(".opt[data-i]:not(.dis)");
      if (o && Number(o.dataset.i) !== open?.sel) hl(Number(o.dataset.i), false);
    });
    pop.addEventListener("click", (e) => {
      const o = e.target.closest(".opt[data-i]:not(.dis)");
      if (o) pick(Number(o.dataset.i));
    });
  }
  function hl(i, scroll = true) {
    if (!open) return;
    open.sel = i;
    open.pop.querySelectorAll(".opt").forEach((o) => o.classList.toggle("sel", Number(o.dataset.i) === i));
    if (scroll && i >= 0) open.pop.querySelector(`.opt[data-i="${i}"]`)?.scrollIntoView({ block: "nearest" });
  }
  function pick(i) {
    const o = open;
    if (!o || i < 0 || !o.items[i] || o.items[i].dis) return;
    closeDrop();
    o.onPick(o.items[i]);
  }
  function move(d) {
    const n = open.items.length;
    let i = open.sel;
    for (let k = 0; k < n; k++) {
      i = i < 0 ? (d > 0 ? 0 : n - 1) : Math.max(0, Math.min(n - 1, i + d));
      if (!open.items[i].dis) break;
    }
    if (n) hl(i);
  }
  // 글자를 치면 그 글자로 시작하는 다음 항목으로(연달아 치면 이어 붙여 찾는다)
  function typeJump(items, from, ch) {
    const now = Date.now();
    const st = typeJump.st || (typeJump.st = { s: "", at: 0 });
    st.s = now - st.at < 700 ? st.s + ch : ch;
    st.at = now;
    const q = st.s.toLowerCase();
    const n = items.length;
    const start = st.s.length > 1 ? from : from + 1;
    for (let k = 0; k < n; k++) {
      const i = (start + k + n) % n;
      if (!items[i].dis && items[i].t.toLowerCase().startsWith(q)) return i;
    }
    return -1;
  }

  // 목록이 열려 있을 때의 키 — 앱의 단축키 처리보다 먼저(window 캡처) 받는다
  window.addEventListener("keydown", (e) => {
    if (!open) return;
    const k = e.key;
    if (k === "ArrowDown") move(1);
    else if (k === "ArrowUp") move(-1);
    else if (k === "PageDown") move(8);
    else if (k === "PageUp") move(-8);
    else if (k === "Home" && open.anchor.tagName !== "INPUT") hl(0);
    else if (k === "End" && open.anchor.tagName !== "INPUT") hl(open.items.length - 1);
    else if (k === "Enter" && open.sel >= 0) pick(open.sel);
    else if (k === "Escape") closeDrop();
    else if (k === "Tab" || k === "Enter") { closeDrop(); return; }
    else if (k.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey && open.anchor.tagName !== "INPUT") {
      const i = typeJump(open.items, open.sel, k);
      if (i >= 0) hl(i);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }, true);
  // 바깥을 누르면 닫는다(같은 상자를 다시 누른 것은 상자가 처리)
  document.addEventListener("mousedown", (e) => {
    if (open && !e.target.closest(".ddpop") && !open.anchor.contains(e.target)) closeDrop();
  }, true);
  window.addEventListener("resize", closeDrop);
  document.addEventListener("scroll", (e) => { if (open && !open.pop.contains(e.target)) closeDrop(); }, true);

  // ── 콤보박스: <select> → 버튼 + 펼침 목록 ───────────────────────────────
  function enhanceSelect(sel) {
    if (sel.dataset.dd) return;
    sel.dataset.dd = "1";
    const b = document.createElement("button");
    b.type = "button";
    b.className = "dd";
    if (sel.id) b.id = sel.id + "-dd";
    b.setAttribute("aria-haspopup", "listbox");
    b.setAttribute("aria-expanded", "false");
    b.innerHTML = `<span class="v"></span>${CHEV}`;
    sel.after(b);
    sel.classList.add("dd-src");
    sel.tabIndex = -1;
    const sync = () => {
      const o = sel.options[sel.selectedIndex];
      b.querySelector(".v").textContent = o ? o.textContent : "";
      b.title = sel.title || (o ? o.textContent : "");
      b.disabled = sel.disabled;
    };
    // 코드가 .value / .selectedIndex 를 바꿔도 표시가 따라오게
    Object.defineProperty(sel, "value", { configurable: true, get() { return VALUE.get.call(this); }, set(v) { VALUE.set.call(this, v); sync(); } });
    Object.defineProperty(sel, "selectedIndex", { configurable: true, get() { return INDEX.get.call(this); }, set(v) { INDEX.set.call(this, v); sync(); } });
    new MutationObserver(sync).observe(sel, { childList: true, subtree: true, attributes: true, characterData: true });
    sel.addEventListener("change", sync);
    sync();
    const items = () => [...sel.options].map((o) => ({ v: o.value, t: o.textContent, dis: o.disabled }));
    const choose = (v) => {
      if (v === sel.value) return;
      sel.value = v;
      sel.dispatchEvent(new Event("input", { bubbles: true }));
      sel.dispatchEvent(new Event("change", { bubbles: true }));
    };
    const openList = () => showList(b, items(), sel.value, (it) => { choose(it.v); b.focus(); });
    b.addEventListener("mousedown", (e) => {
      if (e.button !== 0 || b.disabled) return;
      e.preventDefault();
      b.focus();
      if (open && open.anchor === b) closeDrop();
      else openList();
    });
    b.addEventListener("click", (e) => e.preventDefault());
    b.addEventListener("keydown", (e) => {
      if (open && open.anchor === b) return;
      if (["ArrowDown", "ArrowUp", "Enter", " ", "F4"].includes(e.key)) {
        e.preventDefault();
        openList();
      } else if (e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey) {
        // 닫힌 채로 글자를 치면 바로 그 항목으로
        const its = items();
        const i = typeJump(its, sel.selectedIndex, e.key);
        if (i >= 0) choose(its[i].v);
      }
    });
    b.addEventListener("blur", () => setTimeout(() => { if (open && open.anchor === b && document.activeElement !== b) closeDrop(); }, 0));
  }

  // ── 입력 제안 목록(datalist 대신) ──────────────────────────────────────
  function attachSuggest(input, source) {
    input.setAttribute("autocomplete", "off");
    const show = (all) => {
      const q = input.value.trim().toLowerCase();
      const list = source().filter((s) => all || !q || s.toLowerCase().includes(q)).slice(0, 300);
      if (!list.length || (list.length === 1 && list[0] === input.value)) {
        if (open && open.anchor === input) closeDrop();
        return;
      }
      showList(input, list.map((s) => ({ v: s, t: s })), null, (it) => { input.value = it.v; input.focus(); }, { noAutoSel: true });
    };
    input.addEventListener("input", () => show(false));
    input.addEventListener("keydown", (e) => {
      if (!(open && open.anchor === input) && e.key === "ArrowDown") { e.preventDefault(); show(true); }
    });
    input.addEventListener("mousedown", () => { if (document.activeElement === input && !(open && open.anchor === input)) setTimeout(() => show(true), 0); });
    input.addEventListener("blur", () => setTimeout(() => { if (open && open.anchor === input) closeDrop(); }, 0));
  }

  // ── 숫자 증감 버튼(<span class="num"><button data-step>…<input type=number>…) ──
  document.addEventListener("click", (e) => {
    const b = e.target.closest(".num [data-step]");
    if (!b) return;
    const inp = b.parentElement.querySelector("input[type=number]");
    if (!inp || inp.disabled) return;
    const before = inp.value;
    Number(b.dataset.step) > 0 ? inp.stepUp() : inp.stepDown();
    if (inp.value !== before) inp.dispatchEvent(new Event("change", { bubbles: true }));
  });

  // ── 세그먼트(여럿 중 하나 고르기) — <div class="seg"><button class="bare" data-value>…</button>…</div> ──
  // 손잡이(.thumb)가 고른 칸 밑으로 미끄러진다. 칸 수·고른 번호는 CSS 변수(--n·--sel)로 넘긴다.
  //   const seg = LVControls.segmented(el, (value) => …)   — 누른 칸(이미 고른 칸·흐린 칸 제외)
  //   seg.set(value, { animate })  · seg.enable(value, on)
  function segmented(root, onPick) {
    if (!root.querySelector(".thumb")) root.insertAdjacentHTML("afterbegin", '<span class="thumb" aria-hidden="true"></span>');
    const btns = () => [...root.querySelectorAll("button[data-value]")];
    root.setAttribute("role", "tablist");
    root.style.setProperty("--n", btns().length);
    root.addEventListener("click", (e) => {
      const b = e.target.closest("button[data-value]");
      if (b && !b.disabled && !b.classList.contains("on")) onPick?.(b.dataset.value);
    });
    return {
      set(value, { animate = true } = {}) {
        if (!animate) root.classList.add("noanim"); // 열 때는 미끄러지지 않고 제자리
        const list = btns();
        root.style.setProperty("--n", list.length);
        root.style.setProperty("--sel", Math.max(0, list.findIndex((b) => b.dataset.value === value)));
        for (const b of list) {
          b.dataset.label = b.textContent.trim(); // 굵은 글자 너비를 미리 잡아 둔다(CSS ::after) — 언어를 바꿔도 맞게 매번
          const on = b.dataset.value === value;
          b.classList.toggle("on", on);
          b.setAttribute("role", "tab");
          b.setAttribute("aria-selected", on);
        }
        if (!animate) requestAnimationFrame(() => requestAnimationFrame(() => root.classList.remove("noanim")));
      },
      enable(value, on) {
        const b = btns().find((x) => x.dataset.value === value);
        if (b) b.disabled = !on;
      },
    };
  }

  // ── 파일 목록 — 파일은 이름(확장자 포함)·크기, 폴더는 이름·파일 수·크기(상대 경로의 첫 조각으로 묶는다) ──
  //   LVControls.fileList(box, [{rel, size}…])   — box 에 class="flist" 를 붙여 쓴다
  const IC_FILE = '<svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M4 1.5h5.5L12.5 4.5v10h-8.5z"/><path d="M9.5 1.5v3h3"/></svg>';
  const IC_DIR = '<svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M2 3.5h4l1.5 1.5H14v7.5H2z"/></svg>';
  const fmtSize = (b) => (b < 1024 ? `${b} B` : b < 1048576 ? `${(b / 1024).toFixed(1)} KB` : `${(b / 1048576).toFixed(1)} MB`);
  function fileList(box, items) {
    const groups = new Map(); // 첫 조각 → {dir, n, bytes}
    for (const it of items) {
      const [head, ...rest] = String(it.rel).split("/");
      const g = groups.get(head) || { dir: rest.length > 0, n: 0, bytes: 0 };
      g.n++;
      g.bytes += it.size || 0;
      groups.set(head, g);
    }
    box.classList.add("flist");
    box.innerHTML = [...groups].map(([name, g]) => `<div class="fl">${g.dir ? IC_DIR : IC_FILE}<span class="nm">${escH(name)}</span><span class="sz">${g.dir ? escH(tx("파일 {n}개", { n: g.n })) + " · " : ""}${fmtSize(g.bytes)}</span></div>`).join("");
    box.title = items.map((i) => `${i.rel}  ${fmtSize(i.size || 0)}`).join("\n");
  }

  // ── 양식 — 선언(schema)으로 입력칸을 그린다. 플러그인 설정 창이 쓴다(docs/plugins.md "설정").
  //   const f = LVControls.form(box, schema, values, { pickFolder })   — box 에 class="pform" 을 붙여 쓴다
  //   f.values() → {key: 값}  · f.set(values)
  //   schema 항목: {key, type: string|bool|integer|choice|folder, title, description?, placeholder?, min?, max?, maxLength?, choices?: [{value, title}]}
  //   보이기만 하는 항목: text(값이 있으면 값, 없으면 title) · progress(값 0~max, 기본 100) — values() 에 안 들어간다
  //   f.set(일부 값) 은 준 key 만 바꾼다 · f.disable(on) 입력 잠금
  //   글자(title 등)는 문자열 또는 {ko, en} — 화면 언어로 고른다
  const pickText = (t) => {
    if (t == null || typeof t === "string") return t || "";
    const lang = I18N.lang || "ko";
    return t[lang] ?? t.en ?? t.ko ?? Object.values(t)[0] ?? "";
  };
  const IC_FOLDER = IC_DIR;
  function form(box, schema, values = {}, opts = {}) {
    box.classList.add("pform");
    box.innerHTML = schema.map((d, i) => {
      const id = `pf-${i}-${Math.random().toString(36).slice(2, 7)}`;
      const ttl = escH(pickText(d.title)), desc = d.description ? `<small class="pf-d">${escH(pickText(d.description))}</small>` : "";
      const ph = d.placeholder ? ` placeholder="${escH(pickText(d.placeholder))}"` : "";
      let ctl;
      if (d.type === "text") return `<div class="pf pf-text" data-key="${escH(d.key)}"><p class="pf-t">${ttl}</p>${desc}</div>`;
      if (d.type === "progress") return `<div class="pf" data-key="${escH(d.key)}">${ttl ? `<label>${ttl}</label>` : ""}<progress max="${d.max > 0 ? d.max : 100}" value="0"></progress>${desc}</div>`;
      if (d.type === "bool") return `<div class="pf pf-bool" data-key="${escH(d.key)}"><label for="${id}"><input type="checkbox" class="sw" role="switch" id="${id}"> ${ttl}</label>${desc}</div>`;
      if (d.type === "integer") ctl = `<span class="num"><button type="button" data-step="-1" tabindex="-1">−</button><input type="number" id="${id}" step="1"${d.min != null ? ` min="${d.min}"` : ""}${d.max != null ? ` max="${d.max}"` : ""}><button type="button" data-step="1" tabindex="-1">+</button></span>`;
      else if (d.type === "choice") ctl = `<select id="${id}">${(d.choices || []).map((c) => `<option value="${escH(c.value)}">${escH(pickText(c.title))}</option>`).join("")}</select>`;
      else if (d.type === "folder") ctl = `<div class="pf-row"><input type="text" id="${id}" spellcheck="false"${ph}><button type="button" class="bare ib" data-pick title="${escH(tx("폴더 고르기…"))}">${IC_FOLDER}</button></div>`;
      else ctl = `<input type="text" id="${id}" spellcheck="false"${d.maxLength ? ` maxlength="${d.maxLength}"` : ""}${ph}>`;
      return `<div class="pf" data-key="${escH(d.key)}"><label for="${id}">${ttl}</label>${ctl}${desc}</div>`;
    }).join("");
    const field = (d) => box.querySelector(`.pf[data-key="${CSS.escape(d.key)}"]`);
    const input = (d) => field(d)?.querySelector("input,select,progress,.pf-t");
    const shown = (d) => d.type === "text" || d.type === "progress";
    box.querySelectorAll("[data-pick]").forEach((b) => b.addEventListener("click", async () => {
      const inp = b.parentElement.querySelector("input");
      const p = await (opts.pickFolder ? opts.pickFolder(inp.value) : window.__TAURI__.dialog.open({ directory: true, defaultPath: inp.value || undefined }));
      if (p) { inp.value = p; inp.dispatchEvent(new Event("change", { bubbles: true })); }
    }));
    const api = {
      // 준 key 만 바꾼다(갱신) — 글 항목은 값이 없으면 title
      set(vals) {
        for (const d of schema) {
          const el = input(d);
          if (!el || !(d.key in vals)) continue;
          const v = vals[d.key];
          if (d.type === "bool") el.checked = !!v;
          else if (d.type === "text") el.textContent = v ?? pickText(d.title);
          else if (d.type === "progress") el.value = Number(v) || 0;
          else el.value = v ?? "";
        }
      },
      // 입력·단추를 잠그거나 푼다(작업 중)
      disable(on) {
        box.querySelectorAll("input,select,button,.dd").forEach((el) => { el.disabled = on; el.classList?.toggle("dis", on); });
      },
      values() {
        const out = {};
        for (const d of schema) {
          const el = input(d);
          if (!el || shown(d)) continue;
          if (d.type === "bool") out[d.key] = el.checked;
          else if (d.type === "integer") out[d.key] = el.value.trim() === "" ? null : Number(el.value);
          else out[d.key] = el.value;
        }
        return out;
      },
    };
    api.set(values);
    return api;
  }

  // 새로 그려지는 <select> 도 자동으로 바꾼다(설정 탭 등)
  const scan = (root) => root.querySelectorAll?.("select:not([data-dd])").forEach(enhanceSelect);
  scan(document);
  new MutationObserver((ms) => {
    for (const m of ms) for (const n of m.addedNodes) if (n.nodeType === 1) (n.tagName === "SELECT" ? enhanceSelect(n) : scan(n));
  }).observe(document.body, { childList: true, subtree: true });

  return { closeDrop, attachSuggest, isOpen: () => !!open, segmented, fileList, form, text: pickText };
})();
