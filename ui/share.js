// LetsView 공유 창 — share 인터페이스(docs/plugins.md)의 화면 쪽. 플러그인은 LVPlugins 로만 부른다.
//
//   LVShare.open(doc)   문서 하나(+ 딸린 그림)를 보낼 곳을 골라 보낸다
//   LVShare.available() 공유 제공자가 있는지(메뉴 감추기용, 플러그인 목록이 바뀌면 다시 센다)
//
// 흐름: 제공자 고르기 → discover.start → targets(바뀌면 share/targets.changed) → 보내기(share_send, 묶음은 본체가 만든다)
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
    try {
      const r = await invoke("share_send", { id: st.id, target: t.id, value, path: st.doc.path, note: null });
      st.transfer = r.transferId;
      st.total = r.totalBytes || st.bytes;
      el("sh-prog").hidden = false;
      el("sh-bar").value = 0;
      el("sh-pmsg").textContent = "";
      el("sh-close").textContent = tx("보내기 취소");
      renderTargets();
    } catch (e) {
      msg(tMsg(String(e)), true);
    }
  }

  function finish() {
    st.transfer = null;
    el("sh-close").textContent = tx("닫기");
    renderTargets();
  }

  LVPlugins.on("share/targets.changed", (_p, plugin) => { if (st && plugin === st.id) loadTargets(); });
  LVPlugins.on("share/progress", (p) => {
    if (!st || p?.transferId !== st.transfer) return;
    const total = p.totalBytes || st.total || 1;
    el("sh-bar").value = Math.min(1, p.sentBytes / total);
    el("sh-pmsg").textContent = `${size(p.sentBytes)} / ${size(total)}${p.file ? " · " + p.file : ""}`;
  });
  LVPlugins.on("share/done", (p) => {
    if (!st || p?.transferId !== st.transfer) return;
    finish();
    if (p.ok) {
      toast(p.dest ? tx("보냈습니다: {p}", { p: tilde(p.dest) }) : tx("보냈습니다"));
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
  });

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
  el("sh-prov").addEventListener("change", (e) => useProvider(e.target.value));
  el("sh-send").addEventListener("click", send);
  el("sh-close").addEventListener("click", () => {
    if (st?.transfer) LVPlugins.call("share", st.id, "cancel", { transferId: st.transfer }).catch((e) => msg(tMsg(String(e)), true));
    else close();
  });
  el("dlg-share").addEventListener("cancel", (e) => { e.preventDefault(); el("sh-close").click(); }); // Esc = 닫기(보내는 중이면 취소)

  async function open(doc) {
    if (!doc?.path) return;
    if (!(await refreshProviders()).length) return toast(tx("공유 플러그인이 없습니다 — 설정의 플러그인에서 켭니다"));
    let bundle;
    try { bundle = await invoke("share_bundle", { path: doc.path }); } catch (e) { return toast(String(e)); }
    st = { doc, id: null, targets: [], sel: -1, transfer: null, total: 0, bytes: bundle.totalBytes };
    el("sh-title").textContent = tx("공유 — {t}", { t: doc.title || LVPath.base(doc.path) });
    const extra = bundle.items.length - 1;
    el("sh-files").textContent = (extra ? tx("문서 1개 + 딸린 파일 {n}개", { n: extra }) : tx("문서 1개")) + " · " + size(bundle.totalBytes);
    el("sh-files").title = bundle.items.map((i) => `${i.rel}  ${size(i.size)}`).join("\n");
    const sel = el("sh-prov");
    sel.innerHTML = providers.map((p) => `<option value="${esc(p.id)}">${esc(p.name)}</option>`).join("");
    el("sh-prov-row").hidden = providers.length < 2;
    const last = remember.get();
    sel.value = providers.some((p) => p.id === last) ? last : providers[0].id;
    el("sh-prog").hidden = true;
    el("sh-close").textContent = tx("닫기");
    el("sh-send").disabled = true;
    el("dlg-share").showModal();
    await useProvider(sel.value);
    el("sh-targets").querySelector(".sh-t.on")?.focus();
  }

  return { open, available: () => providers.length > 0 };
})();
