//! 이력 저장소(SQLite). 내용은 압축해 담고, 같은 내용은 한 번만 담는다.

use super::{HistoryStore, New, Result, Rev};
use crate::db;
use crate::index::Stamp;
use rusqlite::{params, Connection, OptionalExtension};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;

/// 표 구조를 바꾸면 여기 단계를 더한다. 이미 나간 단계는 고치지 않는다
const MIGRATIONS: [&str; 1] = ["
CREATE TABLE files(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, mtime INTEGER NOT NULL, size INTEGER NOT NULL);
CREATE TABLE blobs(id INTEGER PRIMARY KEY, hash BLOB NOT NULL UNIQUE, size INTEGER NOT NULL, chars INTEGER NOT NULL, data BLOB NOT NULL);
-- began = 이어진 자동 저장을 하나로 묶을 때 그 첫 때
CREATE TABLE revs(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
  blob INTEGER NOT NULL REFERENCES blobs(id),
  at INTEGER NOT NULL,
  began INTEGER NOT NULL,
  source TEXT NOT NULL);
CREATE INDEX revs_file ON revs(file, id);
CREATE INDEX revs_blob ON revs(blob);
"];

/// 이 시간(초) 안에 이어진 자동 저장은 한 기록으로 묶는다
const AUTO_SPAN: i64 = 300;
/// 문서마다 남기는 기록 수
const MAX_REVS: i64 = 50;
/// 이보다 오래된 것(초)은 하루에 마지막 하나만
const DAILY_AFTER: i64 = 7 * 86400;

pub struct SqliteHistory(Mutex<Connection>);

impl SqliteHistory {
    /// 깨졌으면 옆으로 치우고 새로 시작한다 — 이력이 없어도 문서는 그대로다
    pub fn open(path: &Path) -> Result<SqliteHistory> {
        let conn = match db::open(path, prepare) {
            Err(e) if db::is_broken(&e) => {
                eprintln!("[letsview] 이력 DB 가 깨져 옆으로 치우고 새로 시작한다: {e}");
                db::set_aside(path).map_err(|e| e.to_string())?;
                db::open(path, prepare)
            }
            r => r,
        }
        .map_err(|e| e.to_string())?;
        if version(&conn).map_err(|e| e.to_string())? > MIGRATIONS.len() {
            return Err("더 새 버전의 LetsView 가 쓰던 이력 DB".into());
        }
        Ok(SqliteHistory(Mutex::new(conn)))
    }

    #[cfg(test)]
    pub fn in_memory() -> SqliteHistory {
        let mut c = Connection::open_in_memory().unwrap();
        prepare(&mut c).unwrap();
        SqliteHistory(Mutex::new(c))
    }

    fn run<T>(&self, f: impl FnOnce(&mut Connection) -> rusqlite::Result<T>) -> Result<T> {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner())).map_err(|e| e.to_string())
    }
}

fn version(c: &Connection) -> rusqlite::Result<usize> {
    c.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).map(|v| v as usize)
}

fn prepare(c: &mut Connection) -> rusqlite::Result<()> {
    // secure_delete: 이력을 지우면 파일 안에서도 지운다(비밀번호를 적었다가 지운 문서 등)
    c.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")?;
    if version(c)? == 0 {
        c.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; VACUUM;")?; // 버린 만큼 파일을 줄일 수 있게. 표를 만들기 전에만 정할 수 있다
    }
    let tx = db::write_tx(c)?;
    let v = version(&tx)?;
    for sql in MIGRATIONS.iter().skip(v) {
        tx.execute_batch(sql)?;
    }
    if v < MIGRATIONS.len() {
        tx.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
    }
    tx.commit()
}

fn pack(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    // 메모리에 쓰는 것이라 실패하지 않는다
    e.write_all(data).and_then(|_| e.finish()).unwrap_or_default()
}

fn unpack(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![];
    flate2::read::DeflateDecoder::new(data).read_to_end(&mut out).map_err(|e| format!("이력을 풀지 못함: {e}"))?;
    Ok(out)
}

fn file_id(c: &Connection, path: &str) -> rusqlite::Result<Option<i64>> {
    c.query_row("SELECT id FROM files WHERE path=?1", [path], |r| r.get(0)).optional()
}

/// 아무 기록도 쓰지 않는 내용을 버린다
fn sweep(c: &Connection) -> rusqlite::Result<usize> {
    c.execute("DELETE FROM blobs WHERE NOT EXISTS(SELECT 1 FROM revs WHERE blob=blobs.id)", [])
}

/// 비운 자리를 파일에서 돌려주고, 지운 내용이 -wal 에 남지 않게 한다. 다른 앱이 읽는 중이면 다음에 된다
fn shrink(c: &Connection) {
    for sql in ["PRAGMA incremental_vacuum", "PRAGMA wal_checkpoint(TRUNCATE)"] {
        let _ = c.prepare(sql).and_then(|mut s| {
            let mut rows = s.query([])?;
            while rows.next()?.is_some() {}
            Ok(())
        });
    }
}

impl HistoryStore for SqliteHistory {
    fn seen(&self, path: &str) -> Result<Option<Stamp>> {
        self.run(|c| c.prepare_cached("SELECT mtime, size FROM files WHERE path=?1")?.query_row([path], |r| Ok(Stamp { mtime: r.get(0)?, size: r.get(1)? })).optional())
    }

    fn ending_with(&self, hash: &[u8]) -> Result<Vec<String>> {
        self.run(|c| {
            c.prepare_cached("SELECT f.path FROM blobs b JOIN revs r ON r.blob=b.id JOIN files f ON f.id=r.file WHERE b.hash=?1 AND r.id=(SELECT max(id) FROM revs WHERE file=f.id)")?
                .query_map([hash], |r| r.get(0))?
                .collect()
        })
    }

    fn put(&self, n: &New) -> Result<bool> {
        self.run(|c| {
            let tx = db::write_tx(c)?;
            tx.execute(
                "INSERT INTO files(path, mtime, size) VALUES(?1,?2,?3) ON CONFLICT(path) DO UPDATE SET mtime=?2, size=?3",
                params![n.path, n.stamp.mtime, n.stamp.size],
            )?;
            let file = file_id(&tx, n.path)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
            let last: Option<(i64, String, i64, Vec<u8>)> = tx
                .query_row("SELECT r.id, r.source, r.began, b.hash FROM revs r JOIN blobs b ON b.id=r.blob WHERE r.file=?1 ORDER BY r.id DESC LIMIT 1", [file], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .optional()?;
            if last.as_ref().is_some_and(|l| l.3 == n.hash) {
                tx.commit()?;
                return Ok(false);
            }
            let blob: i64 = match tx.query_row("SELECT id FROM blobs WHERE hash=?1", [n.hash], |r| r.get(0)).optional()? {
                Some(id) => id,
                None => {
                    let chars = String::from_utf8_lossy(n.data).chars().count() as i64;
                    tx.execute("INSERT INTO blobs(hash, size, chars, data) VALUES(?1,?2,?3,?4)", params![n.hash, n.data.len() as i64, chars, pack(n.data)])?;
                    tx.last_insert_rowid()
                }
            };
            let mut dropped = 0;
            match &last {
                // 이어진 자동 저장(또는 그 끝의 저장)은 묶는다. 직접 저장한 것은 덮지 않는다
                Some((id, src, began, _)) if src == "auto" && matches!(n.source, "auto" | "app") && (0..AUTO_SPAN).contains(&(n.at - began)) => {
                    dropped += tx.execute("UPDATE revs SET blob=?2, at=?3, source=?4 WHERE id=?1", params![id, blob, n.at, n.source])?;
                }
                _ => {
                    let source = if last.is_some() { n.source } else { "first" };
                    tx.execute("INSERT INTO revs(file, blob, at, began, source) VALUES(?1,?2,?3,?3,?4)", params![file, blob, n.at, source])?;
                }
            }
            dropped += tx.execute(
                "DELETE FROM revs WHERE file=?1 AND (
                   id NOT IN (SELECT id FROM revs WHERE file=?1 ORDER BY id DESC LIMIT ?2)
                   OR (at<?3 AND id NOT IN (SELECT max(id) FROM revs WHERE file=?1 GROUP BY at/86400) AND id<>(SELECT max(id) FROM revs WHERE file=?1)))",
                params![file, MAX_REVS, n.at - DAILY_AFTER],
            )?;
            if dropped > 0 {
                sweep(&tx)?;
            }
            tx.commit()?;
            Ok(true)
        })
    }

    fn list(&self, path: &str) -> Result<Vec<Rev>> {
        self.run(|c| {
            c.prepare_cached(
                "SELECT r.id, r.at, r.source, b.size, b.chars - lag(b.chars) OVER (ORDER BY r.id) FROM revs r JOIN blobs b ON b.id=r.blob
                 WHERE r.file=(SELECT id FROM files WHERE path=?1) ORDER BY r.id DESC",
            )?
            .query_map([path], |r| Ok(Rev { id: r.get(0)?, at: r.get(1)?, source: r.get(2)?, size: r.get(3)?, delta: r.get(4)? }))?
            .collect()
        })
    }

    fn data(&self, path: &str, id: i64) -> Result<Vec<u8>> {
        let packed: Option<Vec<u8>> = self.run(|c| {
            c.query_row("SELECT b.data FROM revs r JOIN blobs b ON b.id=r.blob JOIN files f ON f.id=r.file WHERE r.id=?1 AND f.path=?2", params![id, path], |r| r.get(0)).optional()
        })?;
        unpack(&packed.ok_or("그 기록이 없음 — 정리되었을 수 있다")?)
    }

    fn moved(&self, old: &str, new: &str) -> Result<()> {
        self.run(|c| {
            let tx = db::write_tx(c)?;
            if let Some(from) = file_id(&tx, old)?.filter(|_| old != new) {
                // 새 자리에 전에 있던 문서의 이력은 이 문서의 앞 이력으로 둔다(버리지 않는다)
                if let Some(to) = file_id(&tx, new)? {
                    tx.execute("UPDATE revs SET file=?1 WHERE file=?2", [from, to])?;
                    tx.execute("DELETE FROM files WHERE id=?1", [to])?;
                }
                tx.execute("UPDATE files SET path=?2 WHERE id=?1", params![from, new])?;
            }
            tx.commit()
        })
    }

    fn forget(&self, path: &str) -> Result<()> {
        self.run(|c| {
            let tx = db::write_tx(c)?;
            tx.execute("DELETE FROM files WHERE path=?1", [path])?;
            sweep(&tx)?;
            tx.commit()?;
            shrink(c);
            Ok(())
        })
    }

    fn trim(&self, max: i64) -> Result<()> {
        self.run(|c| {
            let mut any = false;
            while c.query_row("SELECT coalesce(sum(length(data)),0) FROM blobs", [], |r| r.get::<_, i64>(0))? > max {
                let tx = db::write_tx(c)?;
                let n = tx.execute("DELETE FROM revs WHERE id IN (SELECT id FROM revs r WHERE id<>(SELECT max(id) FROM revs WHERE file=r.file) ORDER BY id LIMIT 50)", [])?;
                sweep(&tx)?;
                tx.commit()?;
                any = true;
                if n == 0 {
                    break; // 문서마다 마지막 하나씩만 남았다
                }
            }
            if any {
                shrink(c);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(s: &SqliteHistory, path: &str, text: &str, at: i64) {
        let hash = <sha2::Sha256 as sha2::Digest>::digest(text.as_bytes());
        s.put(&New { path, stamp: Stamp { mtime: at, size: text.len() as i64 }, hash: &hash, data: text.as_bytes(), at, source: "app" }).unwrap();
    }

    #[test]
    fn thins_old_and_limits() {
        let s = SqliteHistory::in_memory();
        let day = 86400;
        for i in 0..40 {
            put(&s, "/a.md", &format!("옛 {i}"), 100 * day + i * 3600 / 2); // 하루 안에 40 번
        }
        assert_eq!(s.list("/a.md").unwrap().len(), 40, "7 일 안은 그대로");
        put(&s, "/a.md", "지금", 120 * day);
        assert_eq!(s.list("/a.md").unwrap().len(), 2, "오래된 날은 마지막 하나");
        for i in 0..80 {
            put(&s, "/a.md", &format!("새 {i}"), 120 * day + i);
        }
        assert_eq!(s.list("/a.md").unwrap().len(), MAX_REVS as usize);
        let n: i64 = s.run(|c| c.query_row("SELECT count(*) FROM blobs", [], |r| r.get(0))).unwrap();
        assert_eq!(n, MAX_REVS, "안 쓰는 내용은 버린다");
        put(&s, "/b.md", "비", 1);
        s.trim(0).unwrap();
        assert_eq!((s.list("/a.md").unwrap().len(), s.list("/b.md").unwrap().len()), (1, 1), "마지막 기록은 남는다");
    }

    #[test]
    fn forget_leaves_no_trace_and_broken_starts_over() {
        let d = std::env::temp_dir().join(format!("lv-histdb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let p = d.join("history.sqlite3");
        let secret: String = (0..4000u32).map(|i| char::from_u32(0xAC00 + i * 7919 % 11000).unwrap()).collect(); // 잘 안 눌리는 글
        let packed = pack(secret.as_bytes());
        let has = |mark: &[u8]| db::files(&p).iter().filter_map(|f| std::fs::read(f).ok()).any(|b| b.windows(mark.len()).any(|w| w == mark));
        {
            let (s, two) = (SqliteHistory::open(&p).unwrap(), SqliteHistory::open(&p).unwrap()); // 두 앱
            put(&s, "/a.md", &secret, 1);
            put(&two, "/b.md", "남는 글", 2);
            assert!(has(&packed[100..140]));
            let before = std::fs::metadata(&p).unwrap().len();
            s.forget("/a.md").unwrap();
            assert!(!has(&packed[100..140]), "DB 파일과 -wal 어디에도 없다");
            assert!(std::fs::metadata(&p).unwrap().len() <= before.max(40960));
            assert_eq!(s.list("/b.md").unwrap().len(), 1);
        }
        std::fs::write(&p, vec![7u8; 5000]).unwrap();
        for f in &db::files(&p)[1..] {
            let _ = std::fs::remove_file(f);
        }
        let s = SqliteHistory::open(&p).unwrap();
        assert!(s.list("/b.md").unwrap().is_empty());
        put(&s, "/b.md", "다시", 3);
        s.run(|c| c.pragma_update(None, "user_version", 99)).unwrap();
        drop(s);
        assert!(SqliteHistory::open(&p).is_err(), "새 버전의 DB 는 건드리지 않는다");
        let _ = std::fs::remove_dir_all(&d);
    }
}
