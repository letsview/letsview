# 플러그인 계층 (설계)

LetsView 본체 밖에서 기능을 더하는 구조다. 첫 쓰임은 **공유(share)** 이고, 첫 구현은 LocalSend 플러그인이다.
**구현 상태: P1(플러그인 호스트)·P2(공유 인터페이스·공유 창·폴더로 보내기) 완료** — LocalSend(P3)부터는 설계 단계다. 단계 표 참고.

## 목표

- 본체를 다시 빌드하지 않고 기능을 더하고 뺀다(런타임 로딩).
- 기능은 **인터페이스(capability)** 단위로 정한다. 화면과 본체는 인터페이스만 알고, 어느 플러그인이 구현하는지는 모른다.
- 무거운 의존성(LocalSend 의 tokio·hyper·rustls·rsa 등)은 본체 바이너리에 들어오지 않는다.
- 플러그인이 죽거나 멈춰도 앱은 계속 돈다.

## 로딩 방식 — 별도 프로세스

플러그인 = **매니페스트 + 실행 파일**. 본체가 필요할 때 실행하고, 표준 입출력으로 JSON-RPC 를 주고받는다(LSP 와 같은 모양).

| 방식 | 판단 |
|---|---|
| **별도 프로세스 + stdio JSON-RPC** | 채택. ABI 문제가 없고, 언어·빌드가 본체와 독립이며, 죽어도 본체가 산다. 파일은 경로로 넘겨 큰 데이터가 IPC 를 지나지 않는다 |
| 동적 라이브러리(.so·.dll·.dylib) | 탈락. Rust ABI 가 안정되지 않아 같은 컴파일러로 빌드하거나 C ABI 로 다 감싸야 한다. 플러그인 패닉·충돌이 본체를 함께 죽인다 |
| WASM(wasmtime 등) | 탈락. UDP 멀티캐스트·수신 서버 소켓을 못 쓴다(LocalSend 불가) |
| 웹뷰 JS 플러그인 | 탈락. 같은 이유(소켓 없음) + 화면 코드와 섞인다 |

비용: 프로세스 수명 관리(시작·재시작·종료)와 OS 별 실행 파일 배포. 둘 다 호스트 한 곳(`plugin::process`)이 맡는다.

## 계층

```
화면(ui/*.js)                         본체(src-tauri)                              플러그인 프로세스
 share.js  공유 창 ─┐                   plugin/
 plugins.js LVPlugins┴── invoke/event ─▶ ├─ registry  찾기·매니페스트·켜고 끄기
   (인터페이스)                           ├─ process   실행·재시작·종료·stderr 로그
                                          ├─ rpc       줄 단위 JSON-RPC 2.0  ◀── stdio ──▶  letsview-localsend
                                          └─ share     공유 인터페이스 타입·검증·             (LocalSend 코어)
                                                       문서 → 보낼 파일 묶음
```

- 화면은 `LVPlugins` 로만 플러그인에 닿는다(keys.js 처럼 인터페이스와 구현을 나눈다). 플러그인 이름을 화면 코드에 쓰지 않는다.
- 본체는 플러그인이 보낸 값을 그대로 믿지 않는다. 경로·크기·개수는 `plugin::share` 가 검사한다(아래 [보안](#보안)).
- 플러그인은 LetsView 의 문서 개념을 모른다. 공유 인터페이스는 **파일 묶음**만 다룬다. 문서와 딸린 이미지를 묶는 일은 본체가 한다.

## 플러그인 찾기

| 위치 | 용도 |
|---|---|
| 앱 리소스 `plugins/<id>/` | 함께 배포하는 플러그인(LocalSend). deb 의 리소스 폴더 |
| 데이터 폴더 `plugins/<id>/`(리눅스 `~/.local/share/letsview/plugins`) | 사용자가 설치한 플러그인 |

같은 `id` 가 둘 다 있으면 데이터 폴더 쪽을 쓴다(사용자가 더 새 판을 넣은 경우). 켜고 끈 상태는 설정(`config.json` 의 `plugins`)에 둔다.

### 매니페스트 `plugin.json`

```json
{
  "id": "localsend",
  "name": "LocalSend",
  "version": "0.1.0",
  "api": 1,
  "provides": ["share"],
  "exec": {
    "linux": "bin/letsview-localsend",
    "macos": "bin/letsview-localsend",
    "windows": "bin/letsview-localsend.exe"
  },
  "activation": "on-demand",
  "permissions": ["network.lan", "fs.read.shared", "fs.write.inbox"],
  "license": "MIT AND Apache-2.0"
}
```

- `api`: 호스트 프로토콜 판. 호스트가 모르는 판이면 올리지 않고 플러그인 목록에 이유를 보인다.
- `activation`: `on-demand`(인터페이스를 처음 부를 때 실행) 또는 `startup`(앱 시작 때 — 받기를 켠 공유처럼 상시 대기가 필요할 때).
- `permissions`: 사용자에게 보여 주는 선언이다. 프로세스는 OS 권한으로 돌기 때문에 **격리 장치가 아니다**. 본체가 강제할 수 있는 것(본체가 넘기는 경로, 본체가 받아 주는 경로)만 지킨다.

## 호스트 ↔ 플러그인 프로토콜

- 전송: stdin/stdout, **한 줄 = JSON 한 개**(JSON-RPC 2.0). stderr 는 로그로 받아 앱 로그에 `[plugin:<id>]` 로 남긴다.
- 방향: 호스트 → 플러그인 요청, 플러그인 → 호스트 알림(진행·목록 변화), 플러그인 → 호스트 요청(사용자에게 묻기).
- 수명:
  1. `initialize` → `{ api, host: {name, version, locale}, dataDir, capabilities }` / 응답 `{ provides, version }`
  2. 인터페이스 호출들
  3. `shutdown` → 응답 후 `exit` 알림. 2 s 안에 안 끝나면 종료 신호.
- 요청 제한 시간 기본 10 s(전송처럼 긴 일은 바로 `transferId` 를 돌려주고 진행은 알림으로 보낸다).
- 프로세스가 죽으면 진행 중이던 전송은 실패로 알리고, 다음 호출 때 다시 실행한다. 1 분에 3 번 넘게 죽으면 그 세션 동안 끈다.

## 공유 인터페이스 `share` (api 1)

### 보내기

| 메서드 | 방향 | 내용 |
|---|---|---|
| `share/discover.start` · `share/discover.stop` | 호스트→ | 대상 찾기 시작·끝(공유 창을 열고 닫을 때) |
| `share/targets` | 호스트→ | 지금 대상 목록 `[{id, name, kind, detail, ask?}]` — `kind`: `device`(기기) · `link`(브라우저 링크 등) · `folder`. `ask: "directory"` 면 화면이 폴더를 물어 `send` 의 `value` 로 넘긴다 |
| `share/targets.changed` | →호스트 알림 | 목록이 바뀜(새 기기 발견·사라짐) |
| `share/send` | 호스트→ | `{target, value?, items: [{path, rel, size, mime}], note}` → `{transferId, totalBytes}`. 시작할 수 없으면(이름 충돌·폴더 없음 등) 바로 오류 |
| `share/progress` | →호스트 알림 | `{transferId, sentBytes, totalBytes, file}` |
| `share/done` | →호스트 알림 | `{transferId, ok, error?, declined?}` — 상대가 거절한 경우 `declined` |
| `share/cancel` | 호스트→ | `{transferId}` |

- `items[].rel` 은 받는 쪽에서 쓸 상대 경로(`/` 구분). 마크다운과 그 이미지(`문서.assets/…`)를 보내면 받는 쪽에도 같은 모양으로 놓여 링크가 살아 있다.
- `path` 는 본체가 고른 실제 파일 경로다. 플러그인은 이 경로만 읽는다.

### 받기 (2단계)

| 메서드 | 방향 | 내용 |
|---|---|---|
| `share/receive.set` | 호스트→ | `{enabled, inbox, alias, pin?}` |
| `host/confirmIncoming` | →호스트 요청 | `{from, items: [{rel, size}], totalBytes}` → `{accept, subdir?}` — 본체가 수락 창을 띄운다 |
| `share/received` | →호스트 알림 | `{transferId, files: [rel…]}` — 본체가 문서 목록에 반영 |

- 받기는 기본 **꺼짐**. 켤 때 받을 폴더를 정하고, 들어올 때마다 수락 창을 띄운다(자동 수락 없음).

## 본체 쪽 (src-tauri/src/plugin/)

| 파일 | 하는 일 |
|---|---|
| `mod.rs` | `PluginHost`(앱 상태에 하나). 인터페이스별 제공자 찾기, Tauri 명령 |
| `manifest.rs` | `plugin.json` 읽기·검증(api 판, 실행 파일 존재, OS 항목) |
| `registry.rs` | 두 위치 탐색, 켜고 끈 상태, 목록 |
| `process.rs` | 실행·종료·재시작 제한, stdout 줄 읽기 스레드, stderr 로그 |
| `rpc.rs` | 요청 번호·응답 대기(제한 시간)·알림 분배 |
| `share.rs` | 공유 타입, 문서 → 파일 묶음(`doc_assets` 재사용), 받은 경로 검사 |

Tauri 명령(화면용): `plugins_list` · `plugin_set_enabled` · `share_providers` · `share_discover(on)` · `share_targets` · `share_send` · `share_cancel` · `share_receive_set`.
알림은 Tauri 이벤트로 넘긴다: `share://targets` · `share://progress` · `share://done` · `share://incoming` · `share://received`.

## 화면 쪽 (ui/)

- `plugins.js` — `LVPlugins`: `providers(cap)` · `call(cap, method, args)` · `on(event, fn)`. 플러그인이 없으면 빈 목록을 돌려주고, 화면은 메뉴를 숨긴다(platform 계층의 "조용히 줄인다" 규칙과 같다).
- `share.js` — 공유 창: 대상 목록(실시간), 보낼 파일(문서 + 딸린 이미지, 크기), 진행률, 취소. 받기 수락 창.
- 진입점: 문서 목록·탭 문맥 메뉴 "공유…", 단축키(`LVKeys.bind("app", …, "share")`).
- 공유 제공자가 둘 이상이면 창 위에서 고른다(예: LocalSend · 폴더로 보내기).

## LocalSend 플러그인 (plugins/localsend/)

- 같은 저장소의 **별도 크레이트**(본체 워크스페이스 밖). 결과물은 실행 파일 하나 `letsview-localsend`.
- 의존: LocalSend 공식 코어(`localsend/localsend` 저장소 `packages/core`)를 **git 커밋 고정**으로, 기능은 `discovery` + `http` 만(webrtc 제외). crates.io 의 `localsend` 는 다른 사람의 구현이라 쓰지 않는다.
- 대응:

| 공유 인터페이스 | LocalSend |
|---|---|
| `discover.start/stop`, `targets.changed` | 멀티캐스트 UDP `224.0.0.167:53317` 알림 + `register`, 막힌 망은 서브넷 HTTP 탐색 |
| `send` / `progress` / `done` / `cancel` | v2 `prepare-upload` → `upload`(파일별) / `cancel`. 상대 거절 = `declined` |
| `receive.set`, `confirmIncoming`, `received` | 코어 HTTPS 서버 시작, `prepare-upload` 들어올 때 호스트에 묻고 수락 시 `inbox/<subdir>` 에 저장 |

- 기기 정체: 자체 서명 인증서와 키를 플러그인 데이터 폴더에 두어 지문(기기 식별값)이 매번 같다. 별칭은 기본 `LetsView (<호스트 이름>)`.
- 라이선스: LocalSend 코어는 Apache-2.0. 플러그인 폴더에 `LICENSE`(MIT)와 `LICENSE-localsend`(Apache-2.0)를 함께 둔다.

## 보안

- 보낼 파일은 **본체가 정한다**. 플러그인은 `share/send` 로 받은 경로만 읽는다(약속이며, 별도 프로세스라 강제는 못 한다 — 설치한 플러그인을 신뢰하는 모델).
- 받기 경로는 **본체가 검사한다**: `rel` 의 `..`·절대 경로·드라이브 문자·예약 이름을 거르고, 저장 위치가 inbox 아래인지 확인한 뒤 수락한다.
- 받기 기본 꺼짐, 수락 창 필수, 크기·개수 상한(설정).
- 사용자 설치 플러그인은 처음 켤 때 매니페스트의 `permissions` 와 실행 파일 경로를 보여 주고 확인받는다. 함께 배포한 플러그인은 묻지 않는다.

## 단계

| 단계 | 내용 | 확인 |
|---|---|---|
| P1 ✅ | 플러그인 호스트: 매니페스트·탐색·프로세스·RPC, 플러그인 목록(설정 창) | 시험용 echo 플러그인으로 시작·응답·죽음·재시작·제한 시간 |
| P2 ✅ | `share` 인터페이스 + 공유 창 + **폴더로 보내기** 플러그인(참조 구현·시험용) | 문서 + 이미지 묶음이 상대 경로 그대로 복사됨 |
| P3 | LocalSend 플러그인 보내기 | 휴대폰·PC 의 LocalSend 앱으로 실제 전송, 본체·플러그인 크기 측정 |
| P4 | 받기(수락 창·inbox·목록 반영) | LocalSend 앱에서 보낸 파일 수신, 경로 탈출 시도 거부 |

## 정할 것

- 플러그인 자동 업데이트·서명: 이번 범위 밖(함께 배포하는 플러그인은 앱과 같이 갱신).
- 맥·윈도우 배포: 리눅스(deb)부터. 실행 파일 이름·리소스 경로 규칙은 처음부터 OS 별로 둔다.

## P1 구현 메모

- 본체: `src-tauri/src/plugin/`(manifest · registry · rpc · process · mod). 표준 라이브러리 스레드만 쓴다(본체에 비동기 런타임 없음). Tauri 는 `plugin::Sink` 를 구현한 main.rs 쪽만 안다.
- 화면: `ui/plugins.js`(LVPlugins — 인터페이스), 설정 탭 "플러그인" 표는 app.js(구현). 켜고 끔은 `config.json` 의 `plugins`(id → bool), "모두 기본값으로" 도 호스트에 바로 반영.
- 시험용 플러그인 `plugins/echo/`(프로토콜 최소 구현·작성 예시). `plugins/build.sh` 가 `plugins/dist/<id>/` 로 모은다. 개발 중 앱: `LETSVIEW_PLUGINS="$PWD/plugins/dist"`.
- 명령: `plugins_list` · `plugins_rescan` · `plugin_set_enabled` · `plugins_open_dir` · `plugin_providers` · `plugin_call`(인터페이스 이름 + `<cap>/` 메서드만). 이벤트: `plugin://event` · `plugin://changed`.
- 앱이 정상 종료하면 shutdown → exit → 2 s 뒤 강제 종료. 앱이 신호로 죽어도 플러그인은 입력이 닫혀 스스로 끝난다(echo 로 확인, 고아 0).
- 리눅스 ETXTBSY: 막 복사된 실행 파일은 잠깐 실행이 거부될 수 있어 30 ms 간격으로 최대 10번 다시 실행한다.

### 검증(리눅스)

- `cargo test` 47건(플러그인 13건): 매니페스트 검증(id·폴더·API 판·경로 탈출·실행 권한), 위치 우선순위·깨진 매니페스트, RPC 파싱, 실제 echo 프로세스로 왕복·알림·플러그인→호스트 요청·stderr 로그·초기화 값, 제한 시간 뒤 정상 호출, 비정상 종료 → 다시 실행 → 1 분 3회 멈춤 → 다시 켜면 풀림, 끄기·사용자 설치 기본 꺼짐, 정상 종료는 비정상으로 세지 않음, 설정 되돌리기. 8회 연속 통과.
- 격리 인스턴스(LETSVIEW_MULTI · 별도 XDG 폴더): 설정 표에 오류(깨진 매니페스트)·실행 중(startup)·꺼짐(사용자 설치) 표시, 사용자 설치 켜기 확인 창 → 저장, 실행 중 플러그인 끄기 → 프로세스 정상 종료·설정 저장.
- macOS·Windows 는 확인하지 않았다(Windows 콘솔 창 숨김은 `platform::tools::command_at` 이 맡는다).

## P2 구현 메모

- 본체 `plugin/share.rs`: 묶음 = 문서 + `<이름>.assets/` 아래 전부(정렬, `rel` 은 `/`), 확장자로 MIME. 명령 `share_bundle`(창에 보일 목록·합계) · `share_send`(묶음을 본체가 만들어 `share/send`). 화면이 `plugin_call` 로 `share/send` 를 직접 부르는 것은 막는다.
- 화면 `ui/share.js`(LVShare): 제공자 고르기(둘 이상일 때만 보임, 마지막 고른 것 기억) → `discover.start` → 대상 목록(`targets.changed` 로 갱신) → 보내기 → 진행 막대 → 끝나면 알림·창 닫음. 보내는 중 닫기/Esc = 취소. 진입: 문서 메뉴·탭 메뉴·목록 메뉴 "공유…", Ctrl+Shift+S, 명령 팔레트. 제공자가 없으면 메뉴에서 감춘다.
- 플러그인 SDK `plugins/sdk`(letsview-plugin): `Plugin` 트레이트(initialize·call·shutdown) + `run`. 요청마다 스레드, `Arc<Ctx>` 로 알림·호스트에 묻기. 폴더·LocalSend 플러그인이 쓴다(echo 는 SDK 없이 프로토콜을 직접 보여 주는 예).
- **폴더로 보내기** `plugins/folder`: 대상 = "폴더 고르기…"(ask=directory) + 최근 폴더 5개(플러그인 데이터 폴더 `recent.json`). 같은 이름이 하나라도 있으면 시작 전에 거절(덮어쓰지 않음), 경로 탈출 `rel` 거부, 256 KB 조각 복사·진행 알림 0.1 s 간격, 취소·실패 시 이번에 만든 파일·폴더만 지운다.
- 함께 배포: 앱이 찾는 곳은 리소스 `plugins/`(deb: `/usr/lib/LetsView/plugins`)와 실행 파일 기준 `../lib/letsview/plugins`(install.sh: `~/.local/lib/letsview/plugins`). 플러그인은 tauri.conf 가 아니라 릴리스 워크플로(`--config` 로 resources)와 install.sh 에서만 넣는다 — tauri.conf 에 두면 플러그인을 빌드하지 않은 `cargo build/test` 가 깨진다.

### 검증(리눅스)

- `cargo test` 51건(플러그인 17건): 묶음(문서·하위 폴더 그림·`/` 상대 경로·MIME), 폴더 플러그인 실제 프로세스로 복사·진행 끝값·최근 폴더 → 같은 폴더 재전송 거절, 경로 탈출·폴더 미선택·없는 폴더 거부, 복사 중 취소 → 만든 파일·폴더 정리. 3회 연속 통과.
- 격리 인스턴스: 탭 메뉴 "공유… Ctrl+Shift+S" → 공유 창(문서 1개 + 딸린 파일 2개 · 733 B, 대상 = 폴더 고르기… · 최근 폴더) → 최근 폴더로 보내기 → 3개 파일이 상대 경로 그대로 복사(그림 바이트 동일)·완료 알림·창 닫힘 → 같은 폴더로 다시 보내면 창에 "같은 이름이 이미 있음" 오류.
- 확인 못 한 것: "폴더 고르기…" 의 파일 선택 창(자동 조작 불가 — 같은 `value` 경로는 시험이 덮는다), 메뉴바 "문서" 메뉴 펼침(합성 이벤트로 열리지 않음 — 같은 명령을 탭 메뉴로 확인), macOS·Windows.
