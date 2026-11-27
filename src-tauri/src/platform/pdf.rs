//! PDF 내보내기 엔진 — 완성된 HTML 을 화면 밖 웹뷰에 그려 PDF 파일로 저장한다.
//!
//! 리눅스: WebKitGTK 인쇄 기능의 'Print to File'(대화상자 없음). 화면에 보이는 문서 틀을 그대로 찍지 않는 까닭 —
//! 문서 틀은 앱 화면과 한 웹뷰 안의 iframe 이라, 틀 하나만 대화상자 없이 찍는 공개 API 가 없다(대화상자 없이 찍으면
//! 앱 화면 전체가 찍힌다). 그래서 문서를 화면 밖 창(GtkOffscreenWindow)의 새 웹뷰에 `file://` 로 다시 그린다 —
//! 앱 전용 주소(tauri://·rdoc://)는 그 웹뷰에 없으므로 그림·도구 스크립트도 모두 `file://` 로 부른다.
//! 그린 뒤 스크립트 그림(Mermaid 등)이 끝날 때까지 [`READY_JS`] 로 기다렸다 찍는다.
//!
//! 다른 OS: 아직 없음(오류를 돌려준다).

use std::path::{Path, PathBuf};

/// 내보낼 일 하나
pub struct Job {
    /// 완성 페이지(상대 주소는 `base_uri` 기준)
    pub html: String,
    /// 문서 폴더의 `file://` 주소(끝 `/`)
    pub base_uri: String,
    /// 저장할 PDF 경로(절대)
    pub out: PathBuf,
}

/// A4 본문 폭(px, 96 dpi) — 용지 210 mm 에서 좌우 여백 14 mm 씩을 뺀 182 mm. '화면 그대로' 축소 비율 = 이 값 ÷ 화면 폭
pub const A4_CONTENT_PX: f64 = 182.0 / 25.4 * 96.0;

/// 파일 경로 → `file://` 주소(퍼센트 인코딩). 폴더면 끝에 `/` 를 붙여 상대 주소의 기준이 되게 한다.
pub fn file_uri(p: &Path, dir: bool) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        let mut u = gtk::glib::filename_to_uri(p, None).map_err(|e| format!("{}: {e}", p.display()))?.to_string();
        if dir && !u.ends_with('/') {
            u.push('/');
        }
        Ok(u)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (p, dir);
        Err(UNSUPPORTED.into())
    }
}

#[cfg(not(target_os = "linux"))]
const UNSUPPORTED: &str = "PDF 내보내기는 아직 리눅스에서만 됩니다";

/// 그리기가 끝났나 — 문서·글꼴·그림을 다 받았고 Mermaid 도표가 다 그려졌으면 true.
/// Mermaid 스크립트를 못 불렀으면(오류 표시만 남음) 기다릴 것이 없으니 true.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const READY_JS: &str = r#"(function(){try{
if(document.readyState!=='complete')return false;
if(document.fonts&&document.fonts.status!=='loaded')return false;
for(var i of document.images){if(!i.complete)return false;}
if(window.mermaid&&document.querySelector('pre > code.language-mermaid'))return false;
for(var b of document.querySelectorAll('.lv-mermaid')){if(!b.firstChild)return false;}
return true;}catch(e){return true;}})()"#;

/// 기다림 한도 — 이 안에 다 그려지지 않아도 그때까지 그려진 대로 찍는다(150 ms × 100 = 15 s)
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const READY_POLLS: u32 = 100;

/// PDF 로 저장한다. **화면 스레드가 아닌 곳에서** 부른다 — 일은 화면 스레드에 넘기고 끝날 때까지 기다린다.
pub fn export(app: &tauri::AppHandle, job: Job) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
        app.run_on_main_thread(move || linux::start(job, tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(120)).map_err(|_| "PDF 내보내기 시간 초과".to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, job);
        Err(UNSUPPORTED.into())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{Job, READY_JS, READY_POLLS};
    use gtk::prelude::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::Sender;
    use webkit2gtk::{LoadEvent, PrintOperation, PrintOperationExt, WebView, WebViewExt};

    /// 일 하나의 상태 — 화면 밖 창은 끝날 때 없앤다. 결과는 한 번만 보낸다.
    struct State {
        win: gtk::OffscreenWindow,
        tx: RefCell<Option<Sender<Result<(), String>>>>,
        out: std::path::PathBuf,
        printing: std::cell::Cell<bool>,
    }

    impl State {
        fn finish(self: &Rc<Self>, r: Result<(), String>) {
            if let Some(tx) = self.tx.borrow_mut().take() {
                let _ = tx.send(r);
            }
            // 신호 처리 중에 창을 없애지 않게 한 바퀴 뒤에
            let st = self.clone();
            gtk::glib::idle_add_local_once(move || unsafe { st.win.destroy() });
        }
    }

    pub fn start(job: Job, tx: Sender<Result<(), String>>) {
        let win = gtk::OffscreenWindow::new();
        let wv = WebView::new();
        win.add(&wv);
        // 화면 폭은 찍는 쪽 크기와 무관하지만(인쇄는 용지 폭으로 다시 배치) 그리기 전 배치가 있어야 스크립트 그림이 크기를 잡는다
        win.set_default_size(1000, 1400);
        win.show_all();
        let st = Rc::new(State { win, tx: RefCell::new(Some(tx)), out: job.out, printing: Default::default() });

        let s = st.clone();
        wv.connect_load_failed(move |_, _, uri, e| {
            s.finish(Err(format!("문서를 그리지 못함: {uri}: {e}")));
            true
        });
        let s = st.clone();
        wv.connect_load_changed(move |wv, ev| {
            if ev == LoadEvent::Finished {
                wait_ready(wv.clone(), s.clone(), 0);
            }
        });
        wv.load_html(&job.html, Some(&job.base_uri));
    }

    fn wait_ready(wv: WebView, st: Rc<State>, n: u32) {
        if st.printing.get() || st.tx.borrow().is_none() {
            return;
        }
        let wv2 = wv.clone();
        wv.evaluate_javascript(READY_JS, None, None, None::<&gtk::gio::Cancellable>, move |r| {
            use javascriptcore::ValueExt;
            let ready = r.map(|v| v.to_boolean()).unwrap_or(true);
            if ready || n >= READY_POLLS {
                print(&wv2, &st);
            } else {
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || wait_ready(wv2, st, n + 1));
            }
        });
    }

    fn print(wv: &WebView, st: &Rc<State>) {
        if st.printing.replace(true) {
            return;
        }
        let uri = match super::file_uri(&st.out, false) {
            Ok(u) => u,
            Err(e) => return st.finish(Err(e)),
        };
        let settings = gtk::PrintSettings::new();
        settings.set_printer("Print to File");
        settings.set(gtk::PRINT_SETTINGS_OUTPUT_FILE_FORMAT, Some("pdf"));
        settings.set(gtk::PRINT_SETTINGS_OUTPUT_URI, Some(&uri));
        let page = gtk::PageSetup::new();
        page.set_paper_size(&gtk::PaperSize::new(Some(gtk::PAPER_NAME_A4)));
        page.set_orientation(gtk::PageOrientation::Portrait);
        for (set, mm) in [
            (gtk::PageSetup::set_top_margin as fn(&gtk::PageSetup, f64, gtk::Unit), 15.0),
            (gtk::PageSetup::set_bottom_margin, 15.0),
            (gtk::PageSetup::set_left_margin, 14.0),
            (gtk::PageSetup::set_right_margin, 14.0),
        ] {
            set(&page, mm, gtk::Unit::Mm);
        }
        let op = PrintOperation::new(wv);
        op.set_print_settings(&settings);
        op.set_page_setup(&page);
        let s = st.clone();
        op.connect_failed(move |_, e| s.finish(Err(format!("PDF 를 쓰지 못함: {e}"))));
        let s = st.clone();
        op.connect_finished(move |_| {
            let r = match std::fs::metadata(&s.out) {
                Ok(m) if m.len() > 0 => Ok(()),
                _ => Err(format!("PDF 가 만들어지지 않음: {}", s.out.display())),
            };
            s.finish(r);
        });
        op.print();
    }
}
