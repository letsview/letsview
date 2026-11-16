// 웹뷰 엔진 차이 — 엔진마다 다르게 동작하는 것을 '특성' 이름으로 모아 둔다.
// 앱 코드는 엔진 이름(WebKitGTK 등)을 보지 않고 LVWebview.has("특성") 만 본다.
// 엔진은 백엔드 platform_info.webview(Tauri 의 OS 별 웹뷰: 리눅스 webkitgtk · macOS wkwebview · Windows webview2).
//
// 엔진과 무관하게 앱이 같은 동작을 하도록 정한 것(특성 아님 — docs/platform.md '웹뷰 엔진 차이'):
// 편집기 되돌리기 기록(format.js history), 직접 그리는 툴팁·선택 목록(controls.js), 초점 테두리 판정(data-input),
// 초점 거두기(focussink), 문서 안 링크·# 이동·가운데 클릭 처리(백엔드 FIND_JS).
export const LVWebview = (() => {
  // 특성 → 그 특성이 있는 엔진들. 확인한 것만 적는다(모르는 엔진은 없음으로 본다 — 우회를 끈 기본 동작).
  const TRAITS = {
    // 입력기 조합 중 다른 곳을 누르면 조합 글자가 지워지고, 확정 글자가 새로 누른 칸으로 새거나 사라진다
    // (WebKitGTK + ibus-hangul, 11-08 확인 — 앱 없는 WebKitGTK 창도 같음) → app.js 'IME' 가 친 자리에 되돌려 넣는다
    imeLosesCompositionOnPointer: ["webkitgtk"],
    // 숨겼던 iframe 을 다시 보이면 스크롤 등 이벤트가 올 때까지 흰 화면으로 남을 때가 있다(WebKitGTK 사용자 보고)
    // → app.js repaintFrame 이 다시 그리기를 재촉한다
    staleHiddenFrame: ["webkitgtk"],
    // 내장 PDF 뷰어가 주소의 #page=N 을 따른다(Chromium 뷰어). WebKitGTK 는 #page·#search 를 무시한다(11-08 확인)
    pdfPageFragment: ["webview2"],
  };
  let engine = "unknown";
  let override = {};
  // 시험용 덮어쓰기: localStorage "lv.webviewTraits" = {"특성": true|false}
  try { override = JSON.parse(localStorage.getItem("lv.webviewTraits") || "{}") || {}; } catch {}
  const has = (name) => (name in override ? !!override[name] : (TRAITS[name] || []).includes(engine));
  return {
    init: (info) => { if (info?.webview) engine = info.webview; },
    engine: () => engine,
    has,
    // 정보 창·진단용: 지금 켜진 특성
    active: () => Object.keys(TRAITS).filter(has),
  };
})();
