//! 시험용 LocalSend 수신기 — 공식 코어 서버로 들어오는 전송을 정해 둔 대로 처리한다(사람이 누르지 않는다).
//! 시험(tests/)과 `cargo run --example receiver` 가 쓴다. 앱 기능이 아니다(받기는 P4).

use crate::Identity;
use anyhow::Result;
use localsend::discovery::{self, DeviceIdentity, DiscoveryConfig};
use localsend::http::server::common::save::FileUploadTarget;
use localsend::http::server::v2::{PrepareUploadDecisionV2, ServerEventV2};
use localsend::http::server::web::WebConfig;
use localsend::http::server::{start_with_port, ServerConfigV2, TlsConfig};
use localsend::http::state::ClientInfo;
use localsend::model::discovery::{DeviceType, ProtocolType, PROTOCOL_VERSION_V2};
use localsend::multicast::{MulticastDevice, DEFAULT_MULTICAST_GROUP, DEFAULT_MULTICAST_GROUP_V6, DEFAULT_PORT};
use localsend::util::interface::InterfaceFilter;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot};

/// 들어오는 전송을 어떻게 할지
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// 모두 받아 폴더에 저장
    Accept,
    /// 거절(403)
    Decline,
    /// 답하지 않고 붙잡아 둔다(보내는 쪽 취소 시험)
    Hold,
}

pub struct Receiver {
    pub port: u16,
    /// 받은 파일(상대 경로)
    pub received: Arc<Mutex<Vec<String>>>,
    stops: Vec<oneshot::Sender<()>>,
}

impl Receiver {
    pub fn stop(self) {
        for s in self.stops {
            let _ = s.send(());
        }
    }
}

/// 받는 쪽 이름을 저장 폴더 안의 경로로(`..`·절대 경로는 거부)
fn safe_join(dir: &Path, name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    p.components().all(|c| matches!(c, Component::Normal(_))).then(|| dir.join(p))
}

/// `port`(0 = 아무 포트)에 수신기를 띄운다. `multicast` 면 알림에도 답한다(앱의 공유 창이 찾을 수 있게).
pub async fn start(ident: Arc<Identity>, port: u16, dir: PathBuf, mode: Mode, multicast: bool) -> Result<Receiver> {
    let (tx, mut rx) = mpsc::channel::<ServerEventV2>(16);
    let info = ClientInfo {
        alias: ident.alias.clone(),
        version: PROTOCOL_VERSION_V2.into(),
        device_model: Some("TestReceiver".into()),
        device_type: Some(DeviceType::Headless),
        token: ident.fingerprint.clone(),
    };
    let (stop_tx, stop_rx) = oneshot::channel();
    let server = start_with_port(
        port,
        Some(TlsConfig { cert: ident.cert_pem.clone(), private_key: ident.key_pem.clone() }),
        info,
        None,
        Some(ServerConfigV2 { pin: None, verify_checksums: true, event_tx: tx }),
        WebConfig::default(),
        stop_rx,
    )
    .await?;
    let bound = server.port();
    let mut stops = vec![stop_tx];
    if multicast {
        let (dstop_tx, dstop_rx) = oneshot::channel();
        let device = MulticastDevice {
            alias: ident.alias.clone(),
            version: PROTOCOL_VERSION_V2.into(),
            device_model: Some("TestReceiver".into()),
            device_type: Some(DeviceType::Headless),
            fingerprint: ident.fingerprint.clone(),
            port: bound,
            protocol: ProtocolType::Https,
            download: false,
        };
        let d = discovery::start(
            DiscoveryConfig {
                group: DEFAULT_MULTICAST_GROUP,
                group_v6: Some(DEFAULT_MULTICAST_GROUP_V6),
                port: DEFAULT_PORT,
                interface_filter: InterfaceFilter::default(),
                device,
                identity: DeviceIdentity { cert_pem: ident.cert_pem.clone(), private_key_pem: ident.key_pem.clone() },
                timeout: discovery::DEFAULT_DISCOVERY_TIMEOUT,
                event_tx: None,
            },
            dstop_rx,
        )
        .await;
        if let Some(e) = d.multicast_error() {
            eprintln!("수신기 멀티캐스트 없음: {e:#}");
        }
        stops.push(dstop_tx);
        std::mem::forget(d); // 수신기가 사는 동안 유지(멈춤은 dstop)
    }
    let received: Arc<Mutex<Vec<String>>> = Arc::default();
    let got = received.clone();
    tokio::spawn(async move {
        let _server = server; // 수신기가 사는 동안 유지
        let mut held = Vec::new();
        while let Some(ev) = rx.recv().await {
            match ev {
                ServerEventV2::PrepareUpload { info, files, decision_tx, .. } => {
                    eprintln!("수신기: {} 가 {}개 파일을 보내려 함", info.alias, files.len());
                    match mode {
                        Mode::Accept => {
                            let _ = decision_tx.send(PrepareUploadDecisionV2::Accept(files.keys().cloned().collect()));
                        }
                        Mode::Decline => {
                            let _ = decision_tx.send(PrepareUploadDecisionV2::Decline);
                        }
                        Mode::Hold => held.push(decision_tx),
                    }
                }
                ServerEventV2::FileUpload { file, target_tx, .. } => {
                    let Some(path) = safe_join(&dir, &file.file_name) else {
                        eprintln!("수신기: 폴더 밖 이름 거부 {}", file.file_name);
                        continue; // target_tx 를 버리면 500
                    };
                    if let Some(p) = path.parent() {
                        let _ = std::fs::create_dir_all(p);
                    }
                    let (result_tx, result_rx) = oneshot::channel();
                    let _ = target_tx.send(FileUploadTarget::Path { path, result_tx, progress_tx: None });
                    let (got, name) = (got.clone(), file.file_name.clone());
                    tokio::spawn(async move {
                        if let Ok(Ok(())) = result_rx.await {
                            got.lock().unwrap().push(name);
                        }
                    });
                }
                _ => {}
            }
        }
    });
    Ok(Receiver { port: bound, received, stops })
}
