//! 창·웹뷰 — OS 별 손질이 필요한 두 가지.

/// 두 번째 실행 때 창을 앞으로(최소화돼 있으면 복원).
/// 리눅스: GNOME 은 사용자 조작 시각이 없는 요청(unminimize·set_focus 는 시각 0)을 포커스 도둑으로 보고 무시한 채
/// '준비됨' 알림만 띄운다(11-08 확인). X11 에서는 X 서버의 지금 시각을 붙여 present 하면 받아 준다. 웨이랜드면 창 관리자 판단에 맡긴다.
/// 다른 OS: 일반 API(복원·보이기·초점).
pub fn bring_to_front(w: &tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    {
        let w2 = w.clone();
        let done = w.run_on_main_thread(move || {
            use gtk::prelude::*;
            let Ok(gw) = w2.gtk_window() else { return };
            let t = gw
                .window()
                .and_then(|gw| gw.downcast::<gdkx11::X11Window>().ok())
                .map(|xw| gdkx11::functions::x11_get_server_time(&xw))
                .unwrap_or(0);
            gw.deiconify();
            gw.present_with_time(t);
        });
        if done.is_ok() {
            return;
        }
    }
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
}

/// 입력기 조합 중 글자(preedit)를 입력칸 안에 보이게.
/// 리눅스: wry 가 WebKitGTK 웹뷰를 만들며 끄는데(fcitx 후보창 위치용), 그러면 ibus-hangul 의 조합 글자가 입력칸 밖
/// 작은 상자에 따로 나왔다(11-08 확인). 다시 켠다. 다른 OS 는 웹뷰 기본 동작이 이미 입력칸 안 표시라 할 일 없음.
pub fn enable_ime_preedit(_w: &tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    let _ = _w.with_webview(|wv| {
        use webkit2gtk::{InputMethodContextExt, WebViewExt};
        if let Some(ctx) = wv.inner().input_method_context() {
            ctx.set_enable_preedit(true);
        }
    });
}
