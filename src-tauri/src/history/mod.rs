//! 문서 변경 이력 — Markdown·HTML 의 지난 내용을 이 PC 의 데이터 폴더(history.sqlite3)에 남긴다. 규칙은 여기, 저장은 [`HistoryStore`].
//!
//! 본 내용을 그때마다 남기므로, 무엇이 바뀌기 전의 내용은 늘 바로 앞 기록에 있다. 그러려면 처음 한 번은 모든 문서를 남겨야 한다(배경에서).
//! 이력은 거드는 것이라 실패해도 저장·동기화를 막지 않는다. 동기화하지 않는다.

mod sqlite;

pub use sqlite::SqliteHistory;

use crate::index::Stamp;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type Result<T> = std::result::Result<T, String>;

/// 이보다 큰 문서는 남기지 않는다
pub const MAX_DOC: u64 = 5 * 1024 * 1024;
/// 압축해 담은 내용의 합 — 넘으면 오래된 것부터 버린다
const MAX_TOTAL: i64 = 200 * 1024 * 1024;
/// 비교 결과를 화면에 보내는 한도(줄 수, 한 줄의 글자 수)
const DIFF_LINES: usize = 3000;
const DIFF_WIDTH: usize = 1000;

/// 기록이 생긴 까닭: first(처음 봄) · app(저장) · auto(자동 저장) · external(다른 프로그램) · sync(동기화) · restore(되돌림)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Rev {
    pub id: i64,
    /// unix 초
    pub at: i64,
    pub source: String,
    pub size: i64,
    /// 바로 앞 기록보다 늘거나 준 글자 수(첫 기록은 없음)
    pub delta: Option<i64>,
}

pub struct New<'a> {
    pub path: &'a str,
    pub stamp: Stamp,
    pub hash: &'a [u8],
    pub data: &'a [u8],
    pub at: i64,
    pub source: &'a str,
}

pub trait HistoryStore: Send + Sync {
    /// 마지막으로 남길 때의 파일 상태. 처음 보는 문서면 None
    fn seen(&self, path: &str) -> Result<Option<Stamp>>;
    /// 마지막 내용이 이것(hash)인 문서들
    fn ending_with(&self, hash: &[u8]) -> Result<Vec<String>>;
    /// 남긴다. 마지막 기록과 내용이 같으면 파일 상태만 고친다. 새 기록이 생겼으면 true
    fn put(&self, n: &New) -> Result<bool>;
    /// 최근 것이 앞
    fn list(&self, path: &str) -> Result<Vec<Rev>>;
    /// 이 문서의 기록 id 의 내용
    fn data(&self, path: &str, id: i64) -> Result<Vec<u8>>;
    fn moved(&self, old: &str, new: &str) -> Result<()>;
    /// 이 문서의 이력을 모두 지운다
    fn forget(&self, path: &str) -> Result<()>;
    /// 담은 양이 max 를 넘으면 오래된 것부터 버린다. 문서마다 마지막 기록은 남긴다
    fn trim(&self, max: i64) -> Result<()>;
}

pub struct History {
    store: Result<Box<dyn HistoryStore>>,
}

/// 비교 한 줄: 표시(' ' 같음 · '-' 앞에만 · '+' 뒤에만 · '@' 건너뜀)와 글
#[derive(Serialize, Debug, PartialEq)]
pub struct Line(pub char, pub String);

#[derive(Serialize, Debug)]
pub struct Diff {
    pub lines: Vec<Line>,
    /// 너무 길어 뒤를 잘랐다
    pub cut: bool,
}

impl History {
    #[cfg_attr(test, allow(dead_code))]
    pub fn open(path: &Path) -> History {
        let store = SqliteHistory::open(path).map(|s| Box::new(s) as Box<dyn HistoryStore>);
        if let Err(e) = &store {
            eprintln!("[letsview] 변경 이력을 쓸 수 없음: {e}");
        }
        History { store }
    }

    #[cfg(test)]
    pub fn in_memory() -> History {
        History { store: Ok(Box::new(SqliteHistory::in_memory())) }
    }

    fn store(&self) -> Result<&dyn HistoryStore> {
        self.store.as_ref().map(|s| s.as_ref()).map_err(|e| format!("변경 이력을 쓸 수 없음: {e}"))
    }

    /// 지금 파일의 내용을 남긴다. 지난번 그대로면 읽지 않는다. alive = 그 경로의 문서 폴더가 지금 있는가(앱 밖에서 옮긴 문서 찾기)
    pub fn note(&self, path: &Path, source: &str, alive: impl Fn(&str) -> bool) -> Result<bool> {
        let store = self.store()?;
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        let (stamp, key) = (crate::stamp_of(&meta), path.to_string_lossy());
        let seen = store.seen(&key)?;
        if meta.len() > MAX_DOC || seen == Some(stamp) {
            return Ok(false);
        }
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let hash = Sha256::digest(&data);
        if seen.is_none() && !data.is_empty() {
            // 앱 밖에서 옮긴 문서면 이력을 잇는다 — 사라진 문서 가운데 마지막 내용이 같은 것이 꼭 하나일 때만
            let gone: Vec<String> = store.ending_with(&hash)?.into_iter().filter(|p| alive(p) && !Path::new(p).exists()).collect();
            if let [old] = &gone[..] {
                store.moved(old, &key)?;
            }
        }
        // 밖에서 바뀐 것은 파일에 적힌 때, 앱이 쓴 것은 지금
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let at = if source == "external" { (stamp.mtime / 1_000_000_000).min(now) } else { now };
        store.put(&New { path: &key, stamp, hash: &hash, data: &data, at, source })
    }

    pub fn list(&self, path: &str) -> Result<Vec<Rev>> {
        self.store()?.list(path)
    }
    pub fn data(&self, path: &str, id: i64) -> Result<Vec<u8>> {
        self.store()?.data(path, id)
    }
    pub fn forget(&self, path: &str) -> Result<()> {
        self.store()?.forget(path)
    }
    pub fn trim(&self) -> Result<()> {
        self.store()?.trim(MAX_TOTAL)
    }
    /// 앱 안에서 이름·위치를 바꿈. 이력이 안 이어져도 옮기기는 된 것이라 알리기만 한다
    pub fn moved(&self, old: &str, new: &str) {
        if let Err(e) = self.store().and_then(|s| s.moved(old, new)) {
            eprintln!("[letsview] 이력 잇기 실패: {e}");
        }
    }
}

/// 줄 단위 비교 — 바뀐 곳과 앞뒤 세 줄만
pub fn diff(old: &[u8], new: &[u8]) -> Diff {
    let (a, b) = (String::from_utf8_lossy(old), String::from_utf8_lossy(new));
    let d = similar::TextDiff::configure().timeout(Duration::from_secs(2)).diff_lines(a.as_ref(), b.as_ref());
    let mut lines = vec![];
    for (i, group) in d.grouped_ops(3).iter().enumerate() {
        if i > 0 {
            lines.push(Line('@', String::new()));
        }
        for c in group.iter().flat_map(|op| d.iter_changes(op)) {
            if lines.len() >= DIFF_LINES {
                return Diff { lines, cut: true };
            }
            let tag = match c.tag() {
                similar::ChangeTag::Equal => ' ',
                similar::ChangeTag::Delete => '-',
                similar::ChangeTag::Insert => '+',
            };
            let text = c.value().trim_end_matches(['\r', '\n']);
            let short: String = text.chars().take(DIFF_WIDTH).collect();
            lines.push(Line(tag, if short.len() < text.len() { short + "…" } else { short }));
        }
    }
    Diff { lines, cut: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lv-history-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn write(h: &History, p: &Path, text: &str, source: &str) -> bool {
        fs::write(p, text).unwrap();
        // 같은 크기를 같은 순간에 다시 쓰면 파일 상태로는 구별되지 않는다 — 시험에서는 시각을 확실히 벌린다
        std::thread::sleep(Duration::from_millis(12));
        fs::File::options().append(true).open(p).unwrap().set_modified(SystemTime::now()).unwrap();
        h.note(p, source, |_| true).unwrap()
    }
    fn of(h: &History, p: &Path) -> Vec<(String, String)> {
        let k = p.to_string_lossy();
        h.list(&k).unwrap().into_iter().map(|r| (r.source, String::from_utf8(h.data(&k, r.id).unwrap()).unwrap())).collect()
    }
    fn s(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn keeps_every_state_and_skips_same() {
        let d = dir("keep");
        let (h, p) = (History::in_memory(), d.join("글.md"));
        assert!(write(&h, &p, "하나", "external"));
        assert!(!h.note(&p, "app", |_| true).unwrap(), "그대로면 안 남긴다");
        assert!(!write(&h, &p, "하나", "external"), "시각만 바뀜");
        assert!(write(&h, &p, "하나 둘", "app"));
        assert!(write(&h, &p, "둘", "external"));
        assert!(write(&h, &p, "하나", "restore"), "전에 있던 내용으로 돌아가도 새 기록");
        assert_eq!(of(&h, &p), s(&[("restore", "하나"), ("external", "둘"), ("app", "하나 둘"), ("first", "하나")]));
        let k = p.to_string_lossy();
        assert_eq!(h.list(&k).unwrap().iter().map(|r| r.delta).collect::<Vec<_>>(), [Some(1), Some(-3), Some(2), None]);
        let id = h.list(&k).unwrap()[0].id;
        assert!(h.data("/other.md", id).is_err(), "다른 문서의 기록은 못 읽는다");
        h.forget(&k).unwrap();
        assert!(h.list(&k).unwrap().is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn autosaves_merge_but_saves_stay() {
        let d = dir("auto");
        let (h, p) = (History::in_memory(), d.join("a.md"));
        for (t, src) in [("0", "external"), ("01", "auto"), ("012", "auto"), ("0123", "app"), ("01234", "auto"), ("012345", "auto")] {
            write(&h, &p, t, src);
        }
        assert_eq!(of(&h, &p), s(&[("auto", "012345"), ("app", "0123"), ("first", "0")]));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn follows_moves() {
        let d = dir("move");
        let (h, a, b, c) = (History::in_memory(), d.join("a.md"), d.join("b.md"), d.join("c.md"));
        write(&h, &a, "1", "external");
        write(&h, &a, "12", "app");
        fs::rename(&a, &b).unwrap();
        h.moved(&a.to_string_lossy(), &b.to_string_lossy());
        assert_eq!(of(&h, &b).len(), 2);
        fs::rename(&b, &c).unwrap(); // 앱 밖에서
        h.note(&c, "external", |_| true).unwrap();
        assert_eq!((of(&h, &c).len(), of(&h, &b).len()), (2, 0), "앱 밖에서 옮겨도 잇는다");
        fs::copy(&c, &a).unwrap();
        h.note(&a, "external", |_| true).unwrap();
        assert_eq!((of(&h, &a).len(), of(&h, &c).len()), (1, 2), "복사본은 따로");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn diffs_changed_lines_only() {
        let old: String = (1..=40).map(|i| format!("줄 {i}\n")).collect();
        let new = old.replace("줄 5\n", "줄 다섯\n").replace("줄 30\n", "");
        let r = diff(old.as_bytes(), new.as_bytes());
        let pick = |c: char| r.lines.iter().filter(|l| l.0 == c).map(|l| l.1.as_str()).collect::<Vec<_>>();
        assert_eq!((pick('-'), pick('+'), pick('@').len(), pick(' ').len()), (vec!["줄 5", "줄 30"], vec!["줄 다섯"], 1, 12));
        assert!(diff(b"x\n", b"x\n").lines.is_empty());
        let big = diff(b"", "a\n".repeat(DIFF_LINES + 5).as_bytes());
        assert!(big.cut && big.lines.len() == DIFF_LINES);
    }
}
