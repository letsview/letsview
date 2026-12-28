//! 태그 저장소(SQLite). 태그는 다시 만들 수 없으므로 색인과 달리 어떤 경우에도 지우고 새로 만들지 않는다.

use super::{Mark, Result, TagStore, Tagged};
use crate::db;
use crate::index::Stamp;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

/// 표 구조를 바꾸면 여기 단계를 더한다(MIGRATIONS[n] = n 판 → n+1 판). 이미 나간 단계는 고치지 않는다
const MIGRATIONS: [&str; 1] = ["
CREATE TABLE files(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, mtime INTEGER NOT NULL, size INTEGER NOT NULL, hash TEXT NOT NULL);
CREATE TABLE tags(id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, name TEXT NOT NULL);
-- live 0 = 뗀 기록(다른 PC 와 맞출 때 되살아나지 않게 남긴다), at = 달거나 뗀 시각(unix ms)
CREATE TABLE file_tags(
  file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
  tag INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  live INTEGER NOT NULL,
  at INTEGER NOT NULL,
  PRIMARY KEY(file, tag)) WITHOUT ROWID;
CREATE INDEX file_tags_tag ON file_tags(tag);
"];

pub struct SqliteTags(Mutex<Connection>);

impl SqliteTags {
    /// 없거나 깨졌으면 사본(backup)에서 되살린다. 깨진 파일은 옆으로 치운다
    pub fn open(path: &Path, backup: &Path) -> Result<SqliteTags> {
        let mut fresh = !path.exists();
        let conn = match db::open(path, prepare) {
            Err(e) if db::is_broken(&e) => {
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                eprintln!("[letsview] 태그 DB 가 깨져 옆으로 치우고 사본에서 되살린다: {e}");
                for f in db::files(path).iter().filter(|f| f.exists()) {
                    let mut to = f.clone().into_os_string();
                    to.push(format!(".broken-{at}"));
                    std::fs::rename(f, to).map_err(|e| e.to_string())?;
                }
                fresh = true;
                db::open(path, prepare)
            }
            r => r,
        }
        .map_err(|e| e.to_string())?;
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if version as usize > MIGRATIONS.len() {
            return Err("더 새 버전의 LetsView 가 쓰던 태그 DB".into());
        }
        let s = SqliteTags(Mutex::new(conn));
        if fresh && backup.exists() {
            if let Err(e) = s.restore(backup) {
                // 빈 DB 를 남기면 다음 실행이 멀쩡한 줄 알고 사본을 덮어쓴다 — 방금 만든 것을 치우고 다음에 다시 해 본다
                drop(s);
                for f in db::files(path) {
                    let _ = std::fs::remove_file(f);
                }
                return Err(format!("태그 사본({})에서 되살리지 못함: {e}", backup.display()));
            }
        }
        Ok(s)
    }

    fn restore(&self, backup: &Path) -> Result<()> {
        let text = std::fs::read_to_string(backup).map_err(|e| e.to_string())?;
        let all: Vec<Tagged> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        self.merge(&all).map(|_| ())
    }

    #[cfg(test)]
    pub fn in_memory() -> SqliteTags {
        let mut c = Connection::open_in_memory().unwrap();
        prepare(&mut c).unwrap();
        SqliteTags(Mutex::new(c))
    }

    fn run<T>(&self, f: impl FnOnce(&mut Connection) -> rusqlite::Result<T>) -> Result<T> {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner())).map_err(|e| e.to_string())
    }
}

fn prepare(c: &mut Connection) -> rusqlite::Result<()> {
    // 태그는 잃으면 안 되므로 색인과 달리 저장마다 디스크까지 내려쓴다
    c.execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
    let ok: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if ok != "ok" {
        return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), Some(ok)));
    }
    let tx = db::write_tx(c)?;
    let v = tx.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? as usize;
    for sql in MIGRATIONS.iter().skip(v) {
        tx.execute_batch(sql)?;
    }
    if v < MIGRATIONS.len() {
        tx.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
    }
    tx.commit()
}

fn file_id(c: &Connection, path: &str) -> rusqlite::Result<Option<i64>> {
    c.query_row("SELECT id FROM files WHERE path=?1", [path], |r| r.get(0)).optional()
}

/// 문서 줄을 확인한다(없으면 만든다). 있던 파일 상태는 그대로 둔다
fn ensure_file(c: &Connection, path: &str, mtime: i64, size: i64, hash: &str) -> rusqlite::Result<i64> {
    c.execute("INSERT OR IGNORE INTO files(path, mtime, size, hash) VALUES(?1,?2,?3,?4)", params![path, mtime, size, hash])?;
    c.query_row("SELECT id FROM files WHERE path=?1", [path], |r| r.get(0))
}

/// 태그 id(없으면 만든다). 지금 아무 문서에도 안 달린 태그면 새로 적은 대소문자를 따른다
fn tag_id(c: &Connection, name: &str) -> rusqlite::Result<i64> {
    let key = name.to_lowercase();
    c.execute(
        "INSERT INTO tags(key, name) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET name=?2
         WHERE NOT EXISTS(SELECT 1 FROM file_tags x WHERE x.tag=tags.id AND x.live=1)",
        [&key, name],
    )?;
    c.query_row("SELECT id FROM tags WHERE key=?1", [&key], |r| r.get(0))
}

/// 이 PC 에서 달거나 뗌. 시각은 지금 — 단 이미 적힌 것보다는 뒤(다른 PC 의 시계가 빨라도 방금 한 일이 이긴다)
fn set(c: &Connection, file: i64, tag: i64, live: bool, now: i64) -> rusqlite::Result<()> {
    if live {
        c.execute("INSERT OR IGNORE INTO file_tags(file, tag, live, at) VALUES(?1,?2,1,?3)", params![file, tag, now])?;
    }
    c.execute("UPDATE file_tags SET live=?3, at=max(?4, at+1) WHERE file=?1 AND tag=?2 AND live<>?3", params![file, tag, live, now])?;
    Ok(())
}

/// 기록이 하나도 없는 문서·태그는 남기지 않는다
fn sweep(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "DELETE FROM files WHERE NOT EXISTS(SELECT 1 FROM file_tags WHERE file=files.id);
         DELETE FROM tags WHERE NOT EXISTS(SELECT 1 FROM file_tags WHERE tag=tags.id);",
    )
}

impl TagStore for SqliteTags {
    fn all(&self) -> Result<Vec<Tagged>> {
        self.run(|c| {
            let mut st = c.prepare_cached(
                "SELECT f.path, f.mtime, f.size, f.hash, t.name, x.live, x.at FROM files f JOIN file_tags x ON x.file=f.id JOIN tags t ON t.id=x.tag ORDER BY f.path, t.key",
            )?;
            let mut rows = st.query([])?;
            let mut out: BTreeMap<String, Tagged> = BTreeMap::new();
            while let Some(r) = rows.next()? {
                let path: String = r.get(0)?;
                let (mtime, size, hash) = (r.get(1)?, r.get(2)?, r.get(3)?);
                let mark = Mark { name: r.get(4)?, live: r.get(5)?, at: r.get(6)? };
                out.entry(path.clone()).or_insert_with(|| Tagged { path, mtime, size, hash, tags: vec![] }).tags.push(mark);
            }
            Ok(out.into_values().collect())
        })
    }

    fn edit(&self, path: &str, s: Stamp, hash: &str, add: &[String], remove: &[String]) -> Result<()> {
        let now = super::now_ms();
        self.run(|c| {
            let tx = db::write_tx(c)?;
            let id = ensure_file(&tx, path, s.mtime, s.size, hash)?;
            tx.execute("UPDATE files SET mtime=?2, size=?3, hash=?4 WHERE id=?1", params![id, s.mtime, s.size, hash])?;
            for (names, live) in [(remove, false), (add, true)] {
                for t in names {
                    set(&tx, id, tag_id(&tx, t)?, live, now)?;
                }
            }
            sweep(&tx)?;
            tx.commit()
        })
    }

    fn refresh(&self, path: &str, s: Stamp, hash: &str) -> Result<()> {
        self.run(|c| c.execute("UPDATE files SET mtime=?2, size=?3, hash=?4 WHERE path=?1", params![path, s.mtime, s.size, hash]).map(|_| ()))
    }

    fn moved(&self, old: &str, new: &str) -> Result<()> {
        let now = super::now_ms();
        self.run(|c| {
            let tx = db::write_tx(c)?;
            if let Some(from) = file_id(&tx, old)?.filter(|_| old != new) {
                let to = {
                    let (m, s, h): (i64, i64, String) = tx.query_row("SELECT mtime, size, hash FROM files WHERE id=?1", [from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                    ensure_file(&tx, new, m, s, &h)?
                };
                let tags = tx.prepare("SELECT tag FROM file_tags WHERE file=?1 AND live=1")?.query_map([from], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
                for t in tags {
                    set(&tx, to, t, true, now)?;
                    set(&tx, from, t, false, now)?;
                }
                sweep(&tx)?;
            }
            tx.commit()
        })
    }

    fn merge(&self, theirs: &[Tagged]) -> Result<bool> {
        self.run(|c| {
            let tx = db::write_tx(c)?;
            let mut n = 0;
            for t in theirs {
                let id = ensure_file(&tx, &t.path, t.mtime, t.size, &t.hash)?;
                for m in &t.tags {
                    n += tx.execute(
                        "INSERT INTO file_tags(file, tag, live, at) VALUES(?1,?2,?3,?4)
                         ON CONFLICT(file, tag) DO UPDATE SET live=?3, at=?4 WHERE ?4>at OR (?4=at AND ?3>live)",
                        params![id, tag_id(&tx, &m.name)?, m.live, m.at],
                    )?;
                }
            }
            sweep(&tx)?;
            tx.commit()?;
            Ok(n > 0)
        })
    }

    fn forget_removed(&self, before: i64) -> Result<()> {
        self.run(|c| {
            let tx = db::write_tx(c)?;
            tx.execute("DELETE FROM file_tags WHERE live=0 AND at<?1", [before])?;
            sweep(&tx)?;
            tx.commit()
        })
    }
}
