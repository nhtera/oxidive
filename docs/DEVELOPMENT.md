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

## Development switches

All off by default; pass them with `open --env NAME=value /Applications/Oxidive.app`.

| Variable | Effect |
|---|---|
| `OXIDIVE_FAKE=1` | Pretend desktop and a scripted planner; nothing on the Mac is touched |
| `OXIDIVE_STAND_IN="A,B"` | Real desktop, a scripted planner that clicks the named controls in turn |
| `GEMINI_API_KEY` | Key from the environment instead of the Keychain |
| `OXIDIVE_DOCK=1` | Dock icon, so testing tools that only see regular apps can reach Oxidive |
| `OXIDIVE_SHOW_WINDOWS=1` | Oxidive's windows can be captured (normally they are kept out of every frame) |

`scripts/bundle.sh` signs with the Developer ID Application identity when the Keychain has one, so macOS keeps the Accessibility and Screen Recording grants across rebuilds. Install by copying `dist/Oxidive.app` to `/Applications`.

## Local pointing fallback

When Accessibility has no control by the planner's label, Oxidive asks a local model (Holo 3.1 0.8B on MLX) where it is in an 800x500 point region around the planner's aim, and keeps the answer only if a hit test there agrees. Setup: `python3 -m venv .venv && .venv/bin/pip install mlx-vlm pillow`, then set Settings > Planner > Local pointing model command to `<repo>/.venv/bin/python <repo>/scripts/pointer.py`. `oxidive-core point --image crop.png --target "the Save button"` tests it alone.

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
