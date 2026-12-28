//! 문서 색인 — 제목·본문을 저장소에 남겨, 바뀐 문서만 다시 읽는다(앱을 다시 켜도 유지).
//!
//! - `Index`: 규칙. 무엇을 다시 읽을지, 못 읽은 문서 처리, 검색어가 실제로 들어 있는지 확인. 어떤 DB 인지 모른다.
//! - `Store`: 저장소가 할 일. 앱이 필요한 일 단위로 정한다(SQL·DB 타입이 드러나지 않는다).
//! - `sqlite::SqliteStore`: 지금 쓰는 구현.
//!
//! 여기 든 것은 모두 문서에서 다시 만들 수 있다. 저장소 오류는 기능을 막지 않는다: 부르는 쪽이 파일을 직접 읽는다.

mod sqlite;

pub use sqlite::SqliteStore;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

/// 파일이 그대로인지 보는 값 — 수정 시각(ns)과 크기
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp {
    pub mtime: i64,
    pub size: i64,
}

/// 기억해 둔 문서 정보
#[derive(Clone, Debug)]
pub struct Meta {
    pub stamp: Stamp,
    pub title: String,
    pub info: String,
    /// 문서에 적힌 태그
    pub tags: Vec<String>,
    /// 본문을 색인한 때의 파일 상태(None = 아직)
    pub body: Option<Stamp>,
}

/// 넣을 문서 정보
pub struct Entry<'a> {
    pub path: &'a str,
    pub stamp: Stamp,
    pub title: &'a str,
    pub info: &'a str,
    pub tags: &'a [String],
}

/// 넣을 본문(소문자). stamp 가 None 이면 '색인했다' 고 적지 않는다 = 다음 실행에서 다시 읽는다
pub struct Body<'a> {
    pub path: &'a str,
    pub stamp: Option<Stamp>,
    pub text: String,
}

#[derive(Debug)]
pub struct StoreError(pub String);
impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
pub type Result<T> = std::result::Result<T, StoreError>;

/// 색인 저장소. 여러 스레드가 함께 부른다 — 잠금은 구현이 맡는다. 쓰기는 호출 하나가 전부 되거나 전혀 안 된다.
pub trait Store: Send + Sync {
    /// 모든 문서 정보(경로 →)
    fn metas(&self) -> Result<HashMap<String, Meta>>;
    /// 문서 정보를 넣거나 고치고(있던 본문은 그대로), gone 은 본문까지 지운다
    fn update(&self, changed: &[Entry], gone: &[&str]) -> Result<()>;
    /// 본문을 넣거나 바꾼다. 문서 정보가 없는 경로는 건너뛴다
    fn put_bodies(&self, bodies: &[Body]) -> Result<()>;
    /// 낱말(소문자)이 모두 들었을 수 있는 문서마다 each(경로, 본문).
    /// 맞는 문서를 빠뜨리면 안 되고, 안 맞는 문서가 섞이는 것은 된다(Index 가 확인한다)
    fn candidates(&self, words: &[String], each: &mut dyn FnMut(&str, &str)) -> Result<()>;
}

pub struct Index {
    store: Box<dyn Store>,
    /// 본문 색인은 한 번에 하나만
    indexing: Mutex<()>,
    /// 이번 실행에서 본문을 못 읽은 문서 — 검색마다 다시 시도하지 않는다. 저장하지 않아 다음 실행에서 다시 해 본다
    failed: Mutex<HashMap<String, Stamp>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 오류는 기록하고 None
fn logged<T>(what: &str, r: Result<T>) -> Option<T> {
    r.map_err(|e| eprintln!("[letsview] 색인 {what} 실패: {e}")).ok()
}

impl Index {
    pub fn new(store: impl Store + 'static) -> Index {
        Index { store: Box::new(store), indexing: Mutex::new(()), failed: Mutex::default() }
    }

    #[cfg(test)]
    pub fn in_memory() -> Index {
        Index::new(SqliteStore::in_memory())
    }

    /// 기억해 둔 문서 정보 전부. 오류면 비어 있다 = 모두 새로 읽는다
    pub fn metas(&self) -> HashMap<String, Meta> {
        logged("읽기", self.store.metas()).unwrap_or_default()
    }

    /// 새로 읽은 제목을 넣고, 목록에서 없어진 문서를 뺀다
    pub fn update(&self, changed: &[Entry], gone: &[&str]) {
        logged("쓰기", self.store.update(changed, gone));
    }

    /// 본문이 없거나 낡은 문서만 read 로 읽어 색인한다. read 가 None 이면 이번 실행에서는 다시 읽지 않는다
    pub fn refresh_bodies<'a>(&self, docs: impl Iterator<Item = (&'a str, Stamp)>, read: impl Fn(&str) -> Option<String>) {
        const BATCH_BYTES: usize = 4 * 1024 * 1024;
        const BATCH_DOCS: usize = 200;
        let _one = lock(&self.indexing);
        let known = self.metas();
        let stale: Vec<_> = {
            let mut failed = lock(&self.failed);
            failed.retain(|p, _| known.contains_key(p));
            docs.filter(|(p, s)| known.get(*p).is_some_and(|m| m.body != Some(*s)) && failed.get(*p) != Some(s)).collect()
        };
        let mut batch: Vec<Body> = Vec::new();
        let mut bytes = 0;
        for (path, stamp) in stale {
            // 못 읽었으면 빈 본문 — 옛 본문이 남아 걸리지 않게 하되, 색인했다고 적지는 않는다
            let read = read(path);
            if read.is_none() {
                lock(&self.failed).insert(path.to_string(), stamp);
            }
            let body = Body { path, stamp: read.is_some().then_some(stamp), text: read.unwrap_or_default().to_lowercase() };
            bytes += body.text.len();
            batch.push(body);
            if bytes >= BATCH_BYTES || batch.len() >= BATCH_DOCS {
                if logged("본문 쓰기", self.store.put_bodies(&batch)).is_none() {
                    return;
                }
                batch.clear();
                bytes = 0;
            }
        }
        if !batch.is_empty() {
            logged("본문 쓰기", self.store.put_bodies(&batch));
        }
    }

    /// 낱말(소문자)이 모두 든 문서마다 found(경로, 소문자 본문)를 부른다.
    /// 저장소 오류면 false(이미 부른 것은 버릴 것) — 부르는 쪽이 파일을 직접 읽는다
    pub fn search(&self, words: &[String], mut found: impl FnMut(&str, &str)) -> bool {
        let r = self.store.candidates(words, &mut |path, text| {
            if words.iter().all(|w| text.contains(w.as_str())) {
                found(path, text);
            }
        });
        logged("검색", r).is_some()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::Arc;

    /// 가장 단순한 저장소 — 후보를 좁히지 않는다. Index 규칙이 SQLite 에 기대지 않는지 본다. broken 이면 모든 호출이 오류
    #[derive(Default, Clone)]
    pub struct FakeStore {
        docs: Arc<Mutex<HashMap<String, (Meta, String)>>>,
        pub broken: Arc<std::sync::atomic::AtomicBool>,
    }
    impl FakeStore {
        fn docs(&self) -> Result<MutexGuard<'_, HashMap<String, (Meta, String)>>> {
            if self.broken.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(StoreError("시험용 오류".into()));
            }
            Ok(lock(&self.docs))
        }
    }
    impl Store for FakeStore {
        fn metas(&self) -> Result<HashMap<String, Meta>> {
            Ok(self.docs()?.iter().map(|(p, d)| (p.clone(), d.0.clone())).collect())
        }
        fn update(&self, changed: &[Entry], gone: &[&str]) -> Result<()> {
            let mut docs = self.docs()?;
            for e in changed {
                let old = docs.remove(e.path);
                let body = old.as_ref().and_then(|o| o.0.body);
                let meta = Meta { stamp: e.stamp, title: e.title.into(), info: e.info.into(), tags: e.tags.to_vec(), body };
                docs.insert(e.path.into(), (meta, old.map(|o| o.1).unwrap_or_default()));
            }
            for p in gone {
                docs.remove(*p);
            }
            Ok(())
        }
        fn put_bodies(&self, bodies: &[Body]) -> Result<()> {
            let mut docs = self.docs()?;
            for b in bodies {
                if let Some(d) = docs.get_mut(b.path) {
                    d.0.body = b.stamp;
                    d.1 = b.text.clone();
                }
            }
            Ok(())
        }
        fn candidates(&self, _: &[String], each: &mut dyn FnMut(&str, &str)) -> Result<()> {
            self.docs()?.iter().for_each(|(p, d)| each(p, &d.1));
            Ok(())
        }
    }

    fn both(test: impl Fn(Index)) {
        test(Index::new(SqliteStore::in_memory()));
        test(Index::new(FakeStore::default()));
    }
    fn found(i: &Index, q: &str) -> Vec<String> {
        let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
        let mut v = Vec::new();
        assert!(i.search(&words, |p, _| v.push(p.to_string())));
        v.sort();
        v
    }
    const S: Stamp = Stamp { mtime: 1, size: 1 };
    fn put(i: &Index, path: &str, stamp: Stamp, text: Option<&str>) {
        i.update(&[Entry { path, stamp, title: "제목", info: "3쪽", tags: &["태그 하나".into(), "둘".into()] }], &[]);
        i.refresh_bodies([(path, stamp)].into_iter(), |_| text.map(String::from));
    }

    #[test]
    fn short_korean_punctuation_and_nul() {
        both(|i| {
            put(&i, "a", S, Some("봄날 산책 my_module 0.07 m (#1234)"));
            put(&i, "b", S, Some("산 책 \0 뒤쪽 글 100% \"따옴표\" 😀끝"));
            assert_eq!(found(&i, "산책"), ["a"], "두 글자, 띄어 쓴 것은 아님");
            assert_eq!(found(&i, "책"), ["a", "b"], "한 글자");
            assert_eq!(found(&i, "y_mo #1234 0.07"), ["a"], "구두점·낱말 가운데");
            assert_eq!(found(&i, "100% \"따 😀"), ["b"], "NUL 뒤·따옴표·BMP 밖");
            assert!(found(&i, "OR NOT").is_empty());
            assert!(found(&i, &"산책".repeat(500)).is_empty(), "긴 검색어");
        });
    }

    #[test]
    fn changed_removed_and_failed() {
        both(|i| {
            put(&i, "a", S, Some("옛글"));
            let m = &i.metas()["a"];
            assert_eq!((m.stamp, m.title.as_str(), m.info.as_str(), m.body), (S, "제목", "3쪽", Some(S)));
            assert_eq!(m.tags, ["태그 하나", "둘"]);
            let s2 = Stamp { mtime: 2, size: 1 };
            put(&i, "a", s2, Some("새글"));
            assert!(found(&i, "옛글").is_empty());
            assert_eq!(found(&i, "새글"), ["a"]);
            i.refresh_bodies([("a", s2), ("없는 문서", S)].into_iter(), |_| panic!("그대로인 문서·모르는 문서는 읽지 않는다"));
            // 못 읽으면 옛 본문이 걸리지 않고, 이번 실행에서는 다시 읽지 않으며, 색인했다고 적지 않는다
            let s3 = Stamp { mtime: 3, size: 1 };
            put(&i, "a", s3, None);
            assert!(found(&i, "새글").is_empty());
            i.refresh_bodies([("a", s3)].into_iter(), |_| panic!("실패한 문서"));
            assert_eq!(i.metas()["a"].body, None);
            i.update(&[], &["a"]);
            assert!(i.metas().is_empty() && found(&i, "제").is_empty());
        });
    }
}
