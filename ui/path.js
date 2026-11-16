// 경로 — 절대 경로는 OS 고유 형식 그대로 다루고(구분자·홈은 백엔드 platform_info 로 받는다),
// 문서 폴더 기준 상대 경로(doc.rel)는 항상 '/' 다. rdoc:// 주소 ↔ 경로 규칙은
// src-tauri/src/platform/paths.rs(to_url_path·from_url_path)와 같다.
// 리눅스·macOS: /home/a/b.md ↔ rdoc://localhost/home/a/b.md
// Windows:      C:\Users\a\b.md ↔ http://rdoc.localhost/C:/Users/a/b.md, \\srv\share\x ↔ http://rdoc.localhost//srv/share/x
//               (Tauri 는 Windows 에서 사용자 프로토콜을 http://<이름>.localhost 로 연다)
export const LVPath = (() => {
  const info = { os: "linux", sep: "/", home: "" };
  const win = () => info.sep === "\\";
  const lastSep = (p) => (win() ? Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\")) : p.lastIndexOf("/"));
  const trimSep = (p) => (p.length > 1 && /[\\/]$/.test(p) && !/^[A-Za-z]:[\\/]$/.test(p) ? p.slice(0, -1) : p);
  // 이름(마지막 조각) · 확장자 뺀 이름 · 담긴 폴더 · 잇기
  const base = (p) => p.slice(lastSep(p) + 1);
  const stem = (p) => base(p).replace(/\.[^.]+$/, "");
  const dir = (p) => p.slice(0, lastSep(p));
  const join = (d, name) => (/[\\/]$/.test(d) ? d + name : d + info.sep + name);
  // 파일 경로 ↔ 주소의 경로 부분('/' 로 시작, 인코딩 전)
  const toUrlPath = (p) => {
    if (!win()) return p;
    const t = p.replace(/\\/g, "/");
    return t.startsWith("//") ? t : "/" + t;
  };
  const fromUrlPath = (s) => {
    if (!win()) return s;
    const t = /^\/[A-Za-z]:/.test(s) ? s.slice(1) : s;
    return t.replace(/\//g, "\\");
  };
  const enc = (s) => s.split("/").map(encodeURIComponent).join("/");
  // 문서 프로토콜(rdoc)의 출처 — 리눅스·macOS rdoc://localhost, Windows http://rdoc.localhost
  const origin = () => (win() ? "http://rdoc.localhost" : "rdoc://localhost");
  const isDocUrl = (u) => {
    try {
      const x = new URL(u);
      return x.protocol === "rdoc:" || ((x.protocol === "http:" || x.protocol === "https:") && x.hostname === "rdoc.localhost");
    } catch {
      return false;
    }
  };
  // 문서 주소 · 문서가 든 폴더 주소(끝 '/', <base> 용)
  const url = (p) => origin() + enc(toUrlPath(p));
  const dirUrl = (p) => origin() + enc(toUrlPath(p.slice(0, lastSep(p) + 1)));
  // 문서(rdoc) · file:// 주소 → 파일 경로(?·# 는 버린다). 다른 주소면 null
  const fromUrl = (u) => {
    try {
      const x = new URL(u);
      if (x.protocol !== "file:" && !isDocUrl(u)) return null;
      return fromUrlPath(decodeURIComponent(x.pathname));
    } catch {
      return null;
    }
  };
  // p 가 폴더 root 아래인가(Windows 는 대소문자·구분자 무시)
  const norm = (p) => (win() ? p.replace(/\//g, "\\").toLowerCase() : p);
  const under = (p, root) => {
    const r = trimSep(norm(root));
    const q = norm(p);
    return q.startsWith(r + info.sep) || (r.endsWith(info.sep) && q.startsWith(r));
  };
  // root 기준 상대 경로('/' 로). 아래가 아니면 null
  const rel = (p, root) => {
    if (!under(p, root)) return null;
    const r = trimSep(root);
    return p.slice(r.length + (r.endsWith(info.sep) ? 0 : 1)).replace(/\\/g, "/");
  };
  // 보이기용 — 홈 아래면 '~' 로 줄인다
  const tilde = (p) => {
    if (!p || !info.home) return p || "";
    if (norm(p) === norm(info.home)) return "~";
    return under(p, info.home) ? "~" + info.sep + p.slice(trimSep(info.home).length + 1) : p;
  };
  return { info, init: (i) => Object.assign(info, i || {}), base, stem, dir, join, url, dirUrl, isDocUrl, fromUrl, under, rel, tilde };
})();
