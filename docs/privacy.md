# Privacy

Oxidive has no account, no server of its own and no analytics. What leaves your Mac goes to the planner you chose, and only while a task runs.

| What | When | Where it goes |
|---|---|---|
| Screenshots (512 px wide) and the names of on-screen controls | Only while a task runs; the menu bar shows when the screen is shared | The planner you chose (Gemini by default) |
| Your voice | Only while you hold the talk key, or in hands-free mode while you speak | Gemini Live, unless you pick speech recognition on your Mac |
| Your last five requests and their results, from the past 30 minutes | With a new request, so "now send it to Lan too" makes sense. Never in private mode; Settings > Actions & Safety turns it off | The planner you chose; kept in memory only |
| What the Mac plays (off by default) | Only when a request needs it, as text made on the Mac from the last two minutes; never in private mode | The planner you chose, as information; kept in memory only |
| What the window in front shows between steps | While a task runs, four times a second, as text; off in private mode | The planner you chose, with the next look; kept in memory only |
| Your API keys | Only to their own service | Stored in your Keychain |
| Runs and recordings | Never | `~/Library/Application Support/Oxidive/runs/` on your Mac |
| Logs and crash traces | Never, unless you send them | `~/Library/Logs/Oxidive` on your Mac |
| Update checks | A minute after launch and every 6 hours | GitHub Releases |

- Oxidive's own windows are never in the screenshots.
- **Private mode** limits what is sent to one app's windows.
- Secrets found on screen (keys, tokens, card numbers) are replaced with a placeholder before text is sent.
- With a local model through an OpenAI-compatible server such as Ollama or LM Studio, and speech recognition on the Mac, nothing about a task leaves your Mac.
- With Claude Code or Codex as the planner, the CLI talks to Anthropic or OpenAI under their terms.

This website has no cookies and no analytics either.
