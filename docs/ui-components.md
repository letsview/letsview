# UI 컴포넌트

LetsView 화면이 같이 쓰는 조각들. **모양은 한 곳에서만 정한다** — 고치면 그 컴포넌트를 쓰는 모든 화면에 반영된다.

## 규칙

- 모양(테두리·높이·패딩·배경·글자색·글꼴·둥글기)은 `ui/index.html` 의 **"공통 컨트롤"** 절과 바로 뒤 **"UI 컴포넌트"** 절에서만 정한다.
- 쓰는 곳(화면·대화상자)의 CSS 는 **배치만** 정한다: 바깥 여백(margin), 너비, 정렬, 줄 간격. 컴포넌트 내부 모양을 덮어쓰지 않는다.
- 새 모양이 필요하면 쓰는 곳에서 덮어쓰지 말고 **변형 클래스**를 컴포넌트 절에 더한다(예: 푸시 버튼의 `.sm`·`.pri`·`.choice`).
- 다른 기능의 클래스를 모양을 얻으려고 빌려 쓰지 않는다. (플러그인 표가 문서 폴더 표의 `roots` 를 빌려 써서 설정 탭 버튼이 모두 멈춘 적이 있다 — 지금은 둘 다 `.tbl`.)
- 동작이 있는 컴포넌트는 `ui/controls.js`(`LVControls`)가 맡는다. 화면 코드는 부르기만 한다.
- 컴포넌트 절은 화면별 규칙보다 **뒤**에 있다. 같은 우선순위의 규칙이 겹치면 뒤가 이기므로, 컴포넌트를 앞쪽으로 옮기면 모양이 바뀔 수 있다(세그먼트 글꼴이 그랬다 — 아래).

## 목록

| 컴포넌트 | 마크업 | 변형·상태 | 동작 |
|---|---|---|---|
| 푸시 버튼 | `<button>` | `.pri`(주 동작) · `.on`(눌림) · `.sm`(작게) · `.ic`(아이콘만, 정사각) · `.choice`(선택 목록 항목) · `:disabled` | — |
| 모양 없는 버튼 | `<button class="bare">` | 공통 버튼 모양을 쓰지 않는 바탕(아이콘 버튼·세그먼트 칸) | — |
| 아이콘 버튼 | `<button class="bare ib"><svg class="i">…`(또는 `<span class="ib">`) | 크기 기본 28px · `.sm` 22px(입력칸 안) · `.xs` 18px(탭 닫기) · `.on` · 펼침 표시 `svg.chev` | — |
| 입력칸 | `<input type=text·search·password·number>`, `textarea.ctl` | `:focus` 파란 테두리 | — |
| 숫자 입력 | `<span class="num"><button data-step=-1>−</button><input type=number><button data-step=1>+</button></span>` | — | controls.js(증감) |
| 콤보박스 | `<select>` | — | controls.js 가 자동으로 `button.dd` + 펼침 목록으로 바꾼다 |
| 입력 제안 | `<input>` + 목록 | — | `LVControls.attachSuggest(input, …)` |
| 체크박스·스위치 | `<input type=checkbox>` · `<input type=checkbox class="sw" role="switch">` | — | — |
| 선택 목록 | `<div class="choices"><button class="choice [on]"><b>이름</b><small>설명</small></button>…</div>` | `.on`(고름) | 화면 코드 |
| 슬라이드 세그먼트 | `<div class="seg"><button class="bare" data-value="a">…</button>…</div>` | 칸 수 자유(`--n`), `:disabled` | `LVControls.segmented(el, onPick)` → `set(value, {animate})` · `enable(value, on)` |
| 표 | `<table class="tbl">` | 열 `td.c`(가운데·스위치) · `td.fit`(내용만큼) | — |
| 상태 점 | `<span class="dot [ok|bad]">` | 회색·초록·빨강 | — |
| 아이콘 그림 | `<img class="ico s16|s18">` | 16·18 px | — |
| 빈 목록 안내 | `<p class="pnone">` | — | — |
| 파일 목록 | `<div>` | 파일 = 이름(확장자)·크기, 폴더 = 이름·파일 수·크기 | `LVControls.fileList(box, [{rel, size}])` |
| 양식 | `<div>` | 입력 string·bool·integer·choice·folder, 보이기만 하는 text·progress, 제목·설명·자리 글자(`{ko, en}` 가능) | `LVControls.form(box, schema, values)` → `values()` · `set(일부 값)` · `disable(on)` |
| 대화상자 | `<dialog><h3>…<div class="btns">…` | `.note` · `.err` · `label` · 열 때 나타나기 | 확인 창은 `ask(msg, yes, title)`(app.js) |
| 메뉴·문맥 메뉴 | `openCtx(x, y, items)`(app.js) | 항목 `[이름, 단축키, 실행, 흐림, 하위 항목, 아이콘]`, 메뉴 표 하위 목록은 배열 또는 함수 | app.js |

## 세부

- **세그먼트**: 손잡이(`.thumb`)가 고른 칸 밑으로 미끄러진다. `transform` 이 아니라 `left` 로 움직인다 — 합성 레이어가 생기지 않아 WebKit 이 글자를 굵게 그리지 않는다. 열 때는 `set(value, {animate:false})` 로 제자리. 칸 글자는 둘레의 글꼴을 그대로 쓴다(`font:inherit`). 처음엔 13px 로 적었지만 뒤에 오는 `button.bare{font:inherit}` 가 이겨 실제로는 상속 글꼴이었다. 컴포넌트 절로 옮기며 13px 이 살아나 5px 좁아진 것을 캡처 비교로 찾아, 실제 값을 그대로 적었다. 고른 칸의 굵은 글자 너비는 보이지 않는 사본(`::after`, `data-label`)으로 미리 잡아 두어 바꿀 때 너비가 흔들리지 않는다.
- **선택 목록 항목**: 푸시 버튼의 변형이다(글자 왼쪽·여러 줄·고른 것은 파란 테두리). 푸시 버튼 모양을 고치면 함께 바뀐다.

## 정리 이력

- 2026-11-14: 플러그인·공유 작업에서 화면 옆에 따로 만든 조각들을 이 목록으로 모았다 — 세그먼트·파일 목록(동작 포함), 선택 목록(`.sh-t` → `.choice`), 표(`roots`·`plugins` 빌려 쓰기 → `.tbl`), 상태 점(두 벌 → `.dot`), 아이콘 그림(`.mic`·`.pic` → `.ico`), 빈 목록 안내(두 벌 → `.pnone` 하나). 안 쓰는 규칙(`#findbar button:not(.ib)`)은 지웠다. 전후 같은 장면 다섯 개(설정 위·플러그인 표, 문서 목록·상태 표시줄, 공유 창 보내기·받기)를 캡처해 비교 — 같은 바이너리를 두 번 찍을 때 생기는 잡음(메모리 숫자·탭 점) 외에 다른 화소 없음.

- 2026-11-14: 아이콘 버튼 통일 — 새 탭(`#tabnew`), 탭 목록(`#tabmore`), 탭 줄 스크롤 화살표(`.tfade` 안 버튼), 검색 지우기(`#qclear`, `.sm`), 탭·탭 목록 닫기(`.x`, `.xs`), 편집기 도구(`.edb`)가 모두 `.ib` 를 쓴다. 쓰는 곳에는 배치(자리·여백)와 내용(편집 도구 글자 B·I·H1 의 글꼴, 탭 목록 숫자 크기)만 남겼다. 모양이 바뀐 곳: 편집 도구가 흐린 색(올리면 진하게)·26 → 28px(좁은 편집 칸에서 한 칸 일찍 줄바꿈), 탭 목록 버튼이 구분선·막대 바탕 칸에서 다른 아이콘 버튼과 같은 모양으로, 스크롤 화살표 18 → 16px 그림. 전후 7개 장면 캡처로 바뀐 곳이 이 버튼들뿐임을 확인(다른 차이는 포인터 올림·사용자 문서 폴더 변화).

- 2026-11-14: 양식(`LVControls.form`) 추가 — 플러그인 설정 창이 처음 쓴다. 입력칸은 공통 컨트롤(입력칸·숫자 입력·스위치·콤보박스·아이콘 버튼) 그대로, 양식은 배치(항목 간격·제목·설명)만 정한다.

- 2026-11-14: 양식에 보이기만 하는 항목(글·진행 막대), 부분 갱신, 잠금을 더했다 — 플러그인 양식 창(`ui/pluginform.js`)이 쓴다.

## 남은 후보(모양이 조금 바뀌는 통일)

- 문서 종류 표지 세 벌(`.tag`·`.tab .k`·`.tli .k`)을 하나로.
- 창 버튼(`#winbtns button`)은 제목줄 전용이라 그대로 둔다.
