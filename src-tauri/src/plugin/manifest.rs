//! 플러그인 매니페스트(`plugin.json`) — 읽기·검증·실행 파일 경로.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// 아이콘 파일 상한
pub const ICON_MAX: u64 = 256 * 1024;

/// 매니페스트의 아이콘을 data URL 로 — 없거나 잘못됐으면 None(이유는 Err 로, 플러그인은 그대로 쓴다)
pub fn icon_data_url(dir: &Path, rel: &str) -> Result<String, String> {
    use base64::Engine;
    if !inside(rel) {
        return Err(format!("아이콘 경로는 플러그인 폴더 안의 상대 경로여야 함: {rel}"));
    }
    let mime = match rel.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        _ => return Err(format!("아이콘은 PNG·SVG 만: {rel}")),
    };
    let p = dir.join(rel);
    let len = std::fs::metadata(&p).map_err(|e| format!("아이콘이 없음({}): {e}", p.display()))?.len();
    if len > ICON_MAX {
        return Err(format!("아이콘이 너무 큼({len} B > {ICON_MAX} B): {rel}"));
    }
    let bytes = std::fs::read(&p).map_err(|e| format!("아이콘을 읽지 못함: {e}"))?;
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// 이 본체가 아는 호스트 프로토콜 판. 다르면 올리지 않는다.
pub const API: u32 = 1;

pub const FILE: &str = "plugin.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Manifest {
    /// 폴더 이름과 같아야 한다(소문자·숫자·-, 40자 이하)
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    /// 구현하는 인터페이스(예: "share")
    #[serde(default)]
    pub provides: Vec<String>,
    /// OS("linux" · "macos" · "windows") → 플러그인 폴더 기준 실행 파일 상대 경로
    pub exec: BTreeMap<String, String>,
    /// "on-demand"(처음 부를 때 실행) | "startup"(앱 시작 때)
    #[serde(default = "on_demand")]
    pub activation: String,
    /// 사용자에게 보여 주는 선언(격리 장치가 아니다 — docs/plugins.md)
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub description: String,
    /// 플러그인 폴더 기준 아이콘(PNG·SVG, 256 KB 이하) — 메뉴·설정 표에 보인다
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// 사용자 설정 선언 — 본체가 설정 탭에 그리고 저장한다(plugin::settings)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<super::settings::SettingDef>,
    /// 명령 선언 — 본체가 메뉴(정해 둔 자리)·명령 팔레트·단축키에 붙인다(plugin::commands)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<super::commands::CommandDef>,
    /// 받을 이벤트(plugin::events::KNOWN 중) — 실행 중일 때만 알림으로 받는다
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<String>,
}

fn on_demand() -> String {
    "on-demand".into()
}

pub fn os_key() -> &'static str {
    std::env::consts::OS
}

fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 40
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// 폴더 안에 머무는 상대 경로인지(절대 경로·`..`·드라이브 문자 거부)
pub(crate) fn inside(rel: &str) -> bool {
    let p = Path::new(rel);
    !rel.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

impl Manifest {
    /// `dir/plugin.json` 을 읽고 검증한다. 돌려주는 값: (매니페스트, 이 OS 의 실행 파일 절대 경로)
    pub fn load(dir: &Path) -> Result<(Manifest, PathBuf), String> {
        let text = std::fs::read_to_string(dir.join(FILE)).map_err(|e| format!("{FILE} 를 읽지 못함: {e}"))?;
        let m: Manifest = serde_json::from_str(&text).map_err(|e| format!("{FILE} 형식 오류: {e}"))?;
        let exe = m.validate(dir)?;
        Ok((m, exe))
    }

    pub fn validate(&self, dir: &Path) -> Result<PathBuf, String> {
        if !valid_id(&self.id) {
            return Err(format!("플러그인 id 형식 오류: {:?}(소문자·숫자·-)", self.id));
        }
        let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if folder != self.id {
            return Err(format!("폴더 이름({folder})과 id({})가 다름", self.id));
        }
        if self.api != API {
            return Err(format!("지원하지 않는 플러그인 API 판: {}(이 앱은 {API})", self.api));
        }
        if self.activation != "on-demand" && self.activation != "startup" {
            return Err(format!("activation 값 오류: {}", self.activation));
        }
        super::settings::validate(&self.settings)?;
        super::commands::validate(&self.commands)?;
        super::events::validate(&self.events)?;
        let rel = self.exec.get(os_key()).ok_or_else(|| format!("이 OS({}) 용 실행 파일이 없음", os_key()))?;
        if !inside(rel) {
            return Err(format!("실행 파일 경로는 플러그인 폴더 안의 상대 경로여야 함: {rel}"));
        }
        let exe = dir.join(rel);
        if !exe.is_file() {
            return Err(format!("실행 파일이 없음: {}", exe.display()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&exe).map(|m| m.permissions().mode()).unwrap_or(0);
            if mode & 0o111 == 0 {
                return Err(format!("실행 권한이 없음: {}", exe.display()));
            }
        }
        Ok(exe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, exec: &str) -> Manifest {
        Manifest {
            id: id.into(),
            name: "Sample".into(),
            version: "0.1.0".into(),
            api: API,
            provides: vec!["share".into()],
            exec: [(os_key().to_string(), exec.to_string())].into_iter().collect(),
            activation: "on-demand".into(),
            permissions: vec![],
            license: String::new(),
            description: String::new(),
            icon: None,
            settings: vec![],
            commands: vec![],
            events: vec![],
        }
    }

    fn plugin_dir(id: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lv-manifest-{}-{id}", std::process::id())).join(id);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        let exe = d.join("bin/run");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        d
    }

    #[test]
    fn valid_manifest_gives_exe_path() {
        let d = plugin_dir("ok");
        assert_eq!(sample("ok", "bin/run").validate(&d).unwrap(), d.join("bin/run"));
    }

    #[test]
    fn rejects_bad_id_folder_mismatch_api_and_escape() {
        let d = plugin_dir("good");
        assert!(sample("Bad_Id", "bin/run").validate(&d).unwrap_err().contains("id 형식"));
        assert!(sample("other", "bin/run").validate(&d).unwrap_err().contains("폴더 이름"));
        let mut m = sample("good", "bin/run");
        m.api = API + 1;
        assert!(m.validate(&d).unwrap_err().contains("API 판"));
        assert!(sample("good", "../good/bin/run").validate(&d).unwrap_err().contains("상대 경로"));
        assert!(sample("good", "/bin/sh").validate(&d).unwrap_err().contains("상대 경로"));
        assert!(sample("good", "bin/missing").validate(&d).unwrap_err().contains("없음"));
        let mut m = sample("good", "bin/run");
        m.exec.clear();
        assert!(m.validate(&d).unwrap_err().contains("이 OS"));
    }

    #[test]
    fn icon_becomes_data_url_and_bad_icons_are_reported() {
        let d = plugin_dir("icon");
        std::fs::write(d.join("i.svg"), "<svg/>").unwrap();
        assert_eq!(icon_data_url(&d, "i.svg").unwrap(), "data:image/svg+xml;base64,PHN2Zy8+");
        assert!(icon_data_url(&d, "../x.png").unwrap_err().contains("상대 경로"));
        assert!(icon_data_url(&d, "bin/run").unwrap_err().contains("PNG·SVG"));
        assert!(icon_data_url(&d, "none.png").unwrap_err().contains("없음"));
        std::fs::write(d.join("big.png"), vec![0u8; ICON_MAX as usize + 1]).unwrap();
        assert!(icon_data_url(&d, "big.png").unwrap_err().contains("너무 큼"));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_executable() {
        use std::os::unix::fs::PermissionsExt;
        let d = plugin_dir("noexec");
        std::fs::set_permissions(d.join("bin/run"), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(sample("noexec", "bin/run").validate(&d).unwrap_err().contains("실행 권한"));
    }
}
