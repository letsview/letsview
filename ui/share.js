// LetsView 공유 창 — share 인터페이스(docs/plugins.md)의 화면 쪽. 플러그인은 LVPlugins 로만 부른다.
//
//   LVShare.open(doc, id?) 문서 하나(+ 딸린 그림)를 보낼 곳을 골라 보낸다(id = 제공자 — 없으면 지난번 것)
//   LVShare.available() 공유 제공자가 있는지(메뉴 감추기용, 플러그인 목록이 바뀌면 다시 센다)
//   문서 머리의 공유 버튼(#btn-share): 제공자가 있을 때만 보이고, 누르면 제공자를 아이콘과 함께 펼친다
//
// 흐름: 제공자(머리 버튼에서 고른 것·지난번 것) → discover.start → targets(바뀌면 share/targets.changed) → 보내기(share_send, 묶음은 본체가 만든다)
//       → share/progress … share/done. 창을 닫으면 discover.stop, 보내는 중이면 취소.
// app.js 의 tx·esc·size·toast·tMsg·invoke 를 쓴다(app.js 뒤에 불러온다).
const LVShare = (() => {
  const LAST = "lv.shareProvider";
  let providers = [];
  let st = null; // 열린 창 상태 {doc, id, targets, sel, transfer, total}

  const el = (id) => document.getElementById(id);
  const remember = { get: () => { try { return localStorage.getItem(LAST); } catch { return null; } }, set: (v) => { try { localStorage.setItem(LAST, v); } catch {} } };

  async function refreshProviders() {
    providers = await LVPlugins.providers("share");
    el("btn-share").hidden = !providers.length;
    return providers;
  }
  refreshProviders();
  LVPlugins.onChanged(() => refreshProviders());

  const msg = (text, err) => { const m = el("sh-msg"); m.textContent = text || ""; m.className = err ? "err" : "note"; };

  function renderTargets() {
    const box = el("sh-targets");
    if (!st.targets.length) {
      box.innerHTML = `<p class="note">${tx("받을 곳을 찾는 중…")}</p>`;
      return;
    }
    box.innerHTML = st.targets.map((t, i) => `<button type="button" class="sh-t${i === st.sel ? " on" : ""}" data-i="${i}" role="option" aria-selected="${i === st.sel}">
      <b>${esc(t.name)}</b>${t.detail ? `<small>${esc(tilde(t.detail))}</small>` : ""}</button>`).join("");
    el("sh-send").disabled = st.sel < 0 || !!st.transfer;
  }

  async function loadTargets() {
    try {
      const list = await LVPlugins.call("share", st.id, "targets");
      if (!st) return;
      const prev = st.targets[st.sel]?.id;
      st.targets = Array.isArray(list) ? list : [];
      st.sel = Math.max(0, st.targets.findIndex((t) => t.id === prev));
      if (!st.targets.length) st.sel = -1;
      renderTargets();
    } catch (e) {
      msg(tMsg(String(e)), true);
    }
  }

  async function useProvider(id) {
    if (st.id && st.id !== id) LVPlugins.call("share", st.id, "discover.stop").catch(() => {});
    st.id = id;
    st.targets = [];
    st.sel = -1;
    remember.set(id);
    renderTargets();
    msg("");
    try { await LVPlugins.call("share", id, "discover.start"); } catch (e) { msg(tMsg(String(e)), true); return; }
    loadTargets();
  }

  async function send() {
    const t = st.targets[st.sel];
    if (!t || st.transfer) return;
    let value = null;
    if (t.ask === "directory") {
      value = await window.__TAURI__.dialog.open({ directory: true });
      if (!value) return;
    }
    msg("");
    // 플러그인은 transferId 를 돌려주기 전에 알림(대기·진행·끝)을 보낼 수 있다 — 그동안 온 알림은 모아 두었다가 다시 처리
    st.early = [];
    try {
      const r = await invoke("share_send", { id: st.id, target: t.id, value, path: st.doc.path, note: null });
      if (!st) return;
      st.transfer = r.transferId;
      st.total = r.totalBytes || st.bytes;
      el("sh-prog").hidden = false;
      el("sh-bar").value = 0;
      el("sh-pmsg").textContent = "";
      el("sh-close").textContent = tx("보내기 취소");
      renderTargets();
      const early = st.early.filter(([, p]) => p?.transferId === st.transfer);
      st.early = null;
      for (const [kind, p] of early) (kind === "done" ? onDone : onProgress)(p);
    } catch (e) {
      if (st) st.early = null;
      msg(tMsg(String(e)), true);
    }
  }
  // 보내기 요청 중이면 모아 두고 true
  const parked = (kind, p) => (st?.early ? (st.early.push([kind, p]), true) : false);

  function finish() {
    st.transfer = null;
    el("sh-close").textContent = tx("닫기");
    renderTargets();
  }

  LVPlugins.on("share/targets.changed", (_p, plugin) => { if (st && plugin === st.id) loadTargets(); });
  LVPlugins.on("share/progress", (p) => parked("progress", p) || onProgress(p));
  LVPlugins.on("share/done", (p) => parked("done", p) || onDone(p));
  function onProgress(p) {
    if (!st || p?.transferId !== st.transfer) return;
    if (p.waiting) { // 받는 쪽이 수락하기 전 — 막대는 진행 모름(값 없음)
      el("sh-bar").removeAttribute("value");
      el("sh-pmsg").textContent = tx("받는 쪽이 수락하기를 기다리는 중…");
      return;
    }
    const total = p.totalBytes || st.total || 1;
    el("sh-bar").value = Math.min(1, p.sentBytes / total);
    el("sh-pmsg").textContent = `${size(p.sentBytes)} / ${size(total)}${p.file ? " · " + p.file : ""}`;
  }
  function onDone(p) {
    if (!st || p?.transferId !== st.transfer) return;
    finish();
    if (p.ok) {
      const part = p.offered && p.accepted < p.offered ? " " + tx("(받은 파일 {a}/{o})", { a: p.accepted, o: p.offered }) : "";
      toast((p.dest ? tx("보냈습니다: {p}", { p: tilde(p.dest) }) : tx("보냈습니다")) + part);
      close();
    } else if (p.cancelled) {
      el("sh-prog").hidden = true;
      msg(tx("보내기를 취소했습니다"));
    } else if (p.declined) {
      el("sh-prog").hidden = true;
      msg(tx("받는 쪽이 거절했습니다"), true);
    } else {
      el("sh-prog").hidden = true;
      msg(tMsg(String(p.error || tx("보내지 못했습니다"))), true);
    }
  }

  function close() {
    if (!st) return;
    if (st.transfer) LVPlugins.call("share", st.id, "cancel", { transferId: st.transfer }).catch(() => {});
    LVPlugins.call("share", st.id, "discover.stop").catch(() => {});
    st = null;
    el("dlg-share").close();
  }

  // 창 안의 조작
  el("sh-targets").addEventListener("click", (e) => {
    const b = e.target.closest(".sh-t");
    if (!b || st.transfer) return;
    st.sel = Number(b.dataset.i);
    renderTargets();
  });
  el("sh-targets").addEventListener("dblclick", (e) => { if (e.target.closest(".sh-t")) send(); });
  el("sh-targets").addEventListener("keydown", (e) => {
    if (!st || st.transfer || !st.targets.length) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      st.sel = (st.sel + (e.key === "ArrowDown" ? 1 : -1) + st.targets.length) % st.targets.length;
      renderTargets();
      el("sh-targets").querySelector(".sh-t.on")?.focus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      send();
    }
  });
  el("sh-send").addEventListener("click", send);
  el("sh-close").addEventListener("click", () => {
    if (st?.transfer) LVPlugins.call("share", st.id, "cancel", { transferId: st.transfer }).catch((e) => msg(tMsg(String(e)), true));
    else close();
  });
  el("dlg-share").addEventListener("cancel", (e) => { e.preventDefault(); el("sh-close").click(); }); // Esc = 닫기(보내는 중이면 취소)

  // 문서 머리 '공유 ▾' — 버튼 아래에 제공자(아이콘·이름)를 펼친다(다시 누르면 닫기). openCtx·activeTab 은 app.js
  el("btn-share").addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    if (ctxItems) return closeCtx();
    const t = activeTab();
    if (!t || t.special || t.gone || !providers.length) return;
    const r = el("btn-share").getBoundingClientRect();
    openCtx(r.left, r.bottom + 3, providers.map((p) => [p.name, "", () => open(t.doc, p.id), false, undefined, p.icon]));
  });

  async function open(doc, id) {
    if (!doc?.path) return;
    if (!(await refreshProviders()).length) return toast(tx("공유 플러그인이 없습니다 — 설정의 플러그인에서 켭니다"));
    let bundle;
    try { bundle = await invoke("share_bundle", { path: doc.path }); } catch (e) { return toast(String(e)); }
    st = { doc, id: null, targets: [], sel: -1, transfer: null, total: 0, bytes: bundle.totalBytes };
    el("sh-title").textContent = tx("공유 — {t}", { t: doc.title || LVPath.base(doc.path) });
    const extra = bundle.items.length - 1;
    el("sh-files").textContent = (extra ? tx("문서 1개 + 딸린 파일 {n}개", { n: extra }) : tx("문서 1개")) + " · " + size(bundle.totalBytes);
    el("sh-files").title = bundle.items.map((i) => `${i.rel}  ${size(i.size)}`).join("\n");
    // 보낼 플러그인: 문서 머리 공유 버튼에서 고른 것 → 지난번 것 → 첫 번째(창 안에서는 고르지 않는다)
    const want = id || remember.get();
    const pid = providers.some((p) => p.id === want) ? want : providers[0].id;
    el("sh-prog").hidden = true;
    el("sh-close").textContent = tx("닫기");
    el("sh-send").disabled = true;
    el("dlg-share").showModal();
    await useProvider(pid);
    el("sh-targets").querySelector(".sh-t.on")?.focus();
  }

  return { open, available: () => providers.length > 0 };
})();
