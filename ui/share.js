// LetsView 공유 창 — share 인터페이스(docs/plugins.md)의 화면 쪽. 플러그인은 LVPlugins 로만 부른다.
//
//   LVShare.open(doc, id?, mode?) 공유 창 — mode "send"(문서 하나 + 딸린 그림 보내기) | "recv"(받기, 문서 없어도 됨)
//   LVShare.openFor(id?)  파일 메뉴 "공유 ▸"·Ctrl+Shift+S — 문서 탭이면 보내기, 아니면 받기 모드로 연다
//   LVShare.menuEntries() 파일 메뉴 "공유 ▸" 의 하위 항목(플러그인 아이콘·이름)
//   LVShare.available()   공유 제공자가 있는지(메뉴 감추기용, 플러그인 목록이 바뀌면 다시 센다)
//   문서 머리의 공유 버튼(#btn-share): 제공자가 있을 때만 보이고, 누르면 제공자를 아이콘과 함께 펼친다
//
// 받기를 지원하는 제공자(provides share-receive)면 제목 옆에 [보내기|받기]. 받기는 이 창이 받기 모드로 열린 동안만 켜진다
// (share_receive_start ~ stop) — 들어오는 요청은 창 안에서 수락·거절하고, 받은 결과도 창 안에 쌓인다.
//
// 보내기 흐름: discover.start → targets(바뀌면 share/targets.changed) → share_send(묶음은 본체가 만든다)
//       → share/progress … share/done. 창을 닫으면 discover.stop, 보내는 중이면 취소.
// app.js 의 tx·esc·size·toast·tMsg·invoke 를 쓴다(app.js 뒤에 불러온다).
const LVShare = (() => {
  const LAST = "lv.shareProvider";
  let providers = [];
  let st = null; // 열린 창 상태 {doc, id, mode, targets, sel, transfer, total, recv}

  const el = (id) => document.getElementById(id);
  const remember = { get: () => { try { return localStorage.getItem(LAST); } catch { return null; } }, set: (v) => { try { localStorage.setItem(LAST, v); } catch {} } };

  async function refreshProviders() {
    providers = await LVPlugins.providers("share");
    el("btn-share").hidden = !providers.length;
    return providers;
  }
  const canRecv = (p) => !!p?.provides?.includes("share-receive");
  const provider = (id) => providers.find((p) => p.id === id);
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
    if (st.mode === "send") LVPlugins.call("share", st.id, "discover.stop").catch(() => {});
    else stopRecv();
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

  // "LocalSend로"·"메일로"·"슬랙으로" — 한글로 끝나면 받침(ㄹ 빼고)이 있을 때 "으로". 한글이 아니면 "로"(읽는 법을 알 수 없다)
  function josaRo(word) {
    const c = word.trim().slice(-1).charCodeAt(0) - 0xac00;
    if (c < 0 || c > 11171) return "로";
    const jong = c % 28;
    return jong === 0 || jong === 8 ? "로" : "으로";
  }

  // 보낼 것: 파일은 이름(확장자 포함)·크기, 딸린 폴더는 폴더 이름·파일 수·크기 — 묶음의 첫 경로 조각으로 묶는다
  const IC_FILE = '<svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M4 1.5h5.5L12.5 4.5v10h-8.5z"/><path d="M9.5 1.5v3h3"/></svg>';
  const IC_DIR = '<svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M2 3.5h4l1.5 1.5H14v7.5H2z"/></svg>';
  function renderFiles(items, box = el("sh-files")) {
    const groups = new Map(); // 첫 조각 → {dir, n, bytes}
    for (const it of items) {
      const [head, ...rest] = it.rel.split("/");
      const g = groups.get(head) || { dir: rest.length > 0, n: 0, bytes: 0 };
      g.n++;
      g.bytes += it.size;
      groups.set(head, g);
    }
    box.innerHTML = [...groups].map(([name, g]) => `<div class="fl">${g.dir ? IC_DIR : IC_FILE}<span class="nm">${esc(name)}</span><span class="sz">${g.dir ? esc(tx("파일 {n}개", { n: g.n })) + " · " : ""}${size(g.bytes)}</span></div>`).join("");
    box.title = items.map((i) => `${i.rel}  ${size(i.size)}`).join("\n");
  }

  async function open(doc, id, mode = "send") {
    if (!(await refreshProviders()).length) return toast(tx("공유 플러그인이 없습니다 — 설정의 플러그인에서 켭니다"));
    if (!doc?.path) mode = "recv";
    // 제공자: 문서 머리 공유 버튼에서 고른 것 → 지난번 것 → 첫 번째(받기면 받기를 지원하는 것 중에서)
    const pool = mode === "recv" ? providers.filter(canRecv) : providers;
    if (!pool.length) return toast(tx("받기를 지원하는 켜진 플러그인이 없습니다"));
    const want = id || remember.get();
    const pid = pool.some((p) => p.id === want) ? want : pool[0].id;
    const name = provider(pid).name;
    st = { doc: doc?.path ? doc : null, id: pid, mode: null, targets: [], sel: -1, transfer: null, total: 0, bytes: 0, recv: null };
    remember.set(pid);
    el("sh-title").textContent = tx("{p}{ro} 공유", { p: name, ro: josaRo(name) });
    el("sh-mode").hidden = !canRecv(provider(pid));
    el("sh-mode").querySelector('[data-mode="send"]').disabled = !st.doc;
    el("sh-prog").hidden = true;
    el("sh-close").textContent = tx("닫기");
    msg("");
    // 손잡이는 열 때 바로 제자리(미끄러지지 않게) — 그 뒤 바꿀 때만 움직인다
    const seg = el("sh-mode");
    seg.classList.add("noanim");
    seg.dataset.sel = mode === "recv" ? "1" : "0";
    el("dlg-share").showModal();
    requestAnimationFrame(() => requestAnimationFrame(() => seg.classList.remove("noanim")));
    await setMode(mode);
  }

  // 모드 바꾸기 — 들어가는 모드를 먼저 준비하고 나가는 모드를 정리한다(찾기 멈춤·받기 끔).
  // 순서가 거꾸로면 그 사이에 플러그인이 "할 일 없음"으로 보고 네트워크를 내렸다 다시 띄운다
  async function setMode(mode) {
    if (!st || st.mode === mode || st.transfer) return;
    const prev = st.mode;
    const leave = () => {
      if (!st) return;
      if (prev === "send") LVPlugins.call("share", st.id, "discover.stop").catch(() => {});
      if (prev === "recv") stopRecv();
    };
    st.mode = mode;
    el("sh-mode").dataset.sel = mode === "recv" ? "1" : "0"; // 손잡이 위치
    el("sh-mode").querySelectorAll("button").forEach((b) => { b.classList.toggle("on", b.dataset.mode === mode); b.setAttribute("aria-selected", b.dataset.mode === mode); });
    el("sh-send-pane").hidden = mode !== "send";
    el("sh-recv-pane").hidden = mode !== "recv";
    el("sh-send").hidden = mode !== "send";
    msg("");
    if (mode === "send") {
      let bundle;
      try { bundle = await invoke("share_bundle", { path: st.doc.path }); } catch (e) { leave(); return msg(tMsg(String(e)), true); }
      if (!st) return;
      st.bytes = bundle.totalBytes;
      renderFiles(bundle.items);
      el("sh-send").disabled = true;
      await useProvider(st.id);
      leave();
      el("sh-targets").querySelector(".sh-t.on")?.focus();
    } else {
      await startRecv();
      leave();
    }
  }
  el("sh-mode").addEventListener("click", (e) => { const b = e.target.closest("button[data-mode]"); if (b && !b.disabled) setMode(b.dataset.mode); });

  // ── 받기 모드 — 이 창이 받기 모드인 동안만 받는다. 들어오는 요청은 창 안에서 수락(본체가 share://incoming 으로 묻는다) ──
  const queue = []; // 수락을 기다리는 동안 들어온 다른 요청
  let incoming = null; // {reqId, timer}

  async function startRecv(inbox) {
    const name = provider(st.id)?.name || st.id;
    el("rv-dot").classList.remove("on");
    el("rv-me").textContent = tx("받을 준비 중…");
    el("rv-dir").textContent = "";
    el("rv-wait").textContent = tx("다른 기기의 {p}에서 이 PC 를 골라 보내면 여기에 나타납니다", { p: name });
    el("rv-req").hidden = true;
    el("rv-log").innerHTML = "";
    const id = st.id; // 기다리는 동안 창이 닫히거나 모드가 바뀌어도 끌 대상을 안다
    try {
      const r = await invoke("share_receive_start", { id, inbox: inbox || null });
      if (!st || st.mode !== "recv" || st.id !== id) return invoke("share_receive_stop", { id }).catch(() => {});
      st.recv = r;
      el("rv-dot").classList.add("on");
      el("rv-me").innerHTML = tx("이 PC: <b>{a}</b> — 받을 준비 됨", { a: esc(r.alias || "?") });
      el("rv-dir").textContent = tx("저장 위치: {p}", { p: tilde(String(r.dir)) });
    } catch (e) {
      el("rv-me").textContent = tx("받기를 시작하지 못했습니다");
      msg(tMsg(String(e)), true);
    }
  }
  function stopRecv() {
    if (!st) return;
    for (const q of queue.splice(0)) invoke("share_incoming_answer", { reqId: q.reqId, accept: false }).catch(() => {});
    if (incoming) answer(false);
    invoke("share_receive_stop", { id: st.id }).catch(uiLog);
    st.recv = null;
  }
  el("rv-change").addEventListener("click", async () => {
    if (!st || st.mode !== "recv") return;
    const p = await window.__TAURI__.dialog.open({ directory: true, defaultPath: st.recv?.dir });
    if (p) startRecv(p);
  });

  window.__TAURI__.event.listen("share://incoming", (e) => {
    const q = e.payload;
    if (!st || st.mode !== "recv" || q.plugin !== st.id) return invoke("share_incoming_answer", { reqId: q.reqId, accept: false }).catch(() => {});
    queue.push(q);
    if (!incoming) nextIncoming();
  });
  function nextIncoming() {
    const q = queue.shift();
    if (!q) { el("rv-req").hidden = true; el("rv-wait").hidden = false; return; }
    const ends = Date.now() + (q.waitSecs || 55) * 1000 - 1500; // 본체보다 조금 먼저 닫는다
    const from = q.from || {};
    el("rv-from").innerHTML = tx("<b>{a}</b> 이(가) 보내려 합니다", { a: esc(from.alias || "?") }) + ` <small>${esc([from.model, from.host].filter(Boolean).join(" · "))}</small>`;
    renderFiles(q.items || [], el("rv-files"));
    el("rv-dest").textContent = tx("저장 위치: {p}", { p: tilde(String(q.dir || "")) });
    const skip = q.skipped || [];
    el("rv-skip").hidden = !skip.length;
    el("rv-skip").textContent = skip.length ? tx("폴더 밖을 가리키는 이름이라 받지 않음: {n}", { n: skip.join(", ") }) : "";
    const tick = () => {
      const left = Math.max(0, Math.round((ends - Date.now()) / 1000));
      el("rv-left").textContent = tx("{s}초 뒤 거절", { s: left });
      if (left <= 0) answer(false);
    };
    incoming = { reqId: q.reqId, timer: setInterval(tick, 500) };
    tick();
    el("rv-wait").hidden = true;
    el("rv-req").hidden = false;
    el("rv-yes").focus();
  }
  function answer(accept) {
    if (!incoming) return;
    clearInterval(incoming.timer);
    invoke("share_incoming_answer", { reqId: incoming.reqId, accept }).catch(uiLog);
    incoming = null;
    nextIncoming();
  }
  el("rv-yes").addEventListener("click", () => answer(true));
  el("rv-no").addEventListener("click", () => answer(false));

  // 받은 결과 — 창 안에 한 줄씩 쌓고 알림도
  LVPlugins.on("share/received", (p) => {
    const n = (p.files || []).length, bad = (p.failed || []).length;
    let m;
    if (p.cancelled && !n) m = tx("{a} 이(가) 보내기를 취소했습니다", { a: p.from || "?" });
    else {
      m = tx("받았습니다: 파일 {n}개 — {p}", { n, p: tilde(String(p.dir || "")) });
      if (bad) m += " · " + tx("못 받음 {n}개(이미 있음 등)", { n: bad });
    }
    toast(m);
    if (st?.mode === "recv") el("rv-log").insertAdjacentHTML("afterbegin", `<div>${esc(new Date().toLocaleTimeString(I18N.locale(), { hour: "2-digit", minute: "2-digit" }))} · ${esc(m)}</div>`);
  });

  // 파일 메뉴 "공유 ▸" — 플러그인(아이콘·이름)마다 한 줄. 문서 탭이면 보내기로, 아니면 받기로 연다(받기를 못 하는 것은 흐림)
  const docNow = () => { const t = activeTab(); return t && !t.special && !t.gone ? t.doc : null; };
  const openFor = (id) => open(docNow(), id, "send");
  function menuEntries() {
    const doc = docNow();
    return providers.map((p) => ["share:" + p.id, p.name, "", () => openFor(p.id), !doc && !canRecv(p), p.icon]);
  }

  return { open, openFor, menuEntries, available: () => providers.length > 0 };
})();
