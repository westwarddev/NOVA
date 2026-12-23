# NOVA — Dein PC, dein Stil.

NOVA makes a Windows 11 PC look and work the way you want: your own dock or a nicer taskbar, an island at the top of the screen, widgets and glass icons on the desktop, and an assistant you talk to. It is local-first, speaks German, and every change it makes to Windows can be taken back.

**Status:** Version 2.0.3. What is new is in [CHANGELOG.md](CHANGELOG.md), what comes next in [docs/ROADMAP.md](docs/ROADMAP.md).

## Features

| Area | What it does |
| --- | --- |
| **Gestalten (design)** | Six ready designs (NOVA 2.0, Nebelglas, Graphit, Kiln, Aurora, Klassisch) that dress the window, the dock and the island at once; everything can be changed on a live stage and saved as your own. Or describe it (“Mach alles gemütlicher”) and NOVA shows suggestions (needs a connected AI). |
| **Dock** | Replaces the taskbar if you want: apps, open windows with previews, search over programs, files and settings, the tray, and 74 widgets. Switched off, the Windows taskbar is back at once. Without the dock, NOVA sets up the normal Windows taskbar: alignment, search, colour, badges and more. |
| **Desktop** | Clocks and widgets behind your windows, shortcuts as glass icons in six looks, hidden shortcut arrows, coloured folders with signs. Every part has an “Original”. |
| **Windows** | Coloured frame around the window in front, corners and title bars for almost every program, with exceptions. |
| **Start** | Six start pages: Lounge, Konsole, Minimal, Kiln, Karussell and the overview with your own widgets. |
| **System** | Live CPU (per core), memory, GPU utilization and VRAM (when the driver reports them), network throughput, storage, temperatures (only if exposed) and processes. |
| **Apps** | Start menu discovery with real icons, search, favorites, recents, custom apps added through the native picker, and one-click launch. |
| **NOVA AI** | Anthropic, OpenAI and Google Gemini behind one interface. Streaming replies, Markdown and code blocks, conversation history. Keys are stored in Windows Credential Manager. |
| **NOVA AI assistant** | Lives in the island: click it, press Ctrl+Alt+N, say “Hey NOVA” or clap twice (both opt-in, recognized on the PC). Talk or type: it finds files (NOVA Finder), opens apps and files, tells you what slows your PC down and ends programs, works your other apps (tabs, buttons, keys), writes PDF/TXT/Markdown/HTML documents, looks at your screen when you share it, and speaks its answers — sentence by sentence while they are still being written, with its own offline German voices (Piper; Kokoro experimental). Speech recognition uses Windows or, offline, NVIDIA Parakeet. Voices and recognition run on the processor or any DirectX 12 graphics card (NVIDIA, AMD, Intel), whichever was measured to be faster on your PC. Changes wait for your OK; everything it does is logged locally. Without an AI key it still finds files and opens apps. See [the assistant roadmap](docs/ROADMAP.md#nova-ai--the-desktop-assistant). |
| **NOVA Island** | A small island at the top of the screen that grows when something happens: music (cover, controls, a visualizer from the real output level, lyrics), the phone's notifications and calls, and optionally CPU, GPU, memory, temperature and network. It is also where NOVA listens, thinks and answers. At most two at once, in the order you set. See [docs/island/PLAN.md](docs/island/PLAN.md). |
| **Phone (NOVA Companion)** | An Android app (iOS later) as a channel to NOVA AI on your PC: ask “Wie lange geht der Steam-Download noch?” and get the answer with a screenshot, send “Öffne Fortnite, ich komme gleich” now, as soon as the PC is on, or at a set time, and “Sag Bescheid, wenn der Download fertig ist”. Pairing by QR code, everything end-to-end encrypted on your local network, changes approved with your fingerprint on the phone. Comes as the plugin “NOVA Companion” from Plugins → Available, which adds the page “Phone” with a QR code for the app. See [docs/mobile/PLAN.md](docs/mobile/PLAN.md) and [mobile/README.md](mobile/README.md). |
| **Games** | Say “Clip das” while you play and NOVA saves the last 30 seconds with sound, recorded on the graphics card through Windows' screen capture (opt-in; only while a game runs in fullscreen). “Schick das an die Jungs” sends it to a Discord channel you set up. NOVA also knows how long you've been playing and what made the PC stutter in the last two minutes. |
| **Aufräumen (tidy up)** | Finds duplicate files, sorts the desktop into folders (with undo), shows what takes up space, clears leftovers. Your own files go to the recycle bin. |
| **Routinen** | Build routines from steps and run them by hand, at a time, after the PC starts or when something happens (a program starts, downloads are done, the disk gets full). |
| **Mail** | Gmail, Proton (through Bridge) and other IMAP mailboxes. Short summaries and drafts on request; every letter is shown in full before it goes out and can be called back for ten seconds. Warns about unconfirmed senders and misleading links and loads no remote pictures. |
| **Discord** | Write to your channels, send clips, and share a screenshot after cropping and blacking out private parts. |
| **Productivity** | Tasks with priorities, due dates, reminders and projects; Markdown notes; calendar; daily overview. |
| **Media** | Whatever Windows reports as playing (Spotify, browsers, Media Player…): artwork, position, the controls that player supports, system volume, and history. |
| **Files** | Standard folders, favorite folders, recent files, a scoped browser and search. Files open with their Windows associations. Read-only. |
| **Live Information** | Weather (Open-Meteo, no account needed), RSS/Atom news from feeds you add, world clocks, progress and agenda cards. |
| **Widget Studio** | Browse 15 widgets, preview them live with settings, and add them to any layout. |
| **Plugins** | Install signed `.novaplugin` files that add pages, widgets and accent colors. Each runs isolated from the rest of the app and only gets the permissions you allow. See [docs/PLUGIN_API.md](docs/PLUGIN_API.md). |
| **Profiles** | Gaming, Productivity, Creative, Minimal and custom profiles switch layout, accent and appearance together. |
| **Everywhere** | Command palette (Ctrl+K) over pages, apps, tasks, widgets and profiles; notification center; adaptive accent (presets, custom, or matching your wallpaper); backgrounds (your wallpaper, gradient presets or your own gradient) behind adjustable glass; tray icon; opt-in start with Windows and close to tray. |

## Download & updates

- **Install:** download `releases/NOVA_<version>_x64-setup.exe` from this repository and run it. Windows SmartScreen asks once, because the installer is unsigned.
- **Updates:** NOVA checks the repository at every start, including starts with Windows. New versions install after a short notice, and NOVA reopens by itself. You can configure this in Settings → Updates.
- **Publishing a version:** `npm run release`; see [docs/RELEASE.md](docs/RELEASE.md).

## Run it

### Prerequisites (Windows 10/11)

| Tool | Version used | Install |
| --- | --- | --- |
| Node.js | 24.x | <https://nodejs.org> |
| Rust (MSVC toolchain) | 1.99 stable | `winget install Rustlang.Rustup` |
| VS 2022 Build Tools, "Desktop development with C++" | 17.x + Windows SDK | `winget install Microsoft.VisualStudio.2022.BuildTools` (then add the C++ workload) |
| WebView2 Runtime | preinstalled on Windows 10/11 | — |

### Commands

```bash
npm install
npm run desktop
```

| Command | What it does |
| --- | --- |
| `npm run desktop` | Desktop app in development mode with hot reload. |
| `npm run release` | Signed release build and publish into `releases/` (installer, signature, `latest.json`). See [docs/RELEASE.md](docs/RELEASE.md). |
| `npm run desktop:build` | Release build plus the NSIS installer in `src-tauri/target/release/bundle/nsis/`. |
| `npm run dev` | Browser-only preview at <http://localhost:1420>. Native features show a clear "desktop runtime required" state. |
| `npm test` | Frontend unit and UI tests (Vitest + Testing Library). |
| `npm run typecheck` | Strict TypeScript checks. |
| `npm run check:rust` | `cargo check` plus Rust tests (SQLite migrations, parsers, and native integrations on the real machine), and the phone connection's end-to-end test over real sockets. |
| `npm run check` | All of the above. |
| `cargo run --example clap_eval -- [--normal] file.wav …` | Runs the double-clap detector over recordings (in `src-tauri/`): claps should be found, everything else ignored. `CLAP_VERBOSE=1` explains each sharp sound. |

## Project structure

```
src/                         React + TypeScript frontend
├─ app/                      Shell, routes, navigation, shortcuts, query client, error boundary
├─ components/ui|layout|brand Primitives (Button, Dialog, Menu, Markdown, Meter…), sidebar, title bar, backdrop
├─ components/settings-kit   What every settings page is built from: preview stage, cards, sliders, choice cards, sortable lists, drag chips
├─ design/                   Color math, accent engine, wallpaper palette and backdrop, theme sync
├─ features/                 One folder per product area:
│  ├─ home, dashboard        Grid, edit mode, layouts store and repository
│  ├─ system, apps, media    Native data hooks and pages
│  ├─ productivity, ai       Stores, models and pages
│  ├─ files, live, studio    Pages and helpers
│  ├─ profiles, settings     Workspace profiles; settings sections
│  ├─ nova-assistant         Conversation, voice, panel (own entry: assistant.html), settings
│  ├─ dock, desktop, design  Dock (dock.html), widgets behind the windows (desktop.html), the Gestalten studio
│  ├─ island                 Nova Island (own entry: island.html): one view for its window and for Island Studio's stage, priorities, looks, presets
│  └─ notifications, desktop Notification center, toasts; tray/startup sync
├─ widgets/                  Registry (15 widgets), config schemas, frame, boundary
├─ stores/                   Persisted settings, session UI state
└─ lib/                      Native bridge, persistence adapter, formatting, time, calendar
src-tauri/                   Rust / Tauri 2 host
├─ src/system.rs             CPU, memory, GPU, network, processes, temperatures (sysinfo)
├─ src/storage/              SQLite: migrations, settings, layouts, productivity, AI history, shortcuts
├─ src/apps.rs, shell.rs     Start menu scan, icons (IShellItemImageFactory), ShellExecute
├─ src/media.rs              Windows media session (WinRT) and Core Audio volume
├─ src/ai.rs, credentials.rs Provider streaming (SSE) and Windows Credential Manager
├─ src/live.rs, http.rs      Open-Meteo weather, RSS/Atom parsing, the single HTTP client
├─ src/files.rs              Scoped folder listing, search, recent items
├─ src/desktop.rs            Tray, close to tray, start with Windows
├─ src/updates.rs            Signed self-updates (Tauri updater, configurable source)
├─ src/telemetry.rs          Optional usage statistics: consent, closed event list, queue, upload
├─ src/plugins.rs            Plugin packages, signature check, protocol, permission broker, plugin list
├─ src/developer.rs          Developer sign-in for the private analytics plugin
├─ src/assistant.rs          NOVA AI dot and panel windows, multi-monitor placement, global shortcut, fullscreen
├─ src/island.rs, island/    Nova Island: its window, placement per monitor, output level, phone notifications and calls; preferences with limits and migration (island/prefs.rs)
├─ src/agent/                NOVA AI: provider streaming with tools and images, tool registry, local mode, the PC and other apps (pc.rs)
├─ src/finder.rs             NOVA Finder: incremental background index and search (SQLite FTS5)
├─ src/documents.rs          PDF / TXT / Markdown / HTML documents in DocumentsNOVA Workspace
├─ src/capture.rs, voice.rs  Screenshots (own windows excluded), spoken turns (Windows or offline recognition)
├─ src/speech/               NOVA's own voices and offline recognition on ONNX Runtime (CPU / DirectML), hardware detection, measurements, downloads
├─ src/turnlog.rs            Timings of spoken turns (voice-turns.jsonl; numbers only)
├─ src/companion/            NOVA Companion: pairing, encrypted LAN server, mDNS, phone permission tiers, task queue, network and firewall check
├─ src/wake/                 “Hey NOVA” (offline phrase spotting by Windows or NOVA's own recognizer) and the double-clap detector (WASAPI)
└─ capabilities/, build.rs   One explicit permission per command (167 commands)
plugins/companion/           The NOVA Companion plugin's page (packaged into releases/plugins/)
packages/companion-protocol/ Shared by desktop and phone: messages, parsers, encryption, the phone's client and state, fixtures both Rust and TS test against
mobile/                      NOVA Companion, the phone app (Expo, React Native)
releases/                    Signed installers + latest.json (update channel)
scripts/release.mjs          Build, sign and publish a release
scripts/companion-release.mjs Put a built phone app and its update manifest (companion.json) into releases/
scripts/build-helpers.mjs    Builds nova-phonemize before dev and release builds
scripts/mock-anthropic.mjs   Scripted stand-in for the Anthropic API (end-to-end tests)
scripts/cdp.mjs              Drives a dev build over the DevTools protocol
scripts/package-plugin.mjs   Builds and signs a .novaplugin package
scripts/e2e/                 Hostile test plugin and the check that it stays in its sandbox
examples/plugins/            Example plugins
tools/nova-phonemize/        eSpeak NG phonemizer for NOVA's voices (separate program, GPL-3.0)
docs/                        Roadmap, release guide, plugin API
```

## Architecture decisions

- **Feature modules and single registries.** Navigation, routes, commands and widgets each have one source of truth. `ROUTES` is exhaustive by type.
- **Native boundary in Rust, validated twice.** Commands return camelCase structs mirrored in TypeScript. Rust validates every input (ids, sizes, dates, URLs, paths), and the frontend sanitizes everything it loads from storage.
- **Local SQLite with transactional migrations** (`PRAGMA user_version`, schema v2). A database from a newer version is refused, never modified. If storage fails, NOVA keeps working and explains why.
- **Honest data.** Hardware values are `Option`s. GPU utilization, temperatures, media positions and controls appear only when the system reports them. There is no demo or fake data anywhere.
- **Secrets never reach the webview.** AI keys are written to Windows Credential Manager and read only by Rust. Requests, streaming and SSE parsing all happen natively.
- **Scoped OS access.** Apps launch only by id (scanned or user-added). Files open only inside standard folders, favorites or Recent. Links open only over http(s). No shell is ever spawned with user input.
- **Liquid glass on modest hardware.** The backdrop (optionally your wallpaper, pre-scaled to 960 px) is static. Glass uses `backdrop-filter`, a light-from-above rim and inner highlights, with no per-frame effects. Transparency can be turned off for opaque, faster surfaces.
- **Efficient polling.** TanStack Query intervals pause when the window is hidden or the data isn't on screen. Processes, sensors and weather each poll at their own slower rates.
- **Speech that starts early and runs where it is fastest.** Replies are spoken sentence by sentence as they stream in (a sentence counts only once the next character proves it ended, so “z. B.” and “3. Mai” stay whole), German text is normalized for the voice (times, dates, amounts, units), and prompt caching plus a cache prewarm while you speak shorten the wait for the first words. NOVA's voices and recognizer run on one ONNX Runtime build for the processor and DirectML; a measurement in a separate process (so a faulty graphics driver can't take NOVA down) decides where each model runs — never the GPU brand. piper.exe stays as the fallback voice, a Windows voice as the last one.
- **The assistant lives in two tiny windows.** The dot is its own transparent window just larger than the dot, so it never blocks the desktop; the panel is a second window that animates in and out instead of resizing one. Rust places both from each monitor's work area and scale. The dot page has no Tailwind or animation library, and its glow breathes only in short bursts because any running animation makes a transparent window composite every frame.

## Security & privacy

- 173 app commands, each declared in `build.rs` and granted individually: `capabilities/default.json` for the main window, `capabilities/assistant.json` for the dot and panel (conversation, confirmations, screenshots and voice the user starts; no direct file, system or settings-write access — files are reached only through NOVA AI's validated tools in Rust). Plugin permissions are limited to `dialog:allow-open`, `notification:default` and window dragging for the dot. Strict CSP: no remote scripts, styles or connections from the webview.
- Usage statistics are optional. NOVA asks once and sends nothing before you click “Akzeptieren”: a random id, version, online status, usage time, which of NOVA's pages, widgets and tools are used, and update results. Never chats, voice, files, screenshots, keystrokes, window or program names. They go to a statistics service at Cloudflare with its database in the EU. Settings → Privacy shows what was sent, and turning it off stops it at once and deletes this PC's data there. Declining changes nothing about how NOVA works.
- Plugins run in sandboxed frames without access to NOVA, the file system or other plugins, and reach the network only for hosts you allowed. Release builds only install signed packages.
- Other network connections happen only for what you set up: weather (Open-Meteo, coordinates only), news feeds you add, AI providers when you send a message (including screenshots and files you share with NOVA AI), Windows online speech recognition while you talk to NOVA (unless you choose the offline recognizer), downloads of NOVA's voices, speech runtime and offline recognizer from Hugging Face and NuGet when you choose them, or by itself and with a notice when Windows' recognition hears you but returns no words (each file pinned to a SHA-256 hash), the video tool ffmpeg from GitHub (gyan.dev's build) when you turn on clips, pinned to a SHA-256 hash, clips to the Discord webhook you saved when you ask for it (only Discord's own webhook addresses are accepted), public web pages and web searches when NOVA AI looks something up for your request (searches run at Anthropic, about 1 cent each; pages are fetched directly and never from your own network), and update checks against your release repository at startup (can be turned off). Settings → Privacy lists the active ones live.
- Background behavior (tray on close, background assistant, start with Windows) is off until you enable it. NOVA AI uses the microphone only while you hold a conversation by voice — or, if you turn on “Hey NOVA” or the double clap, keeps it open and checks the sound on the PC without recording, storing or sending it — takes screenshots only when you share the screen or allow it, records the screen for clips only after you turned them on and only while a game runs in fullscreen (the last 80 seconds, overwritten as it goes and deleted when the game ends; saved only when you say so), keeps conversations in memory only, and asks before creating, moving, renaming or deleting anything (deleting goes to the Recycle Bin). File actions are limited to your own folders. NOVA AI also asks before ending a program, closing a window, reading another app's window (its contents go to your AI provider) or using keys and clicks there; the list of running programs and window titles it reads without asking. Keys go only to the chosen window, also terminals (what NOVA types there is shown and asked about as a high risk); the Windows key, the Registry Editor and Windows' management consoles are refused, and Windows' own processes can't be ended.
- NOVA Companion (phone) doesn't run until you install its plugin, which only NOVA can sign, and turn the connection on in its page. Then NOVA listens on your local network only (private addresses; Windows asks once about the firewall) and announces itself there by mDNS. Phones pair by a QR code that works once for two minutes and only after you click “Pair” on the PC. Every message is end-to-end encrypted (X25519, HKDF-SHA256, AES-256-GCM, fresh keys per connection); the PC's key and each phone's approval key are in Windows Credential Manager. From the phone, questions, status, screenshots and the apps you allowed run freely; changes need a fingerprint on the phone, bound cryptographically to the phone's Keystore; settings, keys, saved routines, account changes and working websites never run from there. NOVA's auto mode doesn't apply to the phone. Screenshots for the phone aren't stored unless you turn that on (then 7 days). Tasks and approvals are logged only on the PC; notifications on the phone carry no content and use no push service. Removing a phone on the page “Phone” cuts it off at once; uninstalling or turning off the plugin stops the connection, and paired phones work again when it comes back. The Plugins page loads NOVA's plugin list from your update source when you open it. If you ask it to, the page “Phone” adds one Windows firewall rule (with Windows' administrator prompt) that lets in only NOVA, only TCP on its companion port, and only from the local subnet; it checks the firewall read-only otherwise and reads the phone app's newest version from your update source. With forwarding turned on in the app, the phone sends its notifications (or only the app's name) and calls to Nova Island over the same encrypted connection; NOVA shows them and stores none of it, and with “Hide notification previews” the text is removed before it reaches the island's window. The phone app checks your update source on GitHub for a new version at start (can be turned off) and installs only an APK whose SHA-256 matches.
- Data: `%APPDATA%\dev.nova.commandcenter\nova.db`; keys: Windows Credential Manager (`NOVA:ai:*`).
