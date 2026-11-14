//! 플러그인 프로세스 하나 — 실행·요청/응답·알림·종료. 표준 라이브러리 스레드만 쓴다(본체에 비동기 런타임을 더하지 않는다).
//!
//! 스레드: stdout 줄 읽기 1개(응답 분배·알림·플러그인 요청), stderr 로그 1개. 플러그인이 호스트에 묻는 요청은
//! 따로 스레드에서 답한다(사용자에게 묻는 동안 다른 메시지가 막히지 않게).

use super::rpc::{self, Incoming, RpcError};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

type Reply = Result<Value, String>;
type Pending = Arc<Mutex<HashMap<u64, mpsc::Sender<Reply>>>>;

/// 프로세스가 끝났을 때 알리는 값
#[derive(Debug, Clone)]
pub struct ExitInfo {
    pub pid: u32,
    /// 종료 코드(신호로 끝났거나 알 수 없으면 None)
    pub code: Option<i32>,
    /// 호스트가 stop() 으로 끝낸 것인지(아니면 비정상 종료)
    pub expected: bool,
}

pub type NotifyFn = Box<dyn Fn(&str, Value) + Send + Sync>;
pub type RequestFn = Box<dyn Fn(&str, Value) -> Result<Value, RpcError> + Send + Sync>;

/// 프로세스에서 올라오는 것을 받는 쪽
pub struct Hooks {
    pub notify: NotifyFn,
    pub request: RequestFn,
    pub log: Box<dyn Fn(&str) + Send + Sync>,
    pub exited: Box<dyn Fn(ExitInfo) + Send + Sync>,
}

pub struct Proc {
    pub pid: u32,
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    pending: Pending,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
    /// 이벤트 쓰기 대기열(처음 쓸 때 쓰기 스레드를 띄운다) — 플러그인이 입력을 안 읽어도 부르는 쪽이 막히지 않게
    events: Mutex<Option<mpsc::SyncSender<String>>>,
}

/// 이벤트 대기열 길이 — 차면 새 이벤트를 버린다
const EVENT_QUEUE: usize = 64;

fn write_line(stdin: &Mutex<Option<ChildStdin>>, line: &str) -> Result<(), String> {
    let mut g = stdin.lock().unwrap();
    let w = g.as_mut().ok_or("플러그인 입력이 닫힘")?;
    w.write_all(line.as_bytes()).and_then(|_| w.write_all(b"\n")).and_then(|_| w.flush()).map_err(|e| format!("플러그인에 쓰지 못함: {e}"))
}

impl Proc {
    /// `exe` 를 `cwd`(플러그인 폴더)에서 실행한다. 초기화(initialize)는 부르는 쪽이 한다.
    pub fn spawn(exe: &Path, cwd: &Path, hooks: Arc<Hooks>) -> Result<Arc<Proc>, String> {
        let mut cmd = crate::platform::tools::command_at(exe);
        cmd.current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // 막 복사된 실행 파일은 다른 프로세스가 쓰기용으로 잡고 있어 잠깐 실행이 거부될 수 있다(리눅스 ETXTBSY) — 짧게 다시 해 본다
        let mut tries = 0;
        let mut child = loop {
            match cmd.spawn() {
                Ok(c) => break c,
                Err(e) if e.raw_os_error() == Some(26) && cfg!(unix) && tries < 10 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(30));
                }
                Err(e) => return Err(format!("플러그인을 실행하지 못함({}): {e}", exe.display())),
            }
        };
        let pid = child.id();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let p = Arc::new(Proc {
            pid,
            stdin: Arc::new(Mutex::new(child.stdin.take())),
            child: Arc::new(Mutex::new(child)),
            pending: Arc::default(),
            next: AtomicU64::new(1),
            alive: Arc::new(AtomicBool::new(true)),
            stopping: Arc::new(AtomicBool::new(false)),
            events: Mutex::new(None),
        });

        let h = hooks.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                (h.log)(&line);
            }
        });

        let (pending, stdin, alive, stopping, child) = (p.pending.clone(), p.stdin.clone(), p.alive.clone(), p.stopping.clone(), p.child.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                match rpc::parse_line(&line) {
                    Ok(Incoming::Response { id, result }) => {
                        if let Some(tx) = pending.lock().unwrap().remove(&id) {
                            let _ = tx.send(result.map_err(|e| e.message));
                        } // 없으면 제한 시간이 지나 버린 요청의 늦은 답
                    }
                    Ok(Incoming::Notification { method, params }) => (hooks.notify)(&method, params),
                    Ok(Incoming::Request { id, method, params }) => {
                        let (h, stdin) = (hooks.clone(), stdin.clone());
                        std::thread::spawn(move || {
                            let r = (h.request)(&method, params);
                            let _ = write_line(&stdin, &rpc::response_line(&id, &r));
                        });
                    }
                    Err(e) => (hooks.log)(&format!("(프로토콜 아닌 출력 무시: {e}) {line}")),
                }
            }
            // 출력이 닫힘 = 프로세스가 끝났거나 끝나는 중
            alive.store(false, Ordering::SeqCst);
            for (_, tx) in pending.lock().unwrap().drain() {
                let _ = tx.send(Err("플러그인이 끝났습니다".into()));
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            let code = loop {
                match child.lock().unwrap().try_wait() {
                    Ok(Some(st)) => break st.code(),
                    Ok(None) if Instant::now() < deadline => {}
                    _ => break None,
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            (hooks.exited)(ExitInfo { pid, code, expected: stopping.load(Ordering::SeqCst) });
        });
        Ok(p)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// 요청 보내고 답 기다리기. 제한 시간이 지나면 오류(늦게 온 답은 버린다).
    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        if !self.is_alive() {
            return Err("플러그인이 끝났습니다".into());
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(id, tx);
        if let Err(e) = write_line(&self.stdin, &rpc::request_line(id, method, &params)) {
            self.pending.lock().unwrap().remove(&id);
            return Err(e);
        }
        match rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.pending.lock().unwrap().remove(&id);
                Err(format!("플러그인 응답 없음({} ms): {method}", timeout.as_millis()))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err("플러그인이 끝났습니다".into()),
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        write_line(&self.stdin, &rpc::notification_line(method, &params))
    }

    /// 기다리지 않는 알림(이벤트) — 플러그인마다 쓰기 스레드 하나가 대기열에서 꺼내 쓴다. 대기열이 차 있으면 버리고 false
    pub fn notify_nowait(&self, method: &str, params: Value) -> bool {
        if !self.is_alive() {
            return false;
        }
        let line = rpc::notification_line(method, &params);
        let mut g = self.events.lock().unwrap();
        let tx = g.get_or_insert_with(|| {
            let (tx, rx) = mpsc::sync_channel::<String>(EVENT_QUEUE);
            let stdin = self.stdin.clone();
            std::thread::spawn(move || {
                for l in rx {
                    if write_line(&stdin, &l).is_err() {
                        break;
                    }
                }
            });
            tx
        });
        tx.try_send(line).is_ok()
    }

    /// 끝내기: shutdown 요청 → exit 알림 → 입력 닫기 → `grace` 안에 안 끝나면 강제 종료.
    pub fn stop(&self, grace: Duration) {
        self.stopping.store(true, Ordering::SeqCst);
        if self.is_alive() {
            let _ = self.request("shutdown", Value::Null, grace);
            let _ = self.notify("exit", Value::Null);
        }
        self.stdin.lock().unwrap().take();
        let deadline = Instant::now() + grace;
        loop {
            let mut c = self.child.lock().unwrap();
            match c.try_wait() {
                Ok(Some(_)) | Err(_) => return,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = c.kill();
                    let _ = c.wait();
                    return;
                }
                Ok(None) => {}
            }
            drop(c);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Proc {
    /// 고아 프로세스를 남기지 않는다
    fn drop(&mut self) {
        if let Ok(mut c) = self.child.lock() {
            if matches!(c.try_wait(), Ok(None)) {
                self.stopping.store(true, Ordering::SeqCst);
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}
