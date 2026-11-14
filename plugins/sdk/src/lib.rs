//! LetsView 플러그인 작성 도우미 — 호스트 프로토콜(docs/plugins.md)을 감싼다.
//!
//! ```no_run
//! use letsview_plugin::{run, Ctx, Error, Plugin};
//! use serde_json::{json, Value};
//! use std::sync::Arc;
//!
//! struct Hello;
//! impl Plugin for Hello {
//!     fn call(&self, ctx: &Arc<Ctx>, method: &str, params: Value) -> Result<Value, Error> {
//!         match method {
//!             "hello/say" => {
//!                 ctx.notify("hello/said", json!({"text": params}));
//!                 Ok(json!(true))
//!             }
//!             _ => Err(Error::not_found(method)),
//!         }
//!     }
//! }
//! fn main() { run(Hello, &["hello"]) }
//! ```
//!
//! - 요청마다 스레드 하나에서 [`Plugin::call`] 을 부른다(오래 걸리는 일·호스트에 묻기가 다른 요청을 막지 않게).
//! - `ctx` 는 `Arc` 라 복제해 다른 스레드(전송 등)로 넘길 수 있다 — 끝난 뒤 알림을 보낼 때.
//! - `initialize` 는 [`Plugin::initialize`], `shutdown`·`exit` 는 [`Plugin::shutdown`] 뒤 끝낸다.
//! - 사용자 설정은 [`Ctx::settings`](선언은 plugin.json `settings`), 바뀌면 [`Plugin::settings_changed`].
//! - 명령(plugin.json `commands`)은 [`Plugin::call`] 의 `"command/run"`, 이벤트(`events`)는 [`Plugin::event`].
//! - 양식은 [`Ctx::form_open`]·[`Ctx::form_update`]·[`Ctx::form_close`], 단추 누름은 [`Plugin::form_action`].
//! - 로그는 표준 오류로(`eprintln!`). 표준 출력은 프로토콜 전용이다 — 직접 쓰지 말 것.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// 호스트에 돌려줄 오류(JSON-RPC error)
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub code: i64,
    pub message: String,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Error { code: -32000, message: message.into() }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Error { code: -32602, message: message.into() }
    }
    pub fn not_found(method: &str) -> Self {
        Error { code: -32601, message: format!("모르는 메서드: {method}") }
    }
}

impl From<String> for Error {
    fn from(s: String) -> Self {
        Error::new(s)
    }
}
impl From<&str> for Error {
    fn from(s: &str) -> Self {
        Error::new(s)
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::new(e.to_string())
    }
}

type Pending = Mutex<HashMap<String, mpsc::Sender<Result<Value, Error>>>>;

/// 호스트와 이야기하는 손잡이 — 알림 보내기, 호스트에 묻기, 초기화 값
pub struct Ctx {
    out: Mutex<()>,
    pending: Pending,
    seq: AtomicU64,
    init: Mutex<Value>,
}

impl Ctx {
    fn new() -> Self {
        Ctx { out: Mutex::new(()), pending: Mutex::new(HashMap::new()), seq: AtomicU64::new(1), init: Mutex::new(Value::Null) }
    }

    fn send(&self, v: &Value) {
        let _g = self.out.lock().unwrap();
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    }

    /// 호스트에 알림(답을 기다리지 않는다)
    pub fn notify(&self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// 호스트에 묻고 답을 기다린다(예: 받기 수락 창)
    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Error> {
        let id = format!("p{}", self.seq.fetch_add(1, Ordering::SeqCst));
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(id.clone(), tx);
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let r = rx.recv_timeout(timeout).map_err(|_| Error::new(format!("호스트 응답 없음: {method}")));
        self.pending.lock().unwrap().remove(&id);
        r?
    }

    /// initialize 로 받은 값 전체(`api`·`host`·`plugin`·`dataDir`)
    pub fn init(&self) -> Value {
        self.init.lock().unwrap().clone()
    }

    /// 플러그인 데이터 폴더(호스트가 만들어 둔다)
    pub fn data_dir(&self) -> std::path::PathBuf {
        self.init()["dataDir"].as_str().map(Into::into).unwrap_or_else(|| ".".into())
    }

    /// 사용자 설정 지금 값(매니페스트 `settings` 선언의 key → 값, 기본값 포함). 바뀌면 [`Plugin::settings_changed`] 뒤 새 값
    pub fn settings(&self) -> serde_json::Map<String, Value> {
        self.init()["settings"].as_object().cloned().unwrap_or_default()
    }
    /// 설정 하나(없으면 Null)
    pub fn setting(&self, key: &str) -> Value {
        self.init()["settings"][key].clone()
    }
    /// 양식 열기(docs/plugins.md "양식") — 본체가 검사해 그린다. 돌려주는 값: 양식 번호(단추 누름·갱신·닫기에 쓴다).
    /// 한 번에 하나만 열린다(다른 양식이 열려 있으면 오류)
    pub fn form_open(&self, spec: Value) -> Result<u64, Error> {
        let r = self.request("ui/form.open", spec, Duration::from_secs(10))?;
        r["formId"].as_u64().ok_or_else(|| Error::new("양식 번호가 없음"))
    }
    /// 열린 양식 바꾸기: `{values?, message?, error?, busy?}`
    pub fn form_update(&self, form_id: u64, mut patch: Value) {
        patch["formId"] = json!(form_id);
        self.notify("ui/update", patch);
    }
    pub fn form_close(&self, form_id: u64) {
        self.notify("ui/close", json!({"formId": form_id}));
    }
    /// 호스트 화면 언어("ko" · "en" · "system")
    pub fn locale(&self) -> String {
        self.init()["host"]["locale"].as_str().unwrap_or("ko").to_string()
    }
}

pub trait Plugin: Send + Sync + 'static {
    /// initialize 때 한 번. 기본: 아무것도 안 함
    fn initialize(&self, _ctx: &Arc<Ctx>) -> Result<(), Error> {
        Ok(())
    }
    /// 인터페이스 메서드(예: "share/targets")
    fn call(&self, ctx: &Arc<Ctx>, method: &str, params: Value) -> Result<Value, Error>;
    /// 사용자가 설정을 바꿈 — 새 값은 `ctx.settings()`. 기본: 아무것도 안 함(다음에 읽을 때 새 값).
    /// 입력을 읽는 스레드에서 부르므로 오래 걸리는 일은 스레드로 넘긴다.
    fn settings_changed(&self, _ctx: &Arc<Ctx>) {}
    /// 구독한 이벤트(plugin.json `events`) — `name` 은 "doc.opened" 등, `data` 는 docs/plugins.md "이벤트".
    /// 알림이라 답하지 않는다. 입력을 읽는 스레드에서 부르므로 오래 걸리는 일은 스레드로 넘긴다
    fn event(&self, _ctx: &Arc<Ctx>, _name: &str, _data: Value) {}
    /// 양식 단추 누름 — `button` 이 None 이면 사용자가 닫음(Esc·닫기). close 단추·None 이면 이미 닫혔다.
    /// 입력을 읽는 스레드에서 부르므로 오래 걸리는 일은 스레드로 넘긴다(그동안 form_update 로 진행을 알린다)
    fn form_action(&self, _ctx: &Arc<Ctx>, _form_id: u64, _button: Option<&str>, _values: serde_json::Map<String, Value>) {}
    /// 끝나기 직전(shutdown·exit·입력 닫힘)
    fn shutdown(&self, _ctx: &Arc<Ctx>) {}
}

/// 표준 입력을 읽으며 요청을 처리한다. 입력이 닫히거나 exit 알림이 오면 돌아온다.
pub fn run<P: Plugin>(plugin: P, provides: &[&str]) {
    let plugin = Arc::new(plugin);
    let ctx = Arc::new(Ctx::new());
    let provides: Vec<String> = provides.iter().map(|s| s.to_string()).collect();
    let stdin = std::io::stdin();
    let mut shut = false;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            eprintln!("JSON 아닌 입력 무시: {line}");
            continue;
        };
        let method = msg.get("method").and_then(Value::as_str).map(str::to_string);
        let id = msg.get("id").cloned().filter(|v| !v.is_null());
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match (method, id) {
            // 호스트가 내 요청에 답함
            (None, Some(id)) => {
                let key = id.as_str().map(str::to_string).unwrap_or_else(|| id.to_string());
                if let Some(tx) = ctx.pending.lock().unwrap().remove(&key) {
                    let r = match msg.get("error") {
                        Some(e) => Err(Error { code: e["code"].as_i64().unwrap_or(-32000), message: e["message"].as_str().unwrap_or("").into() }),
                        None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                    };
                    let _ = tx.send(r);
                }
            }
            (Some(m), None) if m == "exit" => break,
            (Some(m), None) if m == "settings/changed" => {
                if let Some(v) = params.get("settings") {
                    ctx.init.lock().unwrap()["settings"] = v.clone();
                }
                plugin.settings_changed(&ctx);
            }
            (Some(m), None) if m == "ui/action" => {
                let fid = params["formId"].as_u64().unwrap_or(0);
                let vals = params["values"].as_object().cloned().unwrap_or_default();
                plugin.form_action(&ctx, fid, params["button"].as_str(), vals);
            }
            (Some(m), None) if m == "event" => {
                let name = params["name"].as_str().unwrap_or("").to_string();
                plugin.event(&ctx, &name, params.get("data").cloned().unwrap_or(Value::Null));
            }
            (Some(_), None) => {} // 모르는 알림은 버린다(더 새 본체)
            (Some(m), Some(id)) if m == "initialize" => {
                *ctx.init.lock().unwrap() = params;
                let r = plugin.initialize(&ctx).map(|_| json!({"provides": provides, "version": "0.1.0"}));
                respond(&ctx, &id, r);
            }
            (Some(m), Some(id)) if m == "shutdown" => {
                if !shut {
                    shut = true;
                    plugin.shutdown(&ctx);
                }
                respond(&ctx, &id, Ok(Value::Null));
            }
            (Some(m), Some(id)) => {
                let (p, c) = (plugin.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let r = p.call(&c, &m, params);
                    respond(&c, &id, r);
                });
            }
            (None, None) => {}
        }
    }
    if !shut {
        plugin.shutdown(&ctx);
    }
}

fn respond(ctx: &Ctx, id: &Value, r: Result<Value, Error>) {
    ctx.send(&match r {
        Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": e.code, "message": e.message}}),
    });
}
