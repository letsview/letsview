//! 호스트 ↔ 플러그인 메시지 — 줄 단위 JSON-RPC 2.0(한 줄 = JSON 한 개).

use serde::Serialize;
use serde_json::{json, Value};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub fn not_found(method: &str) -> Self {
        RpcError { code: -32601, message: format!("모르는 메서드: {method}") }
    }
}

#[derive(Debug, PartialEq)]
pub enum Incoming {
    /// 호스트가 보낸 요청의 답
    Response { id: u64, result: Result<Value, RpcError> },
    /// 플러그인이 알림(진행·목록 변화)
    Notification { method: String, params: Value },
    /// 플러그인이 호스트에 묻기(id 는 플러그인이 정한 값 그대로 돌려준다)
    Request { id: Value, method: String, params: Value },
}

pub fn request_line(id: u64, method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

pub fn notification_line(method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string()
}

pub fn response_line(id: &Value, result: &Result<Value, RpcError>) -> String {
    match result {
        Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e}),
    }
    .to_string()
}

pub fn parse_line(line: &str) -> Result<Incoming, String> {
    let v: Value = serde_json::from_str(line).map_err(|e| format!("JSON 아님: {e}"))?;
    let obj = v.as_object().ok_or("객체가 아님")?;
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    match (obj.get("method").and_then(Value::as_str), obj.get("id")) {
        (Some(m), Some(id)) if !id.is_null() => Ok(Incoming::Request { id: id.clone(), method: m.into(), params }),
        (Some(m), _) => Ok(Incoming::Notification { method: m.into(), params }),
        (None, Some(id)) => {
            let id = id.as_u64().ok_or("응답 id 가 숫자가 아님")?;
            let result = match obj.get("error") {
                Some(e) => Err(RpcError {
                    code: e.get("code").and_then(Value::as_i64).unwrap_or(-32000),
                    message: e.get("message").and_then(Value::as_str).unwrap_or("오류").into(),
                }),
                None => Ok(obj.get("result").cloned().unwrap_or(Value::Null)),
            };
            Ok(Incoming::Response { id, result })
        }
        (None, None) => Err("method 도 id 도 없음".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_three_kinds() {
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","id":7,"result":{"a":1}}"#).unwrap(),
            Incoming::Response { id: 7, result: Ok(json!({"a":1})) }
        );
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","id":8,"error":{"code":-32601,"message":"x"}}"#).unwrap(),
            Incoming::Response { id: 8, result: Err(RpcError { code: -32601, message: "x".into() }) }
        );
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","method":"share/progress","params":{"n":1}}"#).unwrap(),
            Incoming::Notification { method: "share/progress".into(), params: json!({"n":1}) }
        );
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","id":"p1","method":"host/confirm"}"#).unwrap(),
            Incoming::Request { id: json!("p1"), method: "host/confirm".into(), params: Value::Null }
        );
        assert!(parse_line("not json").is_err());
        assert!(parse_line(r#"{"jsonrpc":"2.0"}"#).is_err());
    }

    #[test]
    fn lines_are_single_line_json() {
        let l = request_line(1, "echo", &json!({"t": "a\nb"}));
        assert!(!l.contains('\n'));
        assert_eq!(parse_line(&response_line(&json!(3), &Ok(json!(true)))).unwrap(), Incoming::Response { id: 3, result: Ok(json!(true)) });
    }
}
