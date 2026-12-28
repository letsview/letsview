//! SQLite 저장소 — SQL·FTS5·표 판·손상 복구는 모두 이 파일 안에만 있다.
//!
//! 후보 찾기: `grams`(글자·두 글자 조각 → 문서)로 좁힌다. 한글 두 글자 낱말도 걸린다(FTS5 trigram 은 세 글자부터).

use super::{Body, Entry, Meta, Result, Stamp, Store, StoreError};
use crate::db;
use rusqlite::{params, Connection};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// 표 구조·본문 뽑는 방식이 바뀌면 올린다 — 옛 색인은 버리고 다시 만든다
const VERSION: i64 = 2;
/// 후보 좁히기에 쓰는 조각 수 상한 — 긴 글을 붙여 넣어도 질의가 커지지 않게(덜 좁혀질 뿐이다)
const MAX_QUERY_GRAMS: usize = 32;

const SCHEMA: &str = "
CREATE TABLE files(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, mtime INTEGER NOT NULL, size INTEGER NOT NULL,
  title TEXT NOT NULL, info TEXT NOT NULL, tags TEXT NOT NULL, body_mtime INTEGER, body_size INTEGER);
CREATE TABLE body(id INTEGER PRIMARY KEY, text TEXT NOT NULL);
CREATE VIRTUAL TABLE grams USING fts5(g, content='', contentless_delete=1, detail=none, tokenize='ascii');
";

pub struct SqliteStore {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
}

impl SqliteStore {
    /// 파일을 열 수 없으면 이번 실행은 메모리에 둔다
    pub fn open(path: &Path) -> SqliteStore {
        let conn = open_file(path).unwrap_or_else(|e| {
            eprintln!("[letsview] 색인을 열 수 없어 이번 실행은 메모리에 둔다: {}: {e}", path.display());
            memory()
        });
        SqliteStore { conn: Mutex::new(conn), path: Some(path.to_path_buf()) }
    }

    #[cfg(test)]
    pub fn in_memory() -> SqliteStore {
        SqliteStore { conn: Mutex::new(memory()), path: None }
    }

    /// DB 가 깨진 오류면 새로 만들어 두고(다음 호출부터 쓸 수 있다) 오류를 돌려준다
    fn run<T>(&self, f: impl FnOnce(&mut Connection) -> rusqlite::Result<T>) -> Result<T> {
        let mut c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut c).map_err(|e| {
            if db::is_broken(&e) {
                *c = memory(); // 파일을 지우기 전에 연결부터 닫는다(Windows)
                if let Some(p) = &self.path {
                    remove_files(p);
                    match open_file(p) {
                        Ok(n) => *c = n,
                        Err(e) => eprintln!("[letsview] 색인을 다시 만들지 못함: {e}"),
                    }
                }
            }
            StoreError(e.to_string())
        })
    }
}

impl Store for SqliteStore {
    fn metas(&self) -> Result<HashMap<String, Meta>> {
        self.run(|c| {
            let mut st = c.prepare_cached("SELECT path, mtime, size, title, info, body_mtime, body_size, tags FROM files")?;
            let rows = st.query_map([], |r| {
                let body = match (r.get::<_, Option<i64>>(5)?, r.get::<_, Option<i64>>(6)?) {
                    (Some(mtime), Some(size)) => Some(Stamp { mtime, size }),
                    _ => None,
                };
                Ok((r.get(0)?, Meta { stamp: Stamp { mtime: r.get(1)?, size: r.get(2)? }, title: r.get(3)?, info: r.get(4)?, tags: r.get_ref(7)?.as_str()?.lines().map(String::from).collect(), body }))
            })?;
            rows.collect()
        })
    }

    fn update(&self, changed: &[Entry], gone: &[&str]) -> Result<()> {
        self.run(|c| {
            let tx = db::write_tx(c)?;
            {
                let mut put = tx.prepare_cached(
                    "INSERT INTO files(path, mtime, size, title, info, tags) VALUES(?1,?2,?3,?4,?5,?6)
                     ON CONFLICT(path) DO UPDATE SET mtime=?2, size=?3, title=?4, info=?5, tags=?6",
                )?;
                for e in changed {
                    put.execute(params![e.path, e.stamp.mtime, e.stamp.size, e.title, e.info, e.tags.join("\n")])?;
                }
                for path in gone {
                    for sql in [
                        "DELETE FROM grams WHERE rowid=(SELECT id FROM files WHERE path=?1)",
                        "DELETE FROM body WHERE id=(SELECT id FROM files WHERE path=?1)",
                        "DELETE FROM files WHERE path=?1",
                    ] {
                        tx.prepare_cached(sql)?.execute([path])?;
                    }
                }
            }
            tx.commit()
        })
    }

    fn put_bodies(&self, bodies: &[Body]) -> Result<()> {
        // 조각 뽑기는 오래 걸리므로 연결을 잡기 전에 — 그동안 목록이 기다리지 않는다
        let grams: Vec<String> = bodies.iter().map(|b| grams_of(&b.text).into_iter().collect::<Vec<_>>().join(" ")).collect();
        self.run(|c| {
            let tx = db::write_tx(c)?;
            {
                let mut id_of = tx.prepare_cached("SELECT id FROM files WHERE path=?1")?;
                let mut body = tx.prepare_cached("INSERT OR REPLACE INTO body(id, text) VALUES(?1,?2)")?;
                let mut del = tx.prepare_cached("DELETE FROM grams WHERE rowid=?1")?;
                let mut ins = tx.prepare_cached("INSERT INTO grams(rowid, g) VALUES(?1,?2)")?;
                let mut done = tx.prepare_cached("UPDATE files SET body_mtime=?2, body_size=?3 WHERE id=?1")?;
                for (b, grams) in bodies.iter().zip(&grams) {
                    let id: i64 = match id_of.query_row([b.path], |r| r.get(0)) {
                        Ok(id) => id,
                        Err(rusqlite::Error::QueryReturnedNoRows) => continue, // 그 사이 지워짐
                        Err(e) => return Err(e),
                    };
                    body.execute(params![id, b.text])?;
                    del.execute([id])?;
                    ins.execute(params![id, grams])?;
                    done.execute(params![id, b.stamp.map(|s| s.mtime), b.stamp.map(|s| s.size)])?;
                }
            }
            tx.commit()
        })
    }

    fn candidates(&self, words: &[String], each: &mut dyn FnMut(&str, &str)) -> Result<()> {
        let grams: BTreeSet<String> = words.iter().flat_map(|w| query_grams(w)).collect();
        let q = grams.into_iter().take(MAX_QUERY_GRAMS).collect::<Vec<_>>().join(" AND ");
        if q.is_empty() {
            return Ok(());
        }
        self.run(|c| {
            let mut st = c.prepare_cached("SELECT f.path, b.text FROM grams g JOIN body b ON b.id=g.rowid JOIN files f ON f.id=g.rowid WHERE grams MATCH ?1")?;
            let mut rows = st.query([&q])?;
            while let Some(r) = rows.next()? {
                each(r.get_ref(0)?.as_str()?, r.get_ref(1)?.as_str()?);
            }
            Ok(())
        })
    }
}

/// 조각을 FTS5 ascii 토큰으로 — 구두점도 찾을 수 있게 글자 대신 코드값을 쓴다
fn gram1(a: char) -> String {
    format!("{:x}", a as u32)
}
fn gram2(a: char, b: char) -> String {
    format!("{:x}g{:x}", a as u32, b as u32)
}

/// 본문에 나오는 글자·두 글자 조각(겹치지 않게). 검색어는 공백으로 나누므로 공백이 낀 조각은 필요 없다
fn grams_of(text: &str) -> HashSet<String> {
    let mut pairs: HashSet<(char, char)> = HashSet::new();
    let mut ones: HashSet<char> = HashSet::new();
    let mut prev: Option<char> = None;
    for c in text.chars() {
        if c.is_whitespace() {
            prev = None;
            continue;
        }
        ones.insert(c);
        if let Some(p) = prev {
            pairs.insert((p, c));
        }
        prev = Some(c);
    }
    ones.into_iter().map(gram1).chain(pairs.into_iter().map(|(a, b)| gram2(a, b))).collect()
}

fn query_grams(word: &str) -> Vec<String> {
    let cs: Vec<char> = word.chars().collect();
    match cs.as_slice() {
        [c] => vec![gram1(*c)],
        cs => cs.windows(2).map(|w| gram2(w[0], w[1])).collect(),
    }
}

fn memory() -> Connection {
    let mut c = Connection::open_in_memory().expect("SQLite 메모리 DB");
    prepare(&mut c).expect("색인 표 만들기");
    c
}

fn remove_files(path: &Path) {
    for p in db::files(path) {
        let _ = std::fs::remove_file(p);
    }
}

fn open_file(path: &Path) -> rusqlite::Result<Connection> {
    match db::open(path, prepare) {
        Err(e) if db::is_broken(&e) => {
            eprintln!("[letsview] 색인이 깨져 새로 만든다: {e}");
            remove_files(path);
            db::open(path, prepare)
        }
        r => r,
    }
}

fn prepare(c: &mut Connection) -> rusqlite::Result<()> {
    // 다시 만들 수 있는 자료라 synchronous=NORMAL 로 충분(WAL 에서 깨지지 않고, 정전 때 마지막 몇 건만 잃는다)
    c.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA mmap_size=268435456;")?;
    let tx = db::write_tx(c)?;
    let v: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if v != VERSION {
        tx.execute_batch("DROP TABLE IF EXISTS grams; DROP TABLE IF EXISTS body; DROP TABLE IF EXISTS files;")?;
        tx.execute_batch(SCHEMA)?;
        tx.pragma_update(None, "user_version", VERSION)?;
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(s: &SqliteStore, path: &str, text: &str) {
        let stamp = Stamp { mtime: 1, size: 1 };
        s.update(&[Entry { path, stamp, title: "", info: "", tags: &[] }], &[]).unwrap();
        s.put_bodies(&[Body { path, stamp: Some(stamp), text: text.into() }]).unwrap();
    }
    fn found(s: &SqliteStore, w: &str) -> Vec<String> {
        let mut v = Vec::new();
        s.candidates(&[w.to_string()], &mut |p, _| v.push(p.to_string())).unwrap();
        v
    }

    #[test]
    fn grams_narrow_candidates() {
        let s = SqliteStore::in_memory();
        put(&s, "a", "봄날 산책");
        put(&s, "b", "산 책");
        assert_eq!(found(&s, "산책"), ["a"], "조각으로 실제로 좁힌다");
        assert!(found(&s, "OR").is_empty(), "FTS 문법으로 읽지 않는다");
    }

    #[test]
    fn survives_reopen_and_rebuilds_when_broken_or_old() {
        let dir = std::env::temp_dir().join(format!("lv-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = dir.join("new/index.sqlite3");
        put(&SqliteStore::open(&db), "a", "남는 본문");
        assert_eq!(found(&SqliteStore::open(&db), "본문"), ["a"], "다시 열어도 유지");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&db).unwrap().permissions().mode() & 0o777, 0o600);
        }
        Connection::open(&db).unwrap().pragma_update(None, "user_version", 999).unwrap();
        assert!(SqliteStore::open(&db).metas().unwrap().is_empty(), "다른 판이면 새로");
        std::fs::write(&db, "SQLite 가 아닌 파일 ".repeat(500)).unwrap();
        let s = SqliteStore::open(&db);
        assert!(s.metas().unwrap().is_empty());
        put(&s, "b", "다시 만든 색인");
        // 쓰는 도중 깨짐을 만나면: 그 호출은 오류, 다음 호출부터는 새 색인
        let broken = || rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), None);
        assert!(s.run(|_| Err::<(), _>(broken())).is_err());
        assert!(s.metas().unwrap().is_empty());
        put(&s, "c", "또 만든 색인");
        drop(s);
        assert_eq!(found(&SqliteStore::open(&db), "색인"), ["c"], "새 색인도 디스크에 남긴다");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 앱 두 개(연결 둘)가 같은 색인을, 각각 여러 스레드로 함께 읽고 쓴다 — 오류·잃은 쓰기·반쪽 결과가 없어야 한다
    #[test]
    fn two_connections_and_threads_share_one_file() {
        let dir = std::env::temp_dir().join(format!("lv-index-multi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = dir.join("index.sqlite3");
        let start = std::sync::Barrier::new(2);
        let stores: Vec<SqliteStore> = std::thread::scope(|t| {
            let open = || t.spawn(|| { start.wait(); SqliteStore::open(&db) });
            [open(), open()].map(|h| h.join().unwrap()).into()
        });
        std::thread::scope(|t| {
            for (n, s) in stores.iter().enumerate() {
                for w in 0..2 {
                    t.spawn(move || {
                        for i in 0..60 {
                            put(s, "함께", &format!("공통낱말 판{n}{w}{i}"));
                            put(s, &format!("{n}-{w}-{i}"), &format!("공통낱말 {i}"));
                        }
                    });
                }
                t.spawn(move || {
                    for _ in 0..100 {
                        s.candidates(&["공통낱말".into()], &mut |_, text| assert!(text.starts_with("공통낱말"))).unwrap();
                        s.metas().unwrap();
                    }
                });
            }
        });
        for s in &stores {
            assert_eq!(found(s, "공통낱말").len(), 2 * 2 * 60 + 1, "두 쪽이 쓴 것이 양쪽에 모두 보인다");
        }
        let ok: String = stores[0].run(|c| c.query_row("PRAGMA integrity_check", [], |r| r.get(0))).unwrap();
        assert_eq!(ok, "ok");
        drop(stores);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
