//! 플러그인 양식 — 플러그인이 양식을 선언하면(`ui/form.open`) 본체가 검사하고 공통 컴포넌트로 그린다. 화면 핸들은 주지 않는다.
//! 단추를 누르면 `ui/action {formId, button, values}`, 플러그인은 `ui/update`·`ui/close` 로 바꾸고 닫는다. 설계: docs/plugins.md

use super::settings::{self, SettingDef, Text};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

const MAX_FIELDS: usize = 32;
const MAX_BUTTONS: usize = 4;
const MAX_MESSAGE: usize = 2000;
/// 보이기만 하는 항목: 글(값이 있으면 값, 없으면 title) · 진행 막대(값 0~max, 기본 max 100)
const DISPLAY: [&str; 2] = ["text", "progress"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ButtonDef {
    pub id: String,
    pub title: Text,
    /// 주 동작(파란 단추, Enter) — 하나까지
    #[serde(default)]
    pub primary: bool,
    /// 누르면 바로 닫는다(취소·닫기). 아니면 플러그인이 ui/close 로 닫는다
    #[serde(default)]
    pub close: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FormSpec {
    pub title: Text,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Text>,
    /// 입력 항목(설정과 같은 형식: string·bool·integer·choice·folder) + 보이기만 하는 항목(text·progress)
    #[serde(default)]
    pub fields: Vec<SettingDef>,
    pub buttons: Vec<ButtonDef>,
    /// 처음 값(없으면 기본값)
    #[serde(default)]
    pub values: Map<String, Value>,
}

fn valid_id(k: &str) -> bool {
    let b = k.as_bytes();
    !b.is_empty() && b.len() <= 40 && b[0].is_ascii_alphabetic() && b.iter().all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(c))
}

impl FormSpec {
    fn inputs(&self) -> impl Iterator<Item = &SettingDef> {
        self.fields.iter().filter(|f| !DISPLAY.contains(&f.kind.as_str()))
    }

    fn field(&self, key: &str) -> Option<&SettingDef> {
        self.fields.iter().find(|f| f.key == key)
    }

    /// 선언 검사 + 처음 값 채우기(입력 = 기본값 위에 values, 진행 = 0)
    pub fn validate(mut self) -> Result<FormSpec, String> {
        if self.fields.len() > MAX_FIELDS {
            return Err(format!("양식 항목이 너무 많음: {}(최대 {MAX_FIELDS})", self.fields.len()));
        }
        let mut keys = HashSet::new();
        for f in &self.fields {
            if !keys.insert(f.key.as_str()) {
                return Err(format!("양식 항목 key 가 겹침: {}", f.key));
            }
            if DISPLAY.contains(&f.kind.as_str()) {
                if !valid_id(&f.key) {
                    return Err(format!("양식 항목 key 형식 오류: {:?}", f.key));
                }
                if f.kind == "progress" && f.max.is_some_and(|m| m <= 0) {
                    return Err(format!("진행 막대 '{}' 의 max 는 1 이상", f.key));
                }
            }
        }
        let inputs: Vec<SettingDef> = self.inputs().cloned().collect();
        settings::validate(&inputs).map_err(|e| e.replace("설정", "양식 항목"))?;
        if self.buttons.is_empty() || self.buttons.len() > MAX_BUTTONS {
            return Err(format!("양식 단추는 1~{MAX_BUTTONS}개"));
        }
        let mut ids = HashSet::new();
        for b in &self.buttons {
            if !valid_id(&b.id) || !ids.insert(b.id.as_str()) {
                return Err(format!("양식 단추 id 가 잘못됐거나 겹침: {:?}", b.id));
            }
        }
        if self.buttons.iter().filter(|b| b.primary).count() > 1 {
            return Err("주 단추(primary)는 하나까지".into());
        }
        let mut vals = settings::effective(&inputs, None);
        for (k, v) in std::mem::take(&mut self.values) {
            let f = self.field(&k).ok_or_else(|| format!("양식에 없는 항목: {k}"))?;
            vals.insert(k, check_value(f, &v)?);
        }
        for f in self.fields.iter().filter(|f| f.kind == "progress") {
            vals.entry(f.key.clone()).or_insert(json!(0));
        }
        self.values = vals;
        Ok(self)
    }

    /// `ui/update` 검사 — {values?, message?, error?, busy?} 중 아는 것만
    pub fn check_update(&self, p: &Value) -> Result<Value, String> {
        let mut out = json!({});
        if let Some(v) = p.get("values").filter(|v| !v.is_null()) {
            let o = v.as_object().ok_or("ui/update 의 values 는 객체여야 함")?;
            let mut m = Map::new();
            for (k, x) in o {
                let f = self.field(k).ok_or_else(|| format!("양식에 없는 항목: {k}"))?;
                m.insert(k.clone(), check_value(f, x)?);
            }
            out["values"] = Value::Object(m);
        }
        for k in ["message", "error"] {
            if let Some(x) = p.get(k).filter(|x| !x.is_null()) {
                let s = x.as_str().ok_or_else(|| format!("ui/update 의 {k} 는 문자열이어야 함"))?;
                out[k] = json!(s.chars().take(MAX_MESSAGE).collect::<String>());
            }
        }
        if let Some(b) = p.get("busy").filter(|x| !x.is_null()) {
            out["busy"] = json!(b.as_bool().ok_or("ui/update 의 busy 는 참/거짓이어야 함")?);
        }
        Ok(out)
    }

    /// 단추 누름 검사 → (닫을지, 넘길 값). 값은 입력 항목만, 빠진 것은 기본값
    pub fn check_action(&self, button: Option<&str>, values: &Map<String, Value>) -> Result<(bool, Map<String, Value>), String> {
        let close = match button {
            None => true, // Esc·닫기 = 취소
            Some(b) => self.buttons.iter().find(|x| x.id == b).ok_or_else(|| format!("양식에 없는 단추: {b}"))?.close,
        };
        let mut out = Map::new();
        for f in self.inputs() {
            let v = match values.get(&f.key) {
                Some(v) => f.check(v)?,
                None => f.default_value(),
            };
            out.insert(f.key.clone(), v);
        }
        Ok((close, out))
    }
}

/// 항목 하나의 값 — 입력은 설정과 같은 검사, 글은 문자열(2000자에서 자름), 진행은 0~max 로 자른 수
fn check_value(f: &SettingDef, v: &Value) -> Result<Value, String> {
    match f.kind.as_str() {
        "text" => Ok(json!(v.as_str().ok_or_else(|| format!("양식 항목 '{}' 은 문자열", f.key))?.chars().take(MAX_MESSAGE).collect::<String>())),
        "progress" => {
            let n = v.as_f64().ok_or_else(|| format!("양식 항목 '{}' 은 수", f.key))?;
            Ok(json!(n.clamp(0.0, f.max.unwrap_or(100) as f64)))
        }
        _ => f.check(v).map_err(|e| e.replace("설정", "양식 항목")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(v: Value) -> Result<FormSpec, String> {
        serde_json::from_value::<FormSpec>(v).map_err(|e| e.to_string())?.validate()
    }

    fn ok_spec() -> FormSpec {
        spec(json!({
            "title": {"ko": "폴더 통계", "en": "Folder statistics"},
            "fields": [
                {"key": "dir", "type": "folder", "title": "폴더"},
                {"key": "deep", "type": "bool", "title": "하위 폴더", "default": true},
                {"key": "bar", "type": "progress", "title": "", "max": 10},
                {"key": "out", "type": "text", "title": "결과"}
            ],
            "buttons": [{"id": "run", "title": "세기", "primary": true}, {"id": "close", "title": "닫기", "close": true}],
            "values": {"dir": crate::plugin::abs("/d")}
        }))
        .unwrap()
    }

    #[test]
    fn open_fills_values() {
        let s = ok_spec();
        assert_eq!(Value::Object(s.values.clone()), json!({"dir": crate::plugin::abs("/d"), "deep": true, "bar": 0}));
        for (v, why) in [
            (json!({"title": "t", "buttons": []}), "단추"),
            (json!({"title": "t", "buttons": [{"id": "a", "title": "A"}, {"id": "a", "title": "B"}]}), "겹침"),
            (json!({"title": "t", "buttons": [{"id": "a", "title": "A", "primary": true}, {"id": "b", "title": "B", "primary": true}]}), "주 단추"),
            (json!({"title": "t", "fields": [{"key": "x", "type": "color", "title": "X"}], "buttons": [{"id": "a", "title": "A"}]}), "type"),
            (json!({"title": "t", "fields": [{"key": "p", "type": "progress", "title": "", "max": 0}], "buttons": [{"id": "a", "title": "A"}]}), "max"),
            (json!({"title": "t", "buttons": [{"id": "a", "title": "A"}], "values": {"nope": 1}}), "없는 항목"),
            (json!({"title": "t", "fields": [{"key": "d", "type": "folder", "title": "D"}], "buttons": [{"id": "a", "title": "A"}], "values": {"d": "rel"}}), "절대 경로"),
        ] {
            let e = spec(v.clone()).unwrap_err();
            assert!(e.contains(why), "{v} → {e}");
        }
    }

    #[test]
    fn update_and_action() {
        let s = ok_spec();
        assert_eq!(
            s.check_update(&json!({"values": {"bar": 99, "out": "끝"}, "message": "m", "busy": true, "x": 1})).unwrap(),
            json!({"values": {"bar": 10.0, "out": "끝"}, "message": "m", "busy": true}),
            "진행은 max 로 자르고 모르는 필드는 버림"
        );
        assert!(s.check_update(&json!({"values": {"deep": "yes"}})).unwrap_err().contains("형식"));
        assert!(s.check_update(&json!({"busy": 1})).is_err());
        let (close, v) = s.check_action(Some("run"), json!({"dir": crate::plugin::abs("/x"), "bar": 5}).as_object().unwrap()).unwrap();
        assert_eq!((close, Value::Object(v)), (false, json!({"dir": crate::plugin::abs("/x"), "deep": true})), "입력 항목만, 빠진 것은 기본값");
        assert!(s.check_action(Some("close"), &Map::new()).unwrap().0);
        assert!(s.check_action(None, &Map::new()).unwrap().0, "Esc = 닫기");
        assert!(s.check_action(Some("nope"), &Map::new()).is_err());
        assert!(s.check_action(Some("run"), json!({"dir": "rel"}).as_object().unwrap()).is_err());
    }
}
