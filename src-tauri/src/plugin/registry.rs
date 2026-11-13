//! 플러그인 찾기 — 여러 위치를 훑어 id 마다 하나를 고른다(앞 위치가 이긴다).

use super::manifest::{Manifest, FILE};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// LETSVIEW_PLUGINS 로 지정한 개발용 폴더 — 기본 켬
    Dev,
    /// 데이터 폴더의 plugins — 사용자가 설치. 처음 켤 때 확인받는다(기본 끔)
    User,
    /// 앱과 함께 배포 — 기본 켬
    Bundled,
}

impl Source {
    pub fn enabled_by_default(self) -> bool {
        !matches!(self, Source::User)
    }
}

#[derive(Clone, Debug)]
pub struct Found {
    /// 매니페스트가 깨졌으면 폴더 이름
    pub id: String,
    pub dir: PathBuf,
    pub source: Source,
    pub manifest: Option<Manifest>,
    pub exe: Option<PathBuf>,
    pub error: Option<String>,
    /// 아이콘 data URL(찾을 때 한 번 읽는다)
    pub icon: Option<String>,
}

/// `roots` 를 순서대로 훑는다. 같은 id 는 앞 위치의 것만 남는다(사용자 설치가 함께 배포한 판을 덮어쓴다).
pub fn scan(roots: &[(PathBuf, Source)]) -> BTreeMap<String, Found> {
    let mut out = BTreeMap::new();
    for (root, source) in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.join(FILE).is_file()).collect();
        dirs.sort();
        for dir in dirs {
            let f = found(&dir, *source);
            out.entry(f.id.clone()).or_insert(f);
        }
    }
    out
}

fn found(dir: &Path, source: Source) -> Found {
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match Manifest::load(dir) {
        Ok((m, exe)) => {
            // 아이콘이 잘못돼도 플러그인은 쓴다 — 아이콘만 빼고 알린다
            let icon = m.icon.as_deref().and_then(|rel| {
                super::manifest::icon_data_url(dir, rel).map_err(|e| eprintln!("[plugin:{}] {e}", m.id)).ok()
            });
            Found { id: m.id.clone(), dir: dir.to_path_buf(), source, manifest: Some(m), exe: Some(exe), error: None, icon }
        }
        Err(e) => Found { id: folder, dir: dir.to_path_buf(), source, manifest: None, exe: None, error: Some(e), icon: None },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::manifest::{os_key, API};

    fn put(root: &Path, id: &str, version: &str) {
        let d = root.join(id);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        let exe = d.join("bin/run");
        std::fs::write(&exe, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let m = serde_json::json!({"id": id, "name": id, "version": version, "api": API, "exec": {os_key(): "bin/run"}});
        std::fs::write(d.join(FILE), m.to_string()).unwrap();
    }

    #[test]
    fn earlier_root_wins_and_broken_manifest_is_listed_with_error() {
        let base = std::env::temp_dir().join(format!("lv-registry-{}", std::process::id()));
        let (user, bundled) = (base.join("user"), base.join("bundled"));
        put(&user, "share-a", "2.0.0");
        put(&bundled, "share-a", "1.0.0");
        put(&bundled, "share-b", "1.0.0");
        std::fs::create_dir_all(bundled.join("broken")).unwrap();
        std::fs::write(bundled.join("broken").join(FILE), "{").unwrap();

        let found = scan(&[(user, Source::User), (bundled, Source::Bundled), (base.join("missing"), Source::Dev)]);
        assert_eq!(found.keys().cloned().collect::<Vec<_>>(), ["broken", "share-a", "share-b"]);
        let a = &found["share-a"];
        assert_eq!((a.source, a.manifest.as_ref().unwrap().version.as_str()), (Source::User, "2.0.0"));
        assert!(found["broken"].error.as_ref().unwrap().contains("형식 오류"));
        assert!(found["broken"].manifest.is_none());
    }
}
