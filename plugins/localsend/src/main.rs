//! LetsView 공유 플러그인 "LocalSend" — share 인터페이스(api 1)를 LocalSend 로 구현한다(lib.rs 가 실제 일).
//!
//! - 공유 창이 열리면(discover.start·receive.set) 서버·기기 찾기를 띄우고, 창이 닫히고 보내는 것도 없으면 내린다
//!   (공유 창 밖에서는 이 PC 가 다른 기기의 LocalSend 목록에 나타나지 않게).
//! - 받기(share-receive): share/receive.set {enabled} — 본체는 공유 창의 받기 모드가 열린 동안만 켠다(켜면 {alias, port}).
//!   들어오면 host/confirmIncoming 으로 묻고(공유 창에서 수락·저장 폴더는 본체), 끝나면 share/received.
//! - 대상 = 찾은 기기(id = 인증서 지문). 새 기기를 찾으면 share/targets.changed.
//! - 보내기: 받는 쪽 수락을 기다리는 동안 progress{waiting:true}, 그 뒤 0.2 s 마다 progress, 끝나면 done.

use letsview_localsend::{default_alias, describe, Identity, Item, Lan, Offer, Outcome, Receive, Received, Transfer};
use letsview_plugin::{run, Ctx, Error, Plugin};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::runtime::Runtime;

struct Ls {
    rt: Runtime,
    /// 기기 정체(지문은 고정, 이름은 설정에 따라 바뀐다)
    ident: Mutex<Option<Arc<Identity>>>,
    lan: Arc<Mutex<Option<Arc<Lan>>>>,
    /// 공유 창이 열려 있는지(discover.start ~ stop)
    open: Arc<AtomicBool>,
    transfers: Arc<Mutex<HashMap<String, Transfer>>>,
    seq: AtomicU64,
    /// 받기 켜짐(share/receive.set)
    receiving: Arc<AtomicBool>,
    ctx: OnceLock<Arc<Ctx>>,
}

/// 받기 손잡이 — 수락은 본체에 묻고(host/confirmIncoming), 결과는 알린다(share/received)
struct HostReceive(Arc<Ctx>);

impl Receive for HostReceive {
    fn decide(&self, o: &Offer) -> Option<std::path::PathBuf> {
        let total: u64 = o.files.iter().map(|(_, n)| n).sum();
        let params = json!({
            "from": {"alias": o.from_alias, "model": o.from_model, "host": o.from_host},
            "items": o.files.iter().map(|(rel, size)| json!({"rel": rel, "size": size})).collect::<Vec<_>>(),
            "totalBytes": total,
            "skipped": o.skipped,
        });
        match self.0.request("host/confirmIncoming", params, Duration::from_secs(60)) {
            Ok(v) if v["accept"] == true => v["dir"].as_str().map(Into::into),
            Ok(_) => None,
            Err(e) => {
                eprintln!("수락을 묻지 못해 거절: {}", e.message);
                None
            }
        }
    }

    fn done(&self, r: Received) {
        self.0.notify(
            "share/received",
            json!({"from": r.from_alias, "dir": r.dir, "files": r.saved, "failed": r.failed, "cancelled": r.cancelled}),
        );
    }
}

fn ko(ctx: &Ctx) -> bool {
    ctx.locale() != "en"
}

impl Ls {
    fn new() -> Ls {
        Ls {
            rt: tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio 런타임"),
            ident: Mutex::default(),
            lan: Arc::default(),
            open: Arc::default(),
            transfers: Arc::default(),
            seq: AtomicU64::new(1),
            receiving: Arc::default(),
            ctx: OnceLock::new(),
        }
    }

    fn lan(&self, ctx: &Arc<Ctx>) -> Result<Arc<Lan>, Error> {
        let mut g = self.lan.lock().unwrap();
        if let Some(l) = g.as_ref() {
            return Ok(l.clone());
        }
        let ident = self.ident.lock().unwrap().clone().ok_or("초기화 전")?;
        let c = ctx.clone();
        let l = self
            .rt
            .block_on(Lan::start(ident, localsend_port(ctx), true, move |_d| c.notify("share/targets.changed", Value::Null)))
            .map_err(|e| Error::new(format!("LocalSend 를 시작하지 못함: {e:#}")))?;
        eprintln!("LocalSend 시작: 포트 {}", l.port);
        if self.receiving.load(Ordering::SeqCst) {
            l.set_receiver(Some(Arc::new(HostReceive(ctx.clone()))));
        }
        let l = Arc::new(l);
        *g = Some(l.clone());
        Ok(l)
    }

    /// 창도 닫혔고 보내는 것도 없고 받기도 꺼져 있으면 네트워크를 내린다
    fn maybe_stop(lan: &Mutex<Option<Arc<Lan>>>, open: &AtomicBool, receiving: &AtomicBool, transfers: &Mutex<HashMap<String, Transfer>>, rt: &tokio::runtime::Handle) {
        if open.load(Ordering::SeqCst) || receiving.load(Ordering::SeqCst) || !transfers.lock().unwrap().is_empty() {
            return;
        }
        if let Some(l) = lan.lock().unwrap().take() {
            rt.spawn(async move {
                l.stop().await;
                eprintln!("LocalSend 멈춤");
            });
        }
    }

    fn targets(&self) -> Value {
        let Some(l) = self.lan.lock().unwrap().clone() else { return json!([]) };
        let mut v: Vec<Value> = l
            .devices()
            .iter()
            .map(|d| json!({"id": d.device.fingerprint, "name": d.device.alias, "kind": "device", "detail": describe(d)}))
            .collect();
        v.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        Value::Array(v)
    }

    fn send(&self, ctx: &Arc<Ctx>, p: Value) -> Result<Value, Error> {
        let target = p["target"].as_str().ok_or_else(|| Error::invalid("target 이 없음"))?.to_string();
        let lan = self.lan(ctx)?;
        let device = lan
            .devices()
            .into_iter()
            .find(|d| d.device.fingerprint == target)
            .ok_or_else(|| Error::new(if ko(ctx) { "그 기기를 찾을 수 없음 — 목록을 다시 보세요" } else { "Device not found — check the list again" }))?;
        let items: Vec<Item> = p["items"]
            .as_array()
            .ok_or_else(|| Error::invalid("items 가 없음"))?
            .iter()
            .map(|it| {
                Ok(Item {
                    path: it["path"].as_str().ok_or_else(|| Error::invalid("items[].path 가 없음"))?.into(),
                    rel: it["rel"].as_str().ok_or_else(|| Error::invalid("items[].rel 가 없음"))?.into(),
                    mime: it["mime"].as_str().unwrap_or("application/octet-stream").into(),
                })
            })
            .collect::<Result<_, Error>>()?;
        if items.is_empty() {
            return Err(Error::invalid("보낼 파일이 없음"));
        }
        let total: u64 = items.iter().map(|i| std::fs::metadata(&i.path).map(|m| m.len()).unwrap_or(0)).sum();
        let id = format!("localsend-{}", self.seq.fetch_add(1, Ordering::SeqCst));
        let t = Transfer::default();
        self.transfers.lock().unwrap().insert(id.clone(), t.clone());

        let (ctx, transfers, lan_slot, open, handle) = (ctx.clone(), self.transfers.clone(), self.lan.clone(), self.open.clone(), self.rt.handle().clone());
        let receiving = self.receiving.clone();
        let alias = device.device.alias.clone();
        let tid = id.clone();
        self.rt.spawn(async move {
            ctx.notify("share/progress", json!({"transferId": tid, "sentBytes": 0, "totalBytes": total, "waiting": true}));
            // 진행 알림 — 수락 뒤 0.2 s 마다
            let ticker = {
                let (ctx, t, tid) = (ctx.clone(), t.clone(), tid.clone());
                tokio::spawn(async move {
                    let mut last = u64::MAX;
                    loop {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        let acc = t.accepted_bytes.load(Ordering::Relaxed);
                        let sent = t.sent.load(Ordering::Relaxed);
                        if acc > 0 && sent != last {
                            ctx.notify("share/progress", json!({"transferId": tid, "sentBytes": sent, "totalBytes": acc}));
                            last = sent;
                        }
                    }
                })
            };
            let r = lan.send(&device, &items, &t).await;
            ticker.abort();
            let done = match r {
                Ok(Outcome::Sent { accepted, offered }) => {
                    let acc = t.accepted_bytes.load(Ordering::Relaxed);
                    ctx.notify("share/progress", json!({"transferId": tid, "sentBytes": acc, "totalBytes": acc}));
                    json!({"transferId": tid, "ok": true, "dest": alias, "accepted": accepted, "offered": offered})
                }
                Ok(Outcome::Declined) => json!({"transferId": tid, "ok": false, "declined": true}),
                Ok(Outcome::Cancelled) => json!({"transferId": tid, "ok": false, "cancelled": true}),
                Ok(Outcome::CancelledByPeer) => json!({"transferId": tid, "ok": false, "error": "받는 쪽이 취소했습니다"}),
                Err(e) => json!({"transferId": tid, "ok": false, "error": e}),
            };
            ctx.notify("share/done", done);
            transfers.lock().unwrap().remove(&tid);
            Ls::maybe_stop(&lan_slot, &open, &receiving, &transfers, &handle);
        });
        Ok(json!({"transferId": id, "totalBytes": total}))
    }
}

/// 서버 포트 — 시험용 환경 변수 LETSVIEW_LOCALSEND_PORT > 설정 "port" > 53317(LocalSend 표준)
fn localsend_port(ctx: &Ctx) -> u16 {
    std::env::var("LETSVIEW_LOCALSEND_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .or_else(|| ctx.setting("port").as_u64().and_then(|n| u16::try_from(n).ok()))
        .unwrap_or(letsview_localsend::localsend::multicast::DEFAULT_PORT)
}

/// 이 기기의 이름 — 환경 변수 LETSVIEW_LOCALSEND_ALIAS(같은 PC 에 둘을 띄워 시험할 때) > 설정 "alias" > "LetsView (<호스트 이름>)"
fn alias(ctx: &Ctx) -> String {
    let nonempty = |s: String| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    std::env::var("LETSVIEW_LOCALSEND_ALIAS")
        .ok()
        .and_then(nonempty)
        .or_else(|| ctx.setting("alias").as_str().map(str::to_string).and_then(nonempty))
        .unwrap_or_else(default_alias)
}

fn make_ident(ctx: &Ctx) -> Result<Arc<Identity>, Error> {
    let ident = Identity::load_or_create(&ctx.data_dir(), alias(ctx)).map_err(|e| Error::new(format!("기기 정체를 만들지 못함: {e:#}")))?;
    eprintln!("LocalSend 기기: {} ({}…)", ident.alias, &ident.fingerprint[..12.min(ident.fingerprint.len())]);
    Ok(Arc::new(ident))
}

impl Plugin for Ls {
    fn initialize(&self, ctx: &Arc<Ctx>) -> Result<(), Error> {
        *self.ident.lock().unwrap() = Some(make_ident(ctx)?);
        let _ = self.ctx.set(ctx.clone());
        Ok(())
    }

    fn call(&self, ctx: &Arc<Ctx>, method: &str, params: Value) -> Result<Value, Error> {
        match method {
            "share/discover.start" => {
                self.open.store(true, Ordering::SeqCst);
                let lan = self.lan(ctx)?;
                let c = ctx.clone();
                self.rt.spawn(async move {
                    lan.discover().await;
                    c.notify("share/targets.changed", Value::Null);
                });
                Ok(json!(true))
            }
            "share/discover.stop" => {
                self.open.store(false, Ordering::SeqCst);
                Ls::maybe_stop(&self.lan, &self.open, &self.receiving, &self.transfers, self.rt.handle());
                Ok(json!(true))
            }
            "share/receive.set" => {
                let on = params["enabled"] == true;
                self.receiving.store(on, Ordering::SeqCst);
                if on {
                    let lan = self.lan(ctx)?; // 띄우면서 받기 손잡이도 붙는다
                    lan.set_receiver(Some(Arc::new(HostReceive(ctx.clone()))));
                    eprintln!("받기 켬");
                    // 화면에 "이 PC: <별칭>" 으로 보인다 — 보내는 쪽 목록에 나타나는 이름
                    return Ok(json!({"alias": lan.ident.alias, "port": lan.port}));
                } else {
                    if let Some(l) = self.lan.lock().unwrap().as_ref() {
                        l.set_receiver(None);
                    }
                    eprintln!("받기 끔");
                    Ls::maybe_stop(&self.lan, &self.open, &self.receiving, &self.transfers, self.rt.handle());
                }
                Ok(json!(true))
            }
            "share/targets" => Ok(self.targets()),
            "share/send" => self.send(ctx, params),
            "share/cancel" => {
                let id = params["transferId"].as_str().unwrap_or("");
                Ok(json!(self.transfers.lock().unwrap().get(id).map(|t| t.cancel.cancel()).is_some()))
            }
            _ => Err(Error::not_found(method)),
        }
    }

    /// 이름·포트가 바뀜 — 새 정체를 만들고, 네트워크가 떠 있으면 다시 띄운다(보내는 중이면 끝난 뒤 다음에 띄울 때 적용)
    fn settings_changed(&self, ctx: &Arc<Ctx>) {
        match make_ident(ctx) {
            Ok(i) => *self.ident.lock().unwrap() = Some(i),
            Err(e) => return eprintln!("설정을 적용하지 못함: {}", e.message),
        }
        if !self.transfers.lock().unwrap().is_empty() {
            return eprintln!("보내는 중 — 새 이름·포트는 다음에 띄울 때 적용");
        }
        let Some(old) = self.lan.lock().unwrap().take() else { return };
        self.rt.block_on(old.stop());
        eprintln!("설정이 바뀌어 LocalSend 를 다시 띄움");
        if self.open.load(Ordering::SeqCst) || self.receiving.load(Ordering::SeqCst) {
            match self.lan(ctx) {
                Ok(lan) if self.open.load(Ordering::SeqCst) => {
                    let c = ctx.clone();
                    self.rt.spawn(async move {
                        lan.discover().await;
                        c.notify("share/targets.changed", Value::Null);
                    });
                }
                Ok(_) => {}
                Err(e) => eprintln!("다시 띄우지 못함: {}", e.message),
            }
        }
    }

    fn shutdown(&self, _ctx: &Arc<Ctx>) {
        for t in self.transfers.lock().unwrap().values() {
            t.cancel.cancel();
        }
        if let Some(l) = self.lan.lock().unwrap().take() {
            self.rt.block_on(l.stop());
        }
    }
}

fn main() {
    run(Ls::new(), &["share", "share-receive"]);
}
