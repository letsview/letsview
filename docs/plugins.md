# 플러그인 계층 (설계)

LetsView 본체 밖에서 기능을 더하는 구조다. 첫 쓰임은 **공유(share)** 이고, 첫 구현은 LocalSend 플러그인이다.
**구현 상태: P1(플러그인 호스트)·P2(공유 인터페이스·공유 창·폴더로 보내기)·P3(LocalSend 보내기)·P4(받기)·P5a(플러그인 설정)·P5b(메뉴·명령)·P5c(이벤트)·P5d(양식) 완료.** 단계 표 참고. 플러그인에 무엇을 얼마나 열어 주는지는 [확장 지점](#확장-지점-p5--플러그인에-무엇을-열어-주나).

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
- `icon`(선택): 플러그인 폴더 기준 PNG·SVG(256 KB 이하). 본체가 찾을 때 data URL 로 읽어 메뉴·설정 표에 `<img>` 로만 그린다(SVG 스크립트가 돌지 않는다). 잘못돼도 플러그인은 쓰고 아이콘만 뺀다.
- `settings`(선택): 사용자 설정 선언 — 아래 [설정](#설정-settings--p5a). 본체가 설정 탭에 그리고 검사·저장한다.
- `permissions`: 사용자에게 보여 주는 선언이다. 프로세스는 OS 권한으로 돌기 때문에 **격리 장치가 아니다**. 본체가 강제할 수 있는 것(본체가 넘기는 경로, 본체가 받아 주는 경로)만 지킨다.

## 호스트 ↔ 플러그인 프로토콜

- 전송: stdin/stdout, **한 줄 = JSON 한 개**(JSON-RPC 2.0). stderr 는 로그로 받아 앱 로그에 `[plugin:<id>]` 로 남긴다.
- 방향: 호스트 → 플러그인 요청, 플러그인 → 호스트 알림(진행·목록 변화), 플러그인 → 호스트 요청(사용자에게 묻기).
- 수명:
  1. `initialize` → `{ api, host: {name, version, locale}, plugin: {id, version}, dataDir, settings }` / 응답 `{ provides, version }`. `settings` = 설정 지금 값(기본값 포함)
  2. 인터페이스 호출들
  3. `shutdown` → 응답 후 `exit` 알림. 2 s 안에 안 끝나면 종료 신호.
- 요청 제한 시간 기본 10 s(전송처럼 긴 일은 바로 `transferId` 를 돌려주고 진행은 알림으로 보낸다).
- 프로세스가 죽으면 진행 중이던 전송은 실패로 알리고, 다음 호출 때 다시 실행한다. 1 분에 3 번 넘게 죽으면 그 세션 동안 끈다.

- 호스트 → 플러그인 알림: `event {name, data}` — 구독한 이벤트(아래 [이벤트](#이벤트-events--p5c)).
- 호스트 → 플러그인 알림: `settings/changed {settings}` — 사용자가 설정을 바꿈(지금 값 전체). 실행 중일 때만 보낸다(꺼져 있으면 다음 `initialize` 로).

## 수명주기

| 단계 | 언제 | 하는 일 |
|---|---|---|
| 찾기 | 앱 시작, 설정 "다시 찾기" | 세 위치(개발용 → 사용자 설치 → 함께 배포)를 훑어 `plugin.json` 검증, 아이콘 읽기. 깨진 매니페스트는 "오류"로 목록에만 |
| 켬/끔 | 설정 표 | 함께 배포·개발용은 기본 켬, 사용자 설치는 기본 끔(처음 켤 때 확인). `config.json` 의 `plugins` 에 남는다 |
| 실행 | `on-demand`: 그 플러그인을 처음 부를 때 / `startup`: 앱 시작 때 | 프로세스 실행 → `initialize`(5 s 안에 답, 데이터 폴더·호스트 정보 전달). 실패하면 오류로 표시 |
| 사용 | 실행 뒤 | 요청/응답(기본 10 s 제한, 오래 걸리는 일은 id 를 돌려주고 알림으로), 알림, 플러그인→호스트 요청 |
| 유지 | 한번 뜨면 | **앱이 끝나거나 끌 때까지 프로세스를 유지**(놀고 있어도 내리지 않는다). 무거운 자원은 플러그인이 스스로 관리 — LocalSend 는 공유 창이 열려 있거나 보내는 동안만 네트워크를 띄운다 |
| 종료 | 끄기·앱 정상 종료 | `shutdown` → `exit` → 2 s 안에 안 끝나면 강제 종료. 앱이 신호로 죽어도 플러그인은 입력이 닫혀 스스로 끝난다 |
| 비정상 종료 | 실행 중 죽음 | 대기 중이던 요청은 오류. 다음 호출 때 다시 실행. 1 분에 3번이면 이번 앱 실행 동안 "멈춤"(설정에서 다시 켜면 풀림) |

## 확장 지점 (P5) — 플러그인에 무엇을 열어 주나

원칙: **플러그인은 "무엇을" 선언하고, 그리기·저장·실행 시점은 본체가 정한다.** 공유가 이미 그렇다(플러그인은 대상·진행만 알리고 창은 본체가 그린다). 같은 원칙을 메뉴·설정·화면·이벤트로 넓힌다.

| 항목 | 여는 정도 | 방식 | 단계 |
|---|---|---|---|
| 설정 | 연다 | 매니페스트에 형식 선언 → 본체가 설정 탭에서 공통 컨트롤로 그리고, 검사·저장(config)하고, `initialize`·`settings/changed` 로 넘긴다 | **P5a ✅** |
| 메뉴·명령 | 연다 | 매니페스트에 선언. 붙는 자리는 정해 둔다(도구 메뉴·문서 문맥 메뉴·목록 문맥 메뉴, 팔레트는 늘) + 조건(`needs` 문서·고른 글자·없음, `kinds` 문서 종류). 누르면 `command/run` 에 문맥(문서 경로·종류·제목·고른 글자)을 실어 부른다 | **P5b ✅** |
| 단축키 | 제한 | 원하는 키를 선언만, 충돌은 본체가 정한다. 본체 단축키는 덮어쓰지 못한다 | **P5b ✅** |
| 이벤트 | 구독제·알림만 | 받을 이벤트 선언: `doc.opened`·`doc.saved`·`doc.activeChanged`·`folder.changed`(묶어서). 실행 중인 플러그인에만 보내고 답을 기다리지 않는다 | **P5c ✅** |
| 화면 | **양식만, 핸들은 주지 않는다** | 항목(입력·글·진행 막대)·단추를 선언 → 본체가 공통 컴포넌트로 그린다. 바뀐 부분은 `ui/update` 로만 | **P5d ✅** |
| 패널(HTML) | 필요할 때만 | 본체 명령을 부를 수 없는 별도 출처 iframe, postMessage 로만 주고받는다 | 나중 |

화면 핸들(HTML·웹뷰)을 주지 않는 이유:

- **모양** — "모양은 한 곳에서만 정한다"(docs/ui-components.md) 가 플러그인 화면부터 깨진다.
- **보안** — 웹뷰는 로컬 파일을 보여 주는 곳이다. 플러그인 코드가 들어오면 별도 프로세스·권한 선언으로 막아 둔 것이 무의미해진다.
- **안정성** — 지금은 플러그인이 죽거나 멈춰도 본체 화면은 산다. 핸들을 주면 그 보장이 없어진다.

이벤트에서 처음엔 열지 않는 것:

- **동기 훅**(저장 전에 거부 등) — 플러그인 답을 기다리는 동안 앱이 멈출 수 있고, 10 s 제한 시간과 부딪친다.
- **잦은 이벤트**(커서 움직임·고른 글자 바뀜) — 프로세스 사이 메시지가 넘친다. 고른 글자는 명령을 실행할 때 문맥으로 넘긴다.
- **이벤트로 꺼진 플러그인 깨우기** — 선언된 활성 조건으로만. 기본은 실행 중인 플러그인에만 보낸다.

판 관리: 모두 **더하기만 하는 변경**이라 `api 1` 을 유지한다. 옛 본체는 모르는 매니페스트 필드를 무시하고, 옛 플러그인은 새 알림을 무시한다(SDK 는 모르는 알림을 버린다).

## 설정 `settings` — P5a

매니페스트에 선언한다:

```json
"settings": [
  {"key": "alias", "type": "string", "title": {"ko": "이 기기의 이름", "en": "Name of this device"},
   "description": {"ko": "…", "en": "…"}, "placeholder": {"ko": "LetsView (컴퓨터 이름)", "en": "…"}, "maxLength": 63},
  {"key": "port", "type": "integer", "title": {"ko": "포트", "en": "Port"}, "min": 1024, "max": 65535, "default": 53317}
]
```

| 필드 | 뜻 |
|---|---|
| `key` | 영문자로 시작, 영문자·숫자·`_`·`-`·`.`, 40자 이하. 겹치면 매니페스트 오류 |
| `type` | `string` · `bool` · `integer`(`min`·`max`) · `choice`(`choices: [{value, title}]`) · `folder`(절대 경로 또는 빈 값, 화면에 폴더 고르기 단추) |
| `title` · `description` · `placeholder` | 문자열 또는 언어별 `{ko, en}` — 화면 언어로 고른다(없으면 en → ko → 첫 값) |
| `default` | 없으면 형식의 빈 값("" · false · min(0 이상) · 첫 선택지). 형식에 안 맞으면 매니페스트 오류 |
| `maxLength` | string 최대 글자 수(기본·상한 1000). 제어 문자는 받지 않는다 |

- 한 플러그인에 32 항목까지. 비밀값(암호·토큰) 형식은 없다 — config.json 은 평문이라, 필요해지면 OS 키링으로 따로 만든다.
- **검사는 본체가 한다**(`plugin::settings`). 화면에서 온 값이 틀리면 무엇이 틀렸는지 오류로 돌려주고 저장하지 않는다. 모르는 key 도 오류.
- **저장**: `config.json` 의 `plugin_settings`(id → 기본값과 **다른** 값만). 기본값이 판마다 바뀌면 따라간다. 저장된 값이 형식에 안 맞으면(플러그인 갱신으로 선언이 바뀜) 그 항목만 기본값으로 본다.
- **전달**: `initialize` 의 `settings`(지금 값 전체), 바뀌면 `settings/changed {settings}`. SDK: `ctx.settings()`·`ctx.setting(key)`, `Plugin::settings_changed`.
- **화면**: 설정 탭 플러그인 표에서 선언이 있는 플러그인만 설정 단추. 누르면 설정 창 — 공통 양식 `LVControls.form`(docs/ui-components.md)으로 그린다. 저장·취소·기본값으로.
- "모두 기본값으로"(설정 탭)도 플러그인 설정을 비우고 실행 중인 플러그인에 알린다.

## 명령 `commands` — P5b

매니페스트에 선언한다(예제: `plugins/stats`):

```json
"commands": [
  {"id": "count", "title": {"ko": "문서 통계", "en": "Document statistics"},
   "menus": ["tools", "doc", "list"], "kinds": ["md", "html"], "key": "Ctrl+Alt+I"},
  {"id": "countSelection", "title": {"ko": "고른 글자 통계", "en": "Selection statistics"},
   "menus": ["doc"], "needs": "selection"}
]
```

| 필드 | 뜻 |
|---|---|
| `id` | 플러그인 안에서 겹치지 않는 이름(설정 key 와 같은 규칙) |
| `title` | 문자열 또는 `{ko, en}` |
| `menus` | 붙일 자리: `tools`(메뉴바 "도구") · `doc`(문서 문맥 메뉴) · `list`(목록 문맥 메뉴). 비면 명령 팔레트에만. 팔레트에는 늘 나온다(고른 글자가 필요한 명령 빼고) |
| `needs` | `doc`(기본 — 문서가 열려 있어야) · `selection`(문서에서 고른 글자가 있어야 — 문서 문맥 메뉴에서만 나온다) · `none`(자리는 tools 만) |
| `kinds` | 문서 종류 제한(`md`·`html`·`pdf`·`image`), 비면 모두 |
| `key` | 원하는 단축키. Ctrl 또는 Alt 가 든 조합 + 글자(대문자)·숫자·F1~F12. **본체 단축키나 먼저 잡은 플러그인과 겹치면 붙이지 않는다**(앱 로그에 남김) |

- 한 플러그인에 16개까지. 형식이 틀리면 매니페스트 오류(목록에 "오류").
- **실행**: 화면이 문맥 `{doc: {path, kind, title}, selection}` 을 만들어 `plugin_command` 로 넘기면, 본체가 선언한 명령인지·조건을 채우는지(종류·고른 글자) 검사한 뒤 `command/run {command, context}` 를 부른다(30 s 제한). 고른 글자는 10만 자에서 자른다. 조건이 안 맞으면 플러그인을 부르지 않는다.
- **결과**: `{message?, copy?}` 만 받는다(모르는 필드는 버림, 틀린 형식은 오류). `message` 는 알림(2000자), `copy` 는 클립보드(1 MB). 문서를 열거나 화면을 그리는 결과는 아직 없다 — 화면은 P5d 양식으로.
- 화면: 도구 메뉴는 붙일 명령이 있을 때만 메뉴바에 생기고, 지금 문서로 쓸 수 있는 명령만 보인다. 문맥 메뉴에는 맨 아래에 플러그인 아이콘과 함께. 켜고 끔·다시 찾기 뒤에는 메뉴·단축키를 다시 읽는다.
- 권한: 문서 경로·고른 글자가 플러그인으로 간다. 파일을 읽는 명령은 `permissions` 에 `fs.read.doc` 으로 적는다(보여 주는 선언).

## 이벤트 `events` — P5c

매니페스트에 받을 이벤트를 적는다: `"events": ["doc.opened", "doc.saved", "folder.changed"]`. 오면 `event {name, data}` 알림(SDK `Plugin::event`).

| 이벤트 | data | 언제 · 누가 보내나 |
|---|---|---|
| `doc.opened` | `{path, kind, title}` | 탭으로 문서를 엶(미리보기 탭이 다른 문서로 바뀔 때 포함, 이미 열린 탭으로 가는 것은 아님) · 화면 |
| `doc.activeChanged` | `{path, kind, title}` 또는 `{path: null}`(설정 탭·빈 화면) | 보이는 탭이 바뀜(같은 탭이면 거듭 보내지 않음) · 화면 |
| `doc.saved` | `{path, kind}` | LetsView 가 문서를 저장함(`write_text`) · 본체 |
| `folder.changed` | `{paths: [..]}` 또는 `{paths: null}`(300개 넘어 생략) | 문서 폴더의 문서 파일이 생김·바뀜·지워짐(1 s 로 묶음, LetsView 의 저장도 포함) · 본체 감시 |

- **실행 중인 플러그인에만** 보낸다. 이벤트로 플러그인을 띄우지 않는다 — 늘 받아야 하면 `activation: "startup"`.
- **기다리지 않는다**: 플러그인마다 쓰기 스레드 하나와 대기열(64개). 플러그인이 입력을 안 읽어 대기열이 차면 버리고 앱 로그에 남긴다 — 앱이 멈추지 않는다.
- **data 는 본체가 검사**한다(절대 경로·문서 종류, 아는 필드만). 화면은 `plugins_emit` 로 `doc.opened`·`doc.activeChanged` 만 보낼 수 있고, 구독한 실행 중 플러그인이 있을 때만 부른다.
- 동기 훅(저장 전 거부)·잦은 이벤트(커서·고른 글자)·문서 닫힘은 아직 없다(위 "처음엔 열지 않는 것").
- 권한: 이벤트로 연 문서·저장한 문서·폴더 변화의 경로가 플러그인으로 간다. 직접 설치한 플러그인을 켤 때 확인 창에 받는 이벤트를 함께 보인다.

## 양식 `ui/form.*` — P5d

플러그인이 화면을 직접 그리지 않고 **양식을 선언**한다. 본체가 검사해 공통 양식(`LVControls.form`)으로 대화상자에 그린다. 예제: Stats "폴더 통계…".

| 방향 | 메시지 | 내용 |
|---|---|---|
| 플러그인 → 본체 요청 | `ui/form.open` | `{title, description?, fields, buttons, values?}` → 답 `{formId}` |
| 본체 → 플러그인 알림 | `ui/action` | `{formId, button, values}` — 단추 누름. `button: null` = 사용자가 닫음(Esc) |
| 플러그인 → 본체 알림 | `ui/update` | `{formId, values?, message?, error?, busy?}` — 일부 값·안내·오류 글·작업 중(입력·단추 잠금, 닫는 단추만 살림) |
| 플러그인 → 본체 알림 | `ui/close` | `{formId}` |

- `fields`: 설정과 같은 입력 형식(`string`·`bool`·`integer`·`choice`·`folder`) + 보이기만 하는 `text`(값이 있으면 값, 없으면 title — 여러 줄) · `progress`(값 0~`max`, 기본 100). 32개까지.
- `buttons`: `{id, title, primary?, close?}` 1~4개. `primary` 는 하나까지(파란 단추·Enter, 맨 끝에 놓는다). `close` 단추는 누르면 바로 닫히고 작업 중에도 누를 수 있다. 그 밖의 단추는 플러그인이 `ui/close` 로 닫는다.
- **검사는 본체가 한다**: 선언(형식·겹침·단추 수), 처음 값, `ui/update` 값(진행은 0~max 로 자름, 모르는 필드는 버림), 단추 누름의 입력 값(틀리면 양식에 오류 글, 플러그인에 보내지 않음). 다른 플러그인 양식 번호의 갱신은 무시한다.
- **한 번에 하나**: 다른 양식이 열려 있으면 `ui/form.open` 은 오류. 플러그인이 끝나면(죽음·끔) 그 양식은 닫히고 알림이 뜬다.
- 단추 누름은 기다리지 않는 알림이라, 오래 걸리는 일은 플러그인이 스레드로 돌리며 `ui/update` 로 진행을 알린다. SDK: `ctx.form_open`·`form_update`·`form_close`, `Plugin::form_action`.

## 공유 인터페이스 `share` (api 1)

### 보내기

| 메서드 | 방향 | 내용 |
|---|---|---|
| `share/discover.start` · `share/discover.stop` | 호스트→ | 대상 찾기 시작·끝(공유 창을 열고 닫을 때) |
| `share/targets` | 호스트→ | 지금 대상 목록 `[{id, name, kind, detail, ask?}]` — `kind`: `device`(기기) · `link`(브라우저 링크 등) · `folder`. `ask: "directory"` 면 화면이 폴더를 물어 `send` 의 `value` 로 넘긴다 |
| `share/targets.changed` | →호스트 알림 | 목록이 바뀜(새 기기 발견·사라짐) |
| `share/send` | 호스트→ | `{target, value?, items: [{path, rel, size, mime}], note}` → `{transferId, totalBytes}`. 시작할 수 없으면(이름 충돌·폴더 없음 등) 바로 오류 |
| `share/progress` | →호스트 알림 | `{transferId, sentBytes, totalBytes, file?, waiting?}` — `waiting: true` = 받는 쪽 수락 전(막대는 진행 모름) |
| `share/done` | →호스트 알림 | `{transferId, ok, dest?, accepted?, offered?, error?, declined?, cancelled?}` — `declined` = 받는 쪽이 거절, `accepted < offered` = 일부만 받음 |

- 플러그인은 `share/send` 의 답보다 **먼저** 알림을 보낼 수 있다(대기·빨리 끝난 전송). 화면은 보내기 요청 중에 온 알림을 모아 두었다가 `transferId` 를 받은 뒤 다시 처리한다(ui/share.js).
| `share/cancel` | 호스트→ | `{transferId}` |

- `items[].rel` 은 받는 쪽에서 쓸 상대 경로(`/` 구분). 마크다운과 그 이미지(`문서.assets/…`)를 보내면 받는 쪽에도 같은 모양으로 놓여 링크가 살아 있다.
- `path` 는 본체가 고른 실제 파일 경로다. 플러그인은 이 경로만 읽는다.

### 받기 (`share-receive` — 받기를 지원하는 플러그인만 provides 에 함께 적는다)

| 메서드 | 방향 | 내용 |
|---|---|---|
| `share/receive.set` | 호스트→ | `{enabled}` → 켜면 `{alias, port}`(이 기기 이름) — 본체는 **공유 창이 받기 모드인 동안만** 켠다 |
| `host/confirmIncoming` | →호스트 요청 | `{from: {alias, model, host}, items: [{rel, size}], totalBytes, skipped}` → `{accept, dir?}` — 공유 창 안에서 수락·거절, 저장 폴더는 본체가 정한다. 55 s 안에 답이 없으면 거절 |
| `share/received` | →호스트 알림 | `{from, dir, files: [rel…], failed: [rel…], cancelled}` — 공유 창에 한 줄씩 쌓고 알림. 받을 폴더가 문서 폴더 안이면 감시가 목록에 반영 |

- 받기는 **공유 창의 받기 모드가 열린 동안만** 켜진다(늘 대기 없음 — 평소엔 이 PC 가 다른 기기 목록에 나타나지 않는다). 들어올 때마다 창 안에서 묻는다(자동 수락 없음). 받을 폴더는 창에서 바꾸고 마지막 것을 기억한다(`receive_inbox`, 비면 첫 문서 폴더의 `받은 문서`).
- 저장 폴더는 본체가 정한다(`plugin::share::receive_dir`): 받는 것의 맨 위 이름이 받을 폴더에 하나도 없으면 그대로, 하나라도 있으면 `<첫 이름> (2)/` 같은 하위 폴더 — 문서와 그림 폴더가 함께 옮겨 상대 링크가 살고, 덮어쓰지 않는다.
- 플러그인은 보내는 쪽이 준 이름 중 폴더 밖을 가리키는 것(`..`·절대 경로·`\`·드라이브 문자·빈 조각)을 받지 않고(`skipped`), 받는 중에도 이미 있는 파일은 덮어쓰지 않는다.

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
- 진입점: **파일 → 공유 ▸**(등록된 공유 플러그인을 아이콘·이름으로 — 문서 탭이면 보내기로, 아니면 받기로 연다, 받기를 못 하는 것은 문서가 없을 때 흐림), 문서 머리 공유 버튼(▾ — 같은 목록), 문서 목록·탭 문맥 메뉴 "공유…", 단축키 Ctrl+Shift+S(지난번 플러그인).
- 공유 제공자는 창 안에서 고르지 않는다 — 문서 머리 공유 버튼(▾)에서 아이콘으로 고르고, 메뉴·단축키로 열면 지난번 것.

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
| P3 ✅ | LocalSend 플러그인 보내기 | 휴대폰·PC 의 LocalSend 앱으로 실제 전송, 본체·플러그인 크기 측정 |
| P4 ✅ | 받기(수락 창·inbox·목록 반영) | LocalSend 앱에서 보낸 파일 수신, 경로 탈출 시도 거부 |
| P5a ✅ | 플러그인 설정(선언·검사·저장·전달·설정 창) + LocalSend 이름·포트 | 저장·틀린 값 거절·기본값으로·실행 중 알림 |
| P5b ✅ | 메뉴·명령(도구·문서·목록 문맥 메뉴·팔레트·단축키, `command/run`) + Stats(함께 배포) | 메뉴·단축키·문맥 메뉴·팔레트 실행, 조건 검사, 끄면 빠짐 |
| P5c ✅ | 이벤트 구독(알림만) — 열기·활성·저장·폴더 변화 | 실행 중 구독자에게만, 기다리지 않음 |
| P5d ✅ | 양식(`ui/form.open`·`ui/action`·`ui/update`·`ui/close`) + Stats 폴더 통계 | 진행·작업 중 잠금·세는 중 닫으면 멈춤 |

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
- 화면 `ui/share.js`(LVShare): 제공자 = 문서 머리 공유 버튼에서 고른 것 → 지난번 것 → 첫 번째(창 안에는 고르는 칸이 없다) → `discover.start` → 대상 목록(`targets.changed` 로 갱신) → 보내기 → 진행 막대 → 끝나면 알림·창 닫음. 보내는 중 닫기/Esc = 취소. 진입: 문서 메뉴·탭 메뉴·목록 메뉴 "공유…", Ctrl+Shift+S, 명령 팔레트. 제공자가 없으면 메뉴에서 감춘다.
- 플러그인 SDK `plugins/sdk`(letsview-plugin): `Plugin` 트레이트(initialize·call·shutdown) + `run`. 요청마다 스레드, `Arc<Ctx>` 로 알림·호스트에 묻기. 폴더·LocalSend 플러그인이 쓴다(echo 는 SDK 없이 프로토콜을 직접 보여 주는 예).
- **폴더로 보내기** `plugins/folder`: 대상 = "폴더 고르기…"(ask=directory) + 최근 폴더 5개(플러그인 데이터 폴더 `recent.json`). 같은 이름이 하나라도 있으면 시작 전에 거절(덮어쓰지 않음), 경로 탈출 `rel` 거부, 256 KB 조각 복사·진행 알림 0.1 s 간격, 취소·실패 시 이번에 만든 파일·폴더만 지운다.
- 함께 배포: 앱이 찾는 곳은 리소스 `plugins/`(deb: `/usr/lib/LetsView/plugins`)와 실행 파일 기준 `../lib/letsview/plugins`(install.sh: `~/.local/lib/letsview/plugins`). 플러그인은 tauri.conf 가 아니라 릴리스 워크플로(`--config` 로 resources)와 install.sh 에서만 넣는다 — tauri.conf 에 두면 플러그인을 빌드하지 않은 `cargo build/test` 가 깨진다.

### 검증(리눅스)

- `cargo test` 51건(플러그인 17건): 묶음(문서·하위 폴더 그림·`/` 상대 경로·MIME), 폴더 플러그인 실제 프로세스로 복사·진행 끝값·최근 폴더 → 같은 폴더 재전송 거절, 경로 탈출·폴더 미선택·없는 폴더 거부, 복사 중 취소 → 만든 파일·폴더 정리. 3회 연속 통과.
- 격리 인스턴스: 탭 메뉴 "공유… Ctrl+Shift+S" → 공유 창(문서 1개 + 딸린 파일 2개 · 733 B, 대상 = 폴더 고르기… · 최근 폴더) → 최근 폴더로 보내기 → 3개 파일이 상대 경로 그대로 복사(그림 바이트 동일)·완료 알림·창 닫힘 → 같은 폴더로 다시 보내면 창에 "같은 이름이 이미 있음" 오류.
- 확인 못 한 것: "폴더 고르기…" 의 파일 선택 창(자동 조작 불가 — 같은 `value` 경로는 시험이 덮는다), 메뉴바 "문서" 메뉴 펼침(합성 이벤트로 열리지 않음 — 같은 명령을 탭 메뉴로 확인), macOS·Windows.

## P3 구현 메모(LocalSend 보내기)

- `plugins/localsend`: lib(`Identity` · `Lan` · `receiver`) + bin(SDK 어댑터). 코어 `localsend` 는 커밋 `2e7ef19`(2026-11-11) 고정, 기능 `discovery`(= http + multicast). 플러그인 안에 자체 tokio 런타임(본체는 여전히 비동기 런타임 없음).
- 네트워크 수명: 공유 창이 열리면(`discover.start`) HTTPS 서버 + 기기 찾기를 띄우고, 창이 닫히고 보내는 것도 없으면 내린다 — 공유 창 밖에서는 이 PC 가 다른 기기의 LocalSend 목록에 나타나지 않는다. 서버가 필요한 까닭: 다른 기기는 우리 알림에 `POST /register` 로 답하고, 그것이 서버 이벤트로 와서 기기 목록에 들어간다.
- 포트: 53317(표준), 이미 쓰이면(같은 PC 의 LocalSend 앱 등) 아무 포트로 띄워 그 포트를 알린다. 찾기: 멀티캐스트 알림 → 답이 없으면 내 /24 서브넷 훑기(코어 `discover_staged`).
- 보내기: prepare-upload(받는 쪽 수락까지 기다림 — `waiting`) → 파일마다 upload(0.2 s 마다 진행). 파일 이름 = 묶음의 `rel`(`문서.assets/sub/x.svg`) — LocalSend 가 폴더를 보낼 때와 같은 꼴이라 받는 쪽에 폴더 모양이 유지된다. 403 = 거절, 401 = PIN(아직 미지원), 409 = 받는 쪽이 다른 전송 중. 받는 쪽 취소(`/cancel`)는 주소·세션을 맞춰 그 보내기만 끊는다.
- 들어오는 전송은 거절한다(받기 = P4).
- 기기 정체: `identity.json`(인증서·키·지문, 0600) — 지문이 매번 같아 받는 쪽의 "즐겨찾기·신뢰"가 유지된다. 별칭 `LetsView (<호스트 이름>)`, 모델 `LetsView`, 종류 Desktop.
- 크기: 플러그인 실행 파일 7.9 MB(release, strip). 본체 바이너리에는 LocalSend 의존성이 없다.
- 배포: install.sh·릴리스 워크플로가 folder·localsend 를 함께 넣는다. 릴리스 시험에 플러그인 시험(`plugins/localsend` cargo test)도 돈다. 라이선스 고지 `LICENSE-localsend`(LocalSend 저장소 원문 + 출처·커밋).

### 검증(리눅스)

- `plugins/localsend` 시험 4건(같은 PC, 실제 HTTPS, 받는 쪽 = 공식 코어 서버로 만든 수신기, 멀티캐스트 끔): 문서 + 그림(하위 폴더·한글 이름)이 같은 바이트·같은 폴더 모양으로 도착·진행 합계, 받는 쪽 거절 → Declined, 수락 대기 중 취소 → Cancelled, 기기 정체 유지·0600.
- 격리 인스턴스 + 시험 수신기(`cargo run --example receiver`, 53317·멀티캐스트): 공유 창이 LocalSend 로 수신기를 망에서 찾음("Test Receiver · <이 PC 의 사설 IP>") → 보내기 → 3개 파일 바이트 동일·폴더 모양 유지, "보냈습니다: Test Receiver". 창을 닫으면 네트워크 내림 확인(로그). 응답 안 하는 수신기로 "받는 쪽이 수락하기를 기다리는 중…"·보내기 취소 확인.
- 고친 결함: 플러그인이 transferId 를 돌려주기 전에 보낸 알림(대기·빨리 끝난 전송의 끝)을 화면이 버렸다 → 모아 두었다가 다시 처리.
- **확인 못 한 것: 실제 LocalSend 앱(휴대폰·다른 PC)으로 받기** — Flutter 앱은 코어와 다른 구현이라 실기기 확인이 필요하다. PIN 을 켠 받는 쪽, macOS·Windows.

## P4 구현 메모(받기)

- 진입: 공유 창 제목 옆 [보내기 | 받기](받기를 지원하는 제공자만). 문서 없이 받으려면 파일 → 공유 ▸ 에서 플러그인을 고른다(받기 모드로 열리고 보내기 칸은 흐림). 메뉴 표의 하위 목록은 함수도 될 수 있어(`subOf`) 공유 플러그인 목록으로 채운다. 처음엔 받기 설정을 따로 두고 늘 대기했으나, 필요할 때만 열도록 공유 창의 모드로 옮겼다.
- 본체: 명령 `share_receive_start`(받을 폴더 정하고 플러그인 켜기 → `{dir, alias}`, 다른 플러그인이 받기 중이면 먼저 끈다) · `share_receive_stop`(대기 중 수락 요청은 거절로 끝냄) · `share_incoming_answer`. 수락 요청이 오면 받기 모드인 플러그인이 맞을 때만 `share://incoming` 으로 화면에 알리고 창을 앞으로.
- 화면(`ui/share.js`): 받기 모드 — "● 이 PC: <별칭> — 받을 준비 됨", 저장 위치(바꾸기…), 들어온 요청(보낸 기기·파일 이름·폴더 이름·크기·저장 위치·남은 시간·거절/받기)을 창 안에서 차례로, 받은 결과를 창 안에 시각과 함께 쌓음. 모드를 바꿀 때 새 모드를 먼저 준비하고 이전 모드를 정리한다(거꾸로면 플러그인이 그 사이 네트워크를 내렸다 다시 띄웠다). 창을 닫으면 받기를 끈다.
- LocalSend 플러그인: provides `share-receive`. 받기를 켜면 네트워크를 유지, 끄면 공유 창·보내기도 없을 때 내림. 들어오는 전송은 `Receive` 손잡이(lib)로 — 사람이 누를 때까지 따로 스레드에서 기다리고, 수락하면 받을 수 있는 이름만 받는다. 별칭은 `LETSVIEW_LOCALSEND_ALIAS` 로 바꿀 수 있다(같은 PC 에 둘을 띄워 시험할 때).

### 검증(리눅스)

- `cargo test` 53건(받을 폴더 정하기 포함), `plugins/localsend` 8건 — 받기 4건: LetsView 두 개가 실제 HTTPS 로 주고받아 바이트·폴더 모양 동일, 거절·받기 꺼짐(묻지 않고 거절), 이미 있는 파일 덮어쓰지 않음·폴더 밖 이름 받지 않음, 위험한 이름 9종 거부.
- 격리 인스턴스 + **공식 LocalSend CLI**(받아 둔 소스로 빌드, 같은 고정 커밋)를 보내는 쪽으로: 공유 창 → [받기] → "이 PC: <별칭> — 받을 준비 됨"·저장 위치 → CLI `send --to <별칭>` 문서 + 그림 폴더 → 창 안에 요청(보낸 기기·파일·저장 위치·남은 시간) → 받기 → 3개 바이트 동일·폴더 모양 유지, 창에 "받았습니다" 기록. 같은 것을 다시 보내면 `공유 시험 (2)` 하위 폴더(창 모드 전 확인), 거절하면 아무것도 늘지 않음. 창을 닫으면 받기·네트워크가 꺼져 CLI 가 이 PC 를 찾지 못함. 보내기→받기→보내기 전환에 네트워크는 한 번만 뜸(로그).
- 확인 못 한 것: Flutter LocalSend 앱(휴대폰·다른 PC)과 주고받기, 보내는 쪽 PIN, macOS·Windows.

## P5a 구현 메모(플러그인 설정)

- 본체: `plugin/settings.rs`(선언 타입·선언 검사·값 검사·지금 값·저장할 값), `Manifest.settings`, `Host::{settings, set_settings, replace_settings}`, 명령 `plugin_settings_get`·`plugin_settings_set`, config `plugin_settings`.
- SDK: `Ctx::settings()`·`Ctx::setting(key)`(initialize 값, 알림이 오면 갈아 끼운다), `Plugin::settings_changed`(입력 스레드에서 부른다 — 오래 걸리는 일은 넘길 것).
- 화면: `LVControls.form`(공통 양식), `LVPlugins.settings`·`setSettings`, 설정 창 `#dlg-psettings`.
- LocalSend: `alias`(비우면 "LetsView (컴퓨터 이름)")·`port`(53317). 우선순위는 시험용 환경 변수(`LETSVIEW_LOCALSEND_ALIAS`·`_PORT`) > 설정 > 기본값. 바뀌면 기기 정체(지문 그대로·이름만)를 다시 만들고, 네트워크가 떠 있으면 다시 띄운다(보내는 중이면 다음에 띄울 때). 멀티캐스트는 표준 포트 그대로이고 서버 포트는 알림에 실리므로, 포트를 바꿔도 다른 기기가 찾는다.

### 검증(리눅스)

- `cargo test` 58개 — 설정 선언·값 검사(`plugin::settings` 3개), echo 플러그인으로 시작 때 전달·실행 중 알림·틀린 값 거절·통째 바꾸기 알림(1개).
- 가상 화면(Xephyr)의 격리 인스턴스에서 실제 포인터·키로: 설정 탭 → LocalSend 설정 단추 → 창(이름·포트, 설명·자리 글자) → 포트 80 저장 시 "범위를 벗어남" 오류·저장 안 됨 → 53400 저장 시 config `{"localsend": {"alias": "Desk PC", "port": 53400}}` → 기본값으로 저장 시 `{}`.
- LocalSend 실행 파일에 직접 `initialize{settings}` → 기기 이름 "Desk PC", `settings/changed` → 기본 이름으로 다시 만들고 지문은 같음(네트워크는 띄우지 않음).

## P5b 구현 메모(메뉴·명령)

- 본체: `plugin/commands.rs`(선언 검사·문맥 검사·결과 검사), `Manifest.commands`, `PluginInfo.commands`, `Host::run_command`, 명령 `plugin_command`.
- 화면: app.js "플러그인 명령" 절(`loadPluginCommands` — 시작·`plugin://changed` 때 다시 읽어 명령 등록부(`cmd`)에 `pc:<플러그인>:<명령>` 으로 넣는다 — 단축키·팔레트도 거기서), 메뉴바 표(`MENUS`)의 "도구"(함수 — 항목이 없으면 메뉴바에서 빠진다), 문서·목록 문맥 메뉴 끝, 명령 팔레트. keys.js 에 `unbind`·`has`.
- `plugins/stats`(명령의 예제, 함께 배포 — 11-14 결정): 문서 통계(글자·공백 제외·단어·줄·읽기 시간 — 한중일 글자 분당 500, 그 밖 분당 200단어), 고른 글자 통계. HTML 은 스크립트·스타일·태그를 빼고 센다.
- echo(시험용)에 명령 3개: hello(문서 제목·경로 복사), shout(고른 글자), bad(틀린 결과).

### 검증(리눅스)

- `cargo test` 62개 — 선언·문맥·결과 검사(`plugin::commands` 3개), echo 로 실행·조건 미충족 시 부르지 않음·틀린 결과 오류·선언 안 한 명령·꺼진 플러그인(1개). stats 단위 시험 3개.
- 가상 화면(Xephyr) 격리 인스턴스에서 실제 포인터·키로: 메뉴바에 "도구" 생김 → 인사·Bad result·문서 통계(단축키 표시) → 문서 통계 실행 시 "통계 시험: 글자 55(공백 제외 46) · 단어 12 · 줄 5 · 읽기 약 1분" 알림 → Ctrl+Alt+I 같은 결과 → Bad result 는 "명령 결과 'message' 는 문자열이어야 함" → 문서에서 "hello world foo bar" 고르고 오른쪽 클릭 시 맨 아래 인사·Shout·문서 통계·고른 글자 통계(아이콘) → 고른 글자 통계 "글자 19(공백 제외 16) · 단어 4" → 목록 문맥 메뉴에 인사·문서 통계 → 팔레트 "bad" 로 Bad result 찾음 → 설정에서 Stats 끄면 도구 메뉴에서 빠지고 Ctrl+Alt+I 무반응.

## P5c 구현 메모(이벤트)

- 본체: `plugin/events.rs`(아는 이벤트·선언 검사·data 검사), `Manifest.events`, `PluginInfo.events`, `Host::emit_event`, `Proc::notify_nowait`(플러그인마다 쓰기 스레드 + 대기열 64, 차면 버림). `write_text` 가 `doc.saved`, 감시 루프가 `folder.changed`(화면에 보내는 `docs-changed` 와 같은 묶음), 명령 `plugins_emit`(화면 → `doc.opened`·`doc.activeChanged`).
- 화면: `pluginEvent`·`pluginActiveChanged`(app.js "플러그인 명령" 절 옆) — 실행 중 플러그인의 구독 목록(`PSUBS`)에 있을 때만 부른다. `openDoc`(새 탭·미리보기 바뀜)·`activate` 에서.
- SDK: `Plugin::event(ctx, name, data)`. 모르는 알림은 버린다.

### 검증(리눅스)

- `cargo test` 64개 — 선언·data 검사(`plugin::events` 1개), echo 로 실행 전엔 보내지 않음·구독한 것만·틀린 data 오류·받은 순서(1개).
- 가상 화면 격리 인스턴스: 도구 메뉴 "인사"로 echo 를 띄운 뒤 목록에서 둘째 문서 열기 → `doc.opened {둘째.md}`, 편집·저장 → `doc.saved` + `folder.changed [둘째.md]`, 바깥에서 셋째.md 만들기 → `folder.changed [셋째.md]` (echo 로그로 확인).

## P5d 구현 메모(양식)

- 본체: `plugin/forms.rs`(선언·갱신·단추 누름 검사), `Host` 가 플러그인의 `ui/form.open` 요청·`ui/update`·`ui/close` 알림을 가로채(hooks) 검사한 뒤 화면 이벤트(`plugin://event`)로 넘긴다. 열린 양식은 한 번에 하나(`State.form`), 플러그인이 끝나면 `ui/close {error}`. 명령 `plugin_form_action` → `Host::form_action` → `ui/action`(기다리지 않음).
- 화면: `ui/pluginform.js`(대화상자 `#dlg-pform` — 아이콘·제목·설명·양식·안내·오류·단추), 공통 양식에 `text`·`progress`·부분 갱신(`set` 은 준 key 만)·`disable`.
- Stats `folderStats`(도구 메뉴, 조건 없음): 처음 폴더 = 지금 문서의 폴더, 하위 폴더 포함 스위치, 세기 → 작업 중·진행(0.1 s 마다)·결과 글, 닫기 → 멈춤. 숨은 폴더·파일 제외, 2만 파일 상한, 32 MB 넘는 파일 건너뜀.

### 검증(리눅스)

- `cargo test` 67개 — 양식 선언·갱신·단추 검사(`plugin::forms` 2개), echo 로 열기·한 번에 하나·틀린 선언·다른 번호 갱신 무시·갱신 검사·단추 값 검사·닫는 단추·죽으면 닫힘(1개). stats 단위 시험 4개(폴더 훑기 포함).
- 가상 화면 격리 인스턴스: 도구 메뉴 "폴더 통계…" → 양식(아이콘·설명·폴더·스위치·진행 막대·안내 글, 단추 닫기·세기) → 세기 → "문서 301개(Markdown 301 · HTML 0) / 글자 12,798(공백 제외 10,397) · 단어 3,003 · 줄 903 / 읽기 약 13분". 큰 폴더(2,500개·206 MB)에서 Enter(주 단추)로 시작 → 0.5 s 뒤 진행 1796/2500·입력과 세기 잠김·닫기만 살아 있음 → 끝난 뒤 닫기로 닫힘 → 다시 세기 직후 닫기 → 창 닫히고 플러그인 로그 "폴더 통계 멈춤".
