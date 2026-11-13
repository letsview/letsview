//! LetsView 공유 플러그인 "폴더로 보내기" — share 인터페이스(api 1)의 참조 구현.
//!
//! 대상: "폴더 고르기…"(ask=directory — 화면이 폴더를 물어 value 로 넘긴다) + 최근에 보낸 폴더 5개.
//! 보내기: 묶음(문서 + 딸린 그림)을 상대 경로 그대로 복사한다. 같은 이름이 하나라도 있으면 시작 전에 거절하고
//! 덮어쓰지 않는다. 취소·실패하면 이번 전송이 만든 파일·폴더만 지운다.

use letsview_plugin::{run, Ctx, Error, Plugin};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RECENT_MAX: usize = 5;
const CHUNK: usize = 256 * 1024;

#[derive(Default)]
struct St {
    recents: Vec<String>,
    transfers: HashMap<String, Arc<AtomicBool>>,
    seq: u64,
}

#[derive(Default)]
struct Folder {
    st: Arc<Mutex<St>>,
}

struct Item {
    path: PathBuf,
    rel: String,
}

fn ko(ctx: &Ctx) -> bool {
    ctx.locale() != "en"
}

fn recent_file(ctx: &Ctx) -> PathBuf {
    ctx.data_dir().join("recent.json")
}

/// 받는 폴더 안에 머무는 상대 경로인지(`/` 구분, `..`·절대 경로 거부)
fn safe_rel(rel: &str) -> bool {
    !rel.is_empty() && !rel.contains('\\') && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)))
}

fn parse_items(v: &Value) -> Result<Vec<Item>, Error> {
    let arr = v.as_array().ok_or_else(|| Error::invalid("items 가 없음"))?;
    if arr.is_empty() {
        return Err(Error::invalid("보낼 파일이 없음"));
    }
    arr.iter()
        .map(|it| {
            let path = it["path"].as_str().ok_or_else(|| Error::invalid("items[].path 가 없음"))?;
            let rel = it["rel"].as_str().ok_or_else(|| Error::invalid("items[].rel 가 없음"))?;
            if !safe_rel(rel) {
                return Err(Error::invalid(format!("상대 경로가 아님: {rel}")));
            }
            Ok(Item { path: path.into(), rel: rel.into() })
        })
        .collect()
}

/// 시험용: 조각마다 쉬기(취소 시험이 빠른 디스크에서도 중간에 걸리게)
fn test_delay() -> Option<Duration> {
    std::env::var("LETSVIEW_FOLDER_TEST_DELAY_MS").ok()?.parse().ok().map(Duration::from_millis)
}

impl Folder {
    fn targets(&self, ctx: &Ctx) -> Value {
        let st = self.st.lock().unwrap();
        let mut v = vec![json!({
            "id": "pick",
            "name": if ko(ctx) { "폴더 고르기…" } else { "Choose a folder…" },
            "kind": "folder",
            "ask": "directory",
        })];
        for p in st.recents.iter().filter(|p| Path::new(p).is_dir()) {
            let name = Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone());
            v.push(json!({"id": p, "name": name, "kind": "folder", "detail": p}));
        }
        Value::Array(v)
    }

    fn send(&self, ctx: &Arc<Ctx>, p: Value) -> Result<Value, Error> {
        let target = p["target"].as_str().ok_or_else(|| Error::invalid("target 이 없음"))?;
        let dest = PathBuf::from(if target == "pick" { p["value"].as_str().ok_or_else(|| Error::invalid("폴더를 고르지 않음"))? } else { target });
        if !dest.is_dir() {
            return Err(Error::new(format!("폴더가 아님: {}", dest.display())));
        }
        let items = parse_items(&p["items"])?;
        for it in &items {
            if !it.path.is_file() {
                return Err(Error::new(format!("파일이 없음: {}", it.path.display())));
            }
            if dest.join(&it.rel).exists() {
                return Err(Error::new(format!("같은 이름이 이미 있음: {}", it.rel)));
            }
        }
        let total: u64 = items.iter().map(|it| fs::metadata(&it.path).map(|m| m.len()).unwrap_or(0)).sum();
        let cancel = Arc::new(AtomicBool::new(false));
        let id = {
            let mut st = self.st.lock().unwrap();
            st.seq += 1;
            let id = format!("folder-{}", st.seq);
            st.transfers.insert(id.clone(), cancel.clone());
            id
        };
        let reply = json!({"transferId": id, "totalBytes": total});
        // 복사는 따로 — 요청은 바로 transferId 를 돌려주고, 진행·끝은 알림으로
        let (ctx, st) = (ctx.clone(), self.st.clone());
        std::thread::spawn(move || {
            let r = copy_all(&ctx, &id, &dest, &items, total, &cancel);
            st.lock().unwrap().transfers.remove(&id);
            match r {
                Ok(()) => {
                    remember(&st, &ctx, &dest);
                    ctx.notify("share/done", json!({"transferId": id, "ok": true, "dest": dest}));
                }
                Err(e) if cancel.load(Ordering::SeqCst) => {
                    eprintln!("취소: {e}");
                    ctx.notify("share/done", json!({"transferId": id, "ok": false, "cancelled": true}));
                }
                Err(e) => ctx.notify("share/done", json!({"transferId": id, "ok": false, "error": e})),
            }
        });
        Ok(reply)
    }

}

/// 보낸 폴더를 최근 목록 맨 앞에(최대 5개, 데이터 폴더 recent.json)
fn remember(st: &Mutex<St>, ctx: &Ctx, dest: &Path) {
    let mut st = st.lock().unwrap();
    let d = dest.to_string_lossy().into_owned();
    st.recents.retain(|x| *x != d);
    st.recents.insert(0, d);
    st.recents.truncate(RECENT_MAX);
    let _ = fs::write(recent_file(ctx), serde_json::to_string(&st.recents).unwrap());
}

/// 묶음을 복사한다. 실패·취소하면 이번에 만든 파일·폴더를 지운다.
fn copy_all(ctx: &Ctx, id: &str, dest: &Path, items: &[Item], total: u64, cancel: &AtomicBool) -> Result<(), String> {
    let mut made_files: Vec<PathBuf> = Vec::new();
    let mut made_dirs: Vec<PathBuf> = Vec::new();
    let r = (|| {
        let delay = test_delay();
        let mut sent = 0u64;
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut buf = vec![0u8; CHUNK];
        for it in items {
            let to = dest.join(&it.rel);
            // 없는 상위 폴더를 위에서부터 만들며 기록
            let mut need = Vec::new();
            let mut d = to.parent();
            while let Some(p) = d {
                if p.exists() || p == dest {
                    break;
                }
                need.push(p.to_path_buf());
                d = p.parent();
            }
            for p in need.into_iter().rev() {
                fs::create_dir(&p).map_err(|e| format!("폴더를 만들지 못함({}): {e}", p.display()))?;
                made_dirs.push(p);
            }
            let mut src = fs::File::open(&it.path).map_err(|e| format!("읽지 못함({}): {e}", it.path.display()))?;
            let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&to).map_err(|e| format!("만들지 못함({}): {e}", to.display()))?;
            made_files.push(to.clone());
            loop {
                if cancel.load(Ordering::SeqCst) {
                    return Err("취소됨".to_string());
                }
                let n = src.read(&mut buf).map_err(|e| format!("읽지 못함({}): {e}", it.path.display()))?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(|e| format!("쓰지 못함({}): {e}", to.display()))?;
                sent += n as u64;
                if let Some(d) = delay {
                    std::thread::sleep(d);
                }
                if last.elapsed() >= Duration::from_millis(100) {
                    ctx.notify("share/progress", json!({"transferId": id, "sentBytes": sent, "totalBytes": total, "file": it.rel}));
                    last = Instant::now();
                }
            }
            out.sync_all().map_err(|e| format!("쓰지 못함({}): {e}", to.display()))?;
        }
        ctx.notify("share/progress", json!({"transferId": id, "sentBytes": sent, "totalBytes": total, "file": ""}));
        Ok(())
    })();
    if r.is_err() {
        for f in made_files.iter().rev() {
            let _ = fs::remove_file(f);
        }
        for d in made_dirs.iter().rev() {
            let _ = fs::remove_dir(d); // 비었을 때만 지워진다
        }
    }
    r
}

impl Plugin for Folder {
    fn initialize(&self, ctx: &Arc<Ctx>) -> Result<(), Error> {
        if let Ok(t) = fs::read_to_string(recent_file(ctx)) {
            self.st.lock().unwrap().recents = serde_json::from_str(&t).unwrap_or_default();
        }
        Ok(())
    }

    fn call(&self, ctx: &Arc<Ctx>, method: &str, params: Value) -> Result<Value, Error> {
        match method {
            "share/discover.start" | "share/discover.stop" => Ok(json!(true)), // 찾을 것이 없다(대상은 바로 안다)
            "share/targets" => Ok(self.targets(ctx)),
            "share/send" => self.send(ctx, params),
            "share/cancel" => {
                let id = params["transferId"].as_str().unwrap_or("");
                let st = self.st.lock().unwrap();
                Ok(json!(st.transfers.get(id).map(|c| c.store(true, Ordering::SeqCst)).is_some()))
            }
            _ => Err(Error::not_found(method)),
        }
    }

    fn shutdown(&self, _ctx: &Arc<Ctx>) {
        for c in self.st.lock().unwrap().transfers.values() {
            c.store(true, Ordering::SeqCst);
        }
    }
}

fn main() {
    run(Folder::default(), &["share"]);
}
