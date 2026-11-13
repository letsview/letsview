//! 시험용 LocalSend 수신기 — 들어오는 전송을 사람 손 없이 처리한다(LetsView 공유 창 시험용).
//!
//!   cargo run --example receiver -- <저장 폴더> [accept|decline|hold] [별칭]
//!
//! 53317 에 서버를 띄우고 멀티캐스트 알림에도 답한다. 기기 정체는 <저장 폴더>/.receiver/identity.json.
use letsview_localsend::receiver::{self, Mode};
use letsview_localsend::{localsend, Identity};
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let dir: std::path::PathBuf = args.next().expect("저장 폴더").into();
    let mode = match args.next().as_deref() {
        Some("decline") => Mode::Decline,
        Some("hold") => Mode::Hold,
        _ => Mode::Accept,
    };
    let alias = args.next().unwrap_or_else(|| "Test Receiver".into());
    std::fs::create_dir_all(&dir)?;
    let ident = Arc::new(Identity::load_or_create(&dir.join(".receiver"), alias)?);
    let r = receiver::start(ident.clone(), localsend::multicast::DEFAULT_PORT, dir.clone(), mode, true).await?;
    eprintln!("수신기 준비: {} 포트 {} ({mode:?}) → {}", ident.alias, r.port, dir.display());
    tokio::signal::ctrl_c().await?;
    r.stop();
    Ok(())
}
