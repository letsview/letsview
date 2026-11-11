//! 설치된 글꼴 가족 이름(설정의 글꼴 고르기) — fontdb(순수 Rust)로 시스템 글꼴을 훑는다.
//!
//! fontdb 가 OS 별 글꼴 폴더를 안다(리눅스는 fontconfig 설정 파일을 직접 읽어 폴더를 찾고, macOS·Windows 는 시스템·사용자 글꼴 폴더).
//! 외부 프로그램(fc-list)이 필요 없다. 못 구하면 빈 목록 — 화면은 직접 입력도 받는다.

/// 가족 이름 — 글꼴마다 대표 이름 하나(영어 이름이 있으면 그것), 숨김(.로 시작) 빼고, 중복 없이 이름순
pub fn families() -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    finish(db.faces().filter_map(|f| f.families.first().map(|(name, _)| name.clone())).collect())
}

fn finish(mut v: Vec<String>) -> Vec<String> {
    v.iter_mut().for_each(|x| *x = x.trim().to_string());
    v.retain(|x| !x.is_empty() && !x.starts_with('.'));
    v.sort_by_key(|x| x.to_lowercase());
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_names() {
        let v = finish(vec!["B Font".into(), " .Hidden".into(), "A Font ".into(), "b font".into(), "A Font".into(), "".into()]);
        assert_eq!(v, vec!["A Font", "B Font", "b font"]);
    }

    /// fontdb 결과가 fontconfig(fc-list, 시험 환경에 있을 때만)가 아는 이름과 거의 같아야 한다
    #[test]
    fn agrees_with_fontconfig() {
        let ours = families();
        let Ok(out) = std::process::Command::new("fc-list").args([":", "family"]).output() else { return };
        if ours.is_empty() {
            return; // 글꼴이 없는 환경
        }
        let fc: std::collections::HashSet<String> =
            String::from_utf8_lossy(&out.stdout).lines().flat_map(|l| l.split(',').map(|x| x.trim().to_string())).collect();
        let hit = ours.iter().filter(|s| fc.contains(*s)).count();
        eprintln!("[fonts] fontdb 가족 {} 개, fontconfig 와 일치 {} 개", ours.len(), hit);
        assert!(hit * 10 >= ours.len() * 9, "fontdb {} 개 중 fontconfig 와 일치 {} 개", ours.len(), hit);
    }
}
