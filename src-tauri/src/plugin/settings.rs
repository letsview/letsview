//! 플러그인 설정 — 매니페스트 `settings` 에 형식을 선언하면 본체가 그리고(설정 탭)·검사하고·저장한다(config.json).
//! 플러그인은 `initialize` 의 `settings` 로 지금 값을 받고, 바뀌면 `settings/changed` 알림을 받는다. 설계: docs/plugins.md

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

/// 한 항목에 둘 수 있는 상한
pub const MAX_SETTINGS: usize = 32;
const MAX_STRING: usize = 1000;

/// 화면 글자 — 문자열 하나 또는 언어별(`{"ko": "...", "en": "..."}`). 고르는 일은 화면이 한다.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Text {
    Plain(String),
    Lang(BTreeMap<String, String>),
}

impl Text {
    fn is_empty(&self) -> bool {
        match self {
            Text::Plain(s) => s.trim().is_empty(),
            Text::Lang(m) => m.values().all(|s| s.trim().is_empty()),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Choice {
    pub value: String,
    pub title: Text,
}

/// 설정 한 항목
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SettingDef {
    /// 플러그인이 값을 찾는 이름(영문자로 시작, 영문자·숫자·`_`·`-`·`.`, 40자 이하)
    pub key: String,
    /// "string" · "bool" · "integer" · "choice" · "folder"(절대 경로 또는 빈 값 — 화면에 폴더 고르기 단추)
    #[serde(rename = "type")]
    pub kind: String,
    pub title: Text,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Text>,
    /// 기본값(없으면 형식의 빈 값: "" · false · min 또는 0 · 첫 선택지)
    #[serde(default)]
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    /// string: 최대 글자 수(기본 1000)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<Text>,
    /// choice 의 선택지
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
}

const KINDS: [&str; 5] = ["string", "bool", "integer", "choice", "folder"];

fn valid_key(k: &str) -> bool {
    let b = k.as_bytes();
    !b.is_empty() && b.len() <= 40 && b[0].is_ascii_alphabetic() && b.iter().all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(c))
}

impl SettingDef {
    /// 형식의 빈 값
    fn empty(&self) -> Value {
        match self.kind.as_str() {
            "bool" => Value::Bool(false),
            "integer" => Value::from(self.min.unwrap_or(0).max(0).min(self.max.unwrap_or(i64::MAX))),
            "choice" => self.choices.first().map(|c| Value::String(c.value.clone())).unwrap_or(Value::Null),
            _ => Value::String(String::new()),
        }
    }

    pub fn default_value(&self) -> Value {
        if self.default.is_null() { self.empty() } else { self.default.clone() }
    }

    /// 값 검사 — 맞으면 그 값(정수는 정수로), 아니면 이유
    pub fn check(&self, v: &Value) -> Result<Value, String> {
        let bad = || format!("설정 '{}' 값이 형식({})에 맞지 않음: {v}", self.key, self.kind);
        match self.kind.as_str() {
            "bool" => v.as_bool().map(Value::Bool).ok_or_else(bad),
            "integer" => {
                let n = v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9e15).map(|f| f as i64)).ok_or_else(bad)?;
                if self.min.is_some_and(|m| n < m) || self.max.is_some_and(|m| n > m) {
                    return Err(format!("설정 '{}' 값이 범위를 벗어남: {n}", self.key));
                }
                Ok(Value::from(n))
            }
            "choice" => {
                let s = v.as_str().ok_or_else(bad)?;
                if self.choices.iter().any(|c| c.value == s) { Ok(v.clone()) } else { Err(format!("설정 '{}' 에 없는 선택지: {s}", self.key)) }
            }
            "folder" => {
                let s = v.as_str().ok_or_else(bad)?;
                if s.is_empty() || std::path::Path::new(s).is_absolute() { Ok(v.clone()) } else { Err(format!("설정 '{}' 은 절대 경로여야 함: {s}", self.key)) }
            }
            _ => {
                let s = v.as_str().ok_or_else(bad)?;
                if s.chars().count() > self.max_length.unwrap_or(MAX_STRING).min(MAX_STRING) {
                    return Err(format!("설정 '{}' 값이 너무 김", self.key));
                }
                if s.chars().any(|c| c.is_control() && c != '\t') {
                    return Err(format!("설정 '{}' 에 제어 문자가 있음", self.key));
                }
                Ok(v.clone())
            }
        }
    }
}

/// 매니페스트의 설정 선언 검사
pub fn validate(defs: &[SettingDef]) -> Result<(), String> {
    if defs.len() > MAX_SETTINGS {
        return Err(format!("설정 항목이 너무 많음: {}(최대 {MAX_SETTINGS})", defs.len()));
    }
    let mut seen = HashSet::new();
    for d in defs {
        if !valid_key(&d.key) {
            return Err(format!("설정 key 형식 오류: {:?}", d.key));
        }
        if !seen.insert(d.key.as_str()) {
            return Err(format!("설정 key 가 겹침: {}", d.key));
        }
        if !KINDS.contains(&d.kind.as_str()) {
            return Err(format!("설정 '{}' 의 type 이 잘못됨: {}", d.key, d.kind));
        }
        if d.title.is_empty() {
            return Err(format!("설정 '{}' 에 title 이 없음", d.key));
        }
        if d.kind == "choice" {
            let mut vs = HashSet::new();
            if d.choices.is_empty() || !d.choices.iter().all(|c| vs.insert(c.value.as_str())) {
                return Err(format!("설정 '{}' 의 choices 가 비었거나 값이 겹침", d.key));
            }
        }
        if let (Some(a), Some(b)) = (d.min, d.max) {
            if a > b {
                return Err(format!("설정 '{}' 의 min 이 max 보다 큼", d.key));
            }
        }
        d.check(&d.default_value()).map_err(|e| format!("기본값 오류 — {e}"))?;
    }
    Ok(())
}

/// 지금 값 = 기본값 위에 저장된 값(형식에 맞는 것만, 모르는 key 는 버림)
pub fn effective(defs: &[SettingDef], stored: Option<&Map<String, Value>>) -> Map<String, Value> {
    defs.iter()
        .map(|d| {
            let v = stored.and_then(|s| s.get(&d.key)).and_then(|v| d.check(v).ok()).unwrap_or_else(|| d.default_value());
            (d.key.clone(), v)
        })
        .collect()
}

/// 화면에서 온 값 검사 → 저장할 값(기본값과 같은 항목은 남기지 않는다 — 기본값이 바뀌면 따라가게).
/// 모르는 key·틀린 값은 오류(무엇이 틀렸는지 알려 준다). 빈 객체 = 모두 기본값.
pub fn accept(defs: &[SettingDef], incoming: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for (k, v) in incoming {
        let d = defs.iter().find(|d| &d.key == k).ok_or_else(|| format!("모르는 설정: {k}"))?;
        let v = d.check(v)?;
        if v != d.default_value() {
            out.insert(k.clone(), v);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn defs() -> Vec<SettingDef> {
        serde_json::from_value(json!([
            {"key": "alias", "type": "string", "title": {"ko": "이름", "en": "Name"}, "maxLength": 5},
            {"key": "port", "type": "integer", "title": "Port", "min": 1024, "max": 65535, "default": 53317},
            {"key": "multicast", "type": "bool", "title": "Multicast", "default": true},
            {"key": "mode", "type": "choice", "title": "Mode", "choices": [{"value": "a", "title": "A"}, {"value": "b", "title": "B"}]},
            {"key": "dir", "type": "folder", "title": "Folder"}
        ]))
        .unwrap()
    }

    #[test]
    fn defaults_and_effective() {
        let d = defs();
        validate(&d).unwrap();
        let e = effective(&d, None);
        assert_eq!(Value::Object(e), json!({"alias": "", "port": 53317, "multicast": true, "mode": "a", "dir": ""}));
        // 저장된 값 중 틀린 것·모르는 것은 버리고 기본값
        let stored = json!({"port": 99999, "alias": "ab", "gone": 1}).as_object().unwrap().clone();
        let e = effective(&d, Some(&stored));
        assert_eq!((e["port"].clone(), e["alias"].clone(), e.contains_key("gone")), (json!(53317), json!("ab"), false));
    }

    #[test]
    fn accept_checks_and_drops_defaults() {
        let d = defs();
        let ok = accept(&d, json!({"alias": "abc", "port": 53317.0, "multicast": false, "mode": "b", "dir": crate::plugin::abs("/tmp")}).as_object().unwrap()).unwrap();
        assert_eq!(Value::Object(ok), json!({"alias": "abc", "multicast": false, "mode": "b", "dir": crate::plugin::abs("/tmp")}), "기본값과 같은 port 는 저장하지 않음");
        for (bad, why) in [
            (json!({"alias": "abcdef"}), "너무 김"),
            (json!({"alias": "a\nb"}), "제어 문자"),
            (json!({"port": 80}), "범위"),
            (json!({"port": "1"}), "형식"),
            (json!({"multicast": 1}), "형식"),
            (json!({"mode": "c"}), "선택지"),
            (json!({"dir": "rel/x"}), "절대 경로"),
            (json!({"nope": 1}), "모르는 설정"),
        ] {
            let e = accept(&d, bad.as_object().unwrap()).unwrap_err();
            assert!(e.contains(why), "{bad} → {e}");
        }
        assert!(accept(&d, &Map::new()).unwrap().is_empty(), "빈 객체 = 모두 기본값");
    }

    #[test]
    fn validate_rejects_bad_declarations() {
        let one = |v: Value| -> Vec<SettingDef> { serde_json::from_value(json!([v])).unwrap() };
        for (v, why) in [
            (json!({"key": "1x", "type": "bool", "title": "t"}), "key 형식"),
            (json!({"key": "x", "type": "color", "title": "t"}), "type"),
            (json!({"key": "x", "type": "bool", "title": ""}), "title"),
            (json!({"key": "x", "type": "choice", "title": "t", "choices": []}), "choices"),
            (json!({"key": "x", "type": "integer", "title": "t", "min": 5, "max": 1}), "min"),
            (json!({"key": "x", "type": "integer", "title": "t", "max": 10, "default": 11}), "기본값"),
        ] {
            let e = validate(&one(v.clone())).unwrap_err();
            assert!(e.contains(why), "{v} → {e}");
        }
        let two: Vec<SettingDef> = serde_json::from_value(json!([{"key": "x", "type": "bool", "title": "t"}, {"key": "x", "type": "bool", "title": "t"}])).unwrap();
        assert!(validate(&two).unwrap_err().contains("겹침"));
    }
}
