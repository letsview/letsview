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

/// 버튼을 누른 채 움직이는 동안(스크롤바·글자 선택 끌기)에는 창 가장자리 크기 조절 커서를 띄우지 않는다.
/// 리눅스: 창 장식이 없는 창이면 tauri(tauri-runtime-wry 의 undecorated_resizing)가 웹뷰의 motion-notify 에 처리기를 달아,
/// 포인터가 창 가장자리 5 px 안이나 창 밖이면 크기 조절 커서를 걸고 이벤트를 삼킨다(Stop). 버튼 상태는 보지 않는다 —
/// 스크롤바를 잡고 창 밖으로 나가면 크기 조절 커서가 뜨고, 그동안 웹뷰는 움직임을 받지 못했다(11-14 확인).
/// 버튼을 누르면 웹뷰의 motion-notify 에 연결된 처리기를 잠시 막고(웹뷰 자체 처리 = 클래스 기본 처리기는 막히지 않음),
/// 놓으면 푼다. 누름에서 시작된 창 크기 조절처럼 놓기가 오지 않는 경우는 버튼 없이 움직일 때 푼다.
/// 다른 OS 는 OS 가 테두리를 다뤄 해당 없음.
pub fn quiet_edge_cursor_while_dragging(_w: &tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    let _ = _w.with_webview(|wv| {
        use gtk::gdk::{EventType, ModifierType};
        use gtk::glib::{gobject_ffi, translate::{IntoGlib, ToGlibPtr}, Propagation};
        use gtk::prelude::*;
        let view = wv.inner();
        let sig = unsafe { gobject_ffi::g_signal_lookup(c"motion-notify-event".as_ptr(), gtk::Widget::static_type().into_glib()) };
        if sig == 0 {
            return;
        }
        // 막은 처리기 번호(비어 있지 않으면 막는 중). g_signal_handlers_block_matched 는 신호 번호만으로는 아무것도
        // 막지 않으므로(함수·데이터 조건이 있어야 함) 처리기를 하나씩 찾아 막는다.
        let blocked: std::cell::RefCell<Vec<std::os::raw::c_ulong>> = Default::default();
        view.connect_event(move |v, ev| {
            let held = ModifierType::BUTTON1_MASK | ModifierType::BUTTON2_MASK | ModifierType::BUTTON3_MASK;
            let want = match ev.event_type() {
                EventType::ButtonPress => true,
                EventType::ButtonRelease => false,
                EventType::MotionNotify => ev.state().is_some_and(|s| s.intersects(held)),
                _ => return Propagation::Proceed,
            };
            let inst: *mut gobject_ffi::GObject = v.upcast_ref::<gtk::glib::Object>().to_glib_none().0;
            let mut ids = blocked.borrow_mut();
            if want && ids.is_empty() {
                let mask = gobject_ffi::G_SIGNAL_MATCH_ID | gobject_ffi::G_SIGNAL_MATCH_UNBLOCKED;
                loop {
                    let id = unsafe { gobject_ffi::g_signal_handler_find(inst as _, mask, sig, 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
                    if id == 0 {
                        break;
                    }
                    unsafe { gobject_ffi::g_signal_handler_block(inst as _, id) };
                    ids.push(id);
                }
            } else if !want {
                for id in ids.drain(..) {
                    unsafe { gobject_ffi::g_signal_handler_unblock(inst as _, id) };
                }
            }
            Propagation::Proceed
        });
        // 막힌 움직임은 창(toplevel)으로 올라가고, 거기서는 tao 가 같은 판정으로 커서를 건다(event_loop.rs, 역시 버튼 무시).
        // 누른 채이면 그 뒤에 기본 커서로 되돌린다.
        if let Some(top) = view.toplevel() {
            top.connect_motion_notify_event(|win, ev| {
                let held = ModifierType::BUTTON1_MASK | ModifierType::BUTTON2_MASK | ModifierType::BUTTON3_MASK;
                if ev.state().intersects(held) {
                    if let Some(gw) = win.window() {
                        // tao 가 같은 신호 안에서 커서를 거는 순서에 기대지 않도록 신호 처리가 끝난 뒤에 되돌린다
                        gtk::glib::idle_add_local_once(move || gw.set_cursor(gtk::gdk::Cursor::from_name(&gw.display(), "default").as_ref()));
                    }
                }
                Propagation::Proceed
            });
        }
    });
}
