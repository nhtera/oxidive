# Recipes and automation

## Recipes

After a task goes well, press the bookmark on its result card and give it a name. Typing that name in the bar, or picking it in Menu > Recipes, repeats the steps without the model, finding every control again by name. If the screen is different, the planner takes over from there. Menu > Recent Tasks with **Option** held repeats a past task the same way.

## Standing instructions and app notes

Settings > Actions & Safety has a field for standing instructions that apply to every task, and one for notes about single apps, one per line ("Mail: sign emails with Best, Alex").

## Skills for an app

Put notes for an app in `~/Library/Application Support/Oxidive/skills/<App name>.md` (or `<App name>/SKILL.md`). Oxidive reads them whenever that app is in front, so you can tell it how your apps and workflows like to be used.

## Links

`oxidive://run?task=...&mode=act|guide|dry_run` puts a task in the bar from Raycast, Shortcuts or a script. It never runs by itself: you press Return.

## Scheduled tasks

Settings > Automation > Scheduled tasks, one per line: `08:30 task` runs every day at 08:30, `every 45m task` or `every 2h task` repeats. They run while Oxidive is open and the Mac is awake; one that comes due while another runs waits for it. The Mac does not idle-sleep while a task runs.

## Your MCP servers

Add local MCP servers in Settings > Automation > MCP servers, with the usual `mcpServers` JSON. Their tools join Oxidive's. A tool its server marks read-only runs straight away; any other asks you first.

## Oxidive as an MCP server

Other agents can drive Oxidive through its own MCP server (`oxidive-core mcp`). See [Development](DEVELOPMENT.md#use-it-from-other-agents-mcp).

## Chrome link (beta)

Settings > Automation > Chrome link, off by default. With it on and Chrome in front, Oxidive talks to the page through Chrome's DevTools Protocol: it clicks and fills page elements by their text, and calls the tools a page declares through WebMCP. In our tests with the real planner, 15 web tasks run 3 times each passed 41 of 45 times with the Chrome link against 26 of 45 without it, and the median task took 6.5 s instead of 16.9 s. Enable it in Chrome once at `chrome://inspect/#remote-debugging`; Chrome asks you to allow the connection.

### Web tasks in the background

Settings > Automation, under Chrome link, off by default. A task that names a web address or asks for a web search runs in a Chrome window of its own behind your work, so the mouse, the keyboard and the app you are using stay yours. It uses your Chrome's sign-ins and leaves your tabs alone. In a test of 15 web tasks run 3 times each, it finished 41 of 45 with a median of 4.9 s and kept the app in front every time. Chrome asks once per Chrome session to allow the link.
