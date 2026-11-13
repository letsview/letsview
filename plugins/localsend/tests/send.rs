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
