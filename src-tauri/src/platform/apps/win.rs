//! Windows — 탐색기의 '연결 프로그램' 과 같은 목록(SHAssocEnumHandlers). 데스크톱 앱과 스토어 앱이 모두 나온다.
//!
//! 앱의 id 는 핸들러 이름(GetName)이다: 데스크톱 앱은 실행 파일 경로, 스토어 앱은 앱 이름표. 열 때 같은 이름의 핸들러를 다시 찾는다.

use super::App;
use base64::Engine;
use std::collections::HashSet;
use std::ffi::c_void;
use std::path::Path;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IDataObject, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, BHID_DataObject, IAssocHandler, IShellItem, SHAssocEnumHandlers, SHCreateItemFromParsingName, SHDefExtractIconW, SHLoadIndirectString, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR,
    ASSOCSTR_EXECUTABLE, ASSOCSTR_FRIENDLYAPPNAME, ASSOC_FILTER, ASSOC_FILTER_NONE, ASSOC_FILTER_RECOMMENDED,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

const ICON: i32 = 32;

pub fn list(path: &Path, extra: Vec<String>, all: bool) -> Option<Vec<App>> {
    let path = path.to_path_buf();
    // 셸 확장은 STA 에서 돌아야 한다. 목록은 오래 걸릴 수 있어 주 스레드가 아닌 제 스레드에서
    std::thread::spawn(move || {
        let _com = Com::new();
        find(&path, &extra, all).into_iter().map(|(h, default)| App { icon: h.icon(), id: h.id, name: h.name, default }).collect()
    })
    .join()
    .ok()
}

/// 이 스레드(STA)에서 연다 — 앱에서는 주 스레드가 부른다
pub fn launch(id: &str, path: &Path) -> Result<(), String> {
    let h = every(path).into_iter().find(|h| h.id == id && h.usable()).ok_or("앱을 찾을 수 없음 — 지워졌을 수 있다")?;
    let run = || unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>)?;
        let data: IDataObject = item.BindToHandler(None::<&IBindCtx>, &BHID_DataObject)?;
        h.com.Invoke(&data)
    };
    run().map_err(|e| format!("{}: {e}", h.name))
}

/// 이 스레드의 COM(STA). 이미 다른 방식으로 켜져 있으면 끄지 않는다
struct Com(bool);
impl Com {
    fn new() -> Com {
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

struct Handler {
    com: IAssocHandler,
    id: String,
    name: String,
}

impl Handler {
    /// 이 앱 자신과, 앱이 아니라 '고르기 창'·명령 창인 것은 뺀다
    fn usable(&self) -> bool {
        let file = |p: &str| p.rsplit('\\').next().unwrap_or(p).to_lowercase();
        let me = std::env::current_exe().map(|p| file(&p.to_string_lossy())).unwrap_or_default();
        let f = file(&self.id);
        !self.id.is_empty() && !self.name.is_empty() && f != me && !["letsview.exe", "openwith.exe", "cmd.exe", "powershell.exe", "pwsh.exe"].contains(&f.as_str())
    }

    fn icon(&self) -> Option<String> {
        let (mut p, mut index) = (PWSTR::null(), 0);
        unsafe { self.com.GetIconLocation(&mut p, &mut index) }.ok()?;
        let at = take(p)?;
        let png = if at.starts_with('@') {
            // 스토어 앱: "@{꾸러미?ms-resource://…}" → 그림 파일 경로
            let mut buf = [0u16; 1024];
            unsafe { SHLoadIndirectString(&HSTRING::from(&at), &mut buf, None) }.ok()?;
            std::fs::read(until_nul(&buf)).ok().filter(|d| d.starts_with(b"\x89PNG") && d.len() < 512 * 1024)?
        } else {
            let mut icon = HICON::default();
            unsafe { SHDefExtractIconW(&HSTRING::from(&at), index, 0, Some(&mut icon), None, ICON as u32) }.ok().ok()?;
            let png = icon_png(icon);
            let _ = unsafe { DestroyIcon(icon) };
            png?
        };
        Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
    }
}

fn until_nul(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

/// 셸이 준 글을 옮기고 그 메모리를 돌려준다
fn take(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = unsafe { p.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    s
}

fn ext_of(path: &Path) -> String {
    path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default()
}

fn is_text(ext: &str) -> bool {
    matches!(ext, ".md" | ".html" | ".htm" | ".txt")
}

fn handlers(ext: &str, filter: ASSOC_FILTER) -> Vec<Handler> {
    let mut out = vec![];
    let Ok(e) = (unsafe { SHAssocEnumHandlers(&HSTRING::from(ext), filter) }) else { return out };
    loop {
        let mut one = [None];
        let mut n = 0;
        if unsafe { e.Next(&mut one, Some(&mut n)) }.is_err() || n == 0 {
            return out;
        }
        let Some(com) = one[0].take() else { return out };
        let (id, name) = unsafe { (com.GetName().ok().and_then(take), com.GetUIName().ok().and_then(take)) };
        if let (Some(id), Some(name)) = (id, name) {
            out.push(Handler { com, id, name });
        }
    }
}

/// 이 파일을 열 수 있다고 알려진 앱 전부. 글이면 .txt 를 여는 앱(편집기)도
fn every(path: &Path) -> Vec<Handler> {
    let ext = ext_of(path);
    let mut v = handlers(&ext, ASSOC_FILTER_NONE);
    if is_text(&ext) && ext != ".txt" {
        v.extend(handlers(".txt", ASSOC_FILTER_NONE));
    }
    v
}

fn assoc(ext: &str, what: ASSOCSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    // IGNOREUNKNOWN: 기본 앱이 없을 때 '고르기 창'(OpenWith.exe)을 돌려주지 않게
    unsafe { AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, what, &HSTRING::from(ext), PCWSTR::null(), Some(PWSTR(buf.as_mut_ptr())), &mut n) }.ok().ok()?;
    Some(until_nul(&buf)).filter(|s| !s.is_empty())
}

/// (앱, 기본 앱인가) — 순서는 리눅스와 같다: 기본 앱 · 고른 적 있는 앱 · 이 형식의 추천 앱 · (글이면) .txt 의 추천 앱
fn find(path: &Path, extra: &[String], all: bool) -> Vec<(Handler, bool)> {
    let ext = ext_of(path);
    let (exe, friendly) = (assoc(&ext, ASSOCSTR_EXECUTABLE), assoc(&ext, ASSOCSTR_FRIENDLYAPPNAME));
    // 스토어 앱은 실행 파일로 견줄 수 없어 이름도 본다
    let is_default = |h: &Handler| exe.as_ref().is_some_and(|e| e.eq_ignore_ascii_case(&h.id)) || friendly.as_ref().is_some_and(|f| *f == h.name);
    let mut v = every(path);
    if all {
        v.sort_by_key(|h| h.name.to_lowercase());
    } else {
        let mut good: Vec<String> = handlers(&ext, ASSOC_FILTER_RECOMMENDED).into_iter().map(|h| h.id).collect();
        if is_text(&ext) {
            good.extend(handlers(".txt", ASSOC_FILTER_RECOMMENDED).into_iter().map(|h| h.id));
        }
        let rank = |h: &Handler| {
            if is_default(h) {
                return Some(0);
            }
            let at = |v: &[String]| v.iter().position(|id| *id == h.id);
            at(extra).map(|i| 1 + i).or_else(|| at(&good).map(|i| 1 + extra.len() + i))
        };
        let mut ranked: Vec<(usize, Handler)> = v.into_iter().filter_map(|h| rank(&h).map(|r| (r, h))).collect();
        ranked.sort_by_key(|(r, _)| *r);
        v = ranked.into_iter().map(|(_, h)| h).collect();
    }
    // 같은 앱이 여러 자리에 등록된 것(메모장 등)은 이름으로 하나만
    let mut seen = HashSet::new();
    v.into_iter()
        .filter(Handler::usable)
        .filter(|h| seen.insert(h.name.to_lowercase()))
        .map(|h| {
            let d = is_default(&h);
            (h, d)
        })
        .collect()
}

fn icon_png(icon: HICON) -> Option<Vec<u8>> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let mut px = vec![0u8; (ICON * ICON * 4) as usize];
    let mut head = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: ICON,
            biHeight: -ICON, // 위에서 아래로
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let rows = unsafe {
        let dc = GetDC(None);
        let n = GetDIBits(dc, info.hbmColor, 0, ICON as u32, Some(px.as_mut_ptr() as *mut c_void), &mut head, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        n
    };
    if rows != ICON {
        return None;
    }
    let opaque = px.chunks_exact(4).all(|p| p[3] == 0); // 투명도가 없는 옛 아이콘
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2); // BGRA → RGBA
        if opaque {
            p[3] = 255;
        }
    }
    let mut out = vec![];
    let mut enc = png::Encoder::new(&mut out, ICON as u32, ICON as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().ok()?.write_image_data(&px).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{Duration, Instant};

    #[test]
    fn lists_installed_apps() {
        for (file, all) in [("a.md", false), ("a.html", false), ("a.png", false), ("a.txt", false), ("a.md", true)] {
            let v = list(Path::new(file), vec![], all).unwrap();
            println!("{file} all={all}: {:?}", v.iter().map(|a| (&a.name, &a.id, a.default, a.icon.is_some())).collect::<Vec<_>>());
            assert!(!v.is_empty(), "{file}");
            let names: HashSet<_> = v.iter().map(|a| a.name.to_lowercase()).collect();
            assert_eq!(names.len(), v.len(), "{file}: 같은 이름은 하나만");
            assert!(v.iter().skip(1).all(|a| all || !a.default), "{file}: 기본 앱은 맨 위");
            assert!(v.iter().any(|a| a.icon.as_ref().is_some_and(|i| i.starts_with("data:image/png;base64,iVBOR"))), "{file}: 아이콘");
        }
        // 고른 적 있는 앱은 추천이 아니어도 나온다
        let every = list(Path::new("a.png"), vec![], true).unwrap();
        let few = list(Path::new("a.png"), vec![], false).unwrap();
        if let Some(other) = every.iter().find(|a| !few.iter().any(|f| f.id == a.id || f.name == a.name)) {
            assert!(list(Path::new("a.png"), vec![other.id.clone()], false).unwrap().iter().any(|a| a.id == other.id));
        }
    }

    /// 시험용 확장자에 시험용 앱(wscript 사본)을 등록하고 실제로 연다. 등록은 끝나면 지운다
    #[test]
    fn opens_with_chosen_app() {
        let d = std::env::temp_dir().join(format!("lv 앱 {}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ext = format!(".lvt{}", std::process::id());
        let (doc, exe) = (d.join(format!("한글 문서{ext}")), d.join("lvprobe.exe"));
        std::fs::write(&doc, "x").unwrap();
        // 앱 대신: wscript 사본이 받은 경로의 문서를 "<문서>.opened" 로 복사한다
        std::fs::copy(Path::new(&std::env::var("SystemRoot").unwrap()).join("System32\\wscript.exe"), &exe).unwrap();
        let js = d.join("probe.js");
        std::fs::write(&js, "var f=new ActiveXObject('Scripting.FileSystemObject');f.CopyFile(WScript.Arguments(0),WScript.Arguments(0)+'.opened');").unwrap();
        let reg = |args: &[&str]| assert!(Command::new("reg").args(args).output().unwrap().status.success(), "{args:?}");
        let (class, cmd) = (format!("HKCU\\Software\\Classes\\LvProbe{ext}"), format!("\"{}\" //B \"{}\" \"%1\"", exe.display(), js.display()));
        let ext_key = format!("HKCU\\Software\\Classes\\{ext}");
        reg(&["add", &format!("{class}\\shell\\open\\command"), "/ve", "/d", &cmd, "/f"]);
        reg(&["add", &format!("{ext_key}\\OpenWithProgids"), "/v", &format!("LvProbe{ext}"), "/t", "REG_NONE", "/f"]);
        let result = std::panic::catch_unwind(|| {
            let v = list(&doc, vec![], false).unwrap();
            println!("{v:?}");
            let app = v.iter().find(|a| a.id.to_lowercase().ends_with("lvprobe.exe")).expect("등록한 앱이 목록에");
            let (id, doc2) = (app.id.clone(), doc.clone());
            std::thread::spawn(move || {
                let _com = Com::new();
                launch(&id, &doc2).unwrap();
                assert!(launch("C:\\없는 앱.exe", &doc2).is_err());
            })
            .join()
            .unwrap();
            let mark = d.join(format!("한글 문서{ext}.opened"));
            let t = Instant::now();
            while !mark.exists() {
                assert!(t.elapsed() < Duration::from_secs(20), "앱이 문서 경로를 받지 못함");
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        reg(&["delete", &class, "/f"]);
        reg(&["delete", &ext_key, "/f"]);
        let _ = std::fs::remove_dir_all(&d);
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }
}
