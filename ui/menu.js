// LetsView 메뉴 부품 — 메뉴바·문맥 메뉴(오른쪽 클릭·버튼 아래 펼침)·하위 메뉴(▸)를 한 곳에서 그리고 다룬다.
//
// 이 파일은 앱 기능을 모른다(keys.js 와 같은 나눔). 하는 일:
//   · 항목 그리기(이름·아이콘·단축키 표시·▸), 감춘 항목 빼기, 겹친 구분선 정리
//   · 마우스(올림 = 고름·잠깐 뒤 하위 메뉴, 누름 = 실행), 키보드(↑↓ 고름·→← 하위/옆 메뉴·Enter·Esc)
//   · 바깥 누름·창 크기 바뀜이면 닫기. 바깥 누름은 닫기만 한다 — 투명한 막(back)이 받아 아래 항목·문서(iframe)에 닿지 않는다
// 앱은 항목(무엇을 할지)과 메뉴바 목록만 넘긴다.
//
// 항목: "-"(구분선) 또는 객체
//   { label: 보일 이름(번역된 글), accel?: 단축키 표시, run?: 실행 함수, disabled?: 흐림, hidden?: 뺌,
//     children?: 하위 항목 배열 또는 그것(이나 그 Promise)을 돌려주는 함수(열 때마다), icon?: 그림 주소 }
export const LVMenu = (() => {
  const $ = (id) => document.getElementById(id);
  const esc = (s) => String(s ?? "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const cfg = { beforeOpen: () => {} };
  let els = null; // { bar, barPop, ctxPop, subPop }
  let back = null; // 메뉴가 열린 동안 제목줄(메뉴바·창 단추) 아래를 덮는 투명한 막
  let root = null; // 열린 첫 단계 { el, items, sel, bar: 메뉴바 번호 | -1 }
  let sub = null; // 열린 하위 메뉴 { items, sel, row }
  let subTimer = null;
  let waiting = null; // 하위 항목을 기다리는 줄 — 그 사이 다른 줄로 가거나 닫으면 버린다
  let barMenus = () => []; // 메뉴바 [{ label, items: () => 항목 }]
  let hot = -1; // 포인터가 올라간 메뉴바 항목(.hot) — CSS :hover 대신. 나가는 신호가 하나라도 오면 푼다

  // ── 항목 ──
  const childrenOf = (it) => (typeof it.children === "function" ? it.children() : it.children) || null;
  const usable = (it) => it && it !== "-" && !it.disabled;
  // 감춘 항목을 빼고, 그 때문에 앞·뒤·겹쳐 남은 구분선을 정리한다
  function tidy(items) {
    const out = [];
    for (const it of items) {
      if (it === "-") { if (out.length && out[out.length - 1] !== "-") out.push(it); }
      else if (it && !it.hidden) out.push(it);
    }
    while (out[out.length - 1] === "-") out.pop();
    return out;
  }
  function render(el, items, sel) {
    el.innerHTML = items.map((it, j) => it === "-" ? `<div class="sep"></div>` :
      `<div class="it2${it.disabled ? " dis" : ""}${j === sel ? " sel" : ""}" data-j="${j}"><span>${it.icon ? `<img class="ico s16" src="${esc(it.icon)}" alt="">` : ""}${esc(it.label)}</span><span class="ac">${it.children ? "▸" : esc(it.accel || "")}</span></div>`).join("");
  }
  // 고를 수 있는 다음 항목(구분선·흐린 항목 건너뜀). 고른 것이 없을 때 ↑ 는 맨 끝부터
  function step(items, from, dir) {
    const n = items.length;
    let j = from < 0 && dir < 0 ? 0 : from;
    for (let c = 0; c < n; c++) {
      j = (j + dir + n) % n;
      if (usable(items[j])) return j;
    }
    return from;
  }
  function mark(el, j) {
    el.querySelectorAll(".it2").forEach((x) => x.classList.toggle("sel", Number(x.dataset.j) === j));
  }
  const rowOf = (el, j) => el.querySelector(`.it2[data-j="${j}"]`);

  // ── 첫 단계 ──
  function selectRoot(j) {
    if (root.sel !== j) waiting = null;
    root.sel = j;
    mark(root.el, j);
  }
  function runItem(it) {
    close();
    it.run?.();
  }
  // 항목을 실행하거나, 하위 항목이 있으면 펼친다(첫 항목 고름)
  function activateRoot(j) {
    const it = root?.items[j];
    if (!usable(it)) return;
    if (it.children) return openSub(rowOf(root.el, j), childrenOf(it), true);
    runItem(it);
  }

  // ── 하위 메뉴 ──
  function openSub(row, items, selFirst) {
    if (!row || !items) return;
    clearTimeout(subTimer);
    closeSub();
    if (items.then) {
      waiting = row;
      items.then((x) => { if (waiting === row && row.isConnected && root) openSub(row, x, selFirst); });
      return;
    }
    items = tidy(items);
    if (!items.length) return;
    const pop = els.subPop;
    render(pop, items, -1);
    pop.hidden = false;
    // 부모 줄 오른쪽에, 자리가 없으면 왼쪽에
    const r = row.getBoundingClientRect(), pr = pop.getBoundingClientRect();
    let x = r.right - 2;
    if (x + pr.width > innerWidth - 4) x = r.left - pr.width + 2;
    pop.style.left = Math.max(4, x) + "px";
    pop.style.top = Math.max(4, Math.min(r.top - 5, innerHeight - pr.height - 4)) + "px";
    sub = { items, sel: -1, row };
    row.classList.add("subopen");
    if (selFirst) selectSub(step(items, -1, 1));
  }
  function closeSub() {
    clearTimeout(subTimer);
    waiting = null;
    if (!sub) return false;
    sub.row.classList.remove("subopen");
    sub = null;
    els.subPop.hidden = true;
    return true;
  }
  function selectSub(j) {
    sub.sel = j;
    mark(els.subPop, j);
  }
  // 부모 줄에 마우스를 올리면 잠깐 뒤 하위 메뉴를 열고, 다른 줄로 옮기면 닫는다
  function hoverSub(row, it) {
    clearTimeout(subTimer);
    if (row && (sub?.row === row || waiting === row)) return;
    if (!row || !it?.children) { closeSub(); return; }
    subTimer = setTimeout(() => openSub(row, childrenOf(it), false), 120);
  }

  // ── 열기·닫기 ──
  function show(el, items, bar) {
    cfg.beforeOpen();
    close();
    root = { el, items: tidy(items), sel: -1, bar };
    render(el, root.items, -1);
    el.hidden = false;
    back.style.top = Math.max(0, els.bar.getBoundingClientRect().bottom) + "px";
    back.hidden = false;
  }
  // 문맥 메뉴 — (x, y) 에 띄우되 창 밖으로 나가지 않게
  function popup(x, y, items) {
    show(els.ctxPop, items, -1);
    const pop = els.ctxPop, r = pop.getBoundingClientRect();
    pop.style.left = Math.max(4, Math.min(x, innerWidth - r.width - 4)) + "px";
    pop.style.top = Math.max(4, Math.min(y, innerHeight - r.height - 4)) + "px";
  }
  // 메뉴바의 i 번째 메뉴(끝을 넘으면 돌아감). sel = 처음 고를 항목(-1 = 없음)
  function openBar(i, sel = -1) {
    const menus = barMenus(), n = menus.length;
    if (!n) return;
    i = (i + n) % n;
    show(els.barPop, menus[i].items(), i);
    renderBar();
    if (sel >= 0) selectRoot(step(root.items, sel - 1, 1));
    const r = els.bar.children[i].getBoundingClientRect();
    els.barPop.style.left = r.left + "px";
    els.barPop.style.top = r.bottom + 2 + "px";
  }
  // 열린 것을 모두 닫는다. 닫은 것이 있으면 true
  function close() {
    closeSub();
    if (!root) return false;
    const wasBar = root.bar >= 0;
    root.el.hidden = back.hidden = true;
    root = null;
    if (wasBar) renderBar();
    return true;
  }
  function renderBar() {
    if (!els) return;
    const open = root ? root.bar : -1;
    els.bar.innerHTML = barMenus().map((m, i) => `<div class="mi${i === open ? " open" : ""}${i === hot ? " hot" : ""}" data-i="${i}">${esc(m.label)}</div>`).join("");
  }

  // ── 키 — 열린 메뉴가 받았으면 true(호출한 쪽이 기본 동작을 막는다). e 는 키 이벤트 또는 { key } ──
  function key(e) {
    if (!root) return false;
    const k = e.key;
    if (sub) {
      if (k === "ArrowDown" || k === "ArrowUp") selectSub(step(sub.items, sub.sel, k === "ArrowDown" ? 1 : -1));
      else if (k === "Enter") { const it = sub.items[sub.sel]; if (usable(it)) runItem(it); }
      else if (k === "ArrowLeft" || k === "Escape") closeSub();
      else if (k === "ArrowRight") {} // 더 들어갈 곳 없음
      else return false;
      return true;
    }
    const cur = root.items[root.sel], bar = root.bar >= 0;
    if (k === "ArrowDown" || k === "ArrowUp") selectRoot(step(root.items, root.sel, k === "ArrowDown" ? 1 : -1));
    else if ((k === "ArrowRight" || k === "Enter") && usable(cur) && cur.children) activateRoot(root.sel);
    else if (k === "Enter") activateRoot(root.sel);
    else if (k === "Escape") close();
    else if (bar && k === "ArrowRight") openBar(root.bar + 1, 0);
    else if (bar && k === "ArrowLeft") openBar(root.bar - 1, 0);
    else return false;
    return true;
  }

  // ── 연결 — 화면 요소와 앱 고리 ──
  // o: { bar, barPop, ctxPop, subPop: 요소, menus: () => [{ label, items: () => 항목 }], beforeOpen?: 열기 전(다른 펼침 닫기·초점 거두기) }
  function init(o) {
    els = { bar: o.bar, barPop: o.barPop, ctxPop: o.ctxPop, subPop: o.subPop };
    barMenus = o.menus;
    if (o.beforeOpen) cfg.beforeOpen = o.beforeOpen;
    for (const el of [els.barPop, els.ctxPop]) {
      el.addEventListener("mouseover", (e) => {
        if (root?.el !== el) return;
        const row = e.target.closest(".it2:not(.dis)");
        const j = row ? Number(row.dataset.j) : -1;
        if (j === root.sel) return;
        selectRoot(j);
        hoverSub(row, root.items[j]);
      });
      el.addEventListener("click", (e) => {
        const row = e.target.closest(".it2");
        if (row && root?.el === el) activateRoot(Number(row.dataset.j));
      });
    }
    els.subPop.addEventListener("mouseover", (e) => {
      clearTimeout(subTimer);
      const row = e.target.closest(".it2:not(.dis)");
      if (row && sub) selectSub(Number(row.dataset.j));
    });
    els.subPop.addEventListener("click", (e) => {
      const row = e.target.closest(".it2");
      const it = row && sub?.items[Number(row.dataset.j)];
      if (usable(it)) runItem(it);
    });
    back = document.createElement("div");
    back.className = "menuback";
    back.hidden = true;
    document.body.appendChild(back);
    // 누르는 순간 닫고 막을 걷는다 — 왼쪽 클릭은 여기서 끝나고, 오른쪽 클릭의 contextmenu 는 막 아래로 가서 그 자리의 메뉴가 열린다
    back.addEventListener("mousedown", (e) => { e.preventDefault(); e.stopPropagation(); close(); });
    // 메뉴 안을 눌러도 초점·선택(편집기 글 선택 등)이 그대로 남게, 엔진 오른쪽 메뉴도 띄우지 않게
    for (const el of [els.barPop, els.ctxPop, els.subPop]) {
      el.addEventListener("mousedown", (e) => e.preventDefault());
      el.addEventListener("contextmenu", (e) => e.preventDefault());
    }
    els.bar.addEventListener("mousedown", (e) => {
      const mi = e.target.closest(".mi");
      if (!mi) return;
      e.preventDefault();
      // 메뉴바를 다시 그리면 눌린 요소가 문서에서 떨어져, 아래 '바깥 누름 닫기'가 바깥으로 오인해 바로 닫았다 — 전파를 끊는다
      e.stopPropagation();
      const i = Number(mi.dataset.i);
      if (root?.bar === i) close();
      else openBar(i);
    });
    els.bar.addEventListener("mouseover", (e) => {
      const mi = e.target.closest(".mi");
      setHot(mi ? Number(mi.dataset.i) : -1);
      if (mi && root && root.bar >= 0 && Number(mi.dataset.i) !== root.bar) openBar(Number(mi.dataset.i));
    });
    document.addEventListener("mousedown", (e) => {
      if (root && !root.el.contains(e.target) && !els.subPop.contains(e.target) && !(root.bar >= 0 && els.bar.contains(e.target))) close();
    });
    window.addEventListener("resize", () => close());
    // 올림 표시 풀기 — 메뉴바 밖으로(문서 iframe 포함), 창 밖으로, 창이 초점을 잃음, 문서 iframe 안에서 움직임(그 스크립트의 알림)
    els.bar.addEventListener("mouseout", (e) => { if (!els.bar.contains(e.relatedTarget)) setHot(-1); });
    document.documentElement.addEventListener("mouseleave", () => setHot(-1));
    document.addEventListener("mousemove", (e) => { if (hot >= 0 && !els.bar.contains(e.target)) setHot(-1); }, { passive: true });
    window.addEventListener("blur", () => setHot(-1));
    window.addEventListener("message", (e) => { const d = e.data; if (hot >= 0 && d && (d.lvHover != null || d.lvPress != null || d.lvScrolling || d.lvClick)) setHot(-1); });
    renderBar();
  }
  function setHot(i) {
    if (i === hot) return;
    hot = i;
    els.bar.querySelectorAll(".mi").forEach((x) => x.classList.toggle("hot", Number(x.dataset.i) === i));
  }

  return {
    init, popup, openBar, close, key, renderBar,
    isOpen: () => !!root,
    barOpen: () => (root ? root.bar : -1), // 열린 메뉴바 메뉴 번호, 없으면 -1
  };
})();
