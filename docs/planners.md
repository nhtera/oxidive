# Planners

The planner is the model that decides the next actions. Oxidive does the looking, finding and clicking itself, so the planner only plans. Pick it in Settings > Planner > Provider.

| Provider | Key | Notes |
|---|---|---|
| **Gemini Live** (default) | A Gemini API key (free tier available) | Fastest. A session opens as soon as the bar opens. |
| **OpenAI-compatible API** | Your key for that service | OpenAI, Anthropic, OpenRouter, Vercel AI Gateway, Ollama, LM Studio, or any other server with that API, including local models. A Reasoning effort choice appears for these. |
| **Claude Code** | None | Plans with the Claude Code installed and signed in on your Mac, on your Claude plan. |
| **Codex** | None | Plans with the Codex installed and signed in on your Mac, on your ChatGPT plan. |

The Model field lists the models the chosen provider offers, and you can still type a name.

## Multi-step tasks

Multi-step tasks (several apps, dialogs, editors, searching) plan with a stronger model, Gemini 3.8 Flash by default. It writes a short plan once, then Gemini Live carries it out step by step, and takes over again if Live gets stuck. This is slower than Live alone, but such tasks come out right far more often. Turn it off under Planner if you prefer speed, or pick Gemini, Claude Code or Codex as the stronger model.

## Claude Code and Codex

Oxidive starts the CLI in an empty folder of its own, with the CLI's own tools, your settings, hooks and MCP servers off (for Codex: shell, apps and browser off, a read-only sandbox, every approval declined). The CLI only plans: every click and keystroke still goes through Oxidive's own checks. Each step takes a few seconds, slower than Gemini Live. Your use is governed by Anthropic's and OpenAI's terms for those products.

![The Settings menu that picks Gemini, Claude Code or Codex as the planner](images/no-api-key.jpg)

## Local pointing model

When an app exposes no name for a control, an optional local model (Holo 3.1 0.8B on MLX) can find it on screen. Settings > Planner > **Download and turn on** installs it in one click: Oxidive checks free disk space, installs Python and MLX in its own folder, downloads the model and checks that it starts.
