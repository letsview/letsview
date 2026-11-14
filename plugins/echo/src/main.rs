//! LetsView 시험용 플러그인 — 호스트 프로토콜(docs/plugins.md)의 가장 작은 구현.
//!
//! 표준 입력으로 한 줄에 JSON-RPC 하나를 받고, 표준 출력으로 한 줄에 하나를 낸다. 로그는 표준 오류로.
//!
//! | 메서드 | 하는 일 |
//! |---|---|
//! | `initialize` | `{provides, version}` 돌려주기(받은 값은 `init_params` 로 다시 볼 수 있다) |
//! | `echo` | 받은 params 그대로 |
//! | `pid` | 프로세스 번호 |
//! | `sleep` `{ms}` | 그만큼 쉬고 `true` (제한 시간 시험) |
//! | `crash` `{code}` | 그 코드로 바로 끝남(비정상 종료 시험) |
//! | `notify` `{method, params}` | 호스트에 알림 하나 보내기 |
//! | `ask` `{method, params}` | 호스트에 요청 하나 보내고 그 답을 돌려주기 |
//! | `command/run` `{command, context}` | 명령 hello(문서 제목으로 인사·경로 복사)·shout(고른 글자 대문자)·bad(틀린 결과) |
//! | `events` | 받은 `event` 알림 params 목록(로그에도 `event <이름> <data>`) |
//! | `actions` | 받은 `ui/action`(양식 단추 누름) params 목록 |
//! | `last_settings` | 마지막으로 받은 `settings/changed` 알림의 params(없으면 null) |
//! | `shutdown` → `exit` 알림 | 정상 종료 |

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, Write};

fn send(v: &Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn main() {
    eprintln!("letsview-echo 시작");
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    // 호스트에 묻는 동안 먼저 들어온 다른 메시지
    let mut backlog: VecDeque<String> = VecDeque::new();
    let mut init_params = Value::Null;
    let mut last_settings = Value::Null;
    let mut events: Vec<Value> = Vec::new();
    let mut actions: Vec<Value> = Vec::new();
    let mut asks = 0u32;

    loop {
        let line = match backlog.pop_front() {
            Some(l) => l,
            None => match lines.next() {
                Some(Ok(l)) => l,
                _ => break, // 호스트가 입력을 닫음
            },
        };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let method = msg["method"].as_str().unwrap_or("").to_string();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = msg.get("id").cloned() else {
            if method == "exit" {
                break;
            }
            if method == "settings/changed" {
                last_settings = params.clone();
            }
            if method == "ui/action" {
                actions.push(params.clone());
            }
            if method == "event" {
                eprintln!("event {} {}", params["name"].as_str().unwrap_or(""), params["data"]);
                events.push(params);
            }
            continue;
        };
        let result: Result<Value, (i64, String)> = match method.as_str() {
            "initialize" => {
                init_params = params;
                Ok(json!({"provides": ["echo"], "version": env!("CARGO_PKG_VERSION")}))
            }
            "init_params" => Ok(init_params.clone()),
            "last_settings" => Ok(last_settings.clone()),
            "events" => Ok(Value::Array(events.clone())),
            "actions" => Ok(Value::Array(actions.clone())),
            "command/run" => match params["command"].as_str() {
                Some("hello") => Ok(json!({"message": format!("hello {}", params["context"]["doc"]["title"].as_str().unwrap_or("")), "copy": params["context"]["doc"]["path"], "extra": 1})),
                Some("shout") => Ok(json!({"message": params["context"]["selection"].as_str().unwrap_or("").to_uppercase()})),
                Some("bad") => Ok(json!({"message": 42})),
                _ => Err((-32602, "모르는 명령".to_string())),
            },
            "echo" => Ok(params),
            "pid" => Ok(json!(std::process::id())),
            "sleep" => {
                std::thread::sleep(std::time::Duration::from_millis(params["ms"].as_u64().unwrap_or(0)));
                Ok(json!(true))
            }
            "crash" => std::process::exit(params["code"].as_i64().unwrap_or(3) as i32),
            "notify" => {
                send(&json!({"jsonrpc": "2.0", "method": params["method"], "params": params["params"]}));
                Ok(json!(true))
            }
            "ask" => {
                asks += 1;
                let rid = format!("echo-{asks}");
                send(&json!({"jsonrpc": "2.0", "id": rid, "method": params["method"], "params": params["params"]}));
                loop {
                    let Some(Ok(l)) = lines.next() else { std::process::exit(0) };
                    let v: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
                    if v["id"] == json!(rid) && v.get("method").is_none() {
                        break match v.get("error") {
                            Some(e) => Err((e["code"].as_i64().unwrap_or(-32000), e["message"].as_str().unwrap_or("").to_string())),
                            None => Ok(v["result"].clone()),
                        };
                    }
                    backlog.push_back(l);
                }
            }
            "shutdown" => Ok(Value::Null),
            _ => Err((-32601, format!("모르는 메서드: {method}"))),
        };
        send(&match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        });
    }
    eprintln!("letsview-echo 끝");
}
