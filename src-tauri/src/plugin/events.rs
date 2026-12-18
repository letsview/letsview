//! 플러그인 이벤트 — 매니페스트 `events` 에 받을 이벤트를 선언하면, 실행 중인 플러그인에 `event {name, data}` 알림으로 보낸다.
//! 알림만(답을 기다리지 않는다)·실행 중인 플러그인에만(이벤트로 깨우지 않는다). 설계: docs/plugins.md

use serde_json::{json, Value};
use std::collections::HashSet;

/// 아는 이벤트와 그 data
/// - `doc.opened` `{path, kind, title}` — 탭으로 문서를 엶(이미 열린 탭으로 가는 것은 아님)
/// - `doc.activeChanged` `{path, kind, title}` 또는 `{path: null}`(설정 탭·빈 화면) — 보이는 탭이 바뀜
/// - `doc.saved` `{path, kind}` — LetsView 가 문서를 저장함
/// - `folder.changed` `{paths: [..]}` 또는 `{paths: null}`(너무 많아 목록 생략) — 문서 폴더의 문서 파일이 생김·바뀜·지워짐(1 s 로 묶음)
pub const KNOWN: [&str; 4] = ["doc.opened", "doc.activeChanged", "doc.saved", "folder.changed"];

pub fn validate(events: &[String]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for e in events {
        if !KNOWN.contains(&e.as_str()) {
            return Err(format!("모르는 이벤트: {e}"));
        }
        if !seen.insert(e.as_str()) {
            return Err(format!("이벤트가 겹침: {e}"));
        }
    }
    Ok(())
}

/// 화면이 보낸 이벤트 검사 — 아는 이벤트이고 data 모양이 맞으면 넘길 data(아는 필드만)
pub fn check(name: &str, data: &Value) -> Result<Value, String> {
    let doc = |need_title: bool| -> Result<Value, String> {
        let path = data["path"].as_str().filter(|p| std::path::Path::new(p).is_absolute()).ok_or("이벤트의 문서 경로가 잘못됨")?;
        let kind = data["kind"].as_str().filter(|k| super::commands::KINDS.contains(k)).ok_or("이벤트의 문서 종류가 잘못됨")?;
        Ok(if need_title { json!({"path": path, "kind": kind, "title": data["title"].as_str().unwrap_or("")}) } else { json!({"path": path, "kind": kind}) })
    };
    match name {
        "doc.opened" => doc(true),
        "doc.activeChanged" if data["path"].is_null() => Ok(json!({"path": null})),
        "doc.activeChanged" => doc(true),
        "doc.saved" => doc(false),
        "folder.changed" => match &data["paths"] {
            Value::Null => Ok(json!({"paths": null})),
            Value::Array(a) if a.iter().all(|p| p.as_str().is_some_and(|p| std::path::Path::new(p).is_absolute())) => Ok(json!({"paths": a})),
            _ => Err("folder.changed 의 paths 가 잘못됨".into()),
        },
        _ => Err(format!("모르는 이벤트: {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarations_and_data() {
        validate(&["doc.opened".into(), "folder.changed".into()]).unwrap();
        assert!(validate(&["doc.closed".into()]).unwrap_err().contains("모르는"));
        assert!(validate(&["doc.saved".into(), "doc.saved".into()]).unwrap_err().contains("겹침"));
        assert_eq!(check("doc.opened", &json!({"path": crate::plugin::abs("/d/a.md"), "kind": "md", "title": "A", "x": 1})).unwrap(), json!({"path": crate::plugin::abs("/d/a.md"), "kind": "md", "title": "A"}));
        assert_eq!(check("doc.saved", &json!({"path": crate::plugin::abs("/d/a.md"), "kind": "md", "title": "A"})).unwrap(), json!({"path": crate::plugin::abs("/d/a.md"), "kind": "md"}));
        assert_eq!(check("doc.activeChanged", &json!({"path": null})).unwrap(), json!({"path": null}));
        assert!(check("doc.opened", &json!({"path": "a.md", "kind": "md"})).is_err());
        assert!(check("doc.opened", &json!({"path": crate::plugin::abs("/a.docx"), "kind": "docx"})).is_err());
        assert_eq!(check("folder.changed", &json!({"paths": [crate::plugin::abs("/d/a.md")]})).unwrap(), json!({"paths": [crate::plugin::abs("/d/a.md")]}));
        assert_eq!(check("folder.changed", &json!({"paths": null})).unwrap(), json!({"paths": null}));
        assert!(check("folder.changed", &json!({"paths": ["rel"]})).is_err());
        assert!(check("doc.closed", &json!({})).is_err());
    }
}
