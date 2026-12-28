# LetsView

**Let's view** — a small desktop app to find, view and edit the HTML and Markdown documents in your folders.

[한국어](README.ko.md)

If you keep reports, notes and generated HTML pages in a few folders, LetsView gives them one window: a searchable list on the left, documents in tabs on the right, and the list updates itself when files change.

![LetsView — content search in the list, documents in tabs](docs/screenshot.png)

## Features

- **List and search** — every HTML, Markdown, PDF and image file in your document folders, searched by title, path and **full content** (all words must match). Show it as a flat list or as **folders** you can collapse (the button above the list).
- **Drag and drop** — drop files on the window to open them as tabs (also outside your document folders); drop a folder to add it as a document folder; drop images while editing to insert them.
- **Tabs** — a single click opens a preview tab (italic, reused by the next single click), a double-click keeps it open; right-click a tab for close/reopen/move/copy-path, reopen closed tabs with Ctrl+Shift+T, and restore last session's tabs on startup.
- **Mermaid charts and math** — ` ```mermaid ` blocks are drawn as diagrams (flowchart, sequence, Gantt, pie…) and `$…$` / `$$…$$` as formulas with KaTeX, in the viewer and the edit preview, offline. Write `\$` for a literal dollar sign next to another `$`.
- **Code highlighting** — fenced code blocks with a language (`bash`, `python`, `cpp`, `json`… 36 common languages) are colored, with a copy button; guessing the language of unlabeled blocks can be turned on in Settings.
- **Find in document** — Ctrl+F with highlights; each tab keeps its own search.
- **Edit** — edit Markdown and HTML with a live preview and a formatting toolbar (bold, headings, lists, links, tables… plus undo/redo), create new documents, conflict check when the file changed on disk.
- **Live updates** — folders are watched; open documents reload when they change.
- **Several document folders**, exclude patterns, size limits and list order — all in a Settings tab that applies changes immediately.
- **Tags** — tag documents, PDFs and images (Ctrl+Shift+G or right-click), then filter with `#tag` in the search box or by clicking a tag in the list or below the document title. Files are not modified. Tags written in Markdown front matter (`tags:`) or HTML `<meta name="keywords">` are shown too. Tags follow a file renamed or moved outside the app as long as its content is unchanged. They live in this PC's data folder (`tags.sqlite3`, with a copy in `tags.json`); for folders with WebDAV sync on, tags are also merged with your other PCs through `.letsview-tags.json` on the server — for each tag, the most recent change wins.
- **Version history** — past versions of Markdown and HTML documents are kept on this PC, including changes made by other programs and by sync; compare line by line and restore (`history.sqlite3`, never synced, can be turned off).
- **Open with** any installed app that fits the document (detected on Linux and Windows), the default browser or the file manager.
- **Export as PDF** — Markdown, HTML and images to A4 PDF (Ctrl+P, File menu or right-click in a document), with the same look as the viewer including Mermaid, math and code highlighting. Pick the layout when exporting — **Fit to paper** (re-laid out to A4 width, long code lines wrap) or **As on screen** (one long page at the current screen width with no page breaks and the same text size; the last choice is remembered). Linux only for now.
- **File actions** — right-click a document in the list to open, edit, copy its path, rename (F2), move it to the Trash (Delete) or create a new document next to it.
- **Links in documents** — web and mail links open in the default browser or mail app; links to other documents (Markdown, HTML, PDF, images) open as LetsView tabs (`doc.md#section` jumps to that section). Ctrl+click or middle-click opens a tab in the background; hovering a link shows its target at the bottom left.
- **Platform layer** — everything that touches the OS or external programs (paths, opening files, helper tools, fonts, memory, window) lives in `src-tauri/src/platform/`. See [docs/platform.md](docs/platform.md) (Korean).
- **Same look on every platform** — the title bar, menus, buttons and other controls are drawn by the app, with light and dark themes.
- **Korean and English** UI (or follow the system language).
- **WebDAV sync** — two-way sync of a document folder with a WebDAV server (Nextcloud, NAS…). Nothing is overwritten: if a file changed on both sides, the server version is kept as a `(충돌 …)` copy next to yours; deletions go to the Trash; large deletions ask first. The password is kept in the system keyring.
- **Single instance** — opening a file again (e.g. from the file manager) adds a tab to the running window.
- Remembers window size, position and maximized state; shows the app's memory use in the status bar.

## Requirements

LetsView is built with [Tauri v2](https://tauri.app) (Rust + system WebView).
It has been developed and tested on **Linux (Ubuntu 22.04, GNOME on X11)**. Windows and macOS builds are not tested yet.

- Rust (stable) and Cargo
- WebKitGTK 4.1 and the usual Tauri build dependencies — see [Tauri prerequisites](https://tauri.app/start/prerequisites/)
  ```sh
  sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
  ```
- Optional: `poppler-utils` (`pdftotext`) for PDF content search. PDF titles and page counts are read by the app itself
- For `install.sh`: Python 3 with Pillow (to resize the icon)

## Install from a release (Ubuntu / Debian)

Download `LetsView_<version>_amd64.deb` from [Releases](https://github.com/letsview/letsview/releases) and:

```sh
sudo apt install ./LetsView_0.3.0_amd64.deb   # pulls in webkit2gtk / gtk3; poppler-utils is recommended (PDF content search)
```

It installs `/usr/bin/letsview` and the **LetsView** desktop entry. Remove it with `sudo apt remove lets-view`.

## Build and install

```sh
git clone https://github.com/letsview/letsview.git
cd letsview
./install.sh
```

`install.sh` builds a release binary and installs it for the current user (no sudo):

- `~/.local/bin/letsview`
- an icon and a desktop entry, so **LetsView** shows up in the app list and can open `.html` / `.md` files

To build the `.deb` yourself: `cargo install tauri-cli --version '^2' --locked`, then `cargo tauri build --bundles deb` → `src-tauri/target/release/bundle/deb/`.
To only build: `cd src-tauri && cargo build --release` → `src-tauri/target/release/letsview`.
To run the tests: `cd src-tauri && cargo test`.
WebDAV sync tests run against a local server in Docker:

```sh
./tests/webdav/run.sh            # Apache + mod_dav on 127.0.0.1:18080 (test user lvtest / lvpass)
cd src-tauri && LETSVIEW_WEBDAV_TEST="http://127.0.0.1:18080/dav|lvtest|lvpass" cargo test sync::
./tests/webdav/run.sh stop
```

## Usage

```sh
letsview                 # open the window
letsview path/to/doc.md  # open a document (adds a tab if LetsView is already running)
```

The default document folder is your Documents folder (on Linux the XDG user folder, e.g. `~/Documents`; created if missing). If the default folder of earlier versions already exists, it is kept. Add, remove or reorder folders in **Settings** (Ctrl+,).

| Keys | Action |
|---|---|
| Ctrl+K or `/` | Search the list (title, path, content) |
| Ctrl+F · F3 / Shift+F3 | Find in the open document · next / previous |
| Ctrl+W · Ctrl+Shift+W · Ctrl+Shift+T | Close tab · close all · reopen closed tab |
| Ctrl+PgDn / Ctrl+PgUp | Next / previous tab |
| Ctrl+Shift+A | List of open tabs |
| Ctrl+E · Ctrl+S | Toggle edit / view · save |
| Ctrl+N | Start a new document right away (name and place later with F2; discarded if closed untouched) |
| Ctrl+Shift+N | New document — choose name and place first |
| F2 | Rename · name and place for a just-started document |
| Ctrl+R · F5 | Reload document · rescan list |
| Ctrl+Shift+H | Version history (temporary tab) |
| Alt+Enter | File info (size, modified time, character count, SHA-256…) |
| Ctrl+Shift+O / E / B | Open folder · last used app · browser |
| Ctrl+= / Ctrl+- / Ctrl+0 | Zoom in / out / reset |
| Alt or F10 | Menu bar |
| F1 | All shortcuts |

## Making a release

```sh
./release.sh 0.6             # or 0.6.1; add --dry-run to only look
```

Run it on `master`. It runs the unit tests and opens a draft of the release notes (commit subjects since the last release) in your editor. After you save it and confirm, it creates the version commit and tag and pushes them. Nothing is changed before you confirm. The app version lives only in `src-tauri/Cargo.toml`.

When a `v*` tag arrives, GitHub Actions (`release.yml`) builds the Linux deb and the Windows installer and attaches them to a release with their `.sha256`. **Run workflow** (manual run) builds and tests only and keeps the installers as workflow artifacts.

The app reads `latest.json` from the latest release to tell you about a new version (Help › Check for updates…). Installers are only installed if their signature matches. Create the signing key with `npx tauri signer generate -w <file>` and store it in the repository secret `TAURI_SIGNING_PRIVATE_KEY`; the public key is in `src-tauri/tauri.conf.json`. **If you lose the private key, installed apps can no longer be updated**, so keep a backup.

Every push to `master` runs the unit tests on Linux and Windows (`ci.yml`). The same tests locally: `./tests/run.sh`

## Sync

In **Settings → Document folder**, press **Sync…** on a folder and enter the server folder address, user and password (an app password is recommended), then pick an interval or sync manually from the status bar or **File → Sync now**. By default only the documents and the web files their HTML uses (CSS, JS, fonts) are synced; the same dialog can switch a folder to **documents + formats you list** (e.g. `json, csv`) or **the entire folder** (exclude patterns and a per-file size limit, 50 MB by default, still apply). Narrowing the scope never deletes anything. Each folder remembers the last synced state in `~/.local/share/letsview/sync/`.

## Where things are stored

| What | Where (Linux) |
|---|---|
| Settings | `~/.config/letsview/config.json` |
| Window position | `~/.config/letsview/window.json` |
| Window size, maximized state | `~/.config/com.makers.letsview/` |
| Open tabs (WebView storage) | `~/.local/share/com.makers.letsview/` |

Set `LETSVIEW_MULTI=1` to start a second, independent instance (useful for testing with a different `XDG_CONFIG_HOME`).

## Project layout

```
ui/              front end (plain HTML/CSS/JS ES modules, no bundler)
  index.html     layout and styles — loads only the entry point app.js
  app.js         list, tabs, editor, settings, status bar, command registry (menus, shortcuts, palette)
  menu.js        menu component (menu bar, context menus, submenus)
  keys.js        shortcut tables and key handling
  controls.js    shared controls (dropdowns, suggestions, number steppers, forms)
  format.js      editor formatting tools and undo history
  share.js       share dialog · plugins.js plugin bridge · pluginform.js plugin forms
  path.js        paths and document URLs · webview.js webview engine quirks
  util.js        small shared helpers ($, invoke, esc, toast, …)
  i18n.js        translations (Korean source text → English)
src-tauri/       Rust back end (scanning, search index (index/, SQLite — index.sqlite3 in the data folder, safe to delete), tags (tags/), file watching, rdoc:// protocol)
install.sh       build and per-user install
```

## License

[MIT](LICENSE)

Includes [Mermaid](https://mermaid.js.org) 11.4.1 (`ui/vendor/mermaid.min.js`, MIT — see `ui/vendor/MERMAID-LICENSE`), [KaTeX](https://katex.org) 0.16.11 (`ui/vendor/katex/`, MIT — see `ui/vendor/katex/LICENSE`) and [highlight.js](https://highlightjs.org) 11.10.0 (`ui/vendor/hljs/`, BSD 3-Clause — see `ui/vendor/hljs/LICENSE`).
