// LetsView 키 입력 — 인터페이스(이 파일)와 구현(app.js)을 나눈다.
//
// 이 파일은 앱 기능을 모른다. 하는 일:
//   · 키 이벤트 → "Ctrl+Shift+W" 같은 단축키 문자열(accelOf)
//   · 범위(scope)별 "단축키 → 동작 이름" 표(bind) — app(메뉴·전역), editor(편집기 안)
//   · 동작 이름 → 구현 함수를 찾아 부르는 길(provide · run)
//   · 전역 keydown·keyup 을 한 곳에서 받아 순서대로 넘기기(install)
//   · 키보드·마우스 중 무엇으로 움직이는지 판정(초점 테두리용, data-input)
// 구현(무엇을 할지)은 app.js 가 provide 로 넣는다. 동작 함수가 false 를 돌려주면 "해당 없음" — 키는 원래대로 간다.
export const LVKeys = (() => {
  // ── 단축키 문자열 ──
  // 이벤트 또는 { key, ctrl, shift, alt } → "Ctrl+Alt+Shift+K". 글자 하나는 대문자, Shift 가 바꾼 기호는 원래 키로(Ctrl++ = Ctrl+=)
  function norm(e) {
    return "ctrlKey" in e ? { key: e.key, ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey, alt: e.altKey } : e;
  }
  function accelOf(e) {
    const k = norm(e);
    let key = k.key || "";
    if (key.length === 1) key = key.toUpperCase();
    if (key === "+") key = "=";
    if (key === "_") key = "-";
    if (key === "<") key = ",";
    return [k.ctrl && "Ctrl", k.alt && "Alt", k.shift && "Shift", key].filter(Boolean).join("+");
  }

  // ── 범위별 표와 구현 ──
  const maps = { app: new Map(), editor: new Map() };
  const impls = {}; // scope → (동작 이름, ctx, 이벤트) => false 면 해당 없음
  function bind(scope, accel, action) {
    (maps[scope] ||= new Map()).set(accel, action);
  }
  function unbind(scope, accel) {
    maps[scope]?.delete(accel);
  }
  // 그 범위에 이미 잡힌 단축키인지(플러그인 단축키가 본체 단축키를 덮지 않게)
  function has(scope, accel) {
    return !!maps[scope]?.has(accel);
  }
  // 그 범위의 [단축키, 동작 이름] 목록(묶은 순서) — 단축키 표(F1)용
  function list(scope) {
    return [...(maps[scope] || [])];
  }
  function provide(scope, impl) {
    impls[scope] = impl;
  }
  // 표에 있고 구현이 받아들이면 true(호출한 쪽이 기본 동작을 막는다)
  function run(scope, e, ctx) {
    const action = maps[scope]?.get(accelOf(e));
    if (!action || !impls[scope]) return false;
    return impls[scope](action, ctx, e) !== false;
  }

  // 편집기 기본 표 — 엔진과 무관하게 앱이 맡는 키
  [
    ["Ctrl+Z", "undo"], ["Ctrl+Y", "redo"], ["Ctrl+Shift+Z", "redo"], // 되돌리기 기록(format.js history) — 서식 한 번 = 한 단계
    ["Ctrl+B", "bold"], ["Ctrl+I", "italic"], // 앱 단축키(Ctrl+B 목록 보이기)보다 먼저
    ["Tab", "indent"], ["Shift+Tab", "indent"], // 탭 문자 대신 공백(설정 tab_size)
    ["`", "wrapCode"], // 마크다운에서 고른 글자를 코드로 감싸기(고른 것이 없으면 해당 없음)
  ].forEach(([a, n]) => bind("editor", a, n));

  // ── 전역 키 받기 ──
  // hooks: before(e) → true 면 먹음(열린 메뉴·문맥 메뉴 키 등) · editorAt(초점 요소) → 편집기 ctx 또는 null ·
  //        after(e) → 단축키가 아닌 키(/·Esc 등) · altAlone() → Alt 만 눌렀다 뗌
  function install(hooks) {
    let altAlone = false;
    const eat = (e) => { e.preventDefault(); e.stopPropagation(); };
    document.addEventListener("keydown", (e) => {
      if (hooks.before?.(e)) return eat(e);
      altAlone = e.key === "Alt";
      const ectx = hooks.editorAt?.(document.activeElement);
      if (ectx && run("editor", e, ectx)) return eat(e);
      const k = norm(e);
      if ((k.ctrl || k.alt || /^F\d+$/.test(e.key)) && run("app", e)) return eat(e);
      hooks.after?.(e);
    }, true);
    document.addEventListener("keyup", (e) => {
      if (e.key === "Alt" && altAlone) { altAlone = false; hooks.altAlone?.(); }
    });
  }

  // ── 입력 방식(초점 테두리) ──
  // 초점 테두리는 키보드로 옮겨 다닐 때만 — 마우스로 누른 버튼, 대화상자를 닫아 초점이 돌아온 버튼에는 그리지 않는다
  // (:focus-visible 판정이 엔진마다 다르다 — WebKit 은 Esc·Enter 로 닫은 뒤 돌아온 초점을 키보드 초점으로 본다). 그래서 앱이 직접 판정한다
  document.documentElement.dataset.input = "mouse";
  addEventListener("keydown", (e) => {
    if (e.key === "Tab" || (e.key.startsWith("Arrow") && !e.target.closest?.("input,textarea,select,[contenteditable]"))) document.documentElement.dataset.input = "kbd";
  }, true);
  addEventListener("pointerdown", () => { document.documentElement.dataset.input = "mouse"; }, true);

  return { accelOf, bind, unbind, has, list, provide, run, install };
})();
