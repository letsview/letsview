//! LocalSend 연결 — 공식 코어(`localsend` 크레이트)로 기기를 찾고 파일을 보낸다.
//! 플러그인 프로토콜과 무관한 부분이라 시험(tests/)·예제(examples/receiver)도 이것을 쓴다.
//!
//! - 기기 정체: 자체 서명 인증서(RSA-2048)를 `identity.json` 에 두어 지문(기기 식별값)이 매번 같다.
//! - 네트워크: HTTPS 서버 + 기기 찾기. 서버가 필요한 까닭 — 다른 기기는 우리 알림(멀티캐스트)에
//!   `POST /register` 로 답하고, 그 답은 서버 이벤트로 와서 [`DiscoveryHandle::add_device`] 로 넣는다.
//!   53317 이 이미 쓰이면(같은 PC 의 LocalSend 앱) 아무 포트로 띄우고 그 포트를 알린다.
//! - 받기: [`Receive`] 를 붙이면(set_receiver) 들어오는 전송마다 decide 로 묻고, 수락하면 정해 준 폴더에 받는다.
//!   보내는 쪽이 준 이름이 폴더 밖을 가리키면(`..`·절대 경로) 받지 않고, 이미 있는 파일은 덮어쓰지 않는다.
//!   붙이지 않으면 거절.
//! - 보내기: v2 prepare-upload → 파일마다 upload. 파일 이름에 묶음의 상대 경로(`문서.assets/a.png`)를 그대로
//!   쓴다 — LocalSend 가 폴더를 보낼 때와 같은 꼴이라 받는 쪽에 폴더 모양이 유지된다.

use anyhow::{Context, Result};
use bytes::Bytes;
use futures_util::StreamExt;
use localsend::discovery::{
    self, DeviceChannel, DeviceIdentity, DiscoveredDevice, DiscoveryConfig, DiscoveryEvent, DiscoveryHandle, HttpChannel, StatefulDevice,
};
use localsend::http::client::v2::LsHttpClientV2;
use localsend::http::client::ClientError;
use localsend::http::dto_v2::{PrepareUploadRequestDtoV2, RegisterDtoV2};
use localsend::http::server::common::save::FileUploadTarget;
use localsend::http::server::v2::{PrepareUploadDecisionV2, ServerEventV2, SessionEndReasonV2};
use localsend::http::server::web::WebConfig;
use localsend::http::server::{start_with_port, ServerConfigV2, ServerHandle, TlsConfig};
use localsend::http::state::ClientInfo;
use localsend::model::discovery::{DeviceType, ProtocolType, PROTOCOL_VERSION_V2};
use localsend::model::transfer::{FileContent, FileDto, FileMetadata};
use localsend::multicast::{MulticastDevice, DEFAULT_MULTICAST_GROUP, DEFAULT_MULTICAST_GROUP_V6, DEFAULT_PORT};
use localsend::reqwest;
use localsend::util::interface::{local_interface_addresses, InterfaceFilter};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

pub use localsend;

pub mod receiver;

const MODEL: &str = "LetsView";

/// 이 기기의 정체 — 인증서 지문이 다른 기기에서 보는 식별값
#[derive(Clone)]
pub struct Identity {
    pub alias: String,
    pub cert_pem: String,
    pub key_pem: String,
    pub fingerprint: String,
}

impl Identity {
    /// `dir/identity.json` 을 읽거나, 없으면 만들어 저장한다(유닉스에선 소유자만 읽기)
    pub fn load_or_create(dir: &Path, alias: String) -> Result<Identity> {
        let path = dir.join("identity.json");
        if let Ok(text) = std::fs::read_to_string(&path) {
            let v: serde_json::Value = serde_json::from_str(&text).context("identity.json 형식 오류")?;
            let get = |k: &str| v[k].as_str().map(str::to_string).with_context(|| format!("identity.json 에 {k} 없음"));
            return Ok(Identity { alias, cert_pem: get("cert")?, key_pem: get("key")?, fingerprint: get("fingerprint")? });
        }
        let c = localsend::crypto::cert::generate_self_signed()?;
        let id = Identity { alias, cert_pem: c.certificate_pem, key_pem: c.private_key_pem, fingerprint: c.fingerprint };
        std::fs::create_dir_all(dir)?;
        let body = serde_json::json!({"cert": id.cert_pem, "key": id.key_pem, "fingerprint": id.fingerprint}).to_string();
        write_private(&path, body.as_bytes()).with_context(|| format!("{} 를 저장하지 못함", path.display()))?;
        Ok(id)
    }

    fn register_dto(&self, port: u16) -> RegisterDtoV2 {
        RegisterDtoV2 {
            alias: self.alias.clone(),
            version: PROTOCOL_VERSION_V2.to_string(),
            device_model: Some(MODEL.into()),
            device_type: Some(DeviceType::Desktop),
            fingerprint: self.fingerprint.clone(),
            port,
            protocol: ProtocolType::Https,
            download: false,
        }
    }

    fn multicast_device(&self, port: u16) -> MulticastDevice {
        MulticastDevice {
            alias: self.alias.clone(),
            version: PROTOCOL_VERSION_V2.to_string(),
            device_model: Some(MODEL.into()),
            device_type: Some(DeviceType::Desktop),
            fingerprint: self.fingerprint.clone(),
            port,
            protocol: ProtocolType::Https,
            download: false,
        }
    }

    fn client_info(&self) -> ClientInfo {
        ClientInfo {
            alias: self.alias.clone(),
            version: PROTOCOL_VERSION_V2.to_string(),
            device_model: Some(MODEL.into()),
            device_type: Some(DeviceType::Desktop),
            token: self.fingerprint.clone(),
        }
    }
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        f.write_all(data)
    }
    #[cfg(not(unix))]
    std::fs::write(path, data)
}

/// 기본 별칭: "LetsView (<호스트 이름>)"
pub fn default_alias() -> String {
    let host = gethostname::gethostname().to_string_lossy().into_owned();
    if host.is_empty() {
        MODEL.into()
    } else {
        format!("{MODEL} ({host})")
    }
}

/// 보낼 파일 하나(본체가 만든 묶음의 한 줄)
#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    /// 받는 쪽 상대 경로(`/`) — LocalSend 파일 이름으로 그대로 쓴다
    pub rel: String,
    pub mime: String,
}

/// 보내기 결과
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// 받은 파일 수 / 보낸다고 알린 수
    Sent { accepted: usize, offered: usize },
    /// 받는 쪽이 거절(403·204)
    Declined,
    /// 이쪽에서 취소
    Cancelled,
    /// 받는 쪽이 취소
    CancelledByPeer,
}

/// 진행 중인 보내기 하나의 손잡이
#[derive(Clone)]
pub struct Transfer {
    pub cancel: CancellationToken,
    by_peer: Arc<AtomicBool>,
    /// 받는 쪽 주소·세션(받는 쪽 취소 요청을 맞춰 보는 데)
    peer: Arc<Mutex<Option<(String, String)>>>,
    /// 보낸 바이트(지금까지, 모든 파일 합)
    pub sent: Arc<AtomicU64>,
    /// 받는 쪽이 수락한 파일 크기 합(수락 전 0)
    pub accepted_bytes: Arc<AtomicU64>,
}

impl Default for Transfer {
    fn default() -> Self {
        Transfer {
            cancel: CancellationToken::new(),
            by_peer: Arc::default(),
            peer: Arc::default(),
            sent: Arc::default(),
            accepted_bytes: Arc::default(),
        }
    }
}

/// 들어오는 전송 하나(받을지 묻는 데 쓴다)
#[derive(Clone, Debug)]
pub struct Offer {
    pub from_alias: String,
    pub from_model: Option<String>,
    pub from_host: String,
    /// 받을 수 있는 파일(상대 경로, 크기)
    pub files: Vec<(String, u64)>,
    /// 폴더 밖을 가리켜 받지 않는 이름
    pub skipped: Vec<String>,
}

/// 받은 결과
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    pub from_alias: String,
    pub dir: PathBuf,
    /// 저장한 파일(상대 경로)
    pub saved: Vec<String>,
    /// 못 받은 파일(이미 있음·쓰기 실패·보내는 쪽 중단)
    pub failed: Vec<String>,
    /// 보내는 쪽이 취소했는지
    pub cancelled: bool,
}

/// 받기 손잡이 — 플러그인이 호스트(수락 창)와 이어 준다
pub trait Receive: Send + Sync {
    /// 받을지 정한다: 저장할 폴더(받기) 또는 None(거절). 사람이 누를 때까지 막혀도 된다(따로 스레드에서 부른다)
    fn decide(&self, offer: &Offer) -> Option<PathBuf>;
    /// 한 번의 받기가 끝남
    fn done(&self, r: Received);
}

/// 받는 이름을 폴더 안의 경로로 — `/` 로 나눈 보통 이름 조각만(`..`·`.`·빈 조각·절대 경로·`\`·드라이브 문자 거부)
pub fn safe_rel_path(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('\\') || name.contains(':') || name.starts_with('/') {
        return None;
    }
    let mut p = dir.to_path_buf();
    for part in name.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.chars().any(|c| c.is_control()) {
            return None;
        }
        p.push(part);
    }
    Some(p)
}

/// 받는 중인 세션 하나
struct Session {
    from_alias: String,
    dir: PathBuf,
    saved: Vec<String>,
    failed: Vec<String>,
    /// 저장 결과를 아직 기다리는 파일 수
    pending: usize,
}

type Receiver = Arc<Mutex<Option<Arc<dyn Receive>>>>;
type Sessions = Arc<Mutex<HashMap<String, Session>>>;

/// 서버 + 기기 찾기
pub struct Lan {
    pub ident: Arc<Identity>,
    pub port: u16,
    server: Arc<ServerHandle>,
    server_stop: Mutex<Option<oneshot::Sender<()>>>,
    pub discovery: Arc<DiscoveryHandle>,
    discovery_stop: Mutex<Option<oneshot::Sender<()>>>,
    /// 보내는 중인 것 — 받는 쪽 취소(CancelReceived)를 찾아 끊는다
    sending: Arc<Mutex<Vec<Transfer>>>,
    /// 받기 손잡이(없으면 들어오는 전송을 거절)
    receiver: Receiver,
}

impl Lan {
    /// 서버(53317, 쓰이고 있으면 아무 포트)와 기기 찾기를 시작한다.
    /// `on_device` 는 기기를 새로 찾을 때마다 불린다(대상 목록 갱신 알림).
    /// `multicast=false` 면 알림을 듣지도 내지도 않는다(시험용 — 같은 PC 의 다른 시험과 섞이지 않게).
    pub async fn start(ident: Arc<Identity>, port: u16, multicast: bool, on_device: impl Fn(&DiscoveredDevice) + Send + Sync + 'static) -> Result<Lan> {
        let (server_tx, mut server_rx) = mpsc::channel::<ServerEventV2>(16);
        let tls = TlsConfig { cert: ident.cert_pem.clone(), private_key: ident.key_pem.clone() };
        let v2 = || ServerConfigV2 { pin: None, verify_checksums: true, event_tx: server_tx.clone() };
        let (stop_tx, stop_rx) = oneshot::channel();
        let server = match start_with_port(port, Some(tls.clone()), ident.client_info(), None, Some(v2()), WebConfig::default(), stop_rx).await {
            Ok(s) => (s, stop_tx),
            Err(e) if port != 0 => {
                eprintln!("포트 {port} 를 쓰지 못해 아무 포트로 띄운다: {e:#}");
                let (stop_tx, stop_rx) = oneshot::channel();
                (start_with_port(0, Some(tls), ident.client_info(), None, Some(v2()), WebConfig::default(), stop_rx).await?, stop_tx)
            }
            Err(e) => return Err(e),
        };
        let (server, server_stop) = server;
        let bound = server.port();

        let (disc_tx, mut disc_rx) = mpsc::channel::<DiscoveryEvent>(32);
        let (disc_stop_tx, disc_stop_rx) = oneshot::channel();
        let discovery = Arc::new(
            discovery::start(
                DiscoveryConfig {
                    group: DEFAULT_MULTICAST_GROUP,
                    group_v6: Some(DEFAULT_MULTICAST_GROUP_V6),
                    // 멀티캐스트를 끄면 쓰지 않는 포트에 묶어 알림이 오가지 않게 한다
                    port: if multicast { DEFAULT_PORT } else { 0 },
                    interface_filter: InterfaceFilter::default(),
                    device: ident.multicast_device(bound),
                    identity: DeviceIdentity { cert_pem: ident.cert_pem.clone(), private_key_pem: ident.key_pem.clone() },
                    timeout: discovery::DEFAULT_DISCOVERY_TIMEOUT,
                    event_tx: Some(disc_tx),
                },
                disc_stop_rx,
            )
            .await,
        );
        if let Some(e) = discovery.multicast_error() {
            eprintln!("멀티캐스트를 쓸 수 없음(서브넷 훑기로 찾는다): {e:#}");
        }

        let sending: Arc<Mutex<Vec<Transfer>>> = Arc::default();
        let receiver: Receiver = Arc::default();
        let sessions: Sessions = Arc::default();
        // 서버 이벤트: 등록 = 찾은 기기로, 들어오는 전송 = 받기 손잡이에 묻기(없으면 거절), 받는 쪽 취소 = 그 보내기 끊기
        {
            let (discovery, sending, own) = (discovery.clone(), sending.clone(), ident.fingerprint.clone());
            let (receiver, sessions) = (receiver.clone(), sessions.clone());
            tokio::spawn(async move {
                while let Some(ev) = server_rx.recv().await {
                    match ev {
                        ServerEventV2::Register { ip, info } => {
                            if info.fingerprint != own {
                                discovery.add_device(device_from(ip.to_string(), info)).await;
                            }
                        }
                        ServerEventV2::PrepareUpload { session_id, ip, info, files, decision_tx, .. } => {
                            let Some(h) = receiver.lock().unwrap().clone() else {
                                eprintln!("받기가 꺼져 있어 거절: {}", info.alias);
                                let _ = decision_tx.send(PrepareUploadDecisionV2::Decline);
                                continue;
                            };
                            // 사람이 누를 때까지 기다리므로 따로 — 다른 이벤트를 막지 않게
                            let sessions = sessions.clone();
                            tokio::task::spawn_blocking(move || {
                                let probe = Path::new("/");
                                let (ok, bad): (Vec<_>, Vec<_>) = files.values().partition(|f| safe_rel_path(probe, &f.file_name).is_some());
                                let mut list: Vec<(String, u64)> = ok.iter().map(|f| (f.file_name.clone(), f.size)).collect();
                                list.sort();
                                let offer = Offer {
                                    from_alias: info.alias.clone(),
                                    from_model: info.device_model.clone(),
                                    from_host: ip.to_string(),
                                    files: list,
                                    skipped: bad.iter().map(|f| f.file_name.clone()).collect(),
                                };
                                if offer.files.is_empty() {
                                    let _ = decision_tx.send(PrepareUploadDecisionV2::Decline);
                                    return;
                                }
                                match h.decide(&offer) {
                                    Some(dir) => {
                                        sessions.lock().unwrap().insert(
                                            session_id,
                                            Session { from_alias: info.alias, dir, saved: vec![], failed: vec![], pending: 0 },
                                        );
                                        let ids = ok.iter().map(|f| f.id.clone()).collect();
                                        let _ = decision_tx.send(PrepareUploadDecisionV2::Accept(ids));
                                    }
                                    None => {
                                        let _ = decision_tx.send(PrepareUploadDecisionV2::Decline);
                                    }
                                }
                            });
                        }
                        ServerEventV2::FileUpload { session_id, file, target_tx, .. } => {
                            let mut g = sessions.lock().unwrap();
                            let Some(sess) = g.get_mut(&session_id) else { continue }; // target_tx 를 버리면 500
                            let path = safe_rel_path(&sess.dir, &file.file_name);
                            match path {
                                Some(path) if !path.exists() => {
                                    if let Some(parent) = path.parent() {
                                        let _ = std::fs::create_dir_all(parent);
                                    }
                                    let (result_tx, result_rx) = oneshot::channel();
                                    if target_tx.send(FileUploadTarget::Path { path, result_tx, progress_tx: None }).is_err() {
                                        sess.failed.push(file.file_name);
                                        continue;
                                    }
                                    sess.pending += 1;
                                    let (sessions, sid, name) = (sessions.clone(), session_id.clone(), file.file_name.clone());
                                    tokio::spawn(async move {
                                        let ok = matches!(result_rx.await, Ok(Ok(())));
                                        if let Some(s) = sessions.lock().unwrap().get_mut(&sid) {
                                            s.pending -= 1;
                                            if ok { s.saved.push(name) } else { s.failed.push(name) }
                                        }
                                    });
                                }
                                _ => {
                                    // 폴더 밖 이름이거나 이미 있음 — 덮어쓰지 않는다
                                    eprintln!("받지 않음(이미 있거나 폴더 밖): {}", file.file_name);
                                    sess.failed.push(file.file_name);
                                }
                            }
                        }
                        ServerEventV2::SessionEnd { session_id, reason } => {
                            let (receiver, sessions) = (receiver.clone(), sessions.clone());
                            tokio::spawn(async move {
                                // 저장 결과가 다 올 때까지 잠깐 기다린다(세션 끝 알림이 먼저 올 수 있다)
                                for _ in 0..100 {
                                    if sessions.lock().unwrap().get(&session_id).is_none_or(|s| s.pending == 0) {
                                        break;
                                    }
                                    tokio::time::sleep(Duration::from_millis(20)).await;
                                }
                                let Some(s) = sessions.lock().unwrap().remove(&session_id) else { return };
                                let h = receiver.lock().unwrap().clone();
                                if let Some(h) = h {
                                    let mut saved = s.saved;
                                    saved.sort();
                                    h.done(Received {
                                        from_alias: s.from_alias,
                                        dir: s.dir,
                                        saved,
                                        failed: s.failed,
                                        cancelled: reason == SessionEndReasonV2::Cancelled,
                                    });
                                }
                            });
                        }
                        ServerEventV2::PrepareUploadAborted { session_id } => {
                            sessions.lock().unwrap().remove(&session_id);
                        }
                        ServerEventV2::CancelReceived { ip, session_id } => {
                            let ip = ip.to_string();
                            for t in sending.lock().unwrap().iter() {
                                if t.peer.lock().unwrap().as_ref().is_some_and(|(h, s)| *h == ip && *s == session_id) {
                                    t.by_peer.store(true, Ordering::SeqCst);
                                    t.cancel.cancel();
                                }
                            }
                        }
                        ServerEventV2::ListenerFailed { error } => eprintln!("서버가 멈춤: {error}"),
                    }
                }
            });
        }
        tokio::spawn(async move {
            while let Some(ev) = disc_rx.recv().await {
                match ev {
                    DiscoveryEvent::Discovered { device } => on_device(&device),
                    DiscoveryEvent::MulticastFailed => eprintln!("멀티캐스트가 끊김(알림을 듣지 못함)"),
                    DiscoveryEvent::Updated { .. } => {}
                }
            }
        });

        Ok(Lan {
            ident,
            port: bound,
            server: Arc::new(server),
            server_stop: Mutex::new(Some(server_stop)),
            discovery,
            discovery_stop: Mutex::new(Some(disc_stop_tx)),
            sending,
            receiver,
        })
    }

    /// 받기 손잡이 붙이기·떼기(None = 들어오는 전송 거절)
    pub fn set_receiver(&self, r: Option<Arc<dyn Receive>>) {
        *self.receiver.lock().unwrap() = r;
    }

    /// 알림을 보내고(멀티캐스트), 답이 없으면 내 서브넷(/24)들을 훑는다. 찾는 대로 on_device 가 불린다.
    pub async fn discover(&self) {
        let ips = local_interface_addresses(&InterfaceFilter::default()).unwrap_or_default();
        if let Err(e) = self.discovery.discover_staged(vec![], ips, DEFAULT_PORT, ProtocolType::Https, Duration::from_secs(1)).await {
            eprintln!("기기 찾기 실패: {e}");
        }
    }

    /// 주소를 아는 기기에 직접 묻기(시험·즐겨찾기)
    pub async fn discover_at(&self, host: &str, port: u16) -> Result<Option<StatefulDevice>> {
        Ok(self.discovery.discover(host, port, ProtocolType::Https).await?)
    }

    pub fn devices(&self) -> Vec<StatefulDevice> {
        self.discovery.devices().into_iter().filter(|d| d.get_best_channel().and_then(|c| c.http()).is_some()).collect()
    }

    pub async fn stop(&self) {
        if let Some(tx) = self.server_stop.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(tx) = self.discovery_stop.lock().unwrap().take() {
            let _ = tx.send(());
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), self.server.wait_stopped()).await;
        let _ = tokio::time::timeout(Duration::from_secs(1), self.discovery.wait_stopped()).await;
    }

    /// 기기 하나에 묶음을 보낸다. 받는 쪽이 수락할 때까지 기다린다(사람이 누르는 데 걸리는 만큼).
    pub async fn send(&self, device: &StatefulDevice, items: &[Item], t: &Transfer) -> Result<Outcome, String> {
        self.sending.lock().unwrap().push(t.clone());
        let r = self.send_inner(device, items, t).await;
        self.sending.lock().unwrap().retain(|x| !Arc::ptr_eq(&x.sent, &t.sent));
        r
    }

    async fn send_inner(&self, device: &StatefulDevice, items: &[Item], t: &Transfer) -> Result<Outcome, String> {
        let http = device.get_best_channel().and_then(|c| c.http()).ok_or("연결할 주소가 없음")?.clone();
        let pin_fp = (http.protocol == ProtocolType::Https).then(|| device.device.fingerprint.clone());
        let client = LsHttpClientV2::try_new(&self.ident.key_pem, &self.ident.cert_pem, pin_fp, None).map_err(|e| format!("연결 준비 실패: {e}"))?;

        let mut files = HashMap::new();
        let mut paths = HashMap::new();
        for it in items {
            let meta = std::fs::metadata(&it.path).map_err(|e| format!("읽지 못함({}): {e}", it.path.display()))?;
            let id = uuid::Uuid::new_v4().to_string();
            files.insert(
                id.clone(),
                FileDto {
                    id: id.clone(),
                    file_name: it.rel.clone(),
                    size: meta.len(),
                    file_type: it.mime.clone(),
                    sha256: None,
                    preview: None,
                    metadata: FileMetadata::from_fs_metadata(&meta),
                },
            );
            paths.insert(id, it.path.clone());
        }
        let offered = files.len();
        let payload = PrepareUploadRequestDtoV2 { info: self.ident.register_dto(self.port), files: files.clone() };
        let prepared = match client.prepare_upload(http.protocol, &http.host, http.port, None, payload, None, t.cancel.clone()).await {
            Ok(p) => p,
            Err(ClientError::Cancelled) => return Ok(Outcome::Cancelled),
            Err(ClientError::StatusCode(e)) => {
                return match e.status {
                    403 => Ok(Outcome::Declined),
                    401 => Err("받는 쪽이 PIN 을 요구함(아직 지원하지 않음)".into()),
                    409 => Err("받는 쪽이 다른 전송을 처리하는 중".into()),
                    429 => Err("받는 쪽이 요청을 너무 많이 받음 — 잠시 뒤 다시".into()),
                    s => Err(format!("받는 쪽 응답 {s}{}", e.message.map(|m| format!(": {m}")).unwrap_or_default())),
                }
            }
            Err(e) => return Err(format!("보내지 못함: {e}")),
        };
        let Some(resp) = prepared.response else { return Ok(Outcome::Declined) }; // 204 = 하나도 받지 않음
        if resp.session_id.is_empty() || resp.files.iter().any(|(id, tok)| !files.contains_key(id) || tok.is_empty()) {
            return Err("받는 쪽 응답이 올바르지 않음".into());
        }
        *t.peer.lock().unwrap() = Some((http.host.clone(), resp.session_id.clone()));
        let accepted: u64 = resp.files.keys().map(|id| files[id].size).sum();
        t.accepted_bytes.store(accepted, Ordering::SeqCst);

        let mut ids: Vec<&String> = resp.files.keys().collect();
        ids.sort_by_key(|id| &files[*id].file_name);
        let mut base = 0u64;
        for id in ids {
            let body = {
                let sent = t.sent.clone();
                let start = base;
                let mut n = 0u64;
                reqwest::Body::wrap_stream(FileContent::Path(paths[id].clone()).into_stream().map(move |chunk| {
                    let chunk: Bytes = chunk?;
                    n += chunk.len() as u64;
                    sent.store(start + n, Ordering::Relaxed);
                    Ok::<Bytes, anyhow::Error>(chunk)
                }))
            };
            match client.upload(http.protocol, &http.host, http.port, None, &resp.session_id, id, &resp.files[id], body, t.cancel.clone()).await {
                Ok(()) => {
                    base += files[id].size;
                    t.sent.store(base, Ordering::Relaxed);
                }
                Err(ClientError::Cancelled) => {
                    if t.by_peer.load(Ordering::SeqCst) {
                        return Ok(Outcome::CancelledByPeer);
                    }
                    let _ = client.cancel(http.protocol, &http.host, http.port, &resp.session_id).await;
                    return Ok(Outcome::Cancelled);
                }
                Err(e) => {
                    let _ = client.cancel(http.protocol, &http.host, http.port, &resp.session_id).await;
                    return Err(format!("{} 를 보내지 못함: {e}", files[id].file_name));
                }
            }
        }
        Ok(Outcome::Sent { accepted: resp.files.len(), offered })
    }
}

fn device_from(host: String, info: RegisterDtoV2) -> DiscoveredDevice {
    DiscoveredDevice {
        alias: info.alias,
        version: info.version,
        device_model: info.device_model,
        device_type: info.device_type,
        fingerprint: info.fingerprint,
        channel: DeviceChannel::Http(HttpChannel { host, port: info.port, protocol: info.protocol }),
        download: info.download,
    }
}

/// 대상 목록에 보일 설명: "Android · 192.168.0.12"
pub fn describe(d: &StatefulDevice) -> String {
    let host = d.get_best_channel().and_then(|c| c.http()).map(|h| h.host.clone()).unwrap_or_default();
    match &d.device.device_model {
        Some(m) if !m.is_empty() => format!("{m} · {host}"),
        _ => host,
    }
}
