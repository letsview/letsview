// LetsView 화면 언어 — 원문(한국어)을 열쇠로 쓰고, 다른 언어는 사전에서 찾는다(없으면 원문).
// tx("문서 {n}개", { n }) 처럼 {이름} 자리에 값을 넣는다. 언어 추가 = DICT 에 사전 하나 더.
// 백엔드(Rust) 메시지는 한국어로 오므로 tMsg() 가 아래 MSG 틀에 맞춰 바꾼다.
export const I18N = (() => {
  const EN = {
    // 공통·대화상자
    "확인": "OK", "취소": "Cancel", "닫기": "Close", "저장 안 됨": "Unsaved", "충돌": "Conflict",
    "버리고 닫기": "Discard and close", "버리고 보기": "Discard and view", "버리고 끝내기": "Discard and quit",
    "덮어쓰기": "Overwrite", "되돌리기": "Reset",
    "'{title}' 의 저장하지 않은 변경을 버리고 닫을까요?": "Discard unsaved changes to '{title}' and close?",
    "저장하지 않은 문서 {n}개의 변경을 버리고 닫을까요?": "Discard unsaved changes in {n} document(s) and close?",
    "저장하지 않은 문서 {n}개가 있습니다. 변경을 버리고 끝낼까요?": "{n} document(s) have unsaved changes. Discard them and quit?",
    "저장하지 않은 변경이 있습니다. 보기로 돌아가면 변경을 버립니다.": "You have unsaved changes. Going back to view mode discards them.",
    "편집을 시작한 뒤 이 파일이 디스크에서 바뀌었습니다(다른 프로그램·생성 스크립트). 덮어쓸까요?": "This file changed on disk after you started editing (another program or a generator script). Overwrite it?",
    "모든 설정을 기본값으로 되돌릴까요?": "Reset all settings to their defaults?",
    // 목록·검색
    "검색 — 제목·경로·본문 (Ctrl+K)": "Search — title, path, content (Ctrl+K)",
    "전체": "All", "이미지": "Image", "문서 폴더": "Document folder",
    // 태그
    "태그": "Tags", "태그 달기 / 떼기…": "Edit tags…", "태그로 찾기…": "Find by tag…", "이 태그로 거르기": "Filter by this tag", "문서에 적힌 태그 — 누르면 목록 거르기": "Written in the document — click to filter the list",
    "쉼표나 공백으로 나눠 적습니다": "Separate with commas or spaces", "문서 폴더의 문서에만 태그를 달 수 있습니다": "Only documents in a document folder can be tagged",
    "문서에 적힌 태그: {t} — 문서를 고쳐야 바뀝니다": "Tags written in the document: {t} — edit the document to change them",
    "태그 찾기 — Enter 로 목록 거르기 · 빈 칸에서 Backspace 는 명령 목록": "Find tag — Enter filters the list · Backspace on empty goes to commands",
    "문서 {n}개": "{n} documents", "일치하는 태그가 없습니다": "No matching tags", "태그가 없습니다 — 문서에서 Ctrl+Shift+G 로 단다": "No tags — press Ctrl+Shift+G in a document",
    // 실험실: 책갈피
    // 플러그인
    "플러그인": "Plugins", "본체 밖에서 기능을 더하는 프로그램. 직접 설치한 플러그인은 처음 켤 때 확인을 받는다": "Programs that add features from outside the app. Plugins you install yourself ask for confirmation the first time you turn them on",
    "놓으면 열기": "Drop to open", "놓으면 그림 넣기": "Drop to insert images", "앞의 문서 {n}개만 열었습니다": "Opened only the first {n} documents",
    "이미 문서 폴더입니다: {p}": "Already a document folder: {p}", "'{p}' 를 문서 폴더로 추가할까요?": "Add '{p}' as a document folder?", "추가": "Add", "문서 폴더 추가": "Add document folder", "열 수 없는 형식: {n}": "Cannot open this type: {n}",
    "펴기": "Expand", "접기": "Collapse", "하위 폴더까지 모두 펴기": "Expand all inside", "하위 폴더까지 모두 접기": "Collapse all inside", "모두 펴기": "Expand all", "모두 접기": "Collapse all", "폴더 열기": "Open folder",
    "코드 블록 줄바꿈": "Wrap code blocks", "Markdown 코드 블록의 긴 줄을 블록 폭에서 접어 보인다. 끄면 가로로 스크롤한다": "Wrap long lines in Markdown code blocks to the block width. Off = scroll sideways",
    "목록 보기": "List view", "폴더 구조": "Folders", "목록": "List", "폴더 구조로 보기": "Show as folders", "목록으로 보기": "Show as list", "최신순 — 누르면 제목순": "Newest first — click for by title", "제목순 — 누르면 최신순": "By title — click for newest first",
    "폴더 구조는 폴더를 접고 편다. 검색 중에는 맞는 문서가 든 폴더를 모두 펼친다. 목록 위 단추로도 바꾼다": "Folders can be collapsed. While searching, folders with matches are expanded. The button above the list switches too",
    "받는 이벤트: {e}": "Events it receives: {e}",     "{name} 설정": "{name} settings", "기본값으로": "Reset to defaults",
    "함께 배포": "Bundled", "직접 설치": "Installed by you", "개발용": "Development",
    "실행 중": "Running", "대기": "Ready", "꺼짐": "Off", "오류": "Error", "멈춤": "Stopped",
    "제공": "Provides", "출처": "Source", "상태": "Status", "설치된 플러그인이 없습니다": "No plugins installed",
    "공유…": "Share…", "공유": "Share", "{p}{ro} 공유": "Share via {p}", "<b>{a}</b> 이(가) 보내려 합니다": "<b>{a}</b> wants to send", "저장 위치: {p}": "Save to: {p}", "{s}초 뒤 거절": "Declines in {s} s", "거절": "Decline", "받기": "Receive", "폴더 고르기…": "Choose folder…", "바꾸기…": "Change…", "받을 준비 중…": "Getting ready to receive…", "이 PC: <b>{a}</b> — 받을 준비 됨": "This PC: <b>{a}</b> — ready to receive",
    "다른 기기의 {p}에서 이 PC 를 골라 보내면 여기에 나타납니다": "Pick this PC in {p} on the other device and send — it appears here", "받기를 시작하지 못했습니다": "Could not start receiving", "받기를 지원하는 켜진 플러그인이 없습니다": "No enabled plugin supports receiving",
    "폴더 밖을 가리키는 이름이라 받지 않음: {n}": "Not received (name points outside the folder): {n}", "{a} 이(가) 보내기를 취소했습니다": "{a} cancelled sending", "받았습니다: 파일 {n}개 — {p}": "Received {n} file(s) — {p}", "못 받음 {n}개(이미 있음 등)": "{n} not received (already exists, etc.)",
 "파일 {n}개": "{n} files", "받는 곳": "Send to", "보내기": "Send", "보내기 취소": "Cancel sending",
    "받을 곳을 찾는 중…": "Looking for destinations…",
    "보냈습니다": "Sent", "보냈습니다: {p}": "Sent: {p}", "받는 쪽이 수락하기를 기다리는 중…": "Waiting for the receiver to accept…", "(받은 파일 {a}/{o})": "({a} of {o} files accepted)", "보내기를 취소했습니다": "Sending cancelled", "받는 쪽이 거절했습니다": "The receiver declined", "보내지 못했습니다": "Could not send",
    "공유 플러그인이 없습니다 — 설정의 플러그인에서 켭니다": "No share plugin — turn one on under Plugins in Settings",
    "플러그인 폴더 열기": "Open plugin folder", "다시 찾기": "Rescan", "(선언 없음)": "(none declared)", "켜기": "Turn on",
    "직접 설치한 플러그인 '{name}' 을 켤까요? 이 프로그램은 앱과 같은 권한으로 실행됩니다.\n\n위치: {dir}\n선언한 권한: {perms}": "Turn on the plugin '{name}' you installed? It runs with the same permissions as the app.\n\nLocation: {dir}\nDeclared permissions: {perms}",
    "실험실": "Labs", "책갈피": "Bookmarks", "책갈피 (실험)": "Bookmarks (experimental)",
    "다시 볼 문서에 ★ 를 달아 빨리 찾는다. Ctrl+D 달기/떼기, 목록 형식 칸 '★ 책갈피' 또는 Ctrl+Shift+D 로 모아 보기. 문서 안 위치는 기억하지 않는다. 이 PC 에만 저장": "Star documents you want to find again. Ctrl+D adds/removes, '★ Bookmarks' in the list type box or Ctrl+Shift+D shows them. Position in the document is not remembered. Stored on this PC only",
    "책갈피를 달았습니다": "Bookmarked", "책갈피를 뗐습니다": "Bookmark removed", "책갈피 달기": "Add bookmark", "책갈피 떼기": "Remove bookmark",
    "책갈피 달기 / 떼기": "Toggle bookmark", "책갈피 모아 보기…": "Show bookmarks…", "목록에 없음": "not in list",
    "책갈피 찾기 — Enter 열기 · Delete 떼기 · 빈 칸에서 Backspace 는 명령 목록": "Find bookmark — Enter opens · Delete removes · Backspace on empty goes to commands",
    "일치하는 책갈피가 없습니다": "No matching bookmarks", "책갈피가 없습니다 — 문서에서 Ctrl+D 로 단다": "No bookmarks — press Ctrl+D in a document",
    "문서를 찾을 수 없어 책갈피를 뗐습니다": "Document not found — bookmark removed",
    "모든 문서 폴더 ({n})": "All document folders ({n})",
    "{shown} / {total}개": "{shown} / {total}", " · 본문 검색 중…": " · searching content…",
    "본문 {n}회": "{n} in content",
    // 탭·제목줄·머리
    "최소화": "Minimize", "최대화": "Maximize", "이전 크기로": "Restore",
    "왼쪽 탭": "Tabs to the left", "오른쪽 탭": "Tabs to the right",
    "열린 탭에서 찾기 — Enter 열기 · Esc 닫기": "Find in open tabs — Enter to open · Esc to close",
    "일치하는 탭 없음": "No matching tabs", "설정": "Settings", " (삭제됨)": " (deleted)", "닫기 (Ctrl+W)": "Close (Ctrl+W)",
    "문서를 고르세요": "Pick a document", "편집": "Edit", "보기": "View", "저장": "Save",
    "열린 탭 목록": "Open tabs", "담긴 폴더를 파일 관리자로": "Show in file manager", "다른 앱·기본 브라우저로 열기": "Open in another app or the browser", "이전": "Previous", "다음": "Next",
    "담긴 폴더를 파일 관리자로 (Ctrl+Shift+O)": "Open the containing folder (Ctrl+Shift+O)", "폴더 열기": "Open folder",
    "기본 브라우저로 열기 (Ctrl+Shift+B)": "Open in default browser (Ctrl+Shift+B)",
    "브라우저": "Browser", "다른 앱으로 열기": "Open with", "Mermaid 오류": "Mermaid error", "언어 없는 코드 블록 색칠": "Highlight code blocks without a language", "Markdown 에서 언어를 적지 않은 코드 블록도 내용을 보고 언어를 짐작해 색칠한다(로그·출력이 엉뚱하게 칠해질 수 있음)": "Guess the language of Markdown code blocks that don't name one and highlight them (logs and output may be colored oddly)", "Mermaid 를 불러오지 못했습니다": "Could not load Mermaid", "동기화": "Sync", "동기화할 파일": "Files to sync", "문서와 딸린 웹 파일(CSS·JS·글꼴)": "Documents and their web files (CSS, JS, fonts)",
    "문서 + 직접 지정한 형식": "Documents + formats you choose", "폴더 전체(제외 패턴만 적용)": "Entire folder (only exclude patterns apply)",
    "더 맞출 형식(쉼표로)": "More formats (comma-separated)", "파일 하나 크기 상한(MB)": "Max size per file (MB)", "전체": "All", "지정": "Custom",
    "폴더 안 모든 파일(로그·데이터 포함, 상한 넘는 파일 제외)을 맞춥니다. 처음 동기화는 오래 걸리고 서버 용량을 많이 쓸 수 있습니다.": "Syncs every file in the folder (logs and data included, files over the limit skipped). The first sync can take long and use a lot of server space.",
    "문서와 딸린 웹 파일에 더해, 적은 형식도 맞춥니다.": "Syncs documents and their web files, plus the formats you list.",
    "목록에 보이는 문서와, HTML 이 쓰는 CSS·JS·글꼴을 맞춥니다.": "Syncs the documents in the list and the CSS, JS and fonts their HTML uses.", "동기화…": "Sync…", "WebDAV 동기화 설정": "WebDAV sync settings", "{n}분마다": "every {n} min", "수동": "Manual",
    "WebDAV 동기화 — {name}": "WebDAV sync — {name}", "키링에 저장됨 — 바꿀 때만 입력": "Saved in keyring — type only to change",
    "연결 확인 중…": "Checking connection…", "연결됨": "Connected", "연결됨 — 서버에 이 폴더가 없어 첫 동기화 때 만듭니다": "Connected — this folder does not exist on the server yet; the first sync creates it", "서버 주소와 사용자를 넣으세요": "Enter the server address and user",
    "저장하지 못했습니다 — 설정 화면의 오류를 보세요": "Could not save — see the error in Settings", "동기화 설정을 저장했습니다": "Sync settings saved",
    "이 폴더의 동기화를 껐습니다(서버·로컬 파일은 그대로)": "Sync turned off for this folder (files on the server and here are kept)",
    "동기화 충돌 {n}건 — 서버 판을 '(충돌 …)' 사본으로 남겼습니다": "{n} sync conflict(s) — the server version was kept as a '(충돌 …)' copy",
    "동기화 중 오류 {n}건": "{n} error(s) during sync", "동기화했습니다 — 올림 {u} · 받음 {d} · 지움 {x}": "Synced — up {u} · down {d} · deleted {x}",
    "동기화가 '{name}' 에서 파일 {n}개를 지우려 합니다(로컬은 휴지통으로). 진행할까요?": "Sync is about to delete {n} files in '{name}' (local ones go to the Trash). Continue?",
    "진행": "Continue", "동기화 확인": "Confirm sync", "많은 삭제를 보류함": "Held back many deletions", "동기화 실패: {e}": "Sync failed: {e}",
    "동기화를 설정한 문서 폴더가 없습니다 — 설정의 문서 폴더 표에서 '동기화…'": "No document folder has sync set up — use 'Sync…' in the folder table in Settings",
    "⟳ 동기화 중…": "⟳ Syncing…", "⟳ 동기화 오류": "⟳ Sync error", "⟳ 동기화 {t}": "⟳ Synced {t}", "⟳ 동기화 대기": "⟳ Sync pending", "클릭: 지금 동기화": "Click: sync now",
    "지금 동기화": "Sync now", "서버 폴더 주소": "Server folder address", "사용자": "User", "비밀번호(앱 비밀번호 권장)": "Password (an app password is recommended)",
    "자동 동기화": "Automatic sync", "수동만": "Manual only", "5분마다": "Every 5 min", "15분마다": "Every 15 min", "30분마다": "Every 30 min", "1시간마다": "Every hour", "사용": "On",
    "덮어쓰지 않습니다 — 양쪽에서 고친 파일은 서버 판을 '(충돌 …)' 사본으로 함께 남깁니다. 지운 파일은 로컬은 휴지통으로 갑니다. 비밀번호는 시스템 키링에 저장됩니다.": "Nothing is overwritten — if a file changed on both sides, the server version is kept as a '(충돌 …)' copy. Deleted local files go to the Trash. The password is stored in the system keyring.",
    "연결 시험": "Test connection", "동기화 끄기": "Turn off sync", "열기": "Open", "새 탭으로 열기": "Open in new tab", "이름 바꾸기…": "Rename…", "휴지통으로 옮기기…": "Move to Trash…",
    "이 폴더에 새 문서…": "New document in this folder…", "이름 바꾸기": "Rename", "새 파일 이름": "New file name", "바꾸기": "Rename",
    "이름을 바꿨습니다": "Renamed", "휴지통으로": "Move to Trash", "휴지통으로 옮기기": "Move to Trash", "휴지통으로 옮겼습니다": "Moved to Trash",
    "'{title}' 을(를) 휴지통으로 옮길까요?": "Move '{title}' to the Trash?",
    "'{title}' 에 저장하지 않은 변경이 있습니다. 변경을 버리고 휴지통으로 옮길까요?": "'{title}' has unsaved changes. Discard them and move it to the Trash?", "되돌리기": "Undo", "다시 하기": "Redo", "굵게": "Bold", "기울임": "Italic", "취소선": "Strikethrough", "인라인 코드": "Inline code", "링크": "Link",
    "제목 1": "Heading 1", "제목 2": "Heading 2", "제목 3": "Heading 3", "글머리 목록": "Bulleted list", "번호 목록": "Numbered list",
    "체크 목록": "Checklist", "인용": "Quote", "코드 블록": "Code block", "표": "Table", "구분선": "Divider",
    "굵은 글자": "bold text", "기울인 글자": "italic text", "지운 글자": "deleted text", "링크 글자": "link text", "항목": "Item", "내용": "Details", "비고": "Notes", "계속 열어 두기": "Keep open", " (미리보기 — 두 번 눌러 계속 열어 두기)": " (preview — double-click to keep open)", "기본 브라우저": "Default browser",
    "왼쪽 목록에서 문서를 고르면 탭으로 열립니다 · 새 문서는 Ctrl+N": "Pick a document on the left to open it in a tab · Ctrl+N for a new document",
    "다시 열 탭이 없습니다": "No closed tabs to reopen",
    // 찾기
    "문서에서 찾기 (Enter 다음 · Shift+Enter 이전 · Esc 닫기)": "Find in document (Enter next · Shift+Enter previous · Esc close)", "닫기 (Esc)": "Close (Esc)", "없음": "None", "검색어 지우기 (Esc)": "Clear search (Esc)", "그림 넣기": "Insert image", "딸린 그림 폴더 '{f}' (파일 {n}개)도 함께 옮깁니다.": "Its image folder '{f}' ({n} files) will be moved too.", "그림 폴더를 휴지통으로 옮기지 못함: {p}": "Could not move the image folder to the trash: {p}", "SVG로 저장…": "Save as SVG…", "PNG로 저장…": "Save as PNG…", "SVG를 읽지 못했습니다": "Could not read the SVG", "PNG로 바꾸지 못했습니다: {e}": "Could not convert to PNG: {e}", "저장했습니다: {p}": "Saved: {p}", "SVG·PNG 파일로만 저장할 수 있음: {p}": "Can only save as SVG or PNG: {p}", "그림": "Images", "그림 {n}개를 넣었습니다": "Inserted {n} image(s)", "그림을 찾을 수 없음": "Image not found", "버전": "Version",
    "PDF 는 뷰어 왼쪽 위 돋보기(찾기)를 쓰세요": "For PDFs, use the viewer's magnifier (top left)",
    "'{q}' 첫 일치 {p}쪽 — 뷰어 돋보기(왼쪽 위)로 찾기": "First match for '{q}' on page {p} — use the viewer's magnifier (top left)",
    // 이미지·문서 표시
    "클릭: 화면 맞춤 ↔ 원본 크기 · 원본 크기에서 끌어 이동": "Click: fit ↔ actual size · drag to move at actual size", "이미지를 열 수 없음": "Cannot open image", "열 수 없음: {e}": "Cannot open: {e}",
    // 편집·새 문서
    "{kind} 는 보기만 됩니다": "{kind} files are view-only", "저장됨": "Saved", "열 수 없는 링크: {p}": "Cannot open link: {p}", "편집 중": "Editing", "만들었습니다": "Created",
    "켜 둔 문서 폴더가 없습니다 — 설정에서 켜세요": "No document folder is enabled — enable one in Settings",
    "새 문서": "New document", "새 문서 (이름·위치 지정)…": "New document (choose name and place)…",
    "이름·위치 정하기": "Name and place", "이름·위치 정하기…": "Name and place…", "옮기기": "Move", "옮겼습니다": "Moved", "이 폴더에 새 문서": "New document in this folder",
    "새 문서 바로 시작(이름·위치는 나중에 F2) · Ctrl+Shift+N 이름·위치 먼저 정하기": "Start a new document right away (name and place later with F2) · Ctrl+Shift+N to choose name and place first",
    "예: NOTE_2026-11-08 — 확장자는 안 써도 된다": "e.g. NOTE_2026-11-08 — extension optional",
    "문서 폴더 밖 파일은 옮길 수 없음": "Files outside the document folders cannot be moved", "하위 폴더 (비우면 맨 위 · 없으면 만든다)": "Subfolder (empty = top level · created if missing)",
    "예: notes_2026-11 — ↓ 로 기존 폴더 고르기": "e.g. notes_2026-11 — ↓ to pick an existing folder",
    "파일 이름": "File name", "예: NOTE_2026-11-08": "e.g. NOTE_2026-11-08", "종류": "Type", "제목 (첫 줄)": "Title (first line)",
    "비우면 파일 이름": "Empty = file name", "만들고 편집": "Create and edit", "항목 없음": "No items",
    // 설정
    "바꾸면 바로 저장되고 적용됩니다.": "Changes are saved and applied immediately.",
    "일반": "General", "목록·검색": "List & search", "외부 프로그램": "External programs", "화면": "Display",
    "목록·검색·감시 대상. 위에서부터 훑고, 겹친 폴더의 문서는 앞 폴더에 한 번만. 경로에 ~ 사용 가능": "Listed, searched and watched. Scanned top to bottom; documents in overlapping folders appear once, under the first. ~ is allowed in paths",
    "지난 탭 복원": "Restore last tabs", "시작할 때 지난번 열어 둔 탭을 다시 연다": "Reopen the tabs from last time on startup",
    "탭 개수 상한": "Tab limit", "안 본 탭 내리기(분)": "Unload unviewed tabs (min)", "0 = 끔. 이만큼 안 본 탭은 문서를 내려 메모리를 돌려준다. 다시 누르면 읽고 보던 자리로 간다(편집 중인 탭 제외)": "0 = off. Tabs not viewed for this long release their document to free memory; they reload at the same scroll position when you return (tabs being edited excluded)", "0 = 끔. 넘으면 가장 오래 안 본 탭부터 닫는다(저장 안 된 탭·설정 탭 제외)": "0 = off. Over the limit, the least recently viewed tabs close first (unsaved and Settings tabs excluded)",
    "제외 패턴": "Exclude patterns", "한 줄에 하나. 파일·폴더 이름에 맞춘다(* ? 와일드카드, 대소문자 무시)": "One per line, matched against file and folder names (* ? wildcards, case-insensitive)",
    "목록에 넣을 형식": "Formats to list", "끈 형식은 목록·검색에서 빠진다": "Unchecked formats are left out of the list and search",
    "이미지 (png·jpg·gif·svg·webp)": "Images (png·jpg·gif·svg·webp)",
    "최대 크기 (MB)": "Max size (MB)", "이보다 큰 파일은 목록에서 뺀다(1–500). PDF 는 아래 값": "Larger files are left out (1–500). PDFs use the value below",
    "PDF 최대 크기 (MB)": "Max PDF size (MB)", "목록 정렬": "List order", "검색어가 없을 때": "When there is no search", "검색어가 없을 때. 폴더 구조에서는 폴더도 — 최신순이면 안의 가장 최근 문서 기준": "When there is no search. In folder view this orders folders too — newest first uses the most recent document inside", "최신순": "Newest first", "제목순": "By title",
    "글꼴 크기 (px)": "Font size (px)", "탭 크기 (칸)": "Tab size (spaces)", "Tab 키로 넣는 공백 수": "Spaces inserted by the Tab key",
    "목록 글꼴": "List font", "왼쪽 문서 목록. 비우면 앱 기본 글꼴": "The document list on the left. Leave empty for the app's default font",
    "목록 글꼴 크기 (px)": "List font size (px)", "제목 줄 기준(10–24). 경로·요약 줄은 비율대로 따라간다": "Size of the title line (10–24). Path and snippet lines scale with it",
    "본문 글꼴": "Document font", "Markdown 문서 본문. HTML 문서는 문서에 정한 글꼴을 그대로 쓴다. 비우면 기본 글꼴": "Body text of Markdown documents. HTML documents keep their own fonts. Leave empty for the default font",
    "본문 글꼴 크기 (px)": "Document font size (px)", "본문 기준(10–32). 제목·표는 비율대로 따라간다": "Size of body text (10–32). Headings and tables scale with it",
    "기본 글꼴": "Default font", "명령 팔레트…": "Command palette…", "문서 열기…": "Open document…",
    "현재 문서 이름 바꾸기…": "Rename current document…", "현재 문서 휴지통으로 옮기기…": "Move current document to Trash…",
    "명령 찾기 — Enter 실행 · Esc 닫기": "Search commands — Enter to run · Esc to close",
    "문서 찾기 — Enter 열기 · 빈 칸에서 Backspace 는 명령 목록": "Search documents — Enter to open · Backspace on empty for commands",
    "일치하는 명령이 없습니다": "No matching commands", "최근": "Recent", "바깥": "Outside", "파일 열기…": "Open file…", "모든 파일": "All files", "끔": "Off", "일치하는 문서가 없습니다": "No matching documents", "설정 검색 (Ctrl+F)": "Search settings (Ctrl+F)", "일치하는 설정이 없습니다": "No matching settings",
    "자동 저장": "Autosave", "입력이 멈추고 1.5 초 뒤 저장. 디스크에서 바뀐 파일은 확인을 받는다": "Saves 1.5 s after you stop typing. Asks first if the file changed on disk",
    "사용자 지정 명령": "Custom command", "'다른 앱으로 열기' 에 더할 명령. 비우면 안 보인다. {path} 자리에 경로, 없으면 맨 뒤. 공백 든 경로는 따옴표로 묶는다": "An extra command for 'Open with'. Hidden when empty. The path goes where {path} is, or at the end. Quote paths that contain spaces",
    "최근 쓴 앱으로 열기": "Open in the last used app", "다른 앱 고르기…": "Choose another app…", "시스템 기본 앱": "System default app", "기본": "default", "앱 찾기 — Enter 로 '{name}' 열기": "Find an app — Enter opens '{name}'",
    "앱을 찾는 중…": "Looking for apps…", "일치하는 앱이 없습니다": "No matching app", "앱을 찾지 못했습니다": "No apps found", "앱을 찾을 수 없음 — 지워졌을 수 있다": "App not found — it may have been removed", "앱을 여는 데 너무 오래 걸림": "The app took too long to open",
    "브라우저 명령": "Browser command", "'브라우저' 버튼·웹 링크. 비우면 시스템 기본 앱. 예: google-chrome --new-window": "'Browser' button and web links. Empty = system default app. e.g. google-chrome --new-window",
    "폴더 열기 명령": "Folder command", "'폴더 열기' 버튼. 비우면 시스템 파일 관리자(macOS·Windows 는 그 파일을 골라 둔다). 예: nautilus": "'Open folder' button. Empty = system file manager (selects the file on macOS and Windows). e.g. nautilus",
    "테마": "Theme", "시스템 설정 따르기": "Follow system", "밝게": "Light", "어둡게": "Dark",
    "언어": "Language", "시스템 언어 따르기": "Follow system language",
    "켜기/끄기": "On/off", "줄이기": "Decrease", "늘리기": "Increase", "이름": "Name", "켬": "On", "경로": "Path",
    "위로": "Move up", "아래로": "Move down", "빼기": "Remove", "폴더 추가…": "Add folder…", "기본 폴더 추가": "Add default folder", "Tab: 문서 제목에서 뽑은 이름 — {n}": "Tab: name from the document title — {n}",
    "설정 파일: {p}": "Settings file: {p}", "모두 기본값으로": "Reset all", "기본값으로 되돌렸습니다": "Settings reset to defaults",
    // 상태바
    "📁 문서 폴더 {n}개": "📁 {n} document folders", "\n— 설정 탭(Ctrl+,)에서 바꾼다": "\n— change in Settings (Ctrl+,)",
    "문서 폴더 — 설정 탭(Ctrl+,)에서 바꾼다": "Document folder — change in Settings (Ctrl+,)",
    "문서 {n}개 ({parts})": "{n} documents ({parts})", " · 검색 결과 {n}": " · {n} results", " · 마지막 변경 {t}": " · last change {t}",
    "탭 {n}": "{n} tabs", " · 저장 안 됨 {n}": " · {n} unsaved", "설정 — 바꾸면 바로 저장됩니다": "Settings — changes are saved immediately",
    "배율 {p}%": "Zoom {p}%", " · 편집 중(수정됨)": " · editing (modified)", " · 편집 중": " · editing", " · 디스크에서 바뀜": " · changed on disk", " · 삭제됨": " · deleted",
    "수정 {d}": "modified {d}", "메모리 {m}": "Memory {m}", "앱 메모리": "App memory",
    "앱 메모리 (PSS — 공유 메모리를 나눠 센 값, 5 초마다)": "App memory (PSS — shared memory split among processes, every 5 s)",
    "클릭: 지금 다시 재기": "Click: measure now", "앱": "App", "화면(문서)": "Renderer (documents)", "네트워크": "Network",
    "실시간 감시 중": "Watching live", "감시 시작 중": "Starting watcher", "감시 안 됨": "Not watching", "감시 확인 중": "Checking watcher",
    "문서 폴더의 HTML·MD 변화를 감시해 목록을 바로 갱신": "Watches the document folders and updates the list on change",
    "'{title}' 이(가) 디스크에서 바뀌었습니다 — 저장하면 덮어씁니다": "'{title}' changed on disk — saving will overwrite it",
    // 탭 메뉴·본문 메뉴
    "다른 탭 모두 닫기": "Close other tabs", "왼쪽 탭 모두 닫기": "Close tabs to the left", "오른쪽 탭 모두 닫기": "Close tabs to the right",
    "저장된 탭 모두 닫기": "Close saved tabs", "모든 탭 닫기": "Close all tabs", "닫은 탭 다시 열기": "Reopen closed tab",
    "보기로 전환": "Switch to view", "다시 불러오기": "Reload", "경로 복사": "Copy path", "파일 이름 복사": "Copy file name",
    "목록에서 보기": "Show in list", "담긴 폴더 열기": "Open containing folder", 
    "기본 브라우저로 열기": "Open in default browser", "왼쪽으로 옮기기": "Move left", "오른쪽으로 옮기기": "Move right",
    "경로 복사됨": "Path copied", "파일 이름 복사됨": "File name copied", "복사됨": "Copied",
    "링크 문서를 새 탭으로 열기": "Open linked document in new tab", "링크를 브라우저로 열기": "Open link in browser",
    "링크 주소 복사": "Copy link address", "링크 주소 복사됨": "Link address copied",
    "그림을 새 탭으로 열기": "Open image in new tab", "그림 경로 복사": "Copy image path", "그림 경로 복사됨": "Image path copied",
    "원본 크기 / 화면 맞춤": "Actual size / fit", "복사": "Copy", "모두 선택": "Select all",
    "잘라내기": "Cut", "붙여넣기": "Paste", "삭제": "Delete", "서식": "Format",
    "클립보드를 읽을 수 없습니다 — Ctrl+V 로 붙여 넣으세요": "Cannot read the clipboard — paste with Ctrl+V", "클립보드에 글이 없습니다 — 그림은 Ctrl+V 로 붙여 넣으세요": "No text on the clipboard — paste images with Ctrl+V",
    "'{s}' 문서에서 찾기": "Find '{s}' in document", "'{s}' 목록에서 검색": "Search list for '{s}'", "'{s}' 웹에서 검색": "Search the web for '{s}'", "문서에서 찾기": "Find in document",
    "확대": "Zoom in", "축소": "Zoom out", "원래 크기": "Actual size",
    // 메뉴바
    "파일": "File", "도움말": "Help", "문서": "Document", "도구": "Tools",
    "새 문서…": "New document…", "설정…": "Settings…", "목록 다시 읽기": "Rescan list", "탭 닫기": "Close tab", "끝내기": "Quit",
    "목록 검색": "Search list", "다음 찾기": "Find next", "이전 찾기": "Find previous", "문서 경로 복사": "Copy document path",
    "목록 보이기/숨기기": "Show/hide list", "열린 탭 목록…": "Open tabs…", "다음 탭": "Next tab", "이전 탭": "Previous tab",
    "편집 / 보기 전환": "Toggle edit / view", "문서 다시 불러오기": "Reload document", "단축키": "Keyboard shortcuts", "LetsView 정보": "About LetsView",
    "PDF로 내보내기…": "Export as PDF…", "PDF로 내보내기": "Export as PDF", "종이에 맞춤": "Fit to paper", "화면 그대로": "As on screen", "저장 위치 고르기…": "Choose where to save…",
    "지금 화면 폭({w} px) 그대로 긴 한 장으로 — 쪽 나눔 없이 화면을 위에서 아래로 옮깁니다. 글자 크기도 화면과 같습니다(인쇄용은 '종이에 맞춤')": "One long page at the current screen width ({w} px) — the screen top to bottom with no page breaks, same text size (use 'Fit to paper' for printing)",
    "A4 폭에 맞춰 다시 배치합니다 — 글자 크기 그대로, 긴 코드 줄은 접습니다": "Re-lays out to A4 width — same text size; long code lines wrap", "PDF로 내보낼 수 있는 문서가 아닙니다": "This document cannot be exported as PDF", "PDF로 내보내는 중입니다": "Already exporting a PDF",
    "PDF로 내보내는 중…": "Exporting PDF…", "PDF로 저장했습니다: {p}": "Saved as PDF: {p}", "PDF로 내보내지 못했습니다: {e}": "Could not export PDF: {e}",
    "목록을 다시 읽었습니다": "List rescanned", "문서 폴더: {p}": "Document folders: {p}",
    "문서 폴더 밖이거나 목록에 넣지 않는 파일이라 열 수 없습니다: {p}": "Cannot open — outside the document folders or not a listed format: {p}",
    "Let's view — 문서 폴더의 HTML·Markdown 문서를 찾고 보고 고치는 앱.": "Let's view — find, view and edit the HTML and Markdown documents in your folders.",
 "웹뷰 {e}": "Webview {e}", "엔진 우회: {t}": "engine workarounds: {t}", "'{q}' 첫 일치 {p}쪽으로 열었습니다": "Opened at the first match of '{q}' (page {p})",
    // 단축키 표(F1)
    "들여쓰기 (공백)": "Indent (spaces)", "고른 글자를 코드로 감싸기 (Markdown)": "Wrap the selection as code (Markdown)",
    "목록 검색 (입력칸 밖에서)": "Search the list (outside input boxes)", "(검색창에서) 첫 결과 열기": "(In the search box) open the first result",
    "검색어 지우기 · 찾기 막대·팔레트·메뉴 닫기": "Clear the search · close the find bar, palette or menu", "메뉴바 열기(방향키로 이동)": "Open the menu bar (arrow keys to move)",
    "가운데 클릭": "Middle click", "탭 넘기기": "Switch tabs", "탭 막대 위 마우스 휠": "Mouse wheel over the tab bar",
    "탭·목록·문서 메뉴": "Tab, list and document menus", "오른쪽 클릭": "Right click", "편집기": "Editor", "그 밖": "Other",
  };
  // 백엔드 메시지 틀 — {x} 는 아무 글자
  const MSG_EN = {
    "태그로 쓸 수 없음: {t}": "Cannot be used as a tag: {t}", "태그를 쓸 수 없음: {e}": "Tags are unavailable: {e}",
    "업데이트 확인…": "Check for updates…", "업데이트를 확인하는 중…": "Checking for updates…", "지금이 최신 버전입니다": "You have the latest version", "새 버전 {v}": "New version {v}", "업데이트": "Update", "나중에": "Later", "받는 곳 열기": "Open download page",
    "이 설치본은 앱 안에서 업데이트할 수 없습니다. 받는 곳에서 새 설치 파일을 받거나 설치한 방법으로 다시 설치하세요.": "This copy cannot update itself. Download the new installer, or reinstall it the way you installed it.",
    "저장하지 않은 문서 {n}개가 있습니다 — 먼저 저장하세요": "{n} unsaved document(s) — save them first", "내려받는 중…": "Downloading…", "내려받는 중… {a} / {b}": "Downloading… {a} / {b}", "설치하는 중… 관리자 비밀번호를 물을 수 있습니다": "Installing… you may be asked for an administrator password",
    "설치했습니다. 다시 켜면 새 버전입니다.": "Installed. Restart to use the new version.", "지금 다시 켜기": "Restart now",
    "새 버전 확인": "Check for new versions", "켤 때와 하루에 한 번 GitHub 에서 새 버전이 있는지 보고 상태바에 알린다. 설치는 누를 때만 한다": "Looks for a new version on GitHub at startup and once a day, and shows it in the status bar. Nothing is installed until you click",
    "업데이트 정보를 찾을 수 없음": "Update information not found", "업데이트를 확인하지 못함: {e}": "Could not check for updates: {e}", "이 설치본은 앱 안에서 업데이트할 수 없음": "This copy cannot update itself", "먼저 업데이트를 확인해야 함": "Check for updates first",
    "서명이 맞지 않아 설치하지 않음: {e}": "Not installed because the signature does not match: {e}", "내려받지 못함: {e}": "Download failed: {e}", "설치를 취소함": "Installation cancelled", "관리자 권한을 받지 못해 설치하지 못함": "Not installed: no administrator permission", "설치하지 못함: {e}": "Installation failed: {e}",
    "변경 이력": "Version history", "문서 열기": "Open document", "이력: {n}": "History: {n}", "변경 이력 — {p}": "Version history — {p}", "문서가 지워졌거나 옮겨졌습니다": "The document was deleted or moved", "변경 이력…": "Version history…", "지금과 비교": "Compare with now", "바로 전과 비교": "Compare with previous", "이 문서의 이력 지우기…": "Delete this document's history…", "이 내용으로 되돌리기": "Restore this version",
    "처음 기록": "First seen", "다른 프로그램": "Another program", "되돌림": "Restored", "지금": "Now", "{n}자": "{n} chars", "되돌렸습니다": "Restored", "지우기": "Delete",
    "변경 이력은 Markdown·HTML 문서에만 남습니다": "Version history is kept for Markdown and HTML documents only", "저장하지 않은 내용이 있습니다 — 먼저 저장하세요": "There are unsaved changes — save first",
    "초록 = 그 뒤에 더한 줄 · 빨강 = 그 뒤에 없앤 줄": "Green = added since · Red = removed since", "초록 = 이때 더한 줄 · 빨강 = 이때 없앤 줄": "Green = added in this version · Red = removed in this version",
    "너무 길어 여기까지만 보입니다": "Too long — only this much is shown", "지금 내용입니다 — 왼쪽에서 지난 기록을 고르세요": "This is the current version — pick an earlier one on the left", "다른 줄이 없습니다": "No differing lines", "남긴 이력이 없습니다": "No history yet",
    "이력 남기기가 꺼져 있습니다(설정 › 편집)": "history is turned off (Settings › Editing)", "5 MB 가 넘는 문서는 이력을 남기지 않습니다": "documents over 5 MB are not recorded",
    "'{name}' 을(를) {t} 의 내용으로 되돌릴까요? 지금 내용도 이력에 남으므로 다시 돌아올 수 있습니다.": "Restore '{name}' to its version from {t}? The current version stays in the history, so you can come back to it.",
    "'{name}' 의 지난 내용을 모두 지울까요? 문서는 그대로이고, 지운 이력은 되살릴 수 없습니다.": "Delete all past versions of '{name}'? The document itself is not touched. Deleted history cannot be recovered.",
    "변경 이력 남기기": "Keep version history", "Markdown·HTML 문서의 지난 내용을 이 PC 에 남겨 비교하고 되돌린다(문서마다 최대 50개, 오래된 것은 하루에 하나). 끄면 새로 남기지 않는다": "Keep past versions of Markdown and HTML documents on this PC to compare and restore (up to 50 per document, one per day for older ones). When off, nothing new is recorded",
    "변경 이력을 쓸 수 없음: {e}": "Version history is unavailable: {e}", "그 기록이 없음 — 정리되었을 수 있다": "That version is gone — it may have been cleaned up", "지금 내용을 이력에 남기지 못해 되돌리지 않았음": "Not restored: the current version could not be saved to the history",
    "파일 정보": "File info", "계산 중…": "Calculating…", "해시 복사됨": "Hash copied", "파일 정보…": "File info…", "HTML 문서": "HTML document", "Markdown 문서": "Markdown document", "PDF 문서": "PDF document", "그림 파일": "Image",
    "제목": "Title", "위치": "Location", "실제 파일": "Actual file", "크기": "Size", "수정한 때": "Modified", "쓰기": "Writing", "읽기 전용": "Read-only", "가능": "Allowed",
    "쪽수": "Pages", "그림 크기": "Dimensions", "글자 수": "Characters", "낱말 수": "Words", "딸린 그림": "Attached images", "{n}바이트": "{n} bytes", "{a}자 (공백 빼고 {b}자)": "{a} ({b} without spaces)",
    "{name} — 파일 {n}개 · {s}": "{name} — {n} files · {s}", "저장하지 않은 내용은 빠져 있습니다 — 저장된 파일 기준": "Unsaved changes are not included — based on the saved file",
    "태그: {e}": "Tags: {e}", "서버의 태그 파일을 읽을 수 없음: {e}": "Cannot read the tag file on the server: {e}",
    "서버의 태그 파일이 다른 버전의 LetsView 것": "The tag file on the server belongs to another version of LetsView",
    "다른 PC 가 태그를 계속 바꾸는 중 — 다음 동기화에서 다시": "Another PC keeps changing tags — will retry at the next sync",
    "더 새 버전의 LetsView 가 쓰던 태그 DB": "The tag database belongs to a newer version of LetsView",
    "설정 '{k}' 값이 범위를 벗어남: {n}": "Setting '{k}' is out of range: {n}", "설정 '{k}' 값이 너무 김": "Setting '{k}' is too long",
    "설정 '{k}' 값이 형식({t})에 맞지 않음: {v}": "Setting '{k}' has the wrong type ({t}): {v}", "설정 '{k}' 에 없는 선택지: {v}": "Setting '{k}' has no option {v}",
    "설정 '{k}' 은 절대 경로여야 함: {v}": "Setting '{k}' must be an absolute path: {v}", "설정 '{k}' 에 제어 문자가 있음": "Setting '{k}' contains control characters",
    "모르는 설정: {k}": "Unknown setting: {k}",
    "PDF 내보내기는 아직 리눅스에서만 됩니다": "PDF export is only available on Linux for now", "PDF 내보내기 시간 초과": "PDF export timed out",
    "PDF 문서는 내보낼 것이 없음": "A PDF document needs no export", "원본 문서 위에 저장할 수 없음": "Cannot save over the source document",
    "양식 항목 '{k}' 값이 범위를 벗어남: {n}": "Field '{k}' is out of range: {n}", "양식 항목 '{k}' 값이 너무 김": "Field '{k}' is too long",
    "양식 항목 '{k}' 값이 형식({t})에 맞지 않음: {v}": "Field '{k}' has the wrong type ({t}): {v}", "양식 항목 '{k}' 에 없는 선택지: {v}": "Field '{k}' has no option {v}",
    "양식 항목 '{k}' 은 절대 경로여야 함: {v}": "Field '{k}' must be an absolute path: {v}", "열려 있지 않은 양식": "That form is not open",
    "플러그인이 실행 중이 아님": "The plugin is not running",
    "설정 형식 오류": "Invalid settings format", "모르는 설정: {k}": "Unknown setting: {k}", "값 형식 오류: {e}": "Invalid value: {e}",
    "문서 폴더 {p}: {e}": "Document folder {p}: {e}", "폴더가 아님: {p}": "Not a folder: {p}", "같은 폴더가 두 번 있음: {p}": "Same folder listed twice: {p}",
    "폴더 이름이 겹침: {n}": "Duplicate folder name: {n}", "문서 폴더가 하나는 있어야 함": "At least one document folder is required",
    "{w} 값이 범위를 벗어남": "{w} is out of range", "최대 크기(1–500 MB)": "Max size (1–500 MB)", "PDF 최대 크기(1–2000 MB)": "Max PDF size (1–2000 MB)",
    "목록에 넣을 형식을 하나 이상 고르세요": "Choose at least one format to list", "정렬": "Order", "화면 테마": "Theme", "언어": "Language",
    "편집기 글꼴 크기(9–32)": "Editor font size (9–32)", "탭 크기(1–8)": "Tab size (1–8)", "탭 개수 상한(0–200)": "Tab limit (0–200)",
    "목록 글꼴 크기(10–24)": "List font size (10–24)", "본문 글꼴 크기(10–32)": "Document font size (10–32)",
    "{w} 이름에 쓸 수 없는 글자가 있음": "{w} name has characters that can't be used", "목록 글꼴": "List font", "본문 글꼴": "Document font",
    "{n} 명령이 비어 있음": "{n} command is empty", "브라우저": "Browser", "폴더": "Folder", "{n}쪽": "{n} pages",
    "문서 폴더 밖 파일": "File outside the document folders", "편집할 수 있는 형식이 아님(.md·.html·.txt)": "Not an editable format (.md, .html, .txt)",
    "파일 이름이 올바르지 않음": "Invalid file name", "폴더 경로에 .. 나 절대 경로는 쓸 수 없음": "Folder paths cannot use .. or be absolute",
    "켜 둔 문서 폴더에 없음: {r}": "Not among the enabled document folders: {r}", "이미 있음: {p}": "Already exists: {p}", "그림 폴더가 이미 있음: {p}": "Image folder already exists: {p}", "그림 폴더 이름을 바꾸지 못함: {e}": "Could not rename the image folder: {e}", "그림 폴더는 옮겼으나 문서 속 경로를 고치지 못함: {p}": "Moved the image folder but could not update the image paths in: {p}", "그림 파일만 넣을 수 있음(png·jpg·gif·svg·webp): {n}": "Only image files can be inserted (png·jpg·gif·svg·webp): {n}", "문서 폴더 밖": "Outside the document folders",
    "명령이 비어 있음": "Command is empty", "서버 주소는 http:// 또는 https:// 로 시작해야 함": "The server address must start with http:// or https://",
    "동기화 사용자 이름이 비어 있음": "The sync user name is empty", "동기화 주기(0–1440분)": "Sync interval (0–1440 min)", "동기화 범위": "Sync scope", "동기화 파일 크기 상한(1–2000 MB)": "Sync file size limit (1–2000 MB)", "저장된 비밀번호가 없음": "No saved password",
    "이 문서 폴더는 동기화를 쓰지 않음": "This document folder has no sync set up", "서버 인증 실패(사용자·비밀번호 확인)": "Server authentication failed (check user and password)",
    "서버 응답 {c}": "Server responded {c}", "서버에 연결하지 못함: {e}": "Could not connect to the server: {e}", "키링에 저장하지 못함: {e}": "Could not save to the keyring: {e}",
    "서버 목록 응답이 207 이 아님: {c}": "Unexpected server listing response: {c}", "휴지통으로 옮기지 못함: {e}": "Could not move to Trash: {e}", "파일이 없음: {p}": "File not found: {p}", "파일이 아님: {p}": "Not a file: {p}", "열 수 없는 형식(HTML·Markdown·PDF·이미지만): {n}": "Can't open this format (HTML, Markdown, PDF and images only): {n}", "모르는 열기 방식: {h}": "Unknown open method: {h}", "http(s) 주소만 열 수 있음: {u}": "Only http(s) addresses can be opened: {u}",
  };
  Object.assign(MSG_EN, {
    // 플러그인 호스트(src-tauri/src/plugin)
    "플러그인 없음: {id}": "Plugin not found: {id}", "꺼진 플러그인: {id}": "Plugin is turned off: {id}", "플러그인이 끝났습니다": "The plugin exited",
    "비정상 종료(코드 {c})": "Exited unexpectedly (code {c})", "비정상 종료(신호)": "Exited unexpectedly (signal)",
    "{n}회 비정상 종료(코드 {c})": "Exited unexpectedly {n} times (code {c})", "{n}회 비정상 종료(신호)": "Exited unexpectedly {n} times (signal)",
    "플러그인이 잇달아 비정상 종료해 이번 실행 동안 멈춤: {e}": "Stopped for this session after repeated crashes: {e}",
    "플러그인 응답 없음({ms} ms): {m}": "No response from the plugin ({ms} ms): {m}", "초기화 실패: {e}": "Initialization failed: {e}",
    "플러그인을 실행하지 못함({p}): {e}": "Could not start the plugin ({p}): {e}",
    "같은 이름이 이미 있음: {n}": "Something with the same name already exists: {n}", "폴더를 고르지 않음": "No folder chosen",
    "공유할 수 있는 문서가 아님: {n}": "This document can't be shared: {n}",
    // LocalSend 플러그인
    "그 기기를 찾을 수 없음 — 목록을 다시 보세요": "Device not found — check the list again", "LocalSend 를 시작하지 못함: {e}": "Could not start LocalSend: {e}",
    "받는 쪽이 PIN 을 요구함(아직 지원하지 않음)": "The receiver requires a PIN (not supported yet)", "받는 쪽이 다른 전송을 처리하는 중": "The receiver is busy with another transfer",
    "받는 쪽이 요청을 너무 많이 받음 — 잠시 뒤 다시": "The receiver got too many requests — try again shortly", "받는 쪽 응답 {c}": "The receiver responded {c}",
    "보내지 못함: {e}": "Could not send: {e}", "{f} 를 보내지 못함: {e}": "Could not send {f}: {e}", "받는 쪽이 취소했습니다": "The receiver cancelled", "연결할 주소가 없음": "No address to connect to", "{id} 는 share 를 제공하지 않거나 꺼져 있음": "{id} does not provide sharing or is turned off",
    "{id} 는 받기를 지원하지 않거나 꺼져 있음": "{id} does not support receiving or is turned off", "받을 폴더를 만들지 못함({p}): {e}": "Could not create the receive folder ({p}): {e}",
    "{f} 를 읽지 못함: {e}": "Could not read {f}: {e}", "{f} 형식 오류: {e}": "Invalid {f}: {e}",
    "이 OS({o}) 용 실행 파일이 없음": "No executable for this OS ({o})", "실행 파일이 없음: {p}": "Executable not found: {p}", "실행 권한이 없음: {p}": "Not executable: {p}",
    "지원하지 않는 플러그인 API 판: {a}(이 앱은 {b})": "Unsupported plugin API version: {a} (this app uses {b})", "폴더 이름({a})과 id({b})가 다름": "Folder name ({a}) and id ({b}) differ",
  });
  const DICT = { en: EN };
  const MSGS = { en: MSG_EN };

  let lang = "ko";
  const fill = (s, vars) => (vars ? s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? vars[k] : m)) : s);
  function t(ko, vars) {
    const d = DICT[lang];
    return fill((d && d[ko]) ?? ko, vars);
  }
  // 백엔드 메시지(한국어 원문)를 틀에 맞춰 번역. 틀 안의 {x} 자리 값도 다시 번역해 본다(예: "{w} 값이 범위를 벗어남")
  const reCache = new Map();
  function tMsg(s) {
    const m = MSGS[lang];
    if (!m || s == null) return s;
    s = String(s);
    if (m[s]) return m[s];
    for (const [ko, en] of Object.entries(m)) {
      if (!ko.includes("{")) continue;
      let re = reCache.get(ko);
      if (!re) {
        const names = [];
        const src = ko.replace(/[.*+?^$()|[\]\\]/g, "\\$&").replace(/\\?\{(\w+)\\?\}/g, (x, n) => { names.push(n); return "([\\s\\S]+?)"; });
        re = { rx: new RegExp("^" + src + "$"), names };
        reCache.set(ko, re);
      }
      const hit = re.rx.exec(s);
      if (hit) return fill(en, Object.fromEntries(re.names.map((n, i) => [n, m[hit[i + 1]] ?? hit[i + 1]])));
    }
    return s;
  }
  // 정적 화면(index.html) — 처음 본 원문을 기억해 두고 언어가 바뀌면 바꿔 끼운다
  const orig = new WeakMap();
  const ATTRS = ["title", "placeholder"];
  function applyStatic(root = document.body) {
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    for (let n = walk.currentNode; n; n = walk.nextNode()) {
      if (n.nodeType === 1) {
        if (n.closest?.("[data-noi18n],[data-cmd],#list,#tabs,#tlitems,.settings,#menupop,#ctxpop,.ddpop,#menubar")) continue; // data-cmd 툴팁은 app.js(applyCmdTips)
        let o = orig.get(n);
        if (!o) { o = {}; for (const a of ATTRS) if (n.hasAttribute(a)) o[a] = n.getAttribute(a); orig.set(n, o); }
        for (const a of ATTRS) if (o[a] != null && /[가-힣]/.test(o[a])) n.setAttribute(a, t(o[a]));
      } else {
        const p = n.parentElement;
        if (!p || p.closest("script,style,[data-noi18n],#list,#tabs,#tlitems,.settings,#menupop,#ctxpop,.ddpop,#menubar,#status,#ptitle,#count,#fcount,#ttl,#toast,#about-path,#about-ver")) continue;
        let o = orig.get(n);
        if (o == null) { o = n.nodeValue; orig.set(n, o); }
        if (!/[가-힣]/.test(o)) continue;
        const m = /^(\s*)([\s\S]*?)(\s*)$/.exec(o);
        n.nodeValue = m[1] + t(m[2]) + m[3];
      }
    }
  }
  function resolve(pref) {
    if (pref === "ko" || pref === "en") return pref;
    return /^ko\b/i.test(navigator.language || "") ? "ko" : "en"; // 시스템 언어 — 지원 안 하는 언어면 영어
  }
  // 바뀌었으면 true
  function setLang(pref) {
    const next = resolve(pref || "ko");
    const changed = next !== lang;
    lang = next;
    document.documentElement.lang = lang;
    return changed;
  }
  const locale = () => (lang === "ko" ? "ko-KR" : "en-US");
  // 원문과 모든 언어의 번역 — 설정 검색이 지금 언어와 상관없이 어느 말로 쳐도 찾게
  const all = (ko) => [ko, ...Object.values(DICT).map((d) => d[ko]).filter(Boolean)];
  return { t, tMsg, all, applyStatic, setLang, locale, get lang() { return lang; } };
})();
// app.js 는 t 를 탭 변수로 많이 써서 번역 함수는 tx
export const tx = (ko, vars) => I18N.t(ko, vars);
export const tMsg = (s) => I18N.tMsg(s);
