# Developing Oxidive

A macOS menu-bar app that does what you ask on your screen while you watch. It plans with Gemini Live (`gemini-3.8-live`), finds each control through Accessibility, checks every action with a local safety gate, acts, and waits for the screen to settle.

## Layout

| Path | What |
|---|---|
| `core/` | Rust core (`oxidive-core`): planner session, capture, settle detector, target resolver, safety gate, engine, JSON-lines `serve` |
| `app/` | Swift/AppKit shell: menu bar item, command bar, watch overlay, hold card, settings |
| `scripts/bundle.sh` | Builds `dist/Oxidive.app` with the core inside |

The shell starts the core as a child process and talks JSON lines over stdin and stdout (see `core/src/protocol.rs`). As a child of the app, the core uses the app's Screen Recording and Accessibility grants.

## Build and test

```
cargo test                     # unit tests: no network, no permissions
swift test --package-path link # the link to an iPhone: this Mac only, over real connections
./scripts/bundle.sh            # dist/Oxidive.app
```

Practice without touching anything: `OXIDIVE_FAKE=1 dist/Oxidive.app/Contents/MacOS/Oxidive` runs a pretend desktop and a local stand-in planner. The core alone: `target/release/oxidive-core run --fake --task x --mode act`.

A real run needs the Gemini key (Settings saves it in the Keychain; the core gets it over the pipe) and both permissions for Oxidive.app. `oxidive-core run --task "..."` defaults to a dry run that clicks nothing.

## Keys

Option+Space opens the command bar. Hold Right Option to talk. Double Escape stops a run anywhere. Return and Escape answer a hold. Typing "stop", "pause", "resume", "go" or "cancel" during a run works too; any other words are added to the task.

## How a step works

Each look sends the planner a 512 px frame (as live video after the tool results), the frontmost app's name and the names and values of its visible controls. The planner answers with tool calls: click (by label), type_text, key, scroll (on a named list), open_app, open_url, ask_user, wait, done. Clicks resolve by name through Accessibility; the point only breaks ties. A done that follows actions in the same reply is refused until the model has looked again.

Measured on the M4 Pro: a four-step System Settings tour in 7.4 to 8.3 s (5 looks, 0.6 to 1.2 s per look). A 4 minute, 151-look session ran on one connection.

## Recorder and Undo

The receipt card offers Details (the flight recorder: one row per step with think, find and settle times) and Undo. Undo reverses typing through the app's own Edit > Undo in the window that was typed into, and switches by clicking them again if they are still there; the card says when other changes cannot be undone. Every run is also kept as JSON lines in `~/Library/Application Support/Oxidive/runs/`.

## Testing scripts

`scripts/regression.sh` runs the six live scenarios (System Settings tour, sidebar scroll, reading a setting, Calculator, a web page, Finder + TextEdit + Save dialog), checks each result on disk or in its summary and removes what it created. `scripts/run_detail.sh "task"` runs one task with the real planner and prints each step; `scripts/speed.sh` compares frame settings. Both need `GEMINI_API_KEY` and move the mouse. `oxidive-core transcribe --file speech.raw` runs the voice lane on recorded 16 kHz PCM16 audio.

## Shipping

`scripts/bundle.sh` signs with Developer ID, hardened runtime and a timestamp. `scripts/notarize.sh` notarises and staples after a one-time `xcrun notarytool store-credentials oxidive --apple-id <id> --team-id <your team id>`.

## Safety

By default Oxidive does not ask before acting ("Never ask (bypass)"); every restriction is opt-in in Settings > Safety: confirmation before send, delete, pay, buy, post, submit, install, allow and Cmd+Q (wait for you, or a 3, 5 or 10 s countdown), strict mode (ask before clicks Accessibility cannot confirm), excluded apps, private mode (share and act in one app only) and an action limit. These checks are decided locally from the real Accessibility name of the target, so the model cannot skip them. In every mode, password fields and Oxidive's own windows are refused, and sign-ins and codes are handed to you. A run that repeats the same action three times with nothing changing in the app's window stops and asks you.

## Control log

Off by default, with no switch in Settings. `defaults write dev.nhtera.oxidive logControls -bool true` makes every click add a line to `~/Library/Application Support/Oxidive/control-log/day-<n>.jsonl`: the task, the planner's label, the role, name and frame of each named control at the last look, and which one was clicked. It is data for a small local model that picks controls. Names can be personal (people, mail subjects), so the files stay on the Mac, readable by the user only, and are not part of run logs, receipts or diagnostics. Field values, password fields, excluded apps and private mode are never written; API keys and card numbers are hidden. A day's file stops at about 20 MB. `defaults delete dev.nhtera.oxidive logControls` turns it off.

## Development switches

All off by default; pass them with `open --env NAME=value /Applications/Oxidive.app`.

| Variable | Effect |
|---|---|
| `OXIDIVE_FAKE=1` | Pretend desktop and a scripted planner; nothing on the Mac is touched |
| `OXIDIVE_STAND_IN="A,B"` | Real desktop, a scripted planner that clicks the named controls in turn |
| `GEMINI_API_KEY` | Key from the environment instead of the Keychain |
| `OXIDIVE_DOCK=1` | Dock icon, so testing tools that only see regular apps can reach Oxidive |
| `OXIDIVE_SHOW_WINDOWS=1` | Oxidive's windows can be captured (normally they are kept out of every frame) |
| `OXIDIVE_SAW=0` | Actions carry no line about what is new on the screen |
| `OXIDIVE_RECALL=0` | No record of earlier screens; `tool` or `auto` leaves one of the two ways back |
| `OXIDIVE_WATCH=0` | The screen is not read between two looks |

`scripts/bundle.sh` signs with the Developer ID Application identity when the Keychain has one, so macOS keeps the Accessibility and Screen Recording grants across rebuilds. Install by copying `dist/Oxidive.app` to `/Applications`.

## Local pointing fallback

When Accessibility has no control by the planner's label, Oxidive asks a local model (Holo 3.1 0.8B on MLX) where it is in an 800x500 point region around the planner's aim, and keeps the answer only if a hit test there agrees. Setup: `python3 -m venv .venv && .venv/bin/pip install mlx-vlm pillow`, then set Settings > Planner > Local pointing model command to `<repo>/.venv/bin/python <repo>/scripts/pointer.py`. `oxidive-core point --image crop.png --target "the Save button"` tests it alone.

## Chrome link (beta, off by default)

Settings > Automation > Chrome link. With it on and a Chromium browser in front, Oxidive opens a DevTools Protocol connection to that browser (`core/src/chrome.rs`, plain WebSocket, no Node) and:

- adds `web_page_tools` to each look: the tools the page declares through WebMCP (`document.modelContext.registerTool`, or `<form toolname>`), one line each, sent again only when they change;
- offers the planner `web_tool` (call one of them), `web_click` (click a page element by its text) and `web_fill` (fill fields by label, placeholder or name; selects by option text, checkboxes on/off). These act through the page, so nothing is aimed and elements below the fold work.

The user enables it in Chrome once: chrome://inspect/#remote-debugging (Chrome 144+). Chrome writes `DevToolsActivePort` in its profile folder and asks the user to allow every new DevTools connection. So the only connection is kept by a small resident link holder (`oxidive-core web-link`, `core/src/chrome_hold.rs`): the first task or `web` call that needs the link starts it in its own process group, and every task, CLI call and bench check talks to it over a Unix socket only the user can open (`~/Library/Application Support/Oxidive/chrome-link-3.sock`, `OXIDIVE_LINK_SOCK`). It renumbers command ids, sends each tab session's events to the client that attached it, detaches a client's sessions when it leaves, survives core restarts, keeps an allowed link for as long as Chrome runs, and exits after 2 h with no link and no client (`OXIDIVE_LINK_IDLE`, seconds). Chrome asks once per Chrome session. A client can ask `{"linked": endpoint}` without opening a link; background web tasks start only on an allowed link, so Chrome's prompt never waits unseen behind the user's work. `OXIDIVE_LINK=direct` skips the holder. WebMCP itself needs Chrome 149+ (origin trial on the site, or chrome://flags/#enable-webmcp-testing). `OXIDIVE_CDP=http://127.0.0.1:9222` (or a ws:// address) points the core at a browser started with `--remote-debugging-port` instead.

Safety: tools the site marks read-only run freely; others are dry runs outside Act mode; `consequentialHint` tools and any non-read-only tool after an AI-addressed instruction was seen always show a card (even in bypass); tool names and form tools that send, pay or delete use the normal hold. `web_click` goes through the same click verdict as a screen click, by the element's real name. Password fields are never filled. Tool descriptions and results go through the injection check.

Check it by hand: `oxidive-core web status | tools | call NAME '{json}' | click TEXT | fill LABEL=VALUE ... | eval JS` (each prints JSON with its time). Bench with no model: `scripts/web_bench.sh [chrome]` (headless Chromium, pages in `assets/webbench`, whole engine loop with a stand-in planner). Real planner A/B on a Mac: `scripts/web_ab.sh` (link off vs on, 15 tasks, 3 runs each; moves the mouse). `oxidive-core run --web-link` turns the link on for one run.

## What was heard

A task spoken straight to Gemini Live has two separate outputs: the transcript (`heard` events, shown over the bar) and the model's own understanding of the sound, which decides the actions. They can differ: a right transcript does not prove that the model understood the same, and the other way round. A second transcript runs alongside (`core/src/heard.rs`, `core/src/voice.rs`), and no action runs before some recognizer has written down words. The Flight Recorder's `heard` row names the recognizer.

`hands_free` on `start` and `say` marks words from the open microphone. The mark stays for the run, and `Run::bypass` in `engine.rs` then ignores the never-ask setting and the countdown. In the app, `AppDelegate.goCounts` keeps an overheard "go" from answering a card.

## The Mac's own sound

`app/Sources/Oxidive/MacSound.swift` keeps two minutes of it (ScreenCaptureKit, 16 kHz mono) while the `macSound` setting is on. The planner's `hear_mac` tool becomes a `hear_mac` event; the app writes the sound down on this Mac and answers with `mac_heard`. From then until the task ends, each thing said comes as `mac_said` and goes along with the next look as `between_looks` (`core/src/between.rs`), marked as data. It never goes through `say`, which is the user's.

## Voice navigation

Whole requests that only move the page run in the core without the planner: one screen ("cuộn xuống", "scroll down"), on and on ("cuộn liên tục", "auto scroll"), slides, a named part ("tới phần bảng giá"), the ends of the page and words on it ("tìm chữ bảo hành"). As part of a longer request, "scroll down" stays the planner's.

- `core/src/nav.rs` parses the requests and the words that steer a running scroll, and decides which heading a name means (`pick`). When that is not sure, the planner gets the request.
- `core/src/engine/nav.rs` carries them out. A steady scroll turns the wheel on a thread of its own; it ends on "dừng", Stop, double Esc, the end of the page, the user's key, click or wheel, another app in front, or after 10 minutes. `Talk::decide` says what speech does meanwhile: the page stands still from the first sound, and goes on when the words cannot be for it.
- `core/src/page_nav.js` finds parts and words inside the page over the Chrome link; without the link, Accessibility headings, scroll bars and the browser's own find bar are used (`core/src/macos/nav.rs`).
- Slides use Page Down and Page Up, which never change a slide. "Slide 12", first and last are typed only while a slide app is presenting: its front window has no close button and covers a display (Accessibility, no other permission), or the address is a Google Slides show.
- The pointer goes to a clear place on the page before the wheel turns (`SPOTS` in `core/src/macos/nav.rs`): a wheel over another window scrolls that one.
- A spoken request runs here only when the Mac's own recognizer heard it (`voice_partial`, `voice_final`); Gemini is then never told that the words are over, so it cannot act on them too. `app/Sources/Oxidive/GlideTalk.swift` keeps track of turns said over a moving page.

- The wheel is always a real one under the pointer, in background mode too: a browser drops a wheel posted to its process.

Debug builds of the app take speech from a file instead of the microphone: `OXIDIVE_MIC_SCRIPT=<file>`, to which lines are appended: `play <raw 16 kHz mono float32 file>`, and `down` and `up` for the talk key. With `OXIDIVE_FAKE=1 OXIDIVE_FAKE_PAGE=<file>` the page is a pretend one that writes its position to that file.

Tests: `cargo test -p oxidive-core nav`, and against a headless Chrome `OXIDIVE_LINK=direct cargo test -p oxidive-core --test page_nav -- --ignored --nocapture`.

## Use it from other agents (MCP)

`oxidive-core mcp` serves MCP over stdio with two tools: `oxidive_observe` (screenshot, frontmost app, visible controls) and `oxidive_run_task` (text, mode act or dry_run, background). Holds are refused, because nobody can press Go from an MCP client. Claude Code:

```
claude mcp add oxidive --env GEMINI_API_KEY=... -- /Applications/Oxidive.app/Contents/MacOS/oxidive-core mcp
```

The process that starts it needs Accessibility and Screen Recording.

## Modes and instant commands

Background (default in Settings) acts through Accessibility: buttons are pressed, rows selected and text inserted without moving the pointer, so you can keep working; it falls back to real input only when a control has no Accessibility action. Short requests such as "scroll down", "next tab", "zoom in", "go back", "press cmd+t", "type hello", "open Safari", "open example.com" (and Vietnamese: "cuộn xuống", "tab mới", "quay lại", "mở Safari", "gõ xin chào") run at once with no planner and no key, through the same safety gate. Anything that reads like a task goes to the planner.

`oxidive-core doctor` checks permissions, the key, the planner and voice models and the local pointing model.

## Planner providers

Settings > Planner > Provider picks who plans: Gemini Live (a live session, fastest), or any OpenAI-compatible chat API: OpenAI, Anthropic, OpenRouter, Vercel AI Gateway, Ollama or LM Studio on this Mac, or another server. Each provider keeps its own key in the Keychain; local servers need none and keep the screen on the Mac. From a terminal: `oxidive-core run --planner-url http://localhost:11434/v1 --model qwen3-vl:4b --task "..."` (key in `OXIDIVE_PLANNER_KEY` for cloud servers).

Measured on the M4 Pro, 4-step System Settings tour: Gemini Live 5.7 s; GPT-5.4 nano 11.9 s, Grok 4.20 11.9 s, Claude Haiku 5.5 12.4 s, GPT-5.4 mini 12.9 s, Gemini 3.5 Flash-Lite 17.7 s (through Vercel AI Gateway); Qwen3-VL 4B in Ollama 53 to 80 s for a 2-step task, no network.
