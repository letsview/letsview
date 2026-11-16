// LetsView 화면 공용 도구 — 앱 기능을 모르는 작은 도구만. 모든 화면 파일이 쓴다(ES 모듈 — 필요한 것만 import).
//   $(id) · invoke(명령, 인자) · listen(이벤트, fn) — Tauri
//   uiLog(글) — 화면 오류·진단을 터미널로 · esc(글) — HTML 이스케이프 · size(바이트) — "1.2 KB"
//   store.get/set — localStorage(JSON, 막혀 있으면 조용히 무시) · toast(글, ms) — 아래 알림(백엔드 한국어 메시지도 번역)
//   koCompare(a, b) — 한국어 기준 글 비교(정렬용)
import { tMsg } from "./i18n.js";
export const { invoke } = window.__TAURI__.core;
export const { listen } = window.__TAURI__.event;
export const $ = (id) => document.getElementById(id);
// 화면 오류는 터미널로(개발·진단용)
export const uiLog = (m) => invoke("ui_log", { msg: String(m) }).catch(() => {});
window.addEventListener("error", (e) => uiLog(`오류 ${e.message} @${e.lineno}:${e.colno}`));
window.addEventListener("unhandledrejection", (e) => uiLog(`거부 ${e.reason}`));
export const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
// localeCompare(…, "ko") 와 같은 순서지만 비교할 때마다 로캘을 풀지 않는다(문서 4,500개 정렬 22 → 9 ms, node 측정)
export const koCompare = new Intl.Collator("ko").compare;
export const size = (b) => (b < 1024 ? `${b} B` : b < 1048576 ? `${(b / 1024).toFixed(1)} KB` : `${(b / 1048576).toFixed(1)} MB`);
export const store = {
  get: (k) => { try { return JSON.parse(localStorage.getItem(k)); } catch { return null; } },
  set: (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch {} },
};
export function toast(msg, ms = 1800) {
  const t = $("toast");
  t.textContent = tMsg(msg); // 백엔드 메시지(한국어 원문)도 번역
  t.classList.add("on");
  clearTimeout(toast.h);
  toast.h = setTimeout(() => t.classList.remove("on"), ms);
}
