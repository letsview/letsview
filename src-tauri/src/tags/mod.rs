//! 문서 태그 — 두 가지를 함께 보인다.
//!
//! - 직접 단 태그: 태그 DB(tags.sqlite3)에 둔다. 형식을 가리지 않고(PDF·그림도) 문서 파일은 건드리지 않는다.
//! - 문서에 적힌 태그: Markdown 앞머리 `tags:` · HTML `<meta name="keywords">`. 읽기만 한다(색인이 기억한다).
//!
//! 직접 단 태그는 다시 만들 수 없는 자료다. 그래서 색인과 파일을 나누고, 바뀔 때마다 tags.json 으로 사본을 남긴다.
//! DB 가 깨졌으면 옆으로 치워 두고(지우지 않는다) 사본에서 되살린다. 열 수 없으면 태그 기능만 멈춘다.
//!
//! `Tags` = 규칙, `TagStore` = 저장소가 할 일(DB 중립), `sqlite::SqliteTags` = 지금 쓰는 구현.

mod sqlite;
mod sync;

pub use sqlite::SqliteTags;
pub use sync::{Remote, REMOTE_NAME};
use crate::index::Stamp;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub type Result<T> = std::result::Result<T, String>;

/// 태그가 달린 문서 하나 — 경로로 찾고, 앱 밖에서 옮겨졌으면 크기·내용 해시로 다시 찾는다
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tagged {
    pub path: String,
    pub mtime: i64,
    pub size: i64,
    pub hash: String,
    pub tags: Vec<Mark>,
}

/// 태그 하나의 기록 — 뗀 것도 남긴다. 다른 PC 와 맞출 때 태그마다 at(unix ms)이 더 최근인 쪽을 따른다
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub name: String,
    pub live: bool,
    pub at: i64,
}

impl Tagged {
    /// 지금 달려 있는 태그
    fn names(&self) -> Vec<String> {
        self.tags.iter().filter(|m| m.live).map(|m| m.name.clone()).collect()
    }
    fn any(&self) -> bool {
        self.tags.iter().any(|m| m.live)
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// 태그 저장소. 여러 스레드·앱이 함께 부른다 — 잠금은 구현이 맡고, 호출 하나가 전부 되거나 전혀 안 된다.
pub trait TagStore: Send + Sync {
    /// 뗀 기록까지 전부
    fn all(&self) -> Result<Vec<Tagged>>;
    /// 태그를 더하고 뗀다(대소문자만 다르면 같은 태그). 문서의 파일 상태도 함께 적는다
    fn edit(&self, path: &str, stamp: Stamp, hash: &str, add: &[String], remove: &[String]) -> Result<()>;
    /// 내용이 바뀐 문서의 파일 상태
    fn refresh(&self, path: &str, stamp: Stamp, hash: &str) -> Result<()>;
    /// 경로가 바뀜 — 새 경로에 달고 옛 경로에서 뗀다(다른 PC 도 따라오게). 태그가 없는 문서면 아무 일도 없다
    fn moved(&self, old: &str, new: &str) -> Result<()>;
    /// 다른 곳의 기록과 합친다 — 태그마다 더 최근 것(같은 시각이면 단 것). 바뀐 것이 있으면 true
    fn merge(&self, theirs: &[Tagged]) -> Result<bool>;
    /// before(unix ms) 전에 뗀 기록을 버린다
    fn forget_removed(&self, before: i64) -> Result<()>;
}

pub struct Tags {
    store: Result<Box<dyn TagStore>>,
    backup: Option<PathBuf>,
    /// 사본을 한 번에 하나만 쓴다
    saving: Mutex<()>,
    /// 옮겨진 문서를 찾느라 잰 해시 — 목록을 읽을 때마다 다시 재지 않는다
    hashes: Mutex<HashMap<String, (Stamp, String)>>,
}

/// 태그를 붙일 목록 항목
pub struct Item<'a> {
    pub path: &'a str,
    pub stamp: Stamp,
    pub tags: &'a mut Vec<String>,
}

impl Tags {
    /// 데이터 폴더의 tags.sqlite3 · tags.json
    pub fn open(dir: &Path) -> Tags {
        let backup = dir.join("tags.json");
        let store = SqliteTags::open(&dir.join("tags.sqlite3"), &backup).map(|s| Box::new(s) as Box<dyn TagStore>);
        if let Err(e) = &store {
            eprintln!("[letsview] 태그를 쓸 수 없음: {e}");
        }
        Tags::with(store, Some(backup))
    }

    #[cfg(test)]
    pub fn in_memory() -> Tags {
        Tags::with(Ok(Box::new(SqliteTags::in_memory())), None)
    }

    fn with(store: Result<Box<dyn TagStore>>, backup: Option<PathBuf>) -> Tags {
        Tags { store, backup, saving: Mutex::new(()), hashes: Mutex::default() }
    }

    fn store(&self) -> Result<&dyn TagStore> {
        self.store.as_deref().map_err(|e| format!("태그를 쓸 수 없음: {e}"))
    }

    /// 태그를 더하고 뗀다. 이름은 다듬고(clean), 못 쓰는 이름이면 아무것도 바꾸지 않는다
    pub fn edit(&self, path: &str, add: &[String], remove: &[String]) -> Result<()> {
        let store = self.store()?;
        let add = add.iter().map(|t| clean(t).ok_or_else(|| format!("태그로 쓸 수 없음: {t}"))).collect::<Result<Vec<_>>>()?;
        let p = Path::new(path);
        let stamp = crate::stamp_of(&std::fs::metadata(p).map_err(|e| e.to_string())?);
        let hash = hash_file(p).ok_or_else(|| format!("읽을 수 없음: {path}"))?;
        store.edit(path, stamp, &hash, &add, remove)?;
        self.save_backup();
        Ok(())
    }

    /// 앱에서 이름을 바꾸거나 옮겼을 때
    pub fn moved(&self, old: &str, new: &str) {
        let r = self.store().and_then(|s| s.moved(old, new));
        match r {
            Ok(()) => self.save_backup(),
            Err(e) => eprintln!("[letsview] 옮긴 문서의 태그: {e}"),
        }
    }

    /// 목록 항목에 직접 단 태그를 붙인다. 앱 밖에서 옮겨진 문서는 내용으로 찾아 태그를 잇는다 —
    /// 내용이 같은 문서가 꼭 하나일 때만. alive(경로) = 그 문서 폴더를 지금 읽을 수 있는가(빠진 디스크를 '없어짐' 으로 보지 않게)
    pub fn attach(&self, mut items: Vec<Item>, alive: impl Fn(&str) -> bool) {
        let Ok(store) = self.store() else { return };
        let all = match store.all() {
            Ok(a) => a,
            Err(e) => return eprintln!("[letsview] 태그 읽기 실패: {e}"),
        };
        if all.is_empty() {
            return;
        }
        let mut changed = false;
        let mut known: HashMap<&str, &Tagged> = all.iter().map(|t| (t.path.as_str(), t)).collect();
        let mut free: Vec<usize> = Vec::new();
        for (i, it) in items.iter_mut().enumerate() {
            let Some(t) = known.remove(it.path).filter(|t| t.any()) else {
                free.push(i);
                continue;
            };
            *it.tags = t.names();
            if (Stamp { mtime: t.mtime, size: t.size }) != it.stamp {
                if let Some(h) = hash_file(Path::new(it.path)) {
                    changed |= store.refresh(it.path, it.stamp, &h).is_ok();
                }
            }
        }
        // 남은 것 = 태그는 있는데 목록에 없는 문서
        let lost: Vec<&Tagged> = known.into_values().filter(|t| t.any() && t.size > 0 && alive(&t.path) && !Path::new(&t.path).exists()).collect();
        let mut taken = HashSet::new();
        for t in &lost {
            if lost.iter().filter(|o| o.hash == t.hash).count() > 1 {
                continue; // 같은 내용의 문서가 여럿 없어졌다 — 어느 것인지 알 수 없다
            }
            let same: Vec<usize> = free.iter().copied().filter(|&i| items[i].stamp.size == t.size && self.hash_of(items[i].path, items[i].stamp).as_deref() == Some(&t.hash)).collect();
            if let [i] = same[..] {
                let it = &mut items[i];
                if taken.insert(i) && store.moved(&t.path, it.path).and_then(|_| store.refresh(it.path, it.stamp, &t.hash)).is_ok() {
                    *it.tags = t.names();
                    changed = true;
                }
            }
        }
        if changed {
            self.save_backup();
        }
    }

    fn hash_of(&self, path: &str, stamp: Stamp) -> Option<String> {
        let mut m = self.hashes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, h)) = m.get(path) {
            if *s == stamp {
                return Some(h.clone());
            }
        }
        let h = hash_file(Path::new(path))?;
        m.insert(path.to_string(), (stamp, h.clone()));
        Some(h)
    }

    /// 사본(tags.json) — 임시 파일에 쓰고 이름을 바꾼다. 실패해도 태그 자체는 DB 에 있으므로 기록만 한다
    fn save_backup(&self) {
        let (Ok(store), Some(path)) = (self.store(), &self.backup) else { return };
        let _one = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let r = store.all().and_then(|all| {
            let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
            let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
            std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
            crate::db::private(&tmp);
            std::fs::rename(&tmp, path).map_err(|e| e.to_string())
        });
        if let Err(e) = r {
            eprintln!("[letsview] 태그 사본 쓰기 실패: {e}");
        }
    }
}

fn hash_file(p: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(p).ok()?, &mut h).ok()?;
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

// ── 태그 이름 ─────────────────────────────────────────────────────────────

/// 태그 이름 다듬기: 앞의 # 를 떼고 공백 묶음은 _ 로. 숫자만 있는 이름은 받지 않는다 — 검색의 `#1234` 는 본문의 번호를 찾는 것이라서
pub fn clean(raw: &str) -> Option<String> {
    let t = raw.trim().trim_start_matches('#').split_whitespace().collect::<Vec<_>>().join("_");
    let ok = !t.is_empty() && t.chars().count() <= 50 && !t.contains(',') && !t.chars().any(char::is_control) && !t.chars().all(|c| c.is_ascii_digit());
    ok.then_some(t)
}

/// 문서에 적힌 태그들 → 다듬고 겹친 것을 뺀다(20개까지)
fn clean_all<'a>(raw: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    raw.filter_map(clean).filter(|t| seen.insert(t.to_lowercase())).take(20).collect()
}

// ── 문서에 적힌 태그 ────────────────────────────────────────────────────────

/// Markdown 앞머리와 본문을 나눈다. 앞머리 = 첫 줄 `---` 부터 다음 `---` 까지이고 안이 `이름: 값` 꼴일 때만 —
/// 가로줄로 시작하는 보통 문서를 앞머리로 잘못 보고 감추지 않게
pub fn split_front(text: &str) -> (Option<&str>, &str) {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = t.split_inclusive('\n');
    let Some(first) = lines.next().filter(|l| l.trim_end() == "---" && l.ends_with('\n')) else { return (None, text) };
    let mut at = first.len();
    for l in lines {
        if l.trim_end() == "---" {
            let front = &t[first.len()..at];
            let yaml = |l: &str| l.trim().is_empty() || l.starts_with([' ', '\t', '#']) || l.starts_with("- ") || key_value(l).is_some();
            let ok = front.lines().all(yaml) && front.lines().any(|l| key_value(l).is_some());
            return if ok { (Some(front), &t[at + l.len()..]) } else { (None, text) };
        }
        at += l.len();
    }
    (None, text)
}

/// `이름: 값` — 이름은 글자·숫자·_·- 만
fn key_value(l: &str) -> Option<(&str, &str)> {
    let (k, v) = l.split_once(':')?;
    let ok = !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') && (v.is_empty() || v.starts_with(char::is_whitespace));
    ok.then(|| (k, v.trim()))
}

/// 앞머리의 `tags:` — `[a, b]` · `a, b` · 다음 줄부터 `- a`
pub fn from_md(text: &str) -> Vec<String> {
    let Some(front) = split_front(text).0 else { return vec![] };
    let unquote = |s: &'_ str| -> String { s.trim().trim_matches(['"', '\'']).to_string() };
    let mut lines = front.lines();
    while let Some(l) = lines.next() {
        let Some((k, v)) = key_value(l) else { continue };
        if !k.eq_ignore_ascii_case("tags") {
            continue;
        }
        let raw: Vec<String> = if v.is_empty() {
            lines.map_while(|l| l.trim_start().strip_prefix("- ").map(unquote)).collect()
        } else {
            v.trim_start_matches('[').trim_end_matches(']').split(',').map(unquote).collect()
        };
        return clean_all(raw.iter().map(String::as_str));
    }
    vec![]
}

/// `<meta name="keywords" content="a, b">`
pub fn from_html(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find("<meta") {
        let a = at + i;
        let Some(n) = lower[a..].find('>') else { break };
        let (tag, low) = (&text[a..a + n], &lower[a..a + n]);
        at = a + n;
        if attr(tag, low, "name").is_some_and(|v| v.eq_ignore_ascii_case("keywords")) {
            let v = crate::html_to_text(attr(tag, low, "content").unwrap_or(""));
            return clean_all(v.split(','));
        }
    }
    vec![]
}

fn attr<'a>(tag: &'a str, lower: &str, name: &str) -> Option<&'a str> {
    let mut at = 0;
    while let Some(i) = lower[at..].find(name) {
        let a = at + i;
        at = a + name.len();
        if !lower[..a].ends_with(|c: char| c.is_ascii_whitespace()) {
            continue;
        }
        let Some(v) = tag[at..].trim_start().strip_prefix('=') else { continue };
        let v = v.trim_start();
        return match v.chars().next()? {
            q @ ('"' | '\'') => v[1..].split(q).next(),
            _ => v.split(|c: char| c.is_ascii_whitespace() || c == '/').next(),
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lv-tags-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    fn p(d: &Path, n: &str) -> String {
        d.join(n).to_string_lossy().into_owned()
    }
    /// 폴더 안 파일마다 붙은 태그
    fn listed(t: &Tags, d: &Path, alive: bool) -> HashMap<String, Vec<String>> {
        let mut rows: Vec<(String, Stamp, Vec<String>)> = fs::read_dir(d)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
            .map(|e| (e.path().to_string_lossy().into_owned(), crate::stamp_of(&e.metadata().unwrap()), vec![]))
            .collect();
        t.attach(rows.iter_mut().map(|r| Item { path: &r.0, stamp: r.1, tags: &mut r.2 }).collect(), |_| alive);
        rows.into_iter().map(|r| (Path::new(&r.0).file_name().unwrap().to_string_lossy().into_owned(), r.2)).collect()
    }

    #[test]
    fn names() {
        assert_eq!(clean(" ##보류  중 ").as_deref(), Some("보류_중"));
        for bad in ["", "#", "1234", "#1234", "a,b", &"가".repeat(51)] {
            assert_eq!(clean(bad), None, "{bad}");
        }
        assert_eq!(clean("2026년").as_deref(), Some("2026년"));
    }

    #[test]
    fn tags_written_in_documents() {
        assert_eq!(from_md("---\ntitle: x\ntags: [초안, \"할 일\", '#초안', 123]\n---\n# 제목"), ["초안", "할_일"]);
        assert_eq!(from_md("---\r\ntags: a, b\r\n---\r\n본문"), ["a", "b"]);
        assert_eq!(from_md("---\ntags:\n  - a\n  - b\nother: c\n---\n"), ["a", "b"]);
        assert!(from_md("# 제목\ntags: [a]\n").is_empty() && from_md("---\ntags: [a]\n끝나지 않음").is_empty());
        assert_eq!(from_html(r#"<META charset=utf-8><meta content="A &amp; B, 둘" name='keywords'><p>"#), ["A_&_B", "둘"]);
        assert!(from_html(r#"<meta name="description" content="keywords"><meta data-name="keywords" content="x">"#).is_empty());
    }

    #[test]
    fn front_matter_is_not_a_rule_or_text() {
        assert_eq!(split_front("---\na: 1\n---\n# 제목\n"), (Some("a: 1\n"), "# 제목\n"));
        assert_eq!(split_front("\u{feff}---\na: 1\n---"), (Some("a: 1\n"), ""));
        for plain in ["---\n그냥 글\n---\n뒤", "---\n\n---\n뒤", "글\n---\na: 1\n---\n", "---\nhttp://x.y\n---\n", "", "---"] {
            assert_eq!(split_front(plain), (None, plain), "{plain:?}");
        }
    }

    #[test]
    fn follows_renames_edits_and_outside_moves() {
        let d = dir("move");
        let t = Tags::in_memory();
        fs::write(d.join("a.md"), "첫 글").unwrap();
        fs::write(d.join("b.md"), "둘째 글").unwrap();
        t.edit(&p(&d, "a.md"), &s(&["보류", "Idea"]), &[]).unwrap();
        t.edit(&p(&d, "a.md"), &s(&["idea"]), &s(&["없는것"])).unwrap();
        assert_eq!(listed(&t, &d, true)["a.md"], ["Idea", "보류"], "대소문자만 다르면 같은 태그");
        assert!(t.edit(&p(&d, "a.md"), &s(&["새것", "1234"]), &s(&["보류"])).is_err());
        assert_eq!(listed(&t, &d, true)["a.md"].len(), 2, "못 쓰는 이름이 있으면 아무것도 안 바뀐다");
        // 고친 뒤 앱 밖에서 옮겨도 잇는다
        fs::write(d.join("a.md"), "고친 첫 글").unwrap();
        listed(&t, &d, true);
        fs::rename(d.join("a.md"), d.join("c.md")).unwrap();
        assert!(listed(&t, &d, false)["c.md"].is_empty(), "폴더를 못 읽는 중이면 옮겨진 것으로 보지 않는다");
        assert_eq!(listed(&t, &d, true)["c.md"], ["Idea", "보류"]);
        // 같은 내용이 둘이면 짐작하지 않고, 하나만 남으면 잇는다
        fs::copy(d.join("c.md"), d.join("d.md")).unwrap();
        fs::rename(d.join("c.md"), d.join("e.md")).unwrap();
        let l = listed(&t, &d, true);
        assert!(l["d.md"].is_empty() && l["e.md"].is_empty());
        fs::remove_file(d.join("d.md")).unwrap();
        assert_eq!(listed(&t, &d, true)["e.md"], ["Idea", "보류"]);
        // 앱에서 옮기기 — 새 경로의 태그와 합친다
        t.edit(&p(&d, "b.md"), &s(&["둘"]), &[]).unwrap();
        t.moved(&p(&d, "e.md"), &p(&d, "b.md"));
        assert_eq!(listed(&t, &d, true)["b.md"], ["Idea", "둘", "보류"]);
        t.edit(&p(&d, "b.md"), &[], &s(&["IDEA", "둘", "보류"])).unwrap();
        assert!(listed(&t, &d, true)["b.md"].is_empty());
        assert!(!t.store().unwrap().all().unwrap().iter().any(Tagged::any), "뗀 기록만 남는다");
        t.edit(&p(&d, "b.md"), &s(&["idea"]), &[]).unwrap();
        assert_eq!(listed(&t, &d, true)["b.md"], ["idea"], "안 쓰던 태그는 새로 적은 대소문자로");
        t.store().unwrap().forget_removed(i64::MAX).unwrap();
        assert_eq!(t.store().unwrap().all().unwrap().len(), 1);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn restores_from_backup_and_never_deletes() {
        let d = dir("backup");
        fs::write(d.join("a.md"), "글").unwrap();
        let has = |t: &Tags| listed(t, &d, true)["a.md"].clone();
        Tags::open(&d).edit(&p(&d, "a.md"), &s(&["보류"]), &[]).unwrap();
        assert_eq!(has(&Tags::open(&d)), ["보류"], "다시 열어도 유지");
        for f in crate::db::files(&d.join("tags.sqlite3")) {
            let _ = fs::remove_file(f);
        }
        assert_eq!(has(&Tags::open(&d)), ["보류"], "DB 가 없어지면 사본에서");
        fs::write(d.join("tags.sqlite3"), "깨진 파일 ".repeat(500)).unwrap();
        assert_eq!(has(&Tags::open(&d)), ["보류"], "깨지면 사본에서");
        let aside = fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".broken-")).count();
        assert!(aside >= 1, "깨진 파일은 옆에 남긴다");
        // 새 판의 앱이 쓴 DB — 건드리지 않고 태그 기능만 멈춘다
        rusqlite::Connection::open(d.join("tags.sqlite3")).unwrap().pragma_update(None, "user_version", 999).unwrap();
        let before = fs::read(d.join("tags.json")).unwrap();
        let t = Tags::open(&d);
        assert!(t.edit(&p(&d, "a.md"), &s(&["x"]), &[]).unwrap_err().contains("새 버전"));
        assert!(has(&t).is_empty());
        assert_eq!(fs::read(d.join("tags.json")).unwrap(), before);
        rusqlite::Connection::open(d.join("tags.sqlite3")).unwrap().pragma_update(None, "user_version", 1).unwrap();
        assert_eq!(has(&Tags::open(&d)), ["보류"]);
        // 사본도 못 읽으면 빈 DB 로 시작하지 않는다(사본을 덮어쓰지 않게) — 사본을 고치면 되살아난다
        let good = fs::read(d.join("tags.json")).unwrap();
        for f in crate::db::files(&d.join("tags.sqlite3")) {
            let _ = fs::remove_file(f);
        }
        fs::write(d.join("tags.json"), "{깨짐").unwrap();
        for _ in 0..2 {
            assert!(Tags::open(&d).edit(&p(&d, "a.md"), &s(&["x"]), &[]).is_err());
        }
        fs::write(d.join("tags.json"), good).unwrap();
        assert_eq!(has(&Tags::open(&d)), ["보류"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn two_apps_edit_at_once() {
        let d = dir("multi");
        fs::write(d.join("a.md"), "글").unwrap();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|sc| {
            for n in 0..2 {
                let (d, start) = (&d, &start);
                sc.spawn(move || {
                    start.wait();
                    let t = Tags::open(d);
                    for i in 0..30 {
                        t.edit(&p(d, "a.md"), &s(&[&format!("t{n}_{i}")]), &[]).unwrap();
                    }
                });
            }
        });
        assert_eq!(listed(&Tags::open(&d), &d, true)["a.md"].len(), 60, "서로의 태그를 덮지 않는다");
        fs::remove_dir_all(&d).unwrap();
    }
}
