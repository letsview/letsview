//! 플러그인 호스트 — 본체 밖 실행 파일을 인터페이스(capability) 단위로 부른다. 설계: docs/plugins.md
//!
//! | 모듈 | 하는 일 |
//! |---|---|
//! | [`manifest`] | `plugin.json` 읽기·검증, 이 OS 의 실행 파일 |
//! | [`registry`] | 여러 위치 훑기(개발용 → 사용자 설치 → 함께 배포, 앞이 이김) |
//! | [`rpc`] | 줄 단위 JSON-RPC 2.0 |
//! | [`process`] | 프로세스 하나: 실행·요청/응답·알림·종료 |
//! | [`settings`] | 플러그인 설정 선언·검사·지금 값 |
//! | [`commands`] | 플러그인 명령 선언·문맥·결과 검사 |
//! | [`events`] | 플러그인 이벤트 선언·data 검사 |
//! | [`forms`] | 플러그인 양식 선언·갱신·단추 누름 검사 |
//!
//! 이 모듈은 Tauri 를 모른다. 화면으로 넘기는 일(이벤트·확인 창)은 [`Sink`] 를 구현한 쪽(main.rs)이 한다.

pub mod commands;
pub mod events;
pub mod forms;
pub mod manifest;
pub mod process;
pub mod registry;
pub mod rpc;
pub mod settings;
pub mod share;

use process::{ExitInfo, Hooks, Proc};
use registry::{Found, Source};
use rpc::RpcError;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// 플러그인에서 올라오는 것을 받는 쪽(앱)
pub trait Sink: Send + Sync {
    /// 플러그인 알림(예: share/progress)
    fn event(&self, plugin: &str, method: &str, params: Value);
    /// 플러그인이 호스트에 묻기(예: host/confirmIncoming)
    fn request(&self, plugin: &str, method: &str, params: Value) -> Result<Value, RpcError>;
    /// 플러그인 stderr 한 줄
    fn log(&self, plugin: &str, line: &str);
    /// 목록·상태가 바뀜(켜고 끔·실행·종료)
    fn changed(&self);
}

pub struct Options {
    /// 찾을 위치(앞이 이김)
    pub roots: Vec<(PathBuf, Source)>,
    /// 플러그인별 데이터 폴더의 부모(`<data_root>/<id>`)
    pub data_root: PathBuf,
    /// initialize 로 넘기는 호스트 정보
    pub host_info: Value,
    pub init_timeout: Duration,
    pub call_timeout: Duration,
    pub stop_grace: Duration,
    /// `crash_window` 안에 이만큼 비정상 종료하면 이번 실행 동안 멈춘다
    pub crash_limit: usize,
    pub crash_window: Duration,
}

impl Options {
    pub fn new(roots: Vec<(PathBuf, Source)>, data_root: PathBuf, host_info: Value) -> Self {
        Options {
            roots,
            data_root,
            host_info,
            init_timeout: Duration::from_secs(5),
            call_timeout: Duration::from_secs(10),
            stop_grace: Duration::from_secs(2),
            crash_limit: 3,
            crash_window: Duration::from_secs(60),
        }
    }
}

/// 화면에 보이는 플러그인 한 줄
#[derive(Serialize, Clone, Debug)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub provides: Vec<String>,
    pub permissions: Vec<String>,
    pub license: String,
    pub activation: String,
    pub source: Source,
    pub dir: String,
    pub enabled: bool,
    /// "running" | "idle"(켜짐, 실행 전) | "off" | "broken"(매니페스트 오류) | "benched"(잇단 비정상 종료로 멈춤)
    pub state: &'static str,
    pub error: Option<String>,
    /// 아이콘 data URL(매니페스트 icon, 없으면 None) — 화면은 <img> 로만 그린다
    pub icon: Option<String>,
    /// 설정 선언(비면 설정 단추를 그리지 않는다)
    pub settings: Vec<settings::SettingDef>,
    /// 명령 선언(메뉴·팔레트·단축키)
    pub commands: Vec<commands::CommandDef>,
    /// 받는 이벤트(켤 때 확인 창에 보인다)
    pub events: Vec<String>,
}

/// 설정 창이 받는 것: 선언과 지금 값
#[derive(Serialize, Clone, Debug)]
pub struct SettingsView {
    pub schema: Vec<settings::SettingDef>,
    pub values: Map<String, Value>,
}

#[derive(Default)]
struct State {
    found: BTreeMap<String, Found>,
    /// 설정에 적힌 켜고 끔(없으면 출처 기본값)
    enabled: BTreeMap<String, bool>,
    /// 설정에 적힌 플러그인 설정(기본값과 다른 것만)
    settings: BTreeMap<String, Map<String, Value>>,
    procs: HashMap<String, Arc<Proc>>,
    crashes: HashMap<String, VecDeque<Instant>>,
    benched: HashMap<String, String>,
    last_error: HashMap<String, String>,
    /// 열린 플러그인 양식(한 번에 하나) — 화면은 대화상자 하나로 보인다
    form: Option<OpenForm>,
    form_seq: u64,
}

struct OpenForm {
    plugin: String,
    id: u64,
    spec: forms::FormSpec,
}

impl State {
    fn is_enabled(&self, f: &Found) -> bool {
        self.enabled.get(&f.id).copied().unwrap_or(f.source.enabled_by_default())
    }
}

struct Shared {
    opt: Options,
    sink: Arc<dyn Sink>,
    st: Mutex<State>,
}

pub struct Host {
    sh: Arc<Shared>,
}

impl Host {
    pub fn new(opt: Options, sink: Arc<dyn Sink>, enabled: BTreeMap<String, bool>, settings: BTreeMap<String, Map<String, Value>>) -> Host {
        let found = registry::scan(&opt.roots);
        Host { sh: Arc::new(Shared { opt, sink, st: Mutex::new(State { found, enabled, settings, ..Default::default() }) }) }
    }

    /// 설정 선언과 지금 값
    pub fn settings(&self, id: &str) -> Result<SettingsView, String> {
        let st = self.sh.st.lock().unwrap();
        let m = st.found.get(id).and_then(|f| f.manifest.as_ref()).ok_or_else(|| format!("플러그인 없음: {id}"))?;
        Ok(SettingsView { schema: m.settings.clone(), values: settings::effective(&m.settings, st.settings.get(id)) })
    }

    /// 설정 바꾸기(빈 객체 = 모두 기본값). 실행 중이면 `settings/changed` 로 알린다.
    /// 돌려주는 값: config 에 남길 값(기본값과 다른 것만) — 저장은 부르는 쪽
    pub fn set_settings(&self, id: &str, incoming: &Map<String, Value>) -> Result<Map<String, Value>, String> {
        let (stored, eff, proc_) = {
            let mut st = self.sh.st.lock().unwrap();
            let m = st.found.get(id).and_then(|f| f.manifest.as_ref()).ok_or_else(|| format!("플러그인 없음: {id}"))?.clone();
            let stored = settings::accept(&m.settings, incoming)?;
            if stored.is_empty() {
                st.settings.remove(id);
            } else {
                st.settings.insert(id.into(), stored.clone());
            }
            (stored.clone(), settings::effective(&m.settings, Some(&stored)), st.procs.get(id).filter(|p| p.is_alive()).cloned())
        };
        if let Some(p) = proc_ {
            if let Err(e) = p.notify("settings/changed", json!({ "settings": eff })) {
                self.sh.sink.log(id, &format!("설정 변경을 알리지 못함: {e}"));
            }
        }
        Ok(stored)
    }

    /// 설정 표를 통째로 바꾸기(설정 되돌리기 등) — 실행 중인 플러그인에 바뀐 값을 알린다
    pub fn replace_settings(&self, all: BTreeMap<String, Map<String, Value>>) {
        let notes: Vec<(Arc<Proc>, Map<String, Value>)> = {
            let mut st = self.sh.st.lock().unwrap();
            let before = std::mem::replace(&mut st.settings, all);
            st.procs
                .iter()
                .filter(|(id, p)| p.is_alive() && before.get(*id) != st.settings.get(*id))
                .filter_map(|(id, p)| st.found.get(id).and_then(|f| f.manifest.as_ref()).map(|m| (p.clone(), settings::effective(&m.settings, st.settings.get(id)))))
                .collect()
        };
        for (p, eff) in notes {
            let _ = p.notify("settings/changed", json!({ "settings": eff }));
        }
    }

    /// 다시 훑기 — 사라지거나 다른 폴더로 바뀐 플러그인은 끈다
    pub fn rescan(&self) {
        let found = registry::scan(&self.sh.opt.roots);
        let gone: Vec<Arc<Proc>> = {
            let mut st = self.sh.st.lock().unwrap();
            let ids: Vec<String> = st.procs.keys().cloned().collect();
            let mut v = Vec::new();
            for id in ids {
                let same = matches!((st.found.get(&id), found.get(&id)), (Some(a), Some(b)) if a.dir == b.dir && a.manifest == b.manifest);
                if !same {
                    v.extend(st.procs.remove(&id));
                }
            }
            st.found = found;
            v
        };
        for p in gone {
            p.stop(self.sh.opt.stop_grace);
        }
        self.sh.sink.changed();
    }

    pub fn list(&self) -> Vec<PluginInfo> {
        let st = self.sh.st.lock().unwrap();
        st.found.values().map(|f| info(&st, f)).collect()
    }

    /// 이 인터페이스를 제공하고, 켜져 있고, 멈추지 않은 플러그인
    pub fn providers(&self, cap: &str) -> Vec<PluginInfo> {
        self.list().into_iter().filter(|p| p.enabled && p.state != "broken" && p.state != "benched" && p.provides.iter().any(|c| c == cap)).collect()
    }

    /// 켜고 끄기(설정 저장은 부르는 쪽). 다시 켜면 비정상 종료 집계와 멈춤도 푼다.
    pub fn set_enabled(&self, id: &str, on: bool) -> Result<(), String> {
        let stop = {
            let mut st = self.sh.st.lock().unwrap();
            if !st.found.contains_key(id) {
                return Err(format!("플러그인 없음: {id}"));
            }
            st.enabled.insert(id.into(), on);
            st.benched.remove(id);
            st.crashes.remove(id);
            st.last_error.remove(id);
            if on { None } else { st.procs.remove(id) }
        };
        if let Some(p) = stop {
            p.stop(self.sh.opt.stop_grace);
        }
        self.sh.sink.changed();
        Ok(())
    }

    /// 켜고 끔 표를 통째로 바꾸기(설정 되돌리기 등). 꺼지게 된 플러그인은 멈춘다.
    pub fn replace_enabled(&self, enabled: BTreeMap<String, bool>) {
        let stop: Vec<Arc<Proc>> = {
            let mut st = self.sh.st.lock().unwrap();
            st.enabled = enabled;
            let off: Vec<String> = st.procs.keys().filter(|id| st.found.get(*id).is_some_and(|f| !st.is_enabled(f))).cloned().collect();
            off.iter().filter_map(|id| st.procs.remove(id)).collect()
        };
        for p in stop {
            p.stop(self.sh.opt.stop_grace);
        }
        self.sh.sink.changed();
    }

    /// 플러그인 메서드 부르기 — 실행 전이면 실행·초기화부터
    pub fn call(&self, id: &str, method: &str, params: Value, timeout: Option<Duration>) -> Result<Value, String> {
        let p = self.ensure(id)?;
        p.request(method, params, timeout.unwrap_or(self.sh.opt.call_timeout))
    }

    /// 플러그인 명령 실행 — 선언한 명령인지·문맥이 조건을 채우는지 본 뒤 `command/run`, 결과는 정해 둔 모양만
    pub fn run_command(&self, id: &str, command: &str, context: &Value, timeout: Option<Duration>) -> Result<Value, String> {
        let def = {
            let st = self.sh.st.lock().unwrap();
            let f = st.found.get(id).ok_or_else(|| format!("플러그인 없음: {id}"))?;
            f.manifest.as_ref().and_then(|m| m.commands.iter().find(|c| c.id == command)).cloned().ok_or_else(|| format!("선언하지 않은 명령: {id}/{command}"))?
        };
        let ctx = commands::check_context(&def, context)?;
        let r = self.call(id, "command/run", json!({"command": command, "context": ctx}), timeout)?;
        commands::check_result(&r)
    }

    /// 양식 단추 누름(화면) — 검사한 값을 `ui/action {formId, button, values}` 로 플러그인에 알린다.
    /// `button` 이 None(Esc·닫기)이거나 close 단추면 양식을 닫은 것으로 친다. 돌려주는 값: 닫았는지
    pub fn form_action(&self, id: &str, form_id: u64, button: Option<&str>, values: &Map<String, Value>) -> Result<bool, String> {
        let (close, vals, p) = {
            let mut st = self.sh.st.lock().unwrap();
            let f = st.form.as_ref().filter(|f| f.plugin == id && f.id == form_id).ok_or("열려 있지 않은 양식")?;
            let (close, vals) = f.spec.check_action(button, values)?;
            if close {
                st.form = None;
            }
            (close, vals, st.procs.get(id).filter(|p| p.is_alive()).cloned())
        };
        let p = p.ok_or("플러그인이 실행 중이 아님")?;
        if !p.notify_nowait("ui/action", json!({"formId": form_id, "button": button, "values": vals})) {
            return Err("플러그인이 응답하지 않음(대기열이 참)".into());
        }
        Ok(close)
    }

    /// 이벤트 보내기 — data 를 검사한 뒤, 실행 중이고 그 이벤트를 선언한 플러그인에 `event {name, data}`(기다리지 않음).
    /// 돌려주는 값: 보낸 플러그인 수(대기열이 차서 버린 것은 빼고)
    pub fn emit_event(&self, name: &str, data: &Value) -> Result<usize, String> {
        let data = events::check(name, data)?;
        let targets: Vec<(String, Arc<Proc>)> = {
            let st = self.sh.st.lock().unwrap();
            st.procs
                .iter()
                .filter(|(id, p)| p.is_alive() && st.found.get(*id).and_then(|f| f.manifest.as_ref()).is_some_and(|m| m.events.iter().any(|e| e == name)))
                .map(|(id, p)| (id.clone(), p.clone()))
                .collect()
        };
        let mut n = 0;
        for (id, p) in targets {
            if p.notify_nowait("event", json!({"name": name, "data": data})) {
                n += 1;
            } else {
                self.sh.sink.log(&id, &format!("이벤트 대기열이 차서 버림: {name}"));
            }
        }
        Ok(n)
    }

    /// 앱 시작 때: activation=startup 인 켜진 플러그인 실행
    pub fn start_startup(&self) {
        let ids: Vec<String> = {
            let st = self.sh.st.lock().unwrap();
            st.found.values().filter(|f| st.is_enabled(f) && f.manifest.as_ref().is_some_and(|m| m.activation == "startup")).map(|f| f.id.clone()).collect()
        };
        for id in ids {
            if let Err(e) = self.ensure(&id) {
                self.sh.sink.log(&id, &format!("시작하지 못함: {e}"));
            }
        }
    }

    pub fn stop_all(&self) {
        let procs: Vec<Arc<Proc>> = self.sh.st.lock().unwrap().procs.drain().map(|(_, p)| p).collect();
        for p in procs {
            p.stop(self.sh.opt.stop_grace);
        }
    }

    fn ensure(&self, id: &str) -> Result<Arc<Proc>, String> {
        let mut st = self.sh.st.lock().unwrap();
        if let Some(p) = st.procs.get(id) {
            if p.is_alive() {
                return Ok(p.clone());
            }
        }
        st.procs.remove(id);
        let f = st.found.get(id).cloned().ok_or_else(|| format!("플러그인 없음: {id}"))?;
        if let Some(e) = &f.error {
            return Err(e.clone());
        }
        if !st.is_enabled(&f) {
            return Err(format!("꺼진 플러그인: {id}"));
        }
        if let Some(why) = st.benched.get(id) {
            return Err(format!("플러그인이 잇달아 비정상 종료해 이번 실행 동안 멈춤: {why}"));
        }
        let (m, exe) = (f.manifest.clone().unwrap(), f.exe.clone().unwrap());
        let data = self.sh.opt.data_root.join(id);
        let _ = std::fs::create_dir_all(&data);
        let p = Proc::spawn(&exe, &f.dir, self.hooks(id)).inspect_err(|e| {
            st.last_error.insert(id.into(), e.clone());
        })?;
        let init = json!({
            "api": manifest::API,
            "host": self.sh.opt.host_info,
            "plugin": {"id": m.id, "version": m.version},
            "dataDir": data,
            "settings": settings::effective(&m.settings, st.settings.get(id)),
        });
        if let Err(e) = p.request("initialize", init, self.sh.opt.init_timeout) {
            let e = format!("초기화 실패: {e}");
            st.last_error.insert(id.into(), e.clone());
            drop(st);
            p.stop(Duration::from_millis(300));
            self.sh.sink.changed();
            return Err(e);
        }
        st.procs.insert(id.into(), p.clone());
        st.last_error.remove(id);
        drop(st);
        self.sh.sink.changed();
        Ok(p)
    }

    fn hooks(&self, id: &str) -> Arc<Hooks> {
        let (s1, s2, s3) = (self.sh.sink.clone(), self.sh.sink.clone(), self.sh.sink.clone());
        let (i1, i2, i3, i4) = (id.to_string(), id.to_string(), id.to_string(), id.to_string());
        let weak: Weak<Shared> = Arc::downgrade(&self.sh);
        let (w1, w2) = (weak.clone(), weak.clone());
        Arc::new(Hooks {
            // 양식(ui/*)은 본체가 가로채 검사한 뒤 화면에 넘긴다
            notify: Box::new(move |m, p| match (m, w1.upgrade()) {
                ("ui/update" | "ui/close", Some(sh)) => form_notify(&sh, &i1, m, &p),
                _ => s1.event(&i1, m, p),
            }),
            request: Box::new(move |m, p| match (m, w2.upgrade()) {
                ("ui/form.open", Some(sh)) => form_open(&sh, &i2, p),
                _ => s2.request(&i2, m, p),
            }),
            log: Box::new(move |l| s3.log(&i3, l)),
            exited: Box::new(move |x: ExitInfo| {
                if let Some(sh) = weak.upgrade() {
                    on_exit(&sh, &i4, x);
                }
            }),
        })
    }
}

/// `ui/form.open` — 검사하고 열어 둔 뒤 화면에 `ui/form.open {formId, spec}` 로 넘긴다. 답 `{formId}`
fn form_open(sh: &Shared, plugin: &str, p: Value) -> Result<Value, rpc::RpcError> {
    let err = |m: String| rpc::RpcError { code: -32602, message: m };
    let spec: forms::FormSpec = serde_json::from_value(p).map_err(|e| err(format!("양식 형식 오류: {e}")))?;
    let spec = spec.validate().map_err(err)?;
    let id = {
        let mut st = sh.st.lock().unwrap();
        if let Some(f) = &st.form {
            return Err(err(format!("다른 양식이 열려 있음({})", f.plugin)));
        }
        st.form_seq += 1;
        let id = st.form_seq;
        st.form = Some(OpenForm { plugin: plugin.into(), id, spec: spec.clone() });
        id
    };
    sh.sink.event(plugin, "ui/form.open", json!({"formId": id, "spec": spec}));
    Ok(json!({"formId": id}))
}

/// `ui/update`·`ui/close` — 이 플러그인이 연 양식일 때만, 검사한 것만 화면에 넘긴다
fn form_notify(sh: &Shared, plugin: &str, m: &str, p: &Value) {
    let fid = p["formId"].as_u64();
    let out = {
        let mut st = sh.st.lock().unwrap();
        let Some(f) = st.form.as_ref().filter(|f| f.plugin == plugin && Some(f.id) == fid) else {
            drop(st);
            return sh.sink.log(plugin, &format!("{m}: 열려 있지 않은 양식({:?}) — 무시", fid));
        };
        if m == "ui/close" {
            st.form = None;
            Ok(json!({"formId": fid}))
        } else {
            f.spec.check_update(p).map(|mut u| {
                u["formId"] = json!(fid);
                u
            })
        }
    };
    match out {
        Ok(v) => sh.sink.event(plugin, m, v),
        Err(e) => sh.sink.log(plugin, &format!("{m} 무시: {e}")),
    }
}

fn on_exit(sh: &Shared, id: &str, x: ExitInfo) {
    // 그 플러그인이 연 양식은 닫는다
    let closed = {
        let mut st = sh.st.lock().unwrap();
        if st.form.as_ref().is_some_and(|f| f.plugin == id) { st.form.take().map(|f| f.id) } else { None }
    };
    if let Some(fid) = closed {
        sh.sink.event(id, "ui/close", json!({"formId": fid, "error": "플러그인이 끝났습니다"}));
    }
    let mut st = sh.st.lock().unwrap();
    if st.procs.get(id).is_some_and(|p| p.pid == x.pid) {
        st.procs.remove(id);
    }
    if !x.expected {
        let now = Instant::now();
        let window = sh.opt.crash_window;
        let q = st.crashes.entry(id.into()).or_default();
        q.push_back(now);
        while q.front().is_some_and(|t| now.duration_since(*t) > window) {
            q.pop_front();
        }
        let n = q.len();
        let msg = match x.code {
            Some(c) => format!("비정상 종료(코드 {c})"),
            None => "비정상 종료(신호)".to_string(),
        };
        st.last_error.insert(id.into(), msg.clone());
        if n >= sh.opt.crash_limit {
            st.benched.insert(id.into(), format!("{n}회 {msg}"));
        }
    }
    drop(st);
    sh.sink.changed();
}

fn info(st: &State, f: &Found) -> PluginInfo {
    let m = f.manifest.as_ref();
    let enabled = st.is_enabled(f);
    let running = st.procs.get(&f.id).is_some_and(|p| p.is_alive());
    let state = if f.error.is_some() {
        "broken"
    } else if st.benched.contains_key(&f.id) {
        "benched"
    } else if running {
        "running"
    } else if enabled {
        "idle"
    } else {
        "off"
    };
    let error = f.error.clone().or_else(|| st.benched.get(&f.id).cloned()).or_else(|| st.last_error.get(&f.id).cloned());
    PluginInfo {
        id: f.id.clone(),
        name: m.map(|m| m.name.clone()).unwrap_or_else(|| f.id.clone()),
        version: m.map(|m| m.version.clone()).unwrap_or_default(),
        description: m.map(|m| m.description.clone()).unwrap_or_default(),
        provides: m.map(|m| m.provides.clone()).unwrap_or_default(),
        permissions: m.map(|m| m.permissions.clone()).unwrap_or_default(),
        license: m.map(|m| m.license.clone()).unwrap_or_default(),
        activation: m.map(|m| m.activation.clone()).unwrap_or_default(),
        source: f.source,
        dir: f.dir.to_string_lossy().into_owned(),
        enabled,
        state,
        error,
        icon: f.icon.clone(),
        settings: m.map(|m| m.settings.clone()).unwrap_or_default(),
        commands: m.map(|m| m.commands.clone()).unwrap_or_default(),
        events: m.map(|m| m.events.clone()).unwrap_or_default(),
    }
}

/// 시험용 절대 경로 — 시험 자료는 "/d/a.md" 처럼 리눅스 모양으로 적고, Windows 에서는 드라이브를 붙인다("C:/d/a.md").
/// 드라이브 없는 "/d" 는 Windows 에서 절대 경로가 아니다(경로 검사가 맞게 거부한다).
#[cfg(test)]
pub(crate) fn abs(p: &str) -> String {
    if cfg!(windows) { format!("C:{p}") } else { p.to_string() }
}

#[cfg(test)]
pub(crate) mod tests {
    //! 실제 프로세스로 시험한다 — plugins/<이름> 을 빌드해 임시 폴더에 플러그인으로 놓는다.
    use super::*;
    use std::path::Path;
    use std::sync::OnceLock;

    /// plugins/<dir> 크레이트를 한 번 빌드하고 실행 파일 경로를 돌려준다(target/plugin-fixtures 공유)
    fn build_plugin(dir: &str, bin: &str) -> PathBuf {
        static BUILT: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
        let mut built = BUILT.get_or_init(Default::default).lock().unwrap();
        if let Some(p) = built.get(dir) {
            return p.clone();
        }
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let target = here.join("target").join("plugin-fixtures");
        let st = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .args(["build", "--quiet", "--manifest-path"])
            .arg(here.join("../plugins").join(dir).join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .expect("cargo 실행");
        assert!(st.success(), "plugins/{dir} 빌드 실패");
        let exe = target.join("debug").join(format!("{bin}{}", std::env::consts::EXE_SUFFIX));
        built.insert(dir.into(), exe.clone());
        exe
    }

    /// 시험마다 따로 쓰는 플러그인 폴더: root/<dir>/{plugin.json, bin/<bin>}
    pub(crate) fn fixture(tag: &str, plugins: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("lv-plugin-{}-{tag}", std::process::id()));
        for (dir, bin) in plugins {
            let d = root.join(dir);
            std::fs::create_dir_all(d.join("bin")).unwrap();
            std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins").join(dir).join("plugin.json"), d.join("plugin.json")).unwrap();
            // 복사 대신 하드 링크 — 복사 중 열린 쓰기 fd 를 병렬 시험의 fork 가 물고 가면 실행이 거부된다(ETXTBSY)
            let exe = build_plugin(dir, bin);
            let dst = d.join("bin").join(format!("{bin}{}", std::env::consts::EXE_SUFFIX));
            let _ = std::fs::remove_file(&dst);
            if std::fs::hard_link(&exe, &dst).is_err() {
                std::fs::copy(&exe, &dst).unwrap();
            }
        }
        root
    }

    #[derive(Default)]
    pub(crate) struct TestSink {
        pub(crate) events: Mutex<Vec<(String, Value)>>,
        pub(crate) logs: Mutex<Vec<String>>,
    }
    impl Sink for TestSink {
        fn event(&self, _plugin: &str, method: &str, params: Value) {
            self.events.lock().unwrap().push((method.into(), params));
        }
        fn request(&self, _plugin: &str, method: &str, params: Value) -> Result<Value, RpcError> {
            match method {
                "host/ping" => Ok(json!({"pong": params})),
                _ => Err(RpcError::not_found(method)),
            }
        }
        fn log(&self, _plugin: &str, line: &str) {
            self.logs.lock().unwrap().push(line.into());
        }
        fn changed(&self) {}
    }

    fn host(tag: &str, source: Source) -> (Host, Arc<TestSink>) {
        let root = fixture(tag, &[("echo", "letsview-echo")]);
        let sink = Arc::new(TestSink::default());
        let mut opt = Options::new(vec![(root.clone(), source)], root.join("_data"), json!({"name": "test"}));
        opt.stop_grace = Duration::from_secs(1);
        (Host::new(opt, sink.clone(), BTreeMap::new(), BTreeMap::new()), sink)
    }

    fn state(h: &Host) -> &'static str {
        h.list().into_iter().find(|p| p.id == "echo").unwrap().state
    }

    /// 다른 스레드(종료 처리·알림)가 따라올 때까지
    pub(crate) fn wait_until(mut f: impl FnMut() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(5), "시간 초과");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn roundtrip_notification_host_request_and_log() {
        let (h, sink) = host("roundtrip", Source::Dev);
        assert_eq!(state(&h), "idle");
        assert_eq!(h.call("echo", "echo", json!({"a": [1, "둘"]}), None).unwrap(), json!({"a": [1, "둘"]}));
        assert_eq!(state(&h), "running");
        h.call("echo", "notify", json!({"method": "echo/hello", "params": {"x": 1}}), None).unwrap();
        wait_until(|| !sink.events.lock().unwrap().is_empty());
        assert_eq!(sink.events.lock().unwrap()[0], ("echo/hello".to_string(), json!({"x": 1})));
        assert_eq!(h.call("echo", "ask", json!({"method": "host/ping", "params": 5}), None).unwrap(), json!({"pong": 5}));
        assert!(h.call("echo", "nope", Value::Null, None).unwrap_err().contains("모르는 메서드"));
        assert!(sink.logs.lock().unwrap().iter().any(|l| l.contains("letsview-echo 시작")));
        // 초기화 때 받은 값
        let init = h.call("echo", "init_params", Value::Null, None).unwrap();
        assert_eq!(init["api"], json!(manifest::API));
        assert!(init["dataDir"].as_str().unwrap().ends_with("echo"));
        h.stop_all();
    }

    #[test]
    fn timeout_does_not_break_later_calls() {
        let (h, _) = host("timeout", Source::Dev);
        let e = h.call("echo", "sleep", json!({"ms": 800}), Some(Duration::from_millis(100))).unwrap_err();
        assert!(e.contains("응답 없음"), "{e}");
        // 늦게 온 sleep 답은 버려지고, 다음 요청은 제 답을 받는다
        assert_eq!(h.call("echo", "echo", json!("뒤"), Some(Duration::from_secs(3))).unwrap(), json!("뒤"));
        h.stop_all();
    }

    #[test]
    fn crash_restarts_then_benches_and_reenable_clears() {
        let (h, _) = host("crash", Source::Dev);
        let pid1 = h.call("echo", "pid", Value::Null, None).unwrap();
        assert!(h.call("echo", "crash", json!({"code": 7}), None).unwrap_err().contains("끝났습니다"));
        // 요청은 출력이 닫히자마자 오류를 받고, 종료 집계(훅)는 조금 뒤에 온다
        wait_until(|| h.list()[0].error.is_some());
        assert_eq!(state(&h), "idle");
        assert!(h.list()[0].error.as_deref().unwrap().contains("코드 7"));
        let pid2 = h.call("echo", "pid", Value::Null, None).unwrap();
        assert_ne!(pid1, pid2, "다시 실행됨");
        let _ = h.call("echo", "crash", Value::Null, None);
        wait_until(|| h.list()[0].error.as_deref().is_some_and(|e| e.contains("코드 3")));
        let _ = h.call("echo", "crash", Value::Null, None);
        wait_until(|| state(&h) == "benched");
        assert!(h.call("echo", "echo", Value::Null, None).unwrap_err().contains("멈춤"));
        assert!(h.providers("echo").is_empty());
        h.set_enabled("echo", true).unwrap();
        assert_eq!(h.call("echo", "echo", json!(1), None).unwrap(), json!(1));
        h.stop_all();
    }

    #[test]
    fn disable_stops_and_refuses_and_user_plugins_start_off() {
        let (h, _) = host("disable", Source::Dev);
        assert_eq!(h.providers("echo").len(), 1);
        h.call("echo", "echo", Value::Null, None).unwrap();
        h.set_enabled("echo", false).unwrap();
        assert_eq!(state(&h), "off");
        assert!(h.call("echo", "echo", Value::Null, None).unwrap_err().contains("꺼진"));
        assert!(h.providers("echo").is_empty());

        let (u, _) = host("user", Source::User);
        assert_eq!(state(&u), "off", "사용자 설치는 확인 전까지 꺼짐");
        assert!(u.call("echo", "echo", Value::Null, None).is_err());
    }

    #[test]
    fn replace_enabled_stops_newly_disabled() {
        let (h, _) = host("replace", Source::Dev);
        h.call("echo", "echo", Value::Null, None).unwrap();
        h.replace_enabled([("echo".to_string(), false)].into_iter().collect());
        assert_eq!(state(&h), "off");
        h.replace_enabled(BTreeMap::new()); // 기본값(개발용 = 켬)으로
        assert_eq!(state(&h), "idle");
    }

    #[test]
    fn graceful_stop_is_not_a_crash() {
        let (h, sink) = host("stop", Source::Dev);
        h.call("echo", "echo", Value::Null, None).unwrap();
        h.stop_all();
        wait_until(|| sink.logs.lock().unwrap().iter().any(|l| l.contains("letsview-echo 끝")));
        std::thread::sleep(Duration::from_millis(100));
        let p = &h.list()[0];
        assert_eq!((p.state, p.error.clone()), ("idle", None));
    }

    #[test]
    fn settings_reach_plugin_at_start_and_on_change() {
        let (h, _) = host("settings", Source::Dev);
        let v = h.settings("echo").unwrap();
        assert_eq!(v.schema.len(), 2);
        assert_eq!(Value::Object(v.values.clone()), json!({"greeting": "hi", "count": 1}));
        assert_eq!(h.list()[0].settings.len(), 2, "목록에도 선언이 실린다(설정 단추)");
        // 실행 전에 바꾸면 initialize 로
        let stored = h.set_settings("echo", json!({"greeting": "안녕", "count": 1}).as_object().unwrap()).unwrap();
        assert_eq!(Value::Object(stored), json!({"greeting": "안녕"}), "기본값과 같은 count 는 저장 안 함");
        let init = h.call("echo", "init_params", Value::Null, None).unwrap();
        assert_eq!(init["settings"], json!({"greeting": "안녕", "count": 1}));
        // 실행 중에 바꾸면 settings/changed 알림
        h.set_settings("echo", json!({"count": 7}).as_object().unwrap()).unwrap();
        wait_until(|| h.call("echo", "last_settings", Value::Null, None).unwrap() != Value::Null);
        assert_eq!(h.call("echo", "last_settings", Value::Null, None).unwrap(), json!({"settings": {"greeting": "hi", "count": 7}}), "보낸 값만 남고 나머지는 기본값");
        // 틀린 값은 거절하고 저장된 값은 그대로
        assert!(h.set_settings("echo", json!({"count": 11}).as_object().unwrap()).unwrap_err().contains("범위"));
        assert_eq!(h.settings("echo").unwrap().values["count"], json!(7));
        // 통째로 바꾸기(설정 되돌리기)도 알린다
        h.replace_settings(BTreeMap::new());
        wait_until(|| h.call("echo", "last_settings", Value::Null, None).unwrap()["settings"]["count"] == json!(1));
        assert!(h.set_settings("nope", &Map::new()).is_err());
        h.stop_all();
    }

    #[test]
    fn commands_are_checked_both_ways() {
        let (h, _) = host("commands", Source::Dev);
        assert_eq!(h.list()[0].commands.len(), 3, "목록에 선언이 실린다(메뉴·팔레트)");
        let doc = json!({"doc": {"path": abs("/d/노트.md"), "kind": "md", "title": "노트"}});
        assert_eq!(h.run_command("echo", "hello", &doc, None).unwrap(), json!({"message": "hello 노트", "copy": abs("/d/노트.md")}), "모르는 결과 필드는 버림");
        assert!(h.run_command("echo", "hello", &json!({"doc": {"path": abs("/d/a.html"), "kind": "html"}}), None).unwrap_err().contains("종류"));
        assert!(h.run_command("echo", "shout", &doc, None).unwrap_err().contains("고른 뒤"), "조건이 안 맞으면 플러그인을 부르지 않음");
        let mut sel = doc.clone();
        sel["selection"] = json!("abc");
        assert_eq!(h.run_command("echo", "shout", &sel, None).unwrap()["message"], json!("ABC"));
        assert!(h.run_command("echo", "bad", &json!({}), None).unwrap_err().contains("문자열"), "틀린 결과는 오류");
        assert!(h.run_command("echo", "nope", &doc, None).unwrap_err().contains("선언하지 않은"));
        h.set_enabled("echo", false).unwrap();
        assert!(h.run_command("echo", "hello", &doc, None).unwrap_err().contains("꺼진"));
    }

    #[test]
    fn events_reach_only_running_subscribers() {
        let (h, _) = host("events", Source::Dev);
        let doc = json!({"path": abs("/d/노트.md"), "kind": "md", "title": "노트"});
        assert_eq!(h.emit_event("doc.opened", &doc).unwrap(), 0, "실행 전이면 보내지 않음(이벤트로 깨우지 않는다)");
        assert_eq!(h.list()[0].events.len(), 3);
        h.call("echo", "echo", Value::Null, None).unwrap();
        assert_eq!(h.emit_event("doc.opened", &doc).unwrap(), 1);
        assert_eq!(h.emit_event("doc.saved", &doc).unwrap(), 1);
        assert_eq!(h.emit_event("doc.activeChanged", &json!({"path": null})).unwrap(), 0, "선언하지 않은 이벤트는 보내지 않음");
        assert!(h.emit_event("doc.opened", &json!({"path": "rel"})).is_err());
        wait_until(|| h.call("echo", "events", Value::Null, None).unwrap().as_array().is_some_and(|a| a.len() == 2));
        assert_eq!(
            h.call("echo", "events", Value::Null, None).unwrap(),
            json!([{"name": "doc.opened", "data": {"path": abs("/d/노트.md"), "kind": "md", "title": "노트"}}, {"name": "doc.saved", "data": {"path": abs("/d/노트.md"), "kind": "md"}}])
        );
        h.stop_all();
    }

    #[test]
    fn forms_open_update_action_close() {
        let (h, sink) = host("forms", Source::Dev);
        let spec = json!({"title": "T", "fields": [{"key": "n", "type": "integer", "title": "N", "max": 9}, {"key": "bar", "type": "progress", "title": ""}],
                          "buttons": [{"id": "go", "title": "Go", "primary": true}, {"id": "x", "title": "X", "close": true}]});
        let ask = |p: Value| h.call("echo", "ask", json!({"method": "ui/form.open", "params": p}), None);
        assert_eq!(ask(spec.clone()).unwrap(), json!({"formId": 1}));
        let opened = |sink: &TestSink| sink.events.lock().unwrap().iter().filter(|(m, _)| m == "ui/form.open").count();
        wait_until(|| opened(&sink) == 1);
        assert_eq!(sink.events.lock().unwrap().iter().find(|(m, _)| m == "ui/form.open").unwrap().1["spec"]["values"], json!({"n": 0, "bar": 0}));
        assert!(ask(spec.clone()).unwrap_err().contains("다른 양식"), "한 번에 하나");
        assert!(ask(json!({"title": "T", "buttons": []})).unwrap_err().contains("단추"));
        // 갱신: 다른 양식 번호는 무시, 맞으면 검사한 것만 화면으로
        h.call("echo", "notify", json!({"method": "ui/update", "params": {"formId": 7, "message": "무시"}}), None).unwrap();
        h.call("echo", "notify", json!({"method": "ui/update", "params": {"formId": 1, "values": {"bar": 150}, "busy": true, "x": 1}}), None).unwrap();
        wait_until(|| sink.events.lock().unwrap().iter().any(|(m, _)| m == "ui/update"));
        let ups: Vec<Value> = sink.events.lock().unwrap().iter().filter(|(m, _)| m == "ui/update").map(|(_, p)| p.clone()).collect();
        assert_eq!(ups, [json!({"formId": 1, "values": {"bar": 100.0}, "busy": true})]);
        // 단추: 값 검사 → ui/action, close 단추면 닫힘
        assert!(h.form_action("echo", 1, Some("go"), json!({"n": 10}).as_object().unwrap()).unwrap_err().contains("범위"));
        assert!(!h.form_action("echo", 1, Some("go"), json!({"n": 3}).as_object().unwrap()).unwrap());
        assert!(h.form_action("echo", 1, Some("x"), &Map::new()).unwrap());
        assert!(h.form_action("echo", 1, Some("go"), &Map::new()).unwrap_err().contains("열려 있지 않은"));
        wait_until(|| h.call("echo", "actions", Value::Null, None).unwrap().as_array().is_some_and(|a| a.len() == 2));
        assert_eq!(
            h.call("echo", "actions", Value::Null, None).unwrap(),
            json!([{"formId": 1, "button": "go", "values": {"n": 3}}, {"formId": 1, "button": "x", "values": {"n": 0}}])
        );
        // 플러그인이 죽으면 열린 양식은 오류와 함께 닫힌다
        assert_eq!(ask(spec).unwrap(), json!({"formId": 2}));
        let _ = h.call("echo", "crash", Value::Null, None);
        wait_until(|| sink.events.lock().unwrap().iter().any(|(m, p)| m == "ui/close" && p["formId"] == 2));
        assert!(sink.events.lock().unwrap().iter().any(|(m, p)| m == "ui/close" && p["error"].is_string()));
        h.stop_all();
    }

    #[test]
    fn broken_manifest_is_listed_not_started() {
        let (h, _) = host("broken", Source::Dev);
        let d = PathBuf::from(&h.list()[0].dir);
        std::fs::write(d.join("plugin.json"), "{").unwrap();
        h.rescan();
        assert_eq!(state(&h), "broken");
        assert!(h.call("echo", "echo", Value::Null, None).unwrap_err().contains("형식 오류"));
    }
}
