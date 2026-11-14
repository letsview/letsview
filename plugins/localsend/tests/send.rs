//! 같은 PC 에서 실제 HTTPS 로 주고받는다 — 받는 쪽은 공식 코어 서버(receiver 모듈).
//! 멀티캐스트는 끈다(이 시험이 같은 망의 다른 LocalSend 기기에 보이지 않게). 주소를 알려 직접 찾는다.

use letsview_localsend::receiver::{self, Mode};
use letsview_localsend::{Identity, Item, Lan, Outcome, Transfer};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lv-localsend-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 문서 + 그림 폴더(하위 폴더·한글 이름 포함)
fn bundle(dir: &Path) -> Vec<Item> {
    let a = dir.join("보고서.assets");
    std::fs::create_dir_all(a.join("sub")).unwrap();
    std::fs::write(dir.join("보고서.md"), "# 제목\n![](보고서.assets/a.png)\n").unwrap();
    std::fs::write(a.join("a.png"), vec![9u8; 300_000]).unwrap();
    std::fs::write(a.join("sub").join("b.svg"), "<svg/>").unwrap();
    [("보고서.md", "text/markdown"), ("보고서.assets/a.png", "image/png"), ("보고서.assets/sub/b.svg", "image/svg+xml")]
        .iter()
        .map(|(rel, mime)| Item { path: dir.join(rel), rel: rel.to_string(), mime: mime.to_string() })
        .collect()
}

async fn pair(tag: &str, mode: Mode) -> (Lan, receiver::Receiver, PathBuf, PathBuf) {
    let base = tmp(tag);
    let sender_id = Arc::new(Identity::load_or_create(&base.join("sender"), "LetsView (test)".into()).unwrap());
    let recv_id = Arc::new(Identity::load_or_create(&base.join("receiver-id"), "Receiver".into()).unwrap());
    let inbox = base.join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    let r = receiver::start(recv_id, 0, inbox.clone(), mode, false).await.unwrap();
    let lan = Lan::start(sender_id, 0, false, |_| {}).await.unwrap();
    let src = base.join("src");
    std::fs::create_dir_all(&src).unwrap();
    (lan, r, inbox, src)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sends_bundle_keeping_folders() {
    let (lan, r, inbox, src) = pair("send", Mode::Accept).await;
    let dev = lan.discover_at("127.0.0.1", r.port).await.unwrap().expect("수신기를 찾음");
    assert_eq!(dev.device.alias, "Receiver");
    assert_eq!(lan.devices().len(), 1, "찾은 기기가 목록에 들어감");

    let items = bundle(&src);
    let t = Transfer::default();
    assert_eq!(lan.send(&dev, &items, &t).await.unwrap(), Outcome::Sent { accepted: 3, offered: 3 });
    for it in &items {
        assert_eq!(std::fs::read(inbox.join(&it.rel)).unwrap(), std::fs::read(&it.path).unwrap(), "{}", it.rel);
    }
    let total: u64 = items.iter().map(|i| std::fs::metadata(&i.path).unwrap().len()).sum();
    assert_eq!(t.sent.load(std::sync::atomic::Ordering::SeqCst), total);
    assert_eq!(t.accepted_bytes.load(std::sync::atomic::Ordering::SeqCst), total);
    lan.stop().await;
    r.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn declined_is_reported() {
    let (lan, r, inbox, src) = pair("decline", Mode::Decline).await;
    let dev = lan.discover_at("127.0.0.1", r.port).await.unwrap().unwrap();
    assert_eq!(lan.send(&dev, &bundle(&src), &Transfer::default()).await.unwrap(), Outcome::Declined);
    assert_eq!(std::fs::read_dir(&inbox).unwrap().count(), 0);
    lan.stop().await;
    r.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_while_waiting_for_acceptance() {
    let (lan, r, _inbox, src) = pair("cancel", Mode::Hold).await;
    let dev = lan.discover_at("127.0.0.1", r.port).await.unwrap().unwrap();
    let t = Transfer::default();
    let c = t.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        c.cancel();
    });
    let r2 = tokio::time::timeout(Duration::from_secs(5), lan.send(&dev, &bundle(&src), &t)).await.expect("취소가 기다림을 끝냄");
    assert_eq!(r2.unwrap(), Outcome::Cancelled);
    lan.stop().await;
    r.stop();
}

#[test]
fn identity_is_kept_between_runs() {
    let d = tmp("ident");
    let a = Identity::load_or_create(&d, "A".into()).unwrap();
    let b = Identity::load_or_create(&d, "B".into()).unwrap();
    assert_eq!(a.fingerprint, b.fingerprint, "지문(기기 식별값)이 같다");
    assert_eq!(b.alias, "B", "별칭은 매번 정한 값");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(d.join("identity.json")).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

// ── 받기: LetsView 두 개가 주고받는다(받는 쪽 = Lan + Receive) ──

use letsview_localsend::{safe_rel_path, Offer, Receive, Received};
use std::sync::Mutex;

/// 정해 둔 폴더로 받거나(Some) 거절(None)하고, 받은 결과를 모아 둔다
struct Auto {
    dir: Option<PathBuf>,
    offers: Mutex<Vec<Offer>>,
    done: Mutex<Vec<Received>>,
}
impl Receive for Auto {
    fn decide(&self, o: &Offer) -> Option<PathBuf> {
        self.offers.lock().unwrap().push(o.clone());
        self.dir.clone()
    }
    fn done(&self, r: Received) {
        self.done.lock().unwrap().push(r);
    }
}

async fn two_letsviews(tag: &str, accept_into: Option<&str>) -> (Lan, Lan, Arc<Auto>, PathBuf) {
    let base = tmp(tag);
    let a = Arc::new(Identity::load_or_create(&base.join("a"), "LetsView A".into()).unwrap());
    let b = Arc::new(Identity::load_or_create(&base.join("b"), "LetsView B".into()).unwrap());
    let sender = Lan::start(a, 0, false, |_| {}).await.unwrap();
    let recv = Lan::start(b, 0, false, |_| {}).await.unwrap();
    let inbox = base.join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    let auto = Arc::new(Auto { dir: accept_into.map(|d| inbox.join(d)), offers: Mutex::default(), done: Mutex::default() });
    recv.set_receiver(Some(auto.clone()));
    let src = base.join("src");
    std::fs::create_dir_all(&src).unwrap();
    (sender, recv, auto, src)
}

async fn wait_done(auto: &Auto) -> Received {
    for _ in 0..250 {
        if let Some(r) = auto.done.lock().unwrap().first().cloned() {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("받기 결과가 오지 않음");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn receives_bundle_into_chosen_folder() {
    let (sender, recv, auto, src) = two_letsviews("recv", Some("받은 문서")).await;
    let dev = sender.discover_at("127.0.0.1", recv.port).await.unwrap().unwrap();
    assert_eq!(dev.device.alias, "LetsView B");
    let items = bundle(&src);
    assert_eq!(sender.send(&dev, &items, &Transfer::default()).await.unwrap(), Outcome::Sent { accepted: 3, offered: 3 });
    let r = wait_done(&auto).await;
    assert_eq!(r.from_alias, "LetsView A");
    assert_eq!(r.saved, ["보고서.assets/a.png", "보고서.assets/sub/b.svg", "보고서.md"]);
    assert!(r.failed.is_empty() && !r.cancelled);
    for it in &items {
        assert_eq!(std::fs::read(r.dir.join(&it.rel)).unwrap(), std::fs::read(&it.path).unwrap(), "{}", it.rel);
    }
    let offer = auto.offers.lock().unwrap()[0].clone();
    assert_eq!(offer.files.len(), 3);
    assert_eq!(offer.from_model.as_deref(), Some("LetsView"));
    sender.stop().await;
    recv.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn decline_and_receiving_off_both_refuse() {
    let (sender, recv, auto, src) = two_letsviews("recv-decline", None).await;
    let dev = sender.discover_at("127.0.0.1", recv.port).await.unwrap().unwrap();
    assert_eq!(sender.send(&dev, &bundle(&src), &Transfer::default()).await.unwrap(), Outcome::Declined);
    assert_eq!(auto.offers.lock().unwrap().len(), 1, "물어봤고 거절함");
    recv.set_receiver(None);
    assert_eq!(sender.send(&dev, &bundle(&src), &Transfer::default()).await.unwrap(), Outcome::Declined, "받기 꺼짐 = 묻지 않고 거절");
    assert_eq!(auto.offers.lock().unwrap().len(), 1);
    sender.stop().await;
    recv.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn never_overwrites_and_never_writes_outside() {
    let (sender, recv, auto, src) = two_letsviews("recv-safe", Some("in")).await;
    let dir = auto.dir.clone().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("보고서.md"), "원래 내용").unwrap(); // 이미 있는 파일
    let mut items = bundle(&src);
    items.push(Item { path: src.join("보고서.md"), rel: "../밖.md".into(), mime: "text/markdown".into() }); // 폴더 밖
    let dev = sender.discover_at("127.0.0.1", recv.port).await.unwrap().unwrap();
    let out = sender.send(&dev, &items, &Transfer::default()).await;
    // 이미 있는 파일은 받는 쪽이 받지 않아 보내는 쪽에선 실패로 끝날 수 있다 — 중요한 건 받는 쪽 파일이다
    eprintln!("보내는 쪽 결과: {out:?}");
    let r = wait_done(&auto).await;
    assert_eq!(auto.offers.lock().unwrap()[0].skipped, ["../밖.md"]);
    assert!(r.failed.contains(&"보고서.md".to_string()), "{r:?}");
    assert_eq!(std::fs::read_to_string(dir.join("보고서.md")).unwrap(), "원래 내용", "덮어쓰지 않음");
    assert!(!dir.parent().unwrap().join("밖.md").exists(), "폴더 밖에 쓰지 않음");
    assert!(dir.join("보고서.assets/a.png").exists());
    sender.stop().await;
    recv.stop().await;
}

#[test]
fn safe_rel_path_rejects_escapes() {
    let d = Path::new("/inbox");
    assert_eq!(safe_rel_path(d, "a/b.png"), Some(PathBuf::from("/inbox/a/b.png")));
    for bad in ["../x", "a/../../x", "/etc/passwd", "a//b", "./a", "C:\\x", "a\\b", "", "a\n"] {
        assert_eq!(safe_rel_path(d, bad), None, "{bad:?}");
    }
}
