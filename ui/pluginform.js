// LetsView 플러그인 양식 — 플러그인이 선언한 양식(본체가 검사한 것)을 공통 양식(LVControls.form)으로 그린다.
// 화면 핸들은 플러그인에 주지 않는다: 열기·바꾸기·닫기는 알림(ui/form.open·ui/update·ui/close)으로 오고,
// 단추를 누르면 본체(plugin_form_action)가 값을 검사해 플러그인에 ui/action 으로 알린다. 설계: docs/plugins.md "양식"
import { tMsg } from "./i18n.js";
import { invoke, toast } from "./util.js";
import { LVControls } from "./controls.js";
import { LVPlugins } from "./plugins.js";
(() => {
  const $ = (id) => document.getElementById(id);
  const escH = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const T = (t) => LVControls.text(t);
  let cur = null; // {plugin, formId, spec, form, busy}

  function hide() {
    const d = $("dlg-pform");
    if (d.open) d.close();
    cur = null;
  }

  function setBusy(on) {
    if (!cur) return;
    cur.busy = on;
    cur.form.disable(on);
    // 작업 중에도 닫는 단추(close)는 누를 수 있다 — 플러그인이 받아 멈춘다
    $("pf-btns").querySelectorAll("button").forEach((b) => { b.disabled = on && b.dataset.close !== "1"; });
  }

  async function act(button) {
    if (!cur) return;
    const { plugin, formId, form } = cur;
    $("pf-err").textContent = "";
    try {
      const closed = await invoke("plugin_form_action", { id: plugin, formId, button, values: form.values() });
      if (closed && cur?.formId === formId) hide();
    } catch (e) {
      $("pf-err").textContent = tMsg(String(e));
      if (button === null) hide(); // 닫기는 실패해도 닫는다(플러그인이 이미 끝났을 때 등)
    }
  }

  LVPlugins.on("ui/form.open", async (p, plugin) => {
    if (cur) hide();
    const spec = p.spec;
    const info = (await LVPlugins.list().catch(() => [])).find((x) => x.id === plugin);
    $("pf-title").innerHTML = (info?.icon ? `<img class="ico s18" src="${escH(info.icon)}" alt=""> ` : "") + escH(T(spec.title));
    $("pf-desc").textContent = spec.description ? T(spec.description) : "";
    $("pf-desc").hidden = !spec.description;
    $("pf-msg").textContent = "";
    $("pf-err").textContent = "";
    const form = LVControls.form($("pf-form"), spec.fields || [], spec.values || {});
    // 단추 순서는 앱의 다른 창과 같게: 나머지 → 주 단추(맨 끝)
    const btns = [...spec.buttons.filter((b) => !b.primary), ...spec.buttons.filter((b) => b.primary)];
    $("pf-btns").innerHTML = btns.map((b) => `<button data-b="${escH(b.id)}"${b.primary ? ' class="pri"' : ""}${b.close ? ' data-close="1"' : ""}>${escH(T(b.title))}</button>`).join("");
    cur = { plugin, formId: p.formId, spec, form, busy: false };
    const d = $("dlg-pform");
    d.oncancel = (e) => { e.preventDefault(); act(null); };
    if (!d.open) d.showModal();
  });

  LVPlugins.on("ui/update", (p, plugin) => {
    if (!cur || cur.plugin !== plugin || cur.formId !== p.formId) return;
    if (p.values) cur.form.set(p.values);
    if ("message" in p) $("pf-msg").textContent = p.message;
    if ("error" in p) $("pf-err").textContent = p.error;
    if ("busy" in p) setBusy(p.busy);
  });

  LVPlugins.on("ui/close", (p, plugin) => {
    if (!cur || cur.plugin !== plugin || cur.formId !== p.formId) return;
    hide();
    if (p.error && typeof toast === "function") toast(tMsg(p.error), 4000);
  });

  $("pf-btns").addEventListener("click", (e) => {
    const b = e.target.closest("button[data-b]");
    if (b && !b.disabled) act(b.dataset.b);
  });
  // 입력칸에서 Enter = 주 단추
  $("dlg-pform").addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || !cur || e.target.tagName === "TEXTAREA" || e.target.tagName === "BUTTON") return;
    const pri = $("pf-btns").querySelector("button.pri:not(:disabled)");
    if (pri) { e.preventDefault(); act(pri.dataset.b); }
  });
})();
