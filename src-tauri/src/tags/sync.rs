//! 태그를 다른 PC 와 맞추기 — 문서 폴더마다 서버의 파일 하나(REMOTE_NAME)로.
//!
//! DB 파일은 올리지 않는다(두 PC 가 각자 바꾸면 합칠 수 없다). 대신 "어느 문서에 어떤 태그를 언제 달았다/뗐다" 를 모두 적고,
//! 받은 쪽은 태그마다 더 최근 것으로 합친다. PC 마다 자기 기록을 다 갖고 있으므로, 둘이 동시에 올려 한쪽이 덮여도
//! 덮인 쪽이 다음에 맞출 때 다시 올라간다.

use super::{clean, now_ms, Mark, Result, Tagged, Tags};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path};

/// 서버의 태그 파일. 문서 동기화는 이 이름을 건너뛴다
pub const REMOTE_NAME: &str = ".letsview-tags.json";
const FORMAT: u32 = 1;
/// 뗀 기록을 남기는 기간 — 이보다 오래 맞추지 않은 PC 에서는 뗀 태그가 되살아날 수 있다
const KEEP_REMOVED_MS: i64 = 365 * 24 * 3600 * 1000;

/// 서버의 태그 파일 읽기·쓰기
pub trait Remote {
    /// (내용, 판 표시). 없으면 None
    fn get(&self) -> Result<Option<(Vec<u8>, String)>>;
    /// 판이 읽었을 때(seen, None = 없었음)와 같을 때만 쓴다. 그 사이 바뀌었으면 false
    fn put(&self, data: &[u8], seen: Option<&str>) -> Result<bool>;
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    docs: Vec<Doc>,
}
#[derive(Serialize, Deserialize)]
struct Doc {
    /// 문서 폴더 기준 경로(/ 로 나눔) — PC 마다 폴더 위치가 다르다
    path: String,
    size: i64,
    hash: String,
    tags: Vec<Mark>,
}

/// 견줄 내용 — 크기·해시는 문서 동기화가 끝나기 전에는 PC 마다 다를 수 있어 보지 않는다(보면 서로 계속 다시 올린다)
fn marks(docs: &[Doc]) -> BTreeMap<(&str, String), (bool, i64)> {
    docs.iter().flat_map(|d| d.tags.iter().map(|m| ((d.path.as_str(), m.name.to_lowercase()), (m.live, m.at)))).collect()
}

/// 폴더 밖을 가리키지 않는 상대 경로만
fn safe_rel(rel: &str) -> bool {
    !rel.is_empty() && !(cfg!(windows) && rel.contains([':', '\\'])) && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)))
}

impl Tags {
    /// 문서 폴더 하나의 태그를 서버와 맞춘다. 이 PC 의 태그가 바뀌었으면 true
    pub fn sync(&self, root: &Path, remote: &dyn Remote) -> Result<bool> {
        let store = self.store()?;
        let old = now_ms() - KEEP_REMOVED_MS;
        store.forget_removed(old)?;
        let mut changed = false;
        for attempt in 0..5 {
            if attempt > 0 {
                // 방금 바뀐 파일의 판 표시는 1 초쯤 약한 값(W/)이라 견줄 수 없는 서버가 있다
                std::thread::sleep(std::time::Duration::from_millis(1100));
            }
            let got = remote.get()?;
            let theirs = match &got {
                None => vec![],
                Some((data, _)) => {
                    // 읽지 못하는 파일은 덮어쓰지 않는다
                    let v: serde_json::Value = serde_json::from_slice(data).map_err(|e| format!("서버의 태그 파일을 읽을 수 없음: {e}"))?;
                    if v["version"].as_u64() != Some(FORMAT as u64) {
                        return Err("서버의 태그 파일이 다른 버전의 LetsView 것".into());
                    }
                    serde_json::from_value::<File>(v).map_err(|e| format!("서버의 태그 파일을 읽을 수 없음: {e}"))?.docs
                }
            };
            let incoming: Vec<Tagged> = theirs
                .iter()
                .filter(|d| safe_rel(&d.path))
                .map(|d| Tagged {
                    path: d.path.split('/').fold(root.to_path_buf(), |p, s| p.join(s)).to_string_lossy().into_owned(),
                    mtime: 0, // 이 PC 의 시각은 모른다 — 목록을 읽을 때 채운다
                    size: d.size,
                    hash: d.hash.clone(),
                    tags: d.tags.iter().filter(|m| m.live || m.at >= old).filter(|m| clean(&m.name).as_deref() == Some(&m.name)).cloned().collect(),
                })
                .collect();
            if store.merge(&incoming)? {
                changed = true;
                self.save_backup();
            }
            let mine: Vec<Doc> = store
                .all()?
                .into_iter()
                .filter_map(|t| {
                    let rel = crate::platform::paths::rel_slash(Path::new(&t.path).strip_prefix(root).ok()?);
                    Some(Doc { path: rel, size: t.size, hash: t.hash, tags: t.tags })
                })
                .collect();
            if marks(&mine) == marks(&theirs) {
                return Ok(changed);
            }
            let data = serde_json::to_vec_pretty(&File { version: FORMAT, docs: mine }).map_err(|e| e.to_string())?;
            if remote.put(&data, got.as_ref().map(|g| g.1.as_str()))? {
                return Ok(changed);
            }
        }
        Err("다른 PC 가 태그를 계속 바꾸는 중 — 다음 동기화에서 다시".into())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Item, Tags};
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::path::PathBuf;

    #[derive(Default)]
    struct Server {
        file: RefCell<Option<Vec<u8>>>,
        rev: Cell<u32>,
        puts: Cell<u32>,
        /// 다음 쓰기 직전에 끼어드는 다른 PC 의 판
        race: RefCell<Option<Vec<u8>>>,
    }
    impl Remote for Server {
        fn get(&self) -> Result<Option<(Vec<u8>, String)>> {
            Ok(self.file.borrow().clone().map(|d| (d, self.rev.get().to_string())))
        }
        fn put(&self, data: &[u8], seen: Option<&str>) -> Result<bool> {
            if let Some(other) = self.race.borrow_mut().take() {
                *self.file.borrow_mut() = Some(other);
                self.rev.set(self.rev.get() + 1);
            }
            let now = self.file.borrow().as_ref().map(|_| self.rev.get().to_string());
            if now.as_deref() != seen {
                return Ok(false);
            }
            *self.file.borrow_mut() = Some(data.to_vec());
            self.rev.set(self.rev.get() + 1);
            self.puts.set(self.puts.get() + 1);
            Ok(true)
        }
    }

    /// PC 한 대 — 문서 폴더 위치가 저마다 다르다
    struct Pc {
        root: PathBuf,
        tags: Tags,
    }
    impl Pc {
        fn new(base: &Path, name: &str) -> Pc {
            let root = base.join(name).join("문서");
            fs::create_dir_all(root.join("sub")).unwrap();
            for f in ["a.md", "sub/b.md"] {
                fs::write(root.join(f), format!("글 {f}")).unwrap();
            }
            Pc { root, tags: Tags::in_memory() }
        }
        fn path(&self, rel: &str) -> String {
            rel.split('/').fold(self.root.clone(), |p, s| p.join(s)).to_string_lossy().into_owned() // 목록이 주는 경로와 같게(Windows 는 \)
        }
        fn edit(&self, rel: &str, add: &[&str], remove: &[&str]) {
            let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            self.tags.edit(&self.path(rel), &v(add), &v(remove)).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3)); // 시각이 겹치지 않게
        }
        fn of(&self, rel: &str) -> Vec<String> {
            let mut t = vec![];
            let p = self.path(rel);
            let stamp = crate::stamp_of(&fs::metadata(&p).unwrap());
            self.tags.attach(vec![Item { path: &p, stamp, tags: &mut t }], |_| true);
            t
        }
    }
    fn base(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lv-tagsync-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn two_pcs(b: &Path, srv: &dyn Remote) {
        let (x, y) = (Pc::new(b, "x"), Pc::new(b, "y"));
        let sync = |p: &Pc| p.tags.sync(&p.root, srv).unwrap();
        assert!(!sync(&x), "태그가 하나도 없으면 아무 일도 없다");
        x.edit("a.md", &["보류", "Idea"], &[]);
        y.edit("a.md", &["지도"], &[]);
        y.edit("sub/b.md", &["둘"], &[]);
        assert!(!sync(&x));
        assert!(sync(&y));
        assert!(sync(&x));
        assert_eq!((x.of("a.md"), y.of("a.md")), (vec!["Idea".to_string(), "보류".into(), "지도".into()], y.of("a.md")), "서로 다른 태그는 모두 남는다");
        assert_eq!(x.of("a.md"), y.of("a.md"));
        assert_eq!(x.of("sub/b.md"), ["둘"]);
        // 떼면 다른 PC 에서도 떨어지고, 되살아나지 않는다
        x.edit("a.md", &[], &["지도"]);
        sync(&x);
        assert!(sync(&y) && !sync(&x) && !sync(&y));
        assert_eq!(y.of("a.md"), ["Idea", "보류"]);
        // 같은 태그를 한쪽은 떼고 다른 쪽은 (나중에) 다시 닮 — 나중 것
        x.edit("a.md", &[], &["보류"]);
        y.edit("a.md", &[], &["보류"]);
        y.edit("a.md", &["보류"], &[]);
        sync(&y);
        sync(&x);
        sync(&y);
        assert_eq!((x.of("a.md"), y.of("a.md")), (vec!["Idea".to_string(), "보류".into()], vec!["Idea".to_string(), "보류".into()]));
        // 이름 바꾸기 — 다른 PC 는 새 이름에 붙고 옛 이름에는 안 남는다
        for p in [&x, &y] {
            fs::rename(p.root.join("a.md"), p.root.join("c.md")).unwrap();
        }
        x.tags.moved(&x.path("a.md"), &x.path("c.md"));
        sync(&x);
        sync(&y);
        assert_eq!(y.of("c.md"), ["Idea", "보류"]);
        fs::write(y.root.join("a.md"), "새 글").unwrap();
        assert!(y.of("a.md").is_empty());
    }

    #[test]
    fn two_pcs_converge() {
        let b = base("two");
        let srv = Server::default();
        two_pcs(&b, &srv);
        let _ = fs::remove_dir_all(&b);
    }

    #[test]
    fn races_bad_files_and_quiet_when_equal() {
        let b = base("race");
        let srv = Server::default();
        let (x, y) = (Pc::new(&b, "x"), Pc::new(&b, "y"));
        y.edit("a.md", &["둘째"], &[]);
        y.tags.sync(&y.root, &srv).unwrap();
        let from_y = srv.file.borrow_mut().take().unwrap();
        // x 가 쓰려는 순간 y 의 판이 올라옴 — 다시 읽어 합친다
        x.edit("a.md", &["첫째"], &[]);
        *srv.race.borrow_mut() = Some(from_y);
        assert!(x.tags.sync(&x.root, &srv).unwrap());
        assert_eq!(x.of("a.md"), ["둘째", "첫째"]);
        // y 의 판이 덮였더라도 y 가 다시 맞추면 y 것이 올라간다
        y.edit("a.md", &["셋째"], &[]);
        y.tags.sync(&y.root, &srv).unwrap();
        x.tags.sync(&x.root, &srv).unwrap();
        assert_eq!(x.of("a.md").len(), 3);
        let n = srv.puts.get();
        fs::write(y.root.join("a.md"), "y 에서만 바뀐 글").unwrap(); // 해시만 다르다
        y.of("a.md");
        for p in [&x, &y, &x, &y] {
            assert!(!p.tags.sync(&p.root, &srv).unwrap());
        }
        assert_eq!(srv.puts.get(), n, "태그가 같으면 올리지 않는다");
        // 못 읽는 파일·새 형식은 덮어쓰지 않는다
        for bad in ["{깨짐", r#"{"version":99,"docs":[]}"#, "<html>로그인</html>"] {
            *srv.file.borrow_mut() = Some(bad.as_bytes().to_vec());
            assert!(x.tags.sync(&x.root, &srv).is_err());
            assert_eq!(srv.file.borrow().as_deref(), Some(bad.as_bytes()));
        }
        // 폴더 밖 경로·못 쓰는 이름은 받지 않는다
        *srv.file.borrow_mut() = Some(r#"{"version":1,"docs":[{"path":"../x.md","size":1,"hash":"","tags":[{"name":"밖","live":true,"at":9}]},{"path":"/etc/x.md","size":1,"hash":"","tags":[{"name":"밖","live":true,"at":9}]},{"path":"a.md","size":1,"hash":"","tags":[{"name":"1234","live":true,"at":9}]}]}"#.into());
        x.tags.sync(&x.root, &srv).unwrap();
        assert!(!x.tags.store().unwrap().all().unwrap().iter().any(|t| t.tags.iter().any(|m| m.name == "밖" || m.name == "1234")));
        let _ = fs::remove_dir_all(&b);
    }

    /// 실제 WebDAV 서버 — LETSVIEW_WEBDAV_TEST 있을 때만(tests/webdav/run.sh)
    #[test]
    fn webdav_two_pcs() {
        let Ok(spec) = std::env::var("LETSVIEW_WEBDAV_TEST") else { return };
        let v: Vec<&str> = spec.split('|').collect();
        let url = format!("{}/tags-{}/", v[0].trim_end_matches('/'), std::process::id());
        let dav = crate::sync::Dav::new(&url, v[1], v[2]).unwrap();
        dav.ensure_base().unwrap();
        let b = base("dav");
        two_pcs(&b, &dav);
        // 문서 동기화는 태그 파일을 건너뛴다(제외 패턴과 상관없이)
        let sc: crate::SyncConf = serde_json::from_str(r#"{"url":"","user":"","scope":"all"}"#).unwrap();
        let conf = crate::Config { exclude: vec![], ..Default::default() };
        assert!(dav.list(&|n| crate::sync_keep(&conf, &sc, n)).unwrap().is_empty());
        assert_eq!(dav.list(&|_| true).unwrap().len(), 1);
        let _ = dav.delete("");
        let _ = fs::remove_dir_all(&b);
    }
}
