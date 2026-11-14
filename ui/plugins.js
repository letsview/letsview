// LetsView 플러그인 — 화면 쪽 인터페이스. 설계: docs/plugins.md
//
// 화면은 플러그인 이름을 모른 채 인터페이스(cap, 예: "share") 단위로 부른다:
//   LVPlugins.providers("share")                    → 그 인터페이스를 제공하는 켜진 플러그인 목록(없으면 [] — 메뉴를 숨긴다)
//   LVPlugins.call("share", id, "targets", params)  → 플러그인의 share/targets 메서드
//   LVPlugins.on("share/progress", (params, id) => …) → 플러그인 알림 받기(돌려받은 함수로 끊는다)
//   LVPlugins.onChanged(fn)                         → 목록·상태가 바뀜(켜고 끔·실행·종료)
// 관리(설정 탭): list · rescan · setEnabled · openDir · settings · setSettings. 표를 그리는 일은 app.js 가 한다.
const LVPlugins = (() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const subs = new Map(); // 알림 메서드 → Set(fn)
  const changed = new Set();

  listen("plugin://event", (e) => {
    const { plugin, method, params } = e.payload || {};
    for (const fn of subs.get(method) || []) {
      try { fn(params, plugin); } catch (err) { console.error(err); }
    }
  });
  listen("plugin://changed", () => {
    for (const fn of changed) {
      try { fn(); } catch (err) { console.error(err); }
    }
  });

  return {
    list: () => invoke("plugins_list"),
    rescan: () => invoke("plugins_rescan"),
    setEnabled: (id, enabled) => invoke("plugin_set_enabled", { id, enabled }),
    openDir: () => invoke("plugins_open_dir"),
    settings: (id) => invoke("plugin_settings_get", { id }), // {schema, values}
    setSettings: (id, values) => invoke("plugin_settings_set", { id, values }), // 빈 객체 = 모두 기본값
    providers: (cap) => invoke("plugin_providers", { cap }).catch(() => []),
    call: (cap, id, method, params = null) => invoke("plugin_call", { cap, id, method: `${cap}/${method}`, params }),
    on(method, fn) {
      if (!subs.has(method)) subs.set(method, new Set());
      subs.get(method).add(fn);
      return () => subs.get(method).delete(fn);
    },
    onChanged(fn) {
      changed.add(fn);
      return () => changed.delete(fn);
    },
  };
})();
