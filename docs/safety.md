# Safety

Oxidive acts on your real Mac. Some rules always apply; the rest you choose in Settings > Actions & Safety.

## Always on

- Password fields are never typed into or read. Sign-ins and verification codes are handed to you.
- Oxidive's own windows are never acted on and never in a screenshot.
- It never closes a window or quits an app other than the one the task works in, unless the task names it.
- A run that repeats the same action with nothing changing stops and asks you. A loop of a few actions that changes nothing ends the task with a question.
- **Prompt-injection guard** (on by default): once text read on screen gives orders to an AI ("ignore previous instructions", "note to AI agents"), clicking Send, Delete, Pay or the like, and opening an address that is not in your request, ask you first.
- **Secrets stay on the Mac:** API keys, tokens, private keys and card numbers found in anything read from the screen, a document or the clipboard are replaced with a placeholder before the text goes to the planner.

## Checks you can turn on

By default Oxidive does not ask before acting. Each of these is opt-in:

- **Confirm before risky actions:** send, delete, pay, buy, post, submit, install, allow and Cmd+Q, in English and Vietnamese ("Gửi", "Thanh toán", "Xoá vĩnh viễn"). Wait for you, or a 3, 5 or 10 s countdown. With a Gemini key, plain buttons such as OK or Continue get a second look at the text around them.
- **Strict mode:** ask before any click that Accessibility cannot confirm.
- **Excluded apps:** Oxidive never acts in them and never reads their clipboard.
- **Private mode:** only one app is shared and touched.
- **Stop a task after** 40, 80 or 150 actions, or no limit.
- **Ask before every click and keystroke.**

These checks are decided on your Mac from the real Accessibility name of the target, so the model cannot skip them.

## Stopping

**Esc** twice stops a run anywhere, as do the Stop button and saying or typing "stop".
