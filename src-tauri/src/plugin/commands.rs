//! 플러그인 명령 — 매니페스트 `commands` 에 선언하면 본체가 메뉴(정해 둔 자리)·명령 팔레트·단축키에 붙이고,
//! 누르면 `command/run {command, context}` 로 부른다. 결과는 정해 둔 모양만 받는다. 설계: docs/plugins.md

use super::settings::Text;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

pub const MAX_COMMANDS: usize = 16;
/// 붙일 수 있는 자리: 도구 메뉴 · 문서 문맥 메뉴 · 목록 문맥 메뉴(명령 팔레트에는 늘 나온다)
pub const MENUS: [&str; 3] = ["tools", "doc", "list"];
/// 실행 조건: 문서가 있어야 · 문서에서 고른 글자가 있어야 · 없음
pub const NEEDS: [&str; 3] = ["doc", "selection", "none"];
pub const KINDS: [&str; 4] = ["md", "html", "pdf", "image"];
/// 결과 상한
const MAX_MESSAGE: usize = 2000;
const MAX_COPY: usize = 1 << 20;
/// 문맥으로 넘기는 고른 글자 상한(넘으면 자른다)
pub const MAX_SELECTION: usize = 100_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommandDef {
    /// 플러그인 안에서 겹치지 않는 이름(영문자로 시작, 영문자·숫자·`_`·`-`·`.`, 40자 이하)
    pub id: String,
    pub title: Text,
    /// 붙일 자리(MENUS 중). 비면 명령 팔레트에만
    #[serde(default)]
    pub menus: Vec<String>,
    /// 실행 조건(NEEDS 중, 기본 "doc")
    #[serde(default = "needs_doc")]
    pub needs: String,
    /// 문서 종류 제한(KINDS 중, 비면 모두) — needs 가 doc·selection 일 때
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// 원하는 단축키("Ctrl+Alt+K" 꼴). 본체 단축키·먼저 잡은 플러그인과 겹치면 붙이지 않는다
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

fn needs_doc() -> String {
    "doc".into()
}

fn valid_id(k: &str) -> bool {
    let b = k.as_bytes();
    !b.is_empty() && b.len() <= 40 && b[0].is_ascii_alphabetic() && b.iter().all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(c))
}

/// 단축키 꼴: Ctrl 또는 Alt 가 꼭 들어간 조합 + 키 하나(글자·숫자·F1~F12). 수식어만·Shift 만은 안 된다
fn valid_key(k: &str) -> bool {
    let parts: Vec<&str> = k.split('+').collect();
    let Some((key, mods)) = parts.split_last() else { return false };
    let mut seen = HashSet::new();
    let mods_ok = mods.iter().all(|m| ["Ctrl", "Alt", "Shift"].contains(m) && seen.insert(*m));
    let key_ok = (key.len() == 1 && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
        || key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n));
    mods_ok && key_ok && (seen.contains("Ctrl") || seen.contains("Alt"))
}

pub fn validate(defs: &[CommandDef]) -> Result<(), String> {
    if defs.len() > MAX_COMMANDS {
        return Err(format!("명령이 너무 많음: {}(최대 {MAX_COMMANDS})", defs.len()));
    }
    let mut seen = HashSet::new();
    for d in defs {
        if !valid_id(&d.id) {
            return Err(format!("명령 id 형식 오류: {:?}", d.id));
        }
        if !seen.insert(d.id.as_str()) {
            return Err(format!("명령 id 가 겹침: {}", d.id));
        }
        if let Some(m) = d.menus.iter().find(|m| !MENUS.contains(&m.as_str())) {
            return Err(format!("명령 '{}' 의 menus 값이 잘못됨: {m}", d.id));
        }
        if !NEEDS.contains(&d.needs.as_str()) {
            return Err(format!("명령 '{}' 의 needs 값이 잘못됨: {}", d.id, d.needs));
        }
        if let Some(k) = d.kinds.iter().find(|k| !KINDS.contains(&k.as_str())) {
            return Err(format!("명령 '{}' 의 kinds 값이 잘못됨: {k}", d.id));
        }
        if d.needs == "none" && (!d.kinds.is_empty() || d.menus.iter().any(|m| m != "tools")) {
            return Err(format!("명령 '{}': needs 가 none 이면 kinds 를 쓸 수 없고 자리는 tools 만", d.id));
        }
        if let Some(k) = &d.key {
            if !valid_key(k) {
                return Err(format!("명령 '{}' 의 단축키 형식 오류: {k}(Ctrl·Alt 가 든 조합 + 글자·숫자·F1~F12)", d.id));
            }
        }
        if matches!(&d.title, Text::Plain(s) if s.trim().is_empty()) || matches!(&d.title, Text::Lang(m) if m.values().all(|s| s.trim().is_empty())) {
            return Err(format!("명령 '{}' 에 title 이 없음", d.id));
        }
    }
    Ok(())
}

/// 화면이 넘긴 문맥 검사 — 선언한 조건을 채우는지, 모양이 맞는지. 넘길 문맥을 돌려준다
pub fn check_context(d: &CommandDef, ctx: &Value) -> Result<Value, String> {
    let doc = ctx.get("doc").filter(|v| !v.is_null());
    let mut out = json!({});
    if let Some(doc) = doc {
        let path = doc["path"].as_str().filter(|p| std::path::Path::new(p).is_absolute()).ok_or("문맥의 문서 경로가 잘못됨")?;
        let kind = doc["kind"].as_str().filter(|k| KINDS.contains(k)).ok_or("문맥의 문서 종류가 잘못됨")?;
        out["doc"] = json!({"path": path, "kind": kind, "title": doc["title"].as_str().unwrap_or("")});
    }
    let sel = ctx["selection"].as_str().unwrap_or("");
    if !sel.is_empty() {
        out["selection"] = json!(sel.chars().take(MAX_SELECTION).collect::<String>());
    }
    if d.needs != "none" {
        let kind = out["doc"]["kind"].as_str().ok_or("문서를 연 뒤에 쓸 수 있는 명령")?;
        if !d.kinds.is_empty() && !d.kinds.iter().any(|k| k == kind) {
            return Err(format!("이 문서 종류({kind})에는 쓸 수 없는 명령"));
        }
        if d.needs == "selection" && sel.is_empty() {
            return Err("문서에서 글자를 고른 뒤에 쓸 수 있는 명령".into());
        }
    }
    Ok(out)
}

/// 플러그인이 돌려준 결과 — 아는 필드만, 상한 안에서
pub fn check_result(v: &Value) -> Result<Value, String> {
    let mut out = json!({});
    if v.is_null() {
        return Ok(out);
    }
    let o = v.as_object().ok_or("명령 결과 형식 오류(객체가 아님)")?;
    for (k, limit, chars) in [("message", MAX_MESSAGE, true), ("copy", MAX_COPY, false)] {
        let Some(x) = o.get(k) else { continue };
        let s = x.as_str().ok_or_else(|| format!("명령 결과 '{k}' 는 문자열이어야 함"))?;
        if (if chars { s.chars().count() } else { s.len() }) > limit {
            return Err(format!("명령 결과 '{k}' 가 너무 김"));
        }
        out[k] = json!(s);
    }
    // 모르는 필드는 버린다(더 새 플러그인)
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(v: Value) -> Vec<CommandDef> {
        serde_json::from_value(json!([v])).unwrap()
    }

    #[test]
    fn declarations() {
        validate(&one(json!({"id": "count", "title": {"ko": "세기", "en": "Count"}, "menus": ["tools", "doc", "list"], "kinds": ["md"], "key": "Ctrl+Alt+W"}))).unwrap();
        validate(&one(json!({"id": "x", "title": "X", "needs": "none", "menus": ["tools"]}))).unwrap();
        assert_eq!(one(json!({"id": "x", "title": "X"}))[0].needs, "doc", "기본 조건 = 문서");
        for (v, why) in [
            (json!({"id": "1x", "title": "X"}), "id 형식"),
            (json!({"id": "x", "title": ""}), "title"),
            (json!({"id": "x", "title": "X", "menus": ["toolbar"]}), "menus"),
            (json!({"id": "x", "title": "X", "needs": "always"}), "needs"),
            (json!({"id": "x", "title": "X", "kinds": ["docx"]}), "kinds"),
            (json!({"id": "x", "title": "X", "needs": "none", "menus": ["doc"]}), "none"),
            (json!({"id": "x", "title": "X", "key": "Shift+K"}), "단축키"),
            (json!({"id": "x", "title": "X", "key": "Ctrl+Ctrl+K"}), "단축키"),
            (json!({"id": "x", "title": "X", "key": "Ctrl+k"}), "단축키"),
            (json!({"id": "x", "title": "X", "key": "Ctrl"}), "단축키"),
        ] {
            let e = validate(&one(v.clone())).unwrap_err();
            assert!(e.contains(why), "{v} → {e}");
        }
        for k in ["Ctrl+Alt+W", "Alt+F7", "Ctrl+Shift+9", "Ctrl+F12"] {
            assert!(valid_key(k), "{k}");
        }
        let two: Vec<CommandDef> = serde_json::from_value(json!([{"id": "a", "title": "A"}, {"id": "a", "title": "B"}])).unwrap();
        assert!(validate(&two).unwrap_err().contains("겹침"));
    }

    #[test]
    fn context_must_satisfy_declaration() {
        let md = &one(json!({"id": "c", "title": "C", "kinds": ["md"]}))[0];
        let sel = &one(json!({"id": "s", "title": "S", "needs": "selection"}))[0];
        let none = &one(json!({"id": "n", "title": "N", "needs": "none", "menus": ["tools"]}))[0];
        let doc = json!({"doc": {"path": crate::plugin::abs("/d/a.md"), "kind": "md", "title": "A"}});
        assert_eq!(check_context(md, &doc).unwrap(), json!({"doc": {"path": crate::plugin::abs("/d/a.md"), "kind": "md", "title": "A"}}));
        assert!(check_context(md, &json!({"doc": {"path": crate::plugin::abs("/d/a.html"), "kind": "html"}})).unwrap_err().contains("종류"));
        assert!(check_context(md, &json!({})).unwrap_err().contains("문서를 연 뒤"));
        assert!(check_context(md, &json!({"doc": {"path": "rel.md", "kind": "md"}})).unwrap_err().contains("경로"));
        assert!(check_context(sel, &doc).unwrap_err().contains("고른 뒤"));
        let big = "가".repeat(MAX_SELECTION + 5);
        let mut withsel = doc.clone();
        withsel["selection"] = json!(big);
        assert_eq!(check_context(sel, &withsel).unwrap()["selection"].as_str().unwrap().chars().count(), MAX_SELECTION, "고른 글자는 상한에서 자른다");
        assert_eq!(check_context(none, &json!({})).unwrap(), json!({}));
    }

    #[test]
    fn result_shape() {
        assert_eq!(check_result(&Value::Null).unwrap(), json!({}));
        assert_eq!(check_result(&json!({"message": "m", "copy": "c", "future": 1})).unwrap(), json!({"message": "m", "copy": "c"}));
        assert!(check_result(&json!({"message": 1})).unwrap_err().contains("문자열"));
        assert!(check_result(&json!({"message": "x".repeat(MAX_MESSAGE + 1)})).unwrap_err().contains("너무 김"));
        assert!(check_result(&json!("str")).is_err());
    }
}
