# Safety

Oxidive acts on your real Mac. Some rules always apply; the rest you choose in Settings > Actions & Safety.

## Always on

- Password fields are never typed into or read. Sign-ins and verification codes are handed to you.
- **"I'm not a robot" is yours to answer.** Oxidive never ticks such a box or solves its puzzle, even with "never ask" on. It shows a card, waits until you have done it, and goes on.
- Oxidive's own windows are never acted on and never in a screenshot.
- It never closes a window or quits an app other than the one the task works in, unless the task names it.
- A run that repeats the same action with nothing changing stops and asks you. A loop of a few actions that changes nothing ends the task with a question.
- **Prompt-injection guard** (on by default): once text read on screen gives orders to an AI ("ignore previous instructions", "note to AI agents"), clicking Send, Delete, Pay or the like, and opening an address that is not in your request, ask you first.
- **macOS dialogs are yours.** Before every key, click and scroll Oxidive checks which window would get it. A system dialog gets none, and permission prompts are put to you on a card.
- **Proof before "done".** After pressing a button that orders, pays, sends or deletes, Oxidive checks that the window answered. If nothing changed it says so and does not press again.
- **Big file changes ask first.** A task that would change more than 20 files shows a card with the number, the folders and some names, even with "never ask" on.
- **Hands free asks before it sends, deletes, pays or allows**, because an open microphone hears everyone in the room.
- **Question cards can't be approved by accident.** Return counts as "Go" only when pressed anew a moment after the card is up, so a Return meant for another app does nothing. Cards name what is at stake: the files to delete, or the amount and how it is paid.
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

## Undo

"Undo" / "hoàn tác" right after a task puts back files it moved, copied or renamed, and takes out only the words it typed. Nothing is ever overwritten or deleted by file work.

## Stopping

**Esc** twice within a second stops a run anywhere, as do the Stop button and saying or typing "stop".
