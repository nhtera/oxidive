<p align="center"><img src="assets/logo/oxidive-512.png" width="128" alt="Oxidive logo"></p>

# Oxidive

Tell your Mac what to do, by voice or by typing, and watch it happen.

**Website and docs: [oxidive.erai.dev](https://oxidive.erai.dev)**

Oxidive is a macOS menu-bar app that operates your apps for you. It looks at the screen, finds buttons and fields by their real names through macOS Accessibility, clicks and types, and waits for each screen to settle before the next step. It plans with Gemini Live, so the first action usually starts within a second.

<p align="center">
  <img src="docs/images/say-it.jpg" width="49%" alt="Say it, it does it: asked in Vietnamese to turn on dark mode, Oxidive has opened System Settings and is clicking Dark">
  <img src="docs/images/background.jpg" width="49%" alt="Your pointer stays yours: Oxidive computes 1234 times 56 in Calculator while the real pointer scrolls Safari">
</p>
<p align="center">
  <img src="docs/images/guide-mode.jpg" width="49%" alt="Guide mode: asked where Wi-Fi is, Oxidive highlights Wi-Fi in System Settings instead of clicking it">
  <img src="docs/images/no-api-key.jpg" width="49%" alt="No API key needed: the Settings menu that picks Gemini, Claude Code or Codex as the planner">
</p>

> **Beta (0.12.38).** It works on everyday tasks and is still rough on complex ones. It acts on your real Mac: try it on things you can undo.

## Install

1. Download the latest `Oxidive-<version>.dmg` from [Releases](../../releases/latest), open it and drag **Oxidive** to **Applications**. The app is signed and notarized by Apple, and updates itself from this page.
2. Open Oxidive. A setup window walks you through it in about a minute:
   - Allow **Accessibility** and **Screen Recording** (and, for voice, Microphone and Speech). Each row turns green by itself; if Screen Recording needs it, press **Reopen Oxidive**.
   - Get a free **Gemini API key** at [aistudio.google.com/apikey](https://aistudio.google.com/apikey), paste it and press **Check and save**. Oxidive checks it with Google and keeps it in your Keychain.
   - Press **Run checks**, then **Try: open Calculator**.
3. Press **Option+Space** (or double-tap **Option**) and type a task, or hold **Right Option** and say it.

Or with Homebrew:

```sh
brew tap nhtera/oxidive https://github.com/nhtera/oxidive
brew trust nhtera/oxidive
brew install --cask oxidive
```

Requires macOS 14 or later on Apple silicon.

## What you can ask

- "Open Bluetooth settings, then Displays"
- "Open Calculator and compute 1234 times 56"
- "Open example.com and tell me the main heading"
- "Create a folder named Trips on the Desktop, then save a TextEdit note in it"
- "Mở Cài đặt hệ thống rồi vào mục Bluetooth" (Vietnamese works too)
- "Where is Wi-Fi in System Settings? Show me" (Guide mode draws on the screen instead of clicking)

Short commands such as "scroll down", "next tab", "zoom in", "open Safari" run instantly, without the planner.

Move around a page or a playing slideshow by voice or typing, in English or Vietnamese: "scroll down" (one screen), "a little", "more"; "start scrolling" keeps going until "stop", with "faster", "slower" and "scroll up" on the way; "jump to the pricing section", "go to the bottom"; "find warranty", "next match"; "next slide", "go to slide 12". In hands-free mode you can keep talking while the page scrolls.

## How to use it

| Do this | Keys |
|---|---|
| Open or hide the command bar | Option+Space, or double-tap Option (Control+Space in Settings); Esc hides it |
| Shrink a running task to a corner pill | Option+Space, or the bar's minimize button |
| Switch mode (Act, Guide, Dry run) | Tab, or click the mode button |
| Recall an earlier task | Up and Down in the bar |
| Use text you selected | Select it in any app, then open the bar: it goes with the task |
| Say a task | Hold Right Option, speak, release. Or click the microphone (Command+D in the bar), speak, and click or press it again; Esc drops it |
| Talk without holding a key (hands free) | Double-tap Right Option, and again to go back; or menu bar > Voice mode |
| Switch voice off and on | Option+Shift+Space, or menu bar > Voice mode. While it is off the microphone stays closed |
| Correct what was heard | Click the sentence over the bar, edit it, Return |
| Stop anything | Esc twice within a second, the Stop button, or type "stop" |
| Go on with a paused task | Return in the bar, or the play button |
| Add to a running task | Type in the bar while it runs |
| Play a real-time game | "Play this" / "chơi trò này đi" with the game in front; "again" / "ván nữa" for another round; "stop" / "dừng" lets go of every key |
| Switch Game mode | Say or type "turn on Game mode", "turn off Game mode" or "Game mode auto" ("bật game mode", "tắt game mode", "game mode tự động"), or menu bar > Game mode |
| Repeat a past task without the model | Menu bar > Recent Tasks, hold Option |

Modes in the bar: **Act** (does it), **Guide** (points and draws, you click), **Dry run** (plans without touching anything).

After each task a card shows the result, how long it took, **Details** (every step with its timing) and **Undo** for typing and switches.

## Settings worth knowing

- **Voice mode:** push to talk (the default), hands free, or off. The two keys that switch it can be turned off in Settings > Voice.
- **Game mode:** Auto (the default: on while a task plays a real-time game), on for every request to play, or off. Typing or moving the mouse always takes over from it.
- **Speech to text:** straight to Gemini Live (fastest, the default), the Mac's built-in recognizer, Gemini transcription, or Whisper running on your Mac.
- **Read replies aloud:** a Gemini voice (natural, streamed), the Mac's voice (offline), or off.
- **Safety:** by default Oxidive does not ask before acting. Turn on confirmation before send, delete or pay (wait for you, or a 3 to 10 s countdown), strict mode, excluded apps, private mode (only one app is shared and touched) or an action limit if you want them.
- **Planner:** Gemini Live by default, or any OpenAI-compatible API (OpenAI, Anthropic, OpenRouter, Vercel AI Gateway, Ollama, LM Studio), or **Claude Code or Codex already signed in on your Mac**, which plan with your Claude or ChatGPT subscription and need no API key (the CLI only plans, with its own tools off; your use is under Anthropic's or OpenAI's terms). Multi-step tasks plan with a stronger model (Gemini 3.8 Flash): slower, but they come out right far more often; turn it off under Planner if you prefer speed.
- **MCP servers:** add your own local MCP servers in Settings (the usual `mcpServers` JSON); their tools join Oxidive's, and any tool not marked read-only asks you first.
- **Background:** acts through Accessibility so your pointer stays free.

## How it compares

| | Oxidive | ChatGPT Skydive | Claude computer use |
|---|---|---|---|
| Open source | Yes (Apache 2.0) | No | No |
| Runs as | A menu-bar app on your Mac | Part of the ChatGPT desktop app | Part of Claude's apps and API |
| Model | Gemini Live by default, or any OpenAI-compatible API, including local models | OpenAI's | Claude |
| Cost | Your own API key (Gemini has a free tier) | ChatGPT plan | Claude plan or API |

Oxidive's own extras: it finds buttons by their Accessibility names before looking at pixels, can work in the background without taking your pointer, and has Undo, private mode (one app shared) and an MCP server for other agents.

## Privacy

While a task runs, Oxidive sends screenshots (512 px wide) and the names of on-screen controls to the planner you chose (Gemini by default), and only then; the menu bar shows when the screen is being shared. Oxidive's own windows are never in those screenshots. Private mode limits what is sent to one app's windows. So that a task can refer to the ones before it, your last five requests of the past 30 minutes and their results go along with a new one; they are kept in memory only, never in private mode, and Settings > Actions & Safety turns this off. Oxidive can also hear what your Mac plays (Settings > Voice, off by default): the last two minutes stay in memory, are written down on this Mac only when a request asks for them, and only that text goes to the planner. Recordings of each run stay on your Mac in `~/Library/Application Support/Oxidive/runs/`. Your API keys stay in the Keychain.

Oxidive never types into password fields, and hands sign-ins and verification codes to you.

## Build from source

```
git clone https://github.com/nhtera/oxidive && cd oxidive
cargo test
./scripts/bundle.sh          # dist/Oxidive.app (signs with your Developer ID if you have one)
```

Needs Rust and the Xcode command line tools. See [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for the architecture, test scripts, MCP server, local models and development switches.

## License

Apache License 2.0. See [LICENSE](LICENSE).
