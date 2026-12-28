//! SQLite 공통 — 여러 스레드·앱이 한 파일을 함께 쓸 때의 열기·잠금 규칙. 색인(index)·태그(tags)·이력(history)의 sqlite 가 쓴다.

use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 연결을 열고 prepare 까지. 다른 앱이 같은 때 처음 여는 중이면(WAL 로 바꾸는 순간에는 busy_timeout 이 듣지 않는다) 조금 뒤 다시
pub fn open(path: &Path, prepare: impl Fn(&mut Connection) -> rusqlite::Result<()>) -> rusqlite::Result<Connection> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut left = 100;
    loop {
        let r = Connection::open(path).and_then(|mut c| {
            private(path);
            c.busy_timeout(Duration::from_secs(5))?;
            c.execute_batch("PRAGMA journal_mode=WAL;")?;
            prepare(&mut c)?;
            Ok(c)
        });
        match r {
            Err(e) if left > 0 && is_busy(&e) => left -= 1,
            r => return r,
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 쓰기 트랜잭션 — 처음부터 쓰기 잠금을 잡는다. 읽기로 시작해 쓰기로 바꾸면, 그 사이 다른 앱이 썼을 때 기다리지 않고 바로 실패한다
pub fn write_tx(c: &mut Connection) -> rusqlite::Result<Transaction<'_>> {
    c.transaction_with_behavior(TransactionBehavior::Immediate)
}

pub fn is_broken(e: &rusqlite::Error) -> bool {
    matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase))
}

fn is_busy(e: &rusqlite::Error) -> bool {
    matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked))
}

/// DB 파일과 딸린 파일(-wal·-shm)
pub fn files(path: &Path) -> [PathBuf; 3] {
    ["", "-wal", "-shm"].map(|ext| {
        let mut p: OsString = path.as_os_str().to_owned();
        p.push(ext);
        p.into()
    })
}

/// 깨진 DB 를 옆(.broken-<때>)으로 치운다 — 지우지 않는다
pub fn set_aside(path: &Path) -> std::io::Result<()> {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    for f in files(path).iter().filter(|f| f.exists()) {
        let mut to = f.clone().into_os_string();
        to.push(format!(".broken-{at}"));
        std::fs::rename(f, to)?;
    }
    Ok(())
}

/// 문서 본문·태그가 들어 있으므로 본인만 읽게(-wal·-shm 은 SQLite 가 이 권한을 따른다)
pub fn private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}
