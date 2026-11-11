//! 앱 메모리 사용량 — 본체 + 웹뷰 하위 프로세스(화면·네트워크)의 PSS 합(공유 라이브러리를 나눠 센 값).
//! RSS 를 더하면 공유 부분이 겹쳐 세어진다. 리눅스(/proc)만 구현했고, 다른 OS 는 빈 목록(상태바가 표시를 숨긴다).

/// [(이름, kB)] — 이름은 "앱"·"화면(문서)"·"네트워크" 또는 프로세스 이름
pub fn process_tree_usage() -> Vec<(String, u64)> {
    #[cfg(target_os = "linux")]
    {
        linux::usage()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::fs;

    pub fn usage() -> Vec<(String, u64)> {
        let me = std::process::id();
        // /proc 를 훑어 부모→자식 표를 만들고 내 자손을 모은다
        let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
        for e in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
            let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
            // "pid (comm) state ppid …" — comm 에 공백·괄호가 있을 수 있어 마지막 ')' 뒤를 쓴다
            let ppid = stat.rfind(')').and_then(|i| stat[i + 1..].split_whitespace().nth(1)).and_then(|x| x.parse::<u32>().ok());
            if let Some(pp) = ppid {
                kids.entry(pp).or_default().push(pid);
            }
        }
        let mut all = vec![me];
        let mut i = 0;
        while i < all.len() {
            if let Some(c) = kids.get(&all[i]) {
                all.extend(c);
            }
            i += 1;
        }
        let kb = |pid: u32| -> u64 {
            let field = |file: &str, key: &str| {
                fs::read_to_string(format!("/proc/{pid}/{file}")).ok().and_then(|t| {
                    t.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse().ok())
                })
            };
            field("smaps_rollup", "Pss:").or_else(|| field("status", "VmRSS:")).unwrap_or(0)
        };
        all.into_iter()
            .map(|pid| {
                let comm = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default().trim().to_string();
                let name = if pid == me {
                    "앱".to_string()
                } else if comm.starts_with("WebKitWebProces") {
                    "화면(문서)".to_string()
                } else if comm.starts_with("WebKitNetwork") {
                    "네트워크".to_string()
                } else {
                    comm
                };
                (name, kb(pid))
            })
            .collect()
    }
}
