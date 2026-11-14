//! 공유 인터페이스(share, api 1)의 본체 쪽 — 보낼 파일 묶음은 본체가 정한다(docs/plugins.md 보안).
//!
//! 묶음 = 문서 파일 + 딸린 그림 폴더(`<이름>.assets/` 아래 전부). `rel` 은 받는 쪽에서 쓸 상대 경로(항상 `/`)라
//! 받는 쪽에도 같은 모양으로 놓이면 문서 속 그림 링크가 그대로 산다.

use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Item {
    /// 보낼 실제 파일(플러그인은 이 경로만 읽는다)
    pub path: String,
    /// 받는 쪽 상대 경로(`/` 구분)
    pub rel: String,
    pub size: u64,
    pub mime: String,
}

/// 문서 하나의 묶음. `assets` 는 딸린 그림 폴더(없으면 None)
pub fn bundle(doc: &Path, assets: Option<&Path>) -> Result<Vec<Item>, String> {
    let meta = std::fs::metadata(doc).map_err(|e| format!("파일이 없음: {} ({e})", doc.display()))?;
    if !meta.is_file() {
        return Err(format!("파일이 아님: {}", doc.display()));
    }
    let name = doc.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("파일 이름이 없음")?;
    let mut out = vec![item(doc, name.clone(), meta.len())];
    if let Some(a) = assets.filter(|a| a.is_dir()) {
        let base = a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut files: Vec<_> = walkdir::WalkDir::new(a)
            .follow_links(false)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .collect();
        files.sort_by(|x, y| x.path().cmp(y.path()));
        for e in files {
            let sub = e.path().strip_prefix(a).map_err(|e| e.to_string())?;
            let rel = std::iter::once(base.clone())
                .chain(sub.components().map(|c| c.as_os_str().to_string_lossy().into_owned()))
                .collect::<Vec<_>>()
                .join("/");
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            out.push(item(e.path(), rel, size));
        }
    }
    Ok(out)
}

fn item(path: &Path, rel: String, size: u64) -> Item {
    let mime = mime_of(&rel).to_string();
    Item { path: path.to_string_lossy().into_owned(), rel, size, mime }
}

/// 확장자로 고른 MIME(받는 앱이 종류를 보이는 데 쓴다). 모르면 octet-stream
pub fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" => "text/markdown",
        "html" | "htm" => "text/html",
        "txt" => "text/plain",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

/// 받을 폴더 — 받는 것의 맨 위 이름(파일·폴더)이 받는 폴더에 하나도 없으면 그대로, 하나라도 있으면
/// `<첫 이름의 확장자 뺀 이름> (2)` 같은 하위 폴더. 문서와 그림 폴더를 함께 옮겨 상대 링크가 살고, 덮어쓰지 않는다.
pub fn receive_dir(inbox: &Path, rels: &[String]) -> std::path::PathBuf {
    let mut tops: Vec<&str> = rels.iter().filter_map(|r| r.split('/').next()).filter(|t| !t.is_empty()).collect();
    tops.dedup();
    if tops.iter().all(|t| !inbox.join(t).exists()) {
        return inbox.to_path_buf();
    }
    let first = tops.first().copied().unwrap_or("받은 파일");
    let stem = Path::new(first).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| first.to_string());
    (2..)
        .map(|n| inbox.join(format!("{stem} ({n})")))
        .find(|d| !d.exists())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::registry::Source;
    use crate::plugin::tests::{fixture, wait_until, TestSink};
    use crate::plugin::{Host, Options};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::Duration;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lv-share-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 문서 + 그림 폴더(하위 폴더 포함)
    fn doc_with_assets(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
        let doc = dir.join("보고서.md");
        std::fs::write(&doc, "# 제목\n![](보고서.assets/a.png)\n").unwrap();
        let a = dir.join("보고서.assets");
        std::fs::create_dir_all(a.join("sub")).unwrap();
        std::fs::write(a.join("a.png"), [1u8; 10]).unwrap();
        std::fs::write(a.join("sub").join("b.svg"), "<svg/>").unwrap();
        (doc, a)
    }

    #[test]
    fn receive_dir_uses_inbox_unless_names_clash() {
        let d = tmp("recvdir");
        let rels = vec!["보고서.md".to_string(), "보고서.assets/a.png".to_string()];
        assert_eq!(receive_dir(&d, &rels), d);
        std::fs::create_dir_all(d.join("보고서.assets")).unwrap(); // 그림 폴더만 겹쳐도
        assert_eq!(receive_dir(&d, &rels), d.join("보고서 (2)"));
        std::fs::create_dir_all(d.join("보고서 (2)")).unwrap();
        assert_eq!(receive_dir(&d, &rels), d.join("보고서 (3)"));
    }

    #[test]
    fn bundle_has_doc_then_assets_with_slash_rel() {
        let d = tmp("bundle");
        let (doc, a) = doc_with_assets(&d);
        let b = bundle(&doc, Some(&a)).unwrap();
        let rels: Vec<_> = b.iter().map(|i| (i.rel.as_str(), i.size, i.mime.as_str())).collect();
        let n = std::fs::metadata(&doc).unwrap().len();
        assert_eq!(rels, [("보고서.md", n, "text/markdown"), ("보고서.assets/a.png", 10, "image/png"), ("보고서.assets/sub/b.svg", 6, "image/svg+xml")]);
        assert_eq!(bundle(&doc, None).unwrap().len(), 1);
        assert!(bundle(&d.join("없음.md"), None).is_err());
        assert!(bundle(&d, None).unwrap_err().contains("파일이 아님"));
    }

    fn folder_host(tag: &str) -> (Host, Arc<TestSink>) {
        let root = fixture(tag, &[("folder", "letsview-folder")]);
        let sink = Arc::new(TestSink::default());
        let opt = Options::new(vec![(root.clone(), Source::Dev)], root.join("_data"), json!({"name": "test", "locale": "ko"}));
        (Host::new(opt, sink.clone(), BTreeMap::new(), BTreeMap::new()), sink)
    }

    fn send(h: &Host, target: &str, value: Option<&Path>, items: &[Item]) -> Result<Value, String> {
        h.call("folder", "share/send", json!({"target": target, "value": value, "items": items}), None)
    }

    fn done_of(sink: &TestSink, id: &str) -> Option<Value> {
        sink.events.lock().unwrap().iter().find(|(m, p)| m == "share/done" && p["transferId"] == id).map(|(_, p)| p.clone())
    }

    #[test]
    fn folder_plugin_copies_bundle_and_remembers_folder() {
        let (h, sink) = folder_host("copy");
        let src = tmp("copy-src");
        let dst = tmp("copy-dst");
        let (doc, a) = doc_with_assets(&src);
        let items = bundle(&doc, Some(&a)).unwrap();

        let targets = h.call("folder", "share/targets", Value::Null, None).unwrap();
        assert_eq!(targets[0]["ask"], "directory");
        assert_eq!(targets.as_array().unwrap().len(), 1, "처음엔 최근 폴더 없음");

        let r = send(&h, "pick", Some(&dst), &items).unwrap();
        let id = r["transferId"].as_str().unwrap().to_string();
        wait_until(|| done_of(&sink, &id).is_some());
        assert_eq!(done_of(&sink, &id).unwrap()["ok"], true);
        assert_eq!(std::fs::read(dst.join("보고서.assets/sub/b.svg")).unwrap(), b"<svg/>");
        assert_eq!(std::fs::read_to_string(dst.join("보고서.md")).unwrap(), std::fs::read_to_string(&doc).unwrap());
        let last = sink.events.lock().unwrap().iter().rev().find(|(m, _)| m == "share/progress").cloned().unwrap().1;
        assert_eq!(last["sentBytes"], last["totalBytes"]);

        // 최근 폴더가 대상에 생기고, 그 폴더로 다시 보내면 같은 이름이라 시작 전에 거절(덮어쓰지 않음)
        let targets = h.call("folder", "share/targets", Value::Null, None).unwrap();
        assert_eq!(targets[1]["id"], json!(dst));
        let e = send(&h, dst.to_str().unwrap(), None, &items).unwrap_err();
        assert!(e.contains("같은 이름이 이미 있음: 보고서.md"), "{e}");
        h.stop_all();
    }

    #[test]
    fn folder_plugin_rejects_escape_and_missing_folder() {
        let (h, _) = folder_host("reject");
        let dst = tmp("reject-dst");
        let src = tmp("reject-src");
        let (doc, _) = doc_with_assets(&src);
        let mut items = bundle(&doc, None).unwrap();
        items[0].rel = "../밖.md".into();
        assert!(send(&h, "pick", Some(&dst), &items).unwrap_err().contains("상대 경로가 아님"));
        assert!(!dst.parent().unwrap().join("밖.md").exists());
        assert!(send(&h, "pick", None, &bundle(&doc, None).unwrap()).unwrap_err().contains("폴더를 고르지 않음"));
        assert!(send(&h, "pick", Some(&dst.join("없음")), &bundle(&doc, None).unwrap()).unwrap_err().contains("폴더가 아님"));
        h.stop_all();
    }

    #[test]
    fn folder_plugin_cancel_removes_partial_files() {
        // 조각마다 쉬게 해 취소가 복사 중간에 걸리게 한다(플러그인이 이 환경 변수를 본다)
        std::env::set_var("LETSVIEW_FOLDER_TEST_DELAY_MS", "30");
        let (h, sink) = folder_host("cancel");
        let src = tmp("cancel-src");
        let dst = tmp("cancel-dst");
        let (doc, a) = doc_with_assets(&src);
        std::fs::write(a.join("sub").join("big.bin"), vec![7u8; 4 * 1024 * 1024]).unwrap(); // 16 조각 ≈ 0.5 s
        let items = bundle(&doc, Some(&a)).unwrap();
        let id = send(&h, "pick", Some(&dst), &items).unwrap()["transferId"].as_str().unwrap().to_string();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(h.call("folder", "share/cancel", json!({"transferId": id}), None).unwrap(), true);
        wait_until(|| done_of(&sink, &id).is_some());
        assert_eq!(done_of(&sink, &id).unwrap()["cancelled"], true);
        assert_eq!(std::fs::read_dir(&dst).unwrap().count(), 0, "만든 파일·폴더를 지움");
        h.stop_all();
    }
}
