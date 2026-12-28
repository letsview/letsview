//! WebDAV 양방향 동기화 — 문서 폴더 하나를 서버 폴더 하나와 맞춘다.
//!
//! 원칙(문서를 잃지 않게):
//! - 덮어쓰지 않는다: 양쪽이 모두 바뀌면 서버 판을 `이름 (충돌 날짜 시각).확장자` 로 따로 받아 둘 다 남긴다.
//! - 지울 때는 로컬은 휴지통으로, 서버는 DELETE(서버 휴지통이 있으면 거기로).
//! - 처음 맞출 때는 아무것도 지우지 않는다(기억된 상태가 없으면 삭제 판정이 나오지 않는다).
//! - 한 번에 지울 것이 많으면(MANY_DELETES 이상) 멈추고 화면에 묻는다.
//! - 지금 편집 중이고 저장하지 않은 문서는 건너뛴다(화면이 skip 으로 넘긴다).
//!
//! 판정: 파일마다 '지난번 맞춘 상태'(서버 ETag, 로컬 수정 시각·크기)를 기억해 두고 로컬·서버·기억을 세 갈래로 비교한다.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// 한 번에 이만큼 넘게 지우게 되면 멈추고 확인을 받는다
pub const MANY_DELETES: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Base {
    pub etag: String,
    pub mtime: u64,
    pub size: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Local {
    pub mtime: u64,
    pub size: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub etag: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Upload(String),
    Download(String),
    DeleteLocal(String),
    DeleteRemote(String),
    /// 양쪽이 바뀜 — 서버 판을 충돌 사본으로 받고 로컬 판을 올린다
    Conflict(String),
    /// 처음 보는 파일이 양쪽에 다 있음 — 내용이 같으면 기억만, 다르면 충돌
    Compare(String),
    /// 양쪽에서 다 없어짐 — 기억만 지운다
    Forget(String),
}

/// 세 갈래 비교 — 서버 없이 시험할 수 있는 순수 함수
pub fn plan(local: &BTreeMap<String, Local>, remote: &BTreeMap<String, Remote>, base: &BTreeMap<String, Base>, skip: &HashSet<String>) -> Vec<Action> {
    let mut keys: BTreeSet<&String> = local.keys().collect();
    keys.extend(remote.keys());
    keys.extend(base.keys());
    let mut out = Vec::new();
    for k in keys {
        if skip.contains(k) {
            continue;
        }
        let (l, r, b) = (local.get(k), remote.get(k), base.get(k));
        let lchg = |l: &Local| b.map_or(true, |b| b.mtime != l.mtime || b.size != l.size);
        let rchg = |r: &Remote| b.map_or(true, |b| b.etag != r.etag);
        let k = k.clone();
        match (l, r, b) {
            (Some(_), Some(_), None) => out.push(Action::Compare(k)),
            (Some(l), Some(r), Some(_)) => match (lchg(l), rchg(r)) {
                (true, true) => out.push(Action::Conflict(k)),
                (true, false) => out.push(Action::Upload(k)),
                (false, true) => out.push(Action::Download(k)),
                (false, false) => {}
            },
            (Some(_), None, None) => out.push(Action::Upload(k)),
            // 서버에서 지워짐 — 로컬에서 고쳤으면 지운 것보다 고친 것을 살린다
            (Some(l), None, Some(_)) => out.push(if lchg(l) { Action::Upload(k) } else { Action::DeleteLocal(k) }),
            (None, Some(_), None) => out.push(Action::Download(k)),
            (None, Some(r), Some(_)) => out.push(if rchg(r) { Action::Download(k) } else { Action::DeleteRemote(k) }),
            (None, None, Some(_)) => out.push(Action::Forget(k)),
            (None, None, None) => {}
        }
    }
    out
}

pub fn count_deletes(actions: &[Action]) -> usize {
    actions.iter().filter(|a| matches!(a, Action::DeleteLocal(_) | Action::DeleteRemote(_))).count()
}

/// 충돌 사본 이름: `노트.md` → `노트 (충돌 2026-11-08 2031).md`
pub fn conflict_name(rel: &str, stamp: &str) -> String {
    let (dir, name) = rel.rsplit_once('/').map(|(d, n)| (format!("{d}/"), n)).unwrap_or((String::new(), rel));
    let (stem, ext) = name.rsplit_once('.').map(|(s, e)| (s, format!(".{e}"))).unwrap_or((name, String::new()));
    format!("{dir}{stem} (충돌 {stamp}){ext}")
}

// ── WebDAV 클라이언트 ─────────────────────────────────────────────────────

pub struct Dav {
    base: String,      // 끝이 / 인 폴더 주소
    base_path: String, // 주소의 경로 부분(디코드), 끝이 /
    auth: String,
    agent: ureq::Agent,
    made: std::cell::RefCell<HashSet<String>>, // 이번에 확인·생성한 폴더
}

/// ETag 비교용으로 다듬기 — Apache 등은 방금(1 s 안) 바뀐 파일에 약한 표시(W/)를 붙였다가 나중엔 뗀다.
/// 그대로 비교하면 올린 직후 기억한 값과 다음 목록 값이 달라 '서버에서 바뀜'으로 오판해 다시 받았다(11-08)
pub fn norm_etag(e: &str) -> String {
    e.trim().trim_start_matches("W/").trim_start_matches("w/").to_string()
}

fn enc_path(rel: &str) -> String {
    rel.split('/').map(|s| urlencoding::encode(s).into_owned()).collect::<Vec<_>>().join("/")
}

fn err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(401, _) => "서버 인증 실패(사용자·비밀번호 확인)".into(),
        ureq::Error::Status(code, r) => format!("서버 응답 {code} {}", r.status_text()),
        ureq::Error::Transport(t) => format!("서버에 연결하지 못함: {t}"),
    }
}

impl Dav {
    pub fn new(url: &str, user: &str, pass: &str) -> Result<Self, String> {
        let mut base = url.trim().to_string();
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err("서버 주소는 http:// 또는 https:// 로 시작해야 함".into());
        }
        if !base.ends_with('/') {
            base.push('/');
        }
        let after = &base[base.find("://").unwrap() + 3..];
        let path = after.find('/').map(|i| &after[i..]).unwrap_or("/");
        let base_path = urlencoding::decode(path).map(|c| c.into_owned()).unwrap_or_else(|_| path.to_string());
        use base64::Engine;
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}")));
        let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(30)).build();
        Ok(Dav { base, base_path, auth, agent, made: Default::default() })
    }
    fn url(&self, rel: &str) -> String {
        format!("{}{}", self.base, enc_path(rel))
    }
    fn req(&self, method: &str, rel: &str) -> ureq::Request {
        self.agent.request(method, &self.url(rel)).set("Authorization", &self.auth)
    }
    /// PROPFIND 응답 → [(href 디코드 경로, 폴더?, etag, 크기)]
    fn propfind(&self, rel: &str, depth: &str) -> Result<Vec<(String, bool, String, u64)>, String> {
        let body = r#"<?xml version="1.0" encoding="utf-8"?><D:propfind xmlns:D="DAV:"><D:prop><D:resourcetype/><D:getetag/><D:getcontentlength/></D:prop></D:propfind>"#;
        let resp = self.req("PROPFIND", rel).set("Depth", depth).set("Content-Type", "application/xml; charset=utf-8").send_string(body).map_err(err)?;
        // 207(목록)이 아니면 오류 — 리다이렉트·HTML 응답을 빈 목록으로 받아들이면 '서버에서 지워짐'으로 오판해
        // 로컬 파일을 지우게 된다(11-08 시험에서 실제로 발생)
        if resp.status() != 207 {
            return Err(format!("서버 목록 응답이 207 이 아님: {} {}", resp.status(), resp.status_text()));
        }
        let mut xml = String::new();
        resp.into_reader().take(64 * 1024 * 1024).read_to_string(&mut xml).map_err(|e| e.to_string())?;
        Ok(parse_multistatus(&xml))
    }
    /// 서버 폴더 전체를 훑는다(Depth: infinity 를 막는 서버가 많아 한 단계씩). 반환: 상대 경로 → 파일 정보
    pub fn list(&self, keep: &dyn Fn(&str) -> bool) -> Result<BTreeMap<String, Remote>, String> {
        let mut out = BTreeMap::new();
        let mut dirs = vec![String::new()];
        while let Some(d) = dirs.pop() {
            // 폴더는 끝에 / 를 붙여 묻는다(안 붙이면 서버가 리다이렉트로 답함)
            let q = if d.is_empty() { String::new() } else { format!("{d}/") };
            for (href, is_dir, etag, size) in self.propfind(&q, "1")? {
                let Some(rel) = href.strip_prefix(&self.base_path) else { continue };
                let rel = rel.trim_end_matches('/').to_string();
                if rel == d || rel.is_empty() {
                    continue; // 자기 자신
                }
                let name = rel.rsplit('/').next().unwrap_or(&rel);
                if is_dir {
                    self.made.borrow_mut().insert(rel.clone());
                    if keep(&format!("{name}/")) {
                        dirs.push(rel);
                    }
                } else if keep(name) {
                    out.insert(rel, Remote { etag, size });
                }
            }
        }
        Ok(out)
    }
    pub fn check(&self) -> Result<(), String> {
        self.propfind("", "0").map(|_| ())
    }
    /// 서버에 동기화 폴더가 없으면 만든다(첫 동기화)
    pub fn ensure_base(&self) -> Result<(), String> {
        match self.propfind("", "0") {
            Ok(_) => Ok(()),
            Err(e) if e.contains("404") => match self.agent.request("MKCOL", &self.base).set("Authorization", &self.auth).call() {
                Ok(_) | Err(ureq::Error::Status(405, _)) => Ok(()),
                Err(e) => Err(err(e)),
            },
            Err(e) => Err(e),
        }
    }
    pub fn get(&self, rel: &str) -> Result<Vec<u8>, String> {
        let resp = self.req("GET", rel).call().map_err(err)?;
        let mut v = Vec::new();
        resp.into_reader().take(2 * 1024 * 1024 * 1024).read_to_end(&mut v).map_err(|e| e.to_string())?;
        Ok(v)
    }
    fn mkdirs(&self, rel: &str) -> Result<(), String> {
        let parts: Vec<&str> = rel.split('/').collect();
        let mut cur = String::new();
        for p in &parts[..parts.len().saturating_sub(1)] {
            cur = if cur.is_empty() { p.to_string() } else { format!("{cur}/{p}") };
            if self.made.borrow().contains(&cur) {
                continue;
            }
            match self.req("MKCOL", &format!("{cur}/")).call() {
                Ok(_) | Err(ureq::Error::Status(405, _)) => {} // 405 = 이미 있음
                Err(e) => return Err(err(e)),
            }
            self.made.borrow_mut().insert(cur.clone());
        }
        Ok(())
    }
    /// 올리고 새 ETag 를 돌려준다(응답에 없으면 다시 물어본다)
    pub fn put(&self, rel: &str, data: &[u8]) -> Result<String, String> {
        self.mkdirs(rel)?;
        let resp = self.req("PUT", rel).send_bytes(data).map_err(err)?;
        if let Some(e) = resp.header("ETag") {
            return Ok(norm_etag(e));
        }
        self.etag(rel)
    }
    pub fn etag(&self, rel: &str) -> Result<String, String> {
        self.propfind(rel, "0")?.into_iter().find(|x| !x.1).map(|x| x.2).ok_or_else(|| "서버에서 ETag 를 받지 못함".to_string())
    }
    /// 내용과 ETag(서버가 준 그대로). 없으면 None
    fn get_tagged(&self, rel: &str) -> Result<Option<(Vec<u8>, String)>, String> {
        let resp = match self.req("GET", rel).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(404, _)) => return Ok(None),
            Err(e) => return Err(err(e)),
        };
        let etag = resp.header("ETag").unwrap_or("").to_string();
        let mut v = Vec::new();
        resp.into_reader().take(64 * 1024 * 1024).read_to_end(&mut v).map_err(|e| e.to_string())?;
        Ok(Some((v, etag)))
    }
    /// 읽었을 때와 같은 판일 때만 올린다(seen None = 없었음). 그 사이 바뀌었으면 false. ETag 를 안 주는 서버면 그냥 올린다
    fn put_if(&self, rel: &str, data: &[u8], seen: Option<&str>) -> Result<bool, String> {
        let req = self.req("PUT", rel).set("Content-Type", "application/json");
        let req = match seen {
            None => req.set("If-None-Match", "*"),
            Some("") => req,
            Some(e) => req.set("If-Match", e),
        };
        match req.send_bytes(data) {
            Ok(_) => Ok(true),
            Err(ureq::Error::Status(412, _)) => Ok(false),
            Err(e) => Err(err(e)),
        }
    }
    pub fn delete(&self, rel: &str) -> Result<(), String> {
        match self.req("DELETE", rel).call() {
            Ok(_) | Err(ureq::Error::Status(404, _)) => Ok(()),
            Err(e) => Err(err(e)),
        }
    }
}

impl crate::tags::Remote for Dav {
    fn get(&self) -> Result<Option<(Vec<u8>, String)>, String> {
        self.get_tagged(crate::tags::REMOTE_NAME)
    }
    fn put(&self, data: &[u8], seen: Option<&str>) -> Result<bool, String> {
        self.put_if(crate::tags::REMOTE_NAME, data, seen)
    }
}

/// multistatus XML 을 이름공간 접두어와 상관없이 읽는다(`D:`·`lp1:`·`d:` 등 서버마다 다름)
fn parse_multistatus(xml: &str) -> Vec<(String, bool, String, u64)> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    let (mut href, mut is_dir, mut etag, mut size) = (String::new(), false, String::new(), 0u64);
    let mut cur = String::new();
    // 항목마다 200 인 propstat 이 하나라도 있으면 살린다 — 폴더는 크기(getcontentlength)가 없어 서버가 200(나머지)과
    // 404(크기) propstat 을 함께 보내는데, 마지막 상태만 보면 폴더를 통째로 버려 하위 폴더를 못 훑었다(11-08)
    let mut ok = false;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_lowercase();
                match name.as_str() {
                    "response" => {
                        ok = false;
                        href.clear();
                        is_dir = false;
                        etag.clear();
                        size = 0;
                    }
                    "collection" => is_dir = true,
                    _ => {}
                }
                cur = name;
            }
            Ok(Event::Text(t)) => {
                let v = t.unescape().map(|c| c.into_owned()).unwrap_or_default();
                match cur.as_str() {
                    "href" => href.push_str(v.trim()),
                    "getetag" => etag = norm_etag(&v),
                    "getcontentlength" => size = v.trim().parse().unwrap_or(0),
                    "status" => ok |= v.contains(" 200"),
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                if e.local_name().as_ref().eq_ignore_ascii_case(b"response") && ok && !href.is_empty() {
                    // href 는 절대 주소일 수도 경로일 수도 있다 — 경로만 남겨 디코드
                    let path = href.find("://").and_then(|i| href[i + 3..].find('/').map(|j| &href[i + 3 + j..])).unwrap_or(&href);
                    let path = urlencoding::decode(path).map(|c| c.into_owned()).unwrap_or_else(|_| path.to_string());
                    out.push((path, is_dir, etag.clone(), size));
                }
                cur.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

// ── 로컬 ──────────────────────────────────────────────────────────────────

pub fn mtime_of(p: &Path) -> u64 {
    fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// 문서 폴더의 동기화 대상 파일 — keep(이름)이 거르는 규칙(형식·제외 패턴, 폴더는 '이름/')
pub fn list_local(root: &Path, keep: &dyn Fn(&str) -> bool, max_size: u64) -> BTreeMap<String, Local> {
    let mut out = BTreeMap::new();
    let walker = walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !(e.file_type().is_dir() && e.depth() > 0 && !keep(&format!("{}/", e.file_name().to_string_lossy()))));
    for e in walker.flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy();
        if !keep(&name) || name.ends_with(".letsview-tmp") {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if m.len() > max_size {
            continue;
        }
        let rel = e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/");
        out.insert(rel, Local { mtime: mtime_of(e.path()), size: m.len() });
    }
    out
}

/// 임시 파일에 쓰고 바꿔 끼운다(쓰는 도중 끊겨도 원본이 반쯤 덮이지 않게)
fn write_atomic(p: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_file_name(format!(".{}.letsview-tmp", p.file_name().unwrap().to_string_lossy()));
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    fs::rename(&tmp, p).map_err(|e| e.to_string())
}

// ── 한 번 맞추기 ──────────────────────────────────────────────────────────

#[derive(Serialize, Default, Clone, Debug)]
pub struct Report {
    pub uploaded: Vec<String>,
    pub downloaded: Vec<String>,
    pub deleted_local: Vec<String>,
    pub deleted_remote: Vec<String>,
    pub conflicts: Vec<String>,
    pub errors: Vec<String>,
    /// 다른 PC 에서 바꾼 태그를 받았는가
    pub tags: bool,
    /// 끝난 시각(유닉스 초)
    pub at: u64,
}

pub fn state_path(dir: &Path, root: &Path, url: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (root, url).hash(&mut h);
    dir.join(format!("{:016x}.json", h.finish()))
}

pub fn load_state(p: &Path) -> BTreeMap<String, Base> {
    fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn save_state(p: &Path, s: &BTreeMap<String, Base>) {
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = fs::write(p, serde_json::to_string(s).unwrap_or_default());
}

/// 동기화 한 번. force = 많이 지우는 것도 진행, skip = 건너뛸 상대 경로(편집 중 저장 안 된 문서)
pub fn run(
    dav: &Dav,
    root: &Path,
    state_file: &Path,
    keep: &dyn Fn(&str) -> bool,
    max_size: u64,
    skip: &HashSet<String>,
    force: bool,
    stamp: &str,
) -> Result<Report, String> {
    dav.ensure_base()?;
    let remote = dav.list(keep)?;
    let local = list_local(root, keep, max_size);
    let mut base = load_state(state_file);
    let actions = plan(&local, &remote, &base, skip);
    if std::env::var_os("LETSVIEW_SYNC_DEBUG").is_some() {
        eprintln!("[sync] local={:?}\n[sync] remote={:?}\n[sync] base={:?}\n[sync] plan={actions:?}", local.keys().collect::<Vec<_>>(), remote.keys().collect::<Vec<_>>(), base.keys().collect::<Vec<_>>());
    }
    let dels = count_deletes(&actions);
    if dels > MANY_DELETES && !force {
        return Err(format!("MANY_DELETES:{dels}"));
    }
    let mut rep = Report::default();
    let lpath = |rel: &str| root.join(rel);
    let record_local = |rel: &str, etag: String, base: &mut BTreeMap<String, Base>| {
        let p = root.join(rel);
        let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        base.insert(rel.to_string(), Base { etag, mtime: mtime_of(&p), size });
    };
    for a in actions {
        let res: Result<(), String> = (|| {
            match &a {
                Action::Upload(rel) => {
                    let data = fs::read(lpath(rel)).map_err(|e| e.to_string())?;
                    let etag = dav.put(rel, &data)?;
                    record_local(rel, etag, &mut base);
                    rep.uploaded.push(rel.clone());
                }
                Action::Download(rel) => {
                    let data = dav.get(rel)?;
                    crate::note_history(&lpath(rel), "external"); // 덮기 전 내용
                    write_atomic(&lpath(rel), &data)?;
                    crate::note_history(&lpath(rel), "sync");
                    record_local(rel, remote[rel].etag.clone(), &mut base);
                    rep.downloaded.push(rel.clone());
                }
                Action::DeleteLocal(rel) => {
                    crate::note_history(&lpath(rel), "external");
                    trash::delete(lpath(rel)).map_err(|e| format!("휴지통으로 옮기지 못함: {e}"))?;
                    base.remove(rel);
                    rep.deleted_local.push(rel.clone());
                }
                Action::DeleteRemote(rel) => {
                    dav.delete(rel)?;
                    base.remove(rel);
                    rep.deleted_remote.push(rel.clone());
                }
                Action::Compare(rel) | Action::Conflict(rel) => {
                    let theirs = dav.get(rel)?;
                    let mine = fs::read(lpath(rel)).map_err(|e| e.to_string())?;
                    if theirs == mine {
                        record_local(rel, remote[rel].etag.clone(), &mut base);
                        return Ok(());
                    }
                    // 서버 판을 충돌 사본으로 받아 두고(올리기도 함) 로컬 판을 원래 이름으로 올린다 — 둘 다 남는다
                    let copy = conflict_name(rel, stamp);
                    write_atomic(&lpath(&copy), &theirs)?;
                    let e1 = dav.put(&copy, &theirs)?;
                    record_local(&copy, e1, &mut base);
                    let e2 = dav.put(rel, &mine)?;
                    record_local(rel, e2, &mut base);
                    rep.conflicts.push(rel.clone());
                }
                Action::Forget(rel) => {
                    base.remove(rel);
                }
            }
            Ok(())
        })();
        if let Err(e) = res {
            let rel = match &a {
                Action::Upload(r) | Action::Download(r) | Action::DeleteLocal(r) | Action::DeleteRemote(r) | Action::Conflict(r) | Action::Compare(r) | Action::Forget(r) => r,
            };
            rep.errors.push(format!("{rel}: {e}"));
        }
        save_state(state_file, &base); // 한 건마다 저장 — 중간에 끊겨도 다음에 이어서
    }
    rep.at = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(m: u64, s: u64) -> Local {
        Local { mtime: m, size: s }
    }
    fn r(e: &str) -> Remote {
        Remote { etag: e.into(), size: 1 }
    }
    fn b(e: &str, m: u64, s: u64) -> Base {
        Base { etag: e.into(), mtime: m, size: s }
    }

    #[test]
    fn plan_three_way() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        let mut base = BTreeMap::new();
        // 그대로
        local.insert("same".to_string(), l(1, 1));
        remote.insert("same".to_string(), r("e"));
        base.insert("same".to_string(), b("e", 1, 1));
        // 로컬만 바뀜 → 올림
        local.insert("up".to_string(), l(2, 1));
        remote.insert("up".to_string(), r("e"));
        base.insert("up".to_string(), b("e", 1, 1));
        // 서버만 바뀜 → 내려받음
        local.insert("down".to_string(), l(1, 1));
        remote.insert("down".to_string(), r("e2"));
        base.insert("down".to_string(), b("e", 1, 1));
        // 둘 다 바뀜 → 충돌
        local.insert("both".to_string(), l(2, 1));
        remote.insert("both".to_string(), r("e2"));
        base.insert("both".to_string(), b("e", 1, 1));
        // 새 로컬·새 서버
        local.insert("newl".to_string(), l(1, 1));
        remote.insert("newr".to_string(), r("e"));
        // 처음 보는데 양쪽에 다 있음 → 비교
        local.insert("first".to_string(), l(1, 1));
        remote.insert("first".to_string(), r("e"));
        // 서버에서 지움: 로컬 그대로 → 로컬도 지움 / 로컬 고침 → 다시 올림
        local.insert("rdel".to_string(), l(1, 1));
        base.insert("rdel".to_string(), b("e", 1, 1));
        local.insert("rdel-edited".to_string(), l(5, 1));
        base.insert("rdel-edited".to_string(), b("e", 1, 1));
        // 로컬에서 지움: 서버 그대로 → 서버도 지움 / 서버 고침 → 다시 받음
        remote.insert("ldel".to_string(), r("e"));
        base.insert("ldel".to_string(), b("e", 1, 1));
        remote.insert("ldel-edited".to_string(), r("e9"));
        base.insert("ldel-edited".to_string(), b("e", 1, 1));
        // 양쪽에서 지움 → 기억만 지움
        base.insert("gone".to_string(), b("e", 1, 1));
        // 편집 중이라 건너뜀
        local.insert("skip".to_string(), l(9, 9));
        let skip: HashSet<String> = ["skip".to_string()].into();
        let mut a = plan(&local, &remote, &base, &skip);
        a.sort();
        use Action::*;
        let mut want = vec![
            Upload("up".into()),
            Download("down".into()),
            Conflict("both".into()),
            Upload("newl".into()),
            Download("newr".into()),
            Compare("first".into()),
            DeleteLocal("rdel".into()),
            Upload("rdel-edited".into()),
            DeleteRemote("ldel".into()),
            Download("ldel-edited".into()),
            Forget("gone".into()),
        ];
        want.sort();
        assert_eq!(a, want);
        assert_eq!(count_deletes(&a), 2);
    }

    #[test]
    fn first_sync_never_deletes() {
        // 기억이 없으면(처음 맞추기) 어느 쪽에만 있는 파일은 지우지 않고 반대쪽으로 보낸다
        let local: BTreeMap<_, _> = [("a".to_string(), l(1, 1))].into();
        let remote: BTreeMap<_, _> = [("b".to_string(), r("e"))].into();
        let a = plan(&local, &remote, &BTreeMap::new(), &HashSet::new());
        assert_eq!(count_deletes(&a), 0);
        assert_eq!(a, vec![Action::Upload("a".into()), Action::Download("b".into())]);
    }

    #[test]
    fn conflict_names() {
        assert_eq!(conflict_name("노트.md", "2026-11-08 2031"), "노트 (충돌 2026-11-08 2031).md");
        assert_eq!(conflict_name("a/b/x.html", "S"), "a/b/x (충돌 S).html");
        assert_eq!(conflict_name("README", "S"), "README (충돌 S)");
    }

    /// 실제 WebDAV 서버 대상 — LETSVIEW_WEBDAV_TEST="주소|사용자|비밀번호" 일 때만 돈다(예: 로컬 컨테이너)
    #[test]
    fn webdav_roundtrip() {
        let Ok(spec) = std::env::var("LETSVIEW_WEBDAV_TEST") else { return };
        let v: Vec<&str> = spec.split('|').collect();
        let tmp = std::env::temp_dir().join(format!("letsview-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let root = tmp.join("docs");
        fs::create_dir_all(root.join("sub")).unwrap();
        // 로컬 삭제가 사용자 휴지통으로 가지 않게
        std::env::set_var("XDG_DATA_HOME", tmp.join("data"));
        let url = format!("{}/it-{}/", v[0].trim_end_matches('/'), std::process::id());
        let dav = Dav::new(&url, v[1], v[2]).unwrap();
        dav.ensure_base().unwrap(); // 시험 폴더 만들기
        let state = tmp.join("state.json");
        let keep = |n: &str| if n.ends_with('/') { !n.starts_with('.') } else { n.ends_with(".md") || n.ends_with(".html") };
        let go = |force: bool| run(&Dav::new(&url, v[1], v[2]).unwrap(), &root, &state, &keep, 1 << 30, &HashSet::new(), force, "T");
        let bump = |p: &Path, text: &str| {
            fs::write(p, text).unwrap();
            let t = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
            fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
        };
        fs::write(root.join("a.md"), "# a").unwrap();
        fs::write(root.join("sub/한글 문서.md"), "# 한글").unwrap();
        fs::write(root.join("skip.txt"), "x").unwrap(); // 대상 아님
        dav.put("b.md", b"# b").unwrap();

        // 1. 처음: 양쪽으로 보내고 지우지 않는다
        let r = go(false).unwrap();
        assert_eq!((r.uploaded.len(), r.downloaded.len(), r.errors.len()), (2, 1, 0), "{r:?}");
        assert_eq!(fs::read_to_string(root.join("b.md")).unwrap(), "# b");
        assert_eq!(dav.get("sub/한글 문서.md").unwrap(), "# 한글".as_bytes());
        // 2. 바뀐 것 없음(올린 직후 — 약한 ETag 가 강하게 바뀌어도) — 아무것도 올리거나 받거나 지우지 않는다(하위 폴더 포함)
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let r = go(false).unwrap();
        assert!(r.uploaded.is_empty() && r.downloaded.is_empty() && r.deleted_local.is_empty() && r.deleted_remote.is_empty(), "{r:?}");
        assert!(root.join("sub/한글 문서.md").exists());
        assert!(dav.list(&keep).unwrap().contains_key("sub/한글 문서.md"), "하위 폴더 안도 서버 목록에");
        // 3. 로컬 수정 → 올림 / 서버 수정 → 내려받음
        bump(&root.join("a.md"), "# a 고침");
        dav.put("b.md", b"# b server edit").unwrap();
        let r = go(false).unwrap();
        assert_eq!((r.uploaded.clone(), r.downloaded.clone()), (vec!["a.md".to_string()], vec!["b.md".to_string()]));
        assert_eq!(dav.get("a.md").unwrap(), "# a 고침".as_bytes());
        assert_eq!(fs::read_to_string(root.join("b.md")).unwrap(), "# b server edit");
        let b = root.join("b.md").to_string_lossy().into_owned();
        let h = crate::shared_history();
        let revs = h.list(&b).unwrap();
        assert_eq!((revs.len(), revs[0].source.as_str(), h.data(&b, revs[1].id).unwrap()), (2, "sync", b"# b".to_vec()), "덮기 전 내용이 이력에");
        // 4. 양쪽 수정 → 충돌: 둘 다 남는다(서버 판은 사본, 로컬 판이 원래 이름)
        bump(&root.join("a.md"), "# a mine");
        dav.put("a.md", b"# a theirs").unwrap();
        let r = go(false).unwrap();
        assert_eq!(r.conflicts, vec!["a.md".to_string()]);
        assert_eq!(fs::read_to_string(root.join("a.md")).unwrap(), "# a mine");
        assert_eq!(fs::read_to_string(root.join("a (충돌 T).md")).unwrap(), "# a theirs");
        assert_eq!(dav.get("a.md").unwrap(), b"# a mine");
        assert_eq!(dav.get("a (충돌 T).md").unwrap(), b"# a theirs");
        // 5. 로컬에서 지움 → 서버에서도 / 서버에서 지움 → 로컬은 휴지통으로
        fs::remove_file(root.join("b.md")).unwrap();
        dav.delete("sub/한글 문서.md").unwrap();
        let r = go(false).unwrap();
        assert_eq!((r.deleted_remote.clone(), r.deleted_local.clone()), (vec!["b.md".to_string()], vec!["sub/한글 문서.md".to_string()]), "{r:?}");
        assert!(!root.join("sub/한글 문서.md").exists());
        assert!(tmp.join("data/Trash/files/한글 문서.md").exists(), "로컬 삭제는 휴지통으로");
        assert!(dav.get("b.md").is_err());
        // 6. 한 번에 많이 지우면 멈춘다(force 면 진행)
        for i in 0..12 {
            fs::write(root.join(format!("m{i}.md")), "m").unwrap();
        }
        go(false).unwrap();
        for i in 0..12 {
            fs::remove_file(root.join(format!("m{i}.md"))).unwrap();
        }
        assert_eq!(go(false).unwrap_err(), "MANY_DELETES:12");
        assert_eq!(go(true).unwrap().deleted_remote.len(), 12);
        // 7. 하위 폴더를 못 읽는 서버(목록 응답 이상)면 지우지 않고 멈춘다 — 없는 폴더를 폴더로 꾸며 조회
        assert!(Dav::new(&format!("{url}nope/"), v[1], v[2]).unwrap().list(&keep).is_err());
        // 8. 잘못된 비밀번호
        assert!(Dav::new(&url, v[1], "wrong").unwrap().check().unwrap_err().contains("인증"));
        // 정리
        let _ = dav.delete("");
        let _ = fs::remove_dir_all(&tmp);
    }

    /// HTML·MD 를 함께 — 올림·받음·수정·충돌이 형식과 상관없이 같은지(LETSVIEW_WEBDAV_TEST 있을 때만)
    #[test]
    fn webdav_html_and_md() {
        let Ok(spec) = std::env::var("LETSVIEW_WEBDAV_TEST") else { return };
        let v: Vec<&str> = spec.split('|').collect();
        let tmp = std::env::temp_dir().join(format!("letsview-sync-hm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let root = tmp.join("docs");
        fs::create_dir_all(root.join("r/assets")).unwrap();
        std::env::set_var("XDG_DATA_HOME", tmp.join("data"));
        let url = format!("{}/hm-{}/", v[0].trim_end_matches('/'), std::process::id());
        let dav = Dav::new(&url, v[1], v[2]).unwrap();
        dav.ensure_base().unwrap();
        let state = tmp.join("state.json");
        // 앱의 기본 범위('문서'와 같은 거르기: 문서 형식 + 딸린 웹 파일)
        let keep = |n: &str| if n.ends_with('/') { !n.starts_with('.') } else { [".html", ".htm", ".md", ".png", ".pdf", ".css", ".js"].iter().any(|e| n.to_lowercase().ends_with(e)) };
        let go = || run(&Dav::new(&url, v[1], v[2]).unwrap(), &root, &state, &keep, 1 << 30, &HashSet::new(), false, "T").unwrap();
        let bump = |p: &Path, text: &str| {
            fs::write(p, text).unwrap();
            let t = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
            fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
        };
        let html = "<!doctype html><meta charset=utf-8><link rel=stylesheet href=assets/style.css><h1>보고서</h1><img src=assets/chart.png>";
        fs::write(root.join("r/report.html"), html).unwrap();
        fs::write(root.join("r/assets/style.css"), "h1{color:red}").unwrap();
        fs::write(root.join("r/assets/chart.png"), [0x89u8, b'P', b'N', b'G', 0, 1, 2, 255]).unwrap();
        fs::write(root.join("note.md"), "# 노트").unwrap();
        let r = go();
        let mut up = r.uploaded.clone();
        up.sort();
        eprintln!("[html+md] 올림 {up:?}");
        assert_eq!(dav.get("r/report.html").unwrap(), html.as_bytes());
        assert_eq!(dav.get("r/assets/chart.png").unwrap(), [0x89u8, b'P', b'N', b'G', 0, 1, 2, 255], "그림은 바이트 그대로");
        assert_eq!(dav.get("r/assets/style.css").unwrap(), b"h1{color:red}", "HTML 이 쓰는 CSS 도 함께");
        // 서버에서 HTML·MD 수정 → 받음
        std::thread::sleep(std::time::Duration::from_millis(1200));
        dav.put("r/report.html", "<h1>서버 수정</h1>".as_bytes()).unwrap();
        dav.put("note.md", "# 노트 서버 수정".as_bytes()).unwrap();
        let r = go();
        let mut down = r.downloaded.clone();
        down.sort();
        assert_eq!(down, vec!["note.md".to_string(), "r/report.html".to_string()]);
        assert_eq!(fs::read_to_string(root.join("r/report.html")).unwrap(), "<h1>서버 수정</h1>");
        // 로컬에서 HTML 수정 → 올림, 양쪽 수정한 MD → 충돌
        bump(&root.join("r/report.html"), "<h1>로컬 수정</h1>");
        bump(&root.join("note.md"), "# 노트 로컬");
        dav.put("note.md", "# 노트 서버 또".as_bytes()).unwrap();
        let r = go();
        assert_eq!(r.uploaded, vec!["r/report.html".to_string()]);
        assert_eq!(r.conflicts, vec!["note.md".to_string()]);
        assert_eq!(dav.get("r/report.html").unwrap(), "<h1>로컬 수정</h1>".as_bytes());
        assert_eq!(fs::read_to_string(root.join("note (충돌 T).md")).unwrap(), "# 노트 서버 또");
        let _ = dav.delete("");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_apache_multistatus() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:">
<D:response xmlns:lp1="DAV:"><D:href>/dav/sub/</D:href><D:propstat><D:prop><lp1:resourcetype><D:collection/></lp1:resourcetype><lp1:getetag>"1000-a"</lp1:getetag></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat><D:propstat><D:prop><D:getcontentlength/></D:prop><D:status>HTTP/1.1 404 Not Found</D:status></D:propstat></D:response>
<D:response xmlns:lp1="DAV:"><D:href>/dav/sub/%ed%95%9c%ea%b8%80%20%eb%ac%b8%ec%84%9c.md</D:href><D:propstat><D:prop><lp1:resourcetype/><lp1:getcontentlength>12</lp1:getcontentlength><lp1:getetag>"1-b"</lp1:getetag></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>
<d:response xmlns:d="DAV:"><d:href>https://cloud.example/remote.php/dav/files/u/x.md</d:href><d:propstat><d:prop><d:getetag>&quot;e3&quot;</d:getetag><d:getcontentlength>3</d:getcontentlength><d:resourcetype/></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
</D:multistatus>"#;
        let v = parse_multistatus(xml);
        assert_eq!(v[0], ("/dav/sub/".to_string(), true, "\"1000-a\"".to_string(), 0));
        assert_eq!(v[1], ("/dav/sub/한글 문서.md".to_string(), false, "\"1-b\"".to_string(), 12));
        assert_eq!(v[2], ("/remote.php/dav/files/u/x.md".to_string(), false, "\"e3\"".to_string(), 3));
    }
}
