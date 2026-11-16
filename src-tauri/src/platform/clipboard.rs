//! 클립보드 글 읽기 — 편집기 오른쪽 클릭 메뉴의 '붙여넣기'용.
//!
//! 메뉴에서 붙여넣으려면 스크립트가 클립보드를 읽어야 하는데, WebKitGTK 는 `navigator.clipboard.readText()` 를
//! 막고(javascript-can-access-clipboard 를 켜면 되지만 그러면 문서 속 스크립트도 읽게 된다) `execCommand("paste")` 도 false 다.
//! 리눅스는 GTK 클립보드에서 직접 읽는다. 다른 OS 는 None — 화면이 `navigator.clipboard.readText()` 로 읽는다.

/// 클립보드의 글. 글이 없으면 Some(""), 이 OS 에서 지원하지 않으면 None.
pub fn read_text(_app: &tauri::AppHandle) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let done = _app.run_on_main_thread(move || {
            let cb = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
            cb.request_text(move |_, text| {
                let _ = tx.send(text.map(|s| s.to_string()).unwrap_or_default());
            });
        });
        if done.is_err() {
            return None;
        }
        return rx.recv_timeout(std::time::Duration::from_secs(3)).ok();
    }
    #[allow(unreachable_code)]
    None
}
