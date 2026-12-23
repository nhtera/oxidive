// SPDX-License-Identifier: Apache-2.0

// The landing page's copy (English). Every claim follows the README and the
// changelog of the release named in `release`; numbers are the ones measured
// there. Components never hold copy.

import type { IconName } from "@/components/site/icons";

export const landing = {
  hero: {
    announceTag: "0.12.32",
    announce: "Follow-ups that remember, and long tasks that keep your corrections",
    announceHref: "/docs/changelog",
    title: "Tell your Mac what to do. Watch it happen.",
    sub: "Oxidive is an open-source menu-bar app that works your apps for you. Say a task or type it, and it clicks and types through your real apps, finding each button by its real name. The first action usually starts within a second.",
    primary: "Download for Mac",
    secondary: "Read the docs",
    trustLabel: "What Oxidive is",
    trust: [
      { icon: "code", label: "Open source, Apache 2.0" },
      { icon: "key", label: "Free Gemini key, or no key at all" },
      { icon: "mic", label: "Voice in English and Vietnamese" },
      { icon: "shield", label: "Signed and notarized by Apple" },
    ] satisfies { icon: IconName; label: string }[],
    status: "Beta for Macs with Apple silicon and macOS 14 or later.",
    video: {
      label: "Demo: Oxidive turns on dark mode from a Vietnamese voice request, then computes in Calculator while you keep reading in Safari",
      caption: "Real time, no cuts, except where the video says 2× speed.",
    },
  },
  shots: {
    id: "how",
    title: "Say it. It does it.",
    lead: "Oxidive looks at the screen, lists the app's controls by their Accessibility names, and plans the next steps. It acts, waits for the screen to settle, and looks again until the task is done.",
    tabsLabel: "What Oxidive looks like",
    items: [
      {
        id: "say-it",
        label: "Say it",
        alt: "Asked in Vietnamese to turn on dark mode, Oxidive has opened System Settings and is clicking Dark.",
        caption: "Hold Right Option and say the task, in English or Vietnamese. Oxidive opens System Settings and clicks Dark.",
      },
      {
        id: "background",
        label: "Your pointer stays yours",
        alt: "Oxidive computes 1234 times 56 in Calculator while the real pointer scrolls Safari.",
        caption: "In background mode it acts through Accessibility, so you can keep reading while it works in another app.",
      },
      {
        id: "guide-mode",
        label: "Guide mode",
        alt: "Asked where Wi-Fi is, Oxidive highlights Wi-Fi in System Settings instead of clicking it.",
        caption: "Guide mode points and draws instead of clicking, so you learn where things are and click yourself.",
      },
      {
        id: "no-api-key",
        label: "No API key",
        alt: "The Settings menu that picks Gemini, Claude Code or Codex as the planner.",
        caption: "No key? Plan with the Claude Code or Codex already signed in on your Mac, on the plan you already pay for.",
      },
    ] as const,
  },
  steps: {
    id: "steps",
    title: "How a task runs",
    lead: "The model only plans. Finding, checking and acting happen on your Mac, so every click goes through the same rules.",
    items: [
      { n: "1", title: "Look", body: "A small screenshot and the names and values of the visible controls of the app in front." },
      { n: "2", title: "Plan", body: "Gemini Live, or the planner you chose, answers with the next actions: click Save, type, scroll the list." },
      { n: "3", title: "Find", body: "Each target is found by its real Accessibility name. Pixels only break ties." },
      { n: "4", title: "Check", body: "Your safety settings and the injection guard decide locally, from the target's real name. The model can't skip them." },
      { n: "5", title: "Act and settle", body: "Oxidive acts, then waits for the app in front to settle before it looks again." },
    ],
  },
  point: {
    id: "point",
    title: "Point at it. Ask about it.",
    lead: "Put the mouse on a control and ask “What does this do?” or “Cái này để làm gì?”. Oxidive marks the control under the pointer and answers about it, without clicking.",
    alt: "Oxidive explains AutoFill & Passwords in System Settings: the setting that fills in your saved passwords and logins. In tests, 6 of 6 answers were about the item under the mouse, against 0 of 6 before.",
    stat: "6 of 6 answers about the right item in System Settings, Finder and Chrome, against 0 of 6 before.",
  },
  game: {
    id: "games",
    title: "Fast enough for games",
    lead: "Some games need reactions within tens of milliseconds, faster than any model answers. Game mode runs a local reflex that looks at the screen about every 20 ms and presses the keys itself.",
    label: "Demo: Oxidive plays Chrome's dinosaur game for 3 minutes and 186 jumps, looking at the screen every 23 ms with no human input.",
    caption: "Chrome Dino on a Mac: no game code, no API, just the screen and the keyboard. Part of the video runs at 10× speed, as marked.",
    points: [
      "Three reflexes: jump games, fly-through-the-gap games, and games where notes fall onto targets.",
      "Each finds the player and measures speed and key lag from what it sees.",
      "Turn-based games such as 2048 run on the normal planner, which reads the board as text.",
    ],
    link: "How Game mode works",
  },
  measured: {
    id: "measured",
    title: "Measured, not promised",
    lead: "Every release is run against a live regression of about 35 tasks on a real Mac before it reaches the Stable channel. The changelog lists the numbers, and the tasks that failed.",
    items: [
      { value: "32/35", label: "regression tasks passed by 0.12.10 with an OpenAI planner, in 423 s for the whole set" },
      { value: "2.6×", label: "faster on multi-step tasks since 0.9.6: plan once with a stronger model, then act with Gemini Live" },
      { value: "41/45", label: "web tasks passed with the Chrome link, against 26 of 45 without it; median 6.5 s instead of 16.9 s" },
      { value: "0.15 s", label: "from the planner's command to the click going out" },
    ],
    link: "Read the changelog",
  },
  privacy: {
    id: "privacy",
    title: "What leaves your Mac",
    lead: "Oxidive has no account, no server of its own and no analytics. Screenshots go to the planner you chose, and only while a task runs.",
    rules: [
      {
        what: "Screenshots and control names",
        small: "512 px wide, and the names of on-screen controls",
        verdict: "Only during a task",
        tone: "allow",
        how: "Sent to the planner you chose, and only while a task runs. The menu bar shows when the screen is shared. Oxidive's own windows are never in them, and private mode limits them to one app.",
      },
      {
        what: "Secrets on screen",
        small: "API keys, tokens, private keys, card numbers",
        verdict: "Replaced",
        tone: "never",
        how: "Found in anything read from the screen, a document or the clipboard, and replaced with a placeholder before text goes to the planner.",
      },
      {
        what: "Passwords and sign-ins",
        verdict: "Never touched",
        tone: "never",
        how: "Password fields are never read or typed into. Sign-ins and verification codes are handed to you.",
      },
      {
        what: "Runs, logs and keys",
        verdict: "Stay on your Mac",
        tone: "never",
        how: "Every run is kept as JSON lines in your Library folder, logs in ~/Library/Logs/Oxidive, keys in your Keychain.",
      },
      {
        what: "Telemetry and analytics",
        verdict: "None",
        tone: "never",
        how: "Updates are checked on GitHub Releases. Crash reports stay on your Mac until you copy them yourself.",
      },
    ] as { what: string; small?: string; verdict: string; tone: "never" | "allow"; how: string }[],
    footnote: "With a local model through Ollama or LM Studio and speech recognition on the Mac, nothing about a task leaves your Mac. This website has no cookies and no analytics either.",
    link: "Privacy in detail",
  },
  compare: {
    id: "compare",
    title: "How it compares",
    lead: "The big assistants can drive a computer too. Oxidive is the open one that runs as its own small app on your Mac, with the model you pick.",
    question: "Question",
    cols: ["Oxidive", "ChatGPT Skydive", "Claude computer use"],
    rows: [
      { q: "Open source", cells: ["Yes, Apache 2.0", "No", "No"] },
      { q: "Runs as", cells: ["A menu-bar app on your Mac", "Part of the ChatGPT desktop app", "Part of Claude's apps and API"] },
      { q: "Model", cells: ["Gemini Live by default, or any OpenAI-compatible API, including local models", "OpenAI's", "Claude"] },
      { q: "Cost", cells: ["Your own API key (Gemini has a free tier), or your Claude or ChatGPT plan through their CLIs", "ChatGPT plan", "Claude plan or API"] },
    ],
    extras: "Oxidive's own extras: it finds buttons by their Accessibility names before looking at pixels, works in the background without taking your pointer, and has Undo, private mode and an MCP server for other agents.",
    note: "Independent project, not affiliated with OpenAI or Anthropic.",
  },
  features: {
    id: "features",
    title: "Everything else it does",
    items: [
      { title: "Voice, your way", body: "Push to talk or hands free, which tells speech from noise and leaves talk between people alone. Click the sentence it heard to fix it. Talk over a running task to change it." },
      { title: "Move around a page", body: "\"Scroll down\", \"start scrolling\" until \"stop\", \"jump to the pricing section\", \"find warranty\", \"next slide\". In English or Vietnamese, at once, without the planner." },
      { title: "Act, Guide, Dry run", body: "Do it, show me where, or plan without touching anything. Press Tab in the bar to switch." },
      { title: "Undo and a flight recorder", body: "\"Undo\" puts back files a task moved or renamed and takes out only the words it typed. Details shows every step with its timing, and every run is kept on your Mac." },
      { title: "Recipes, links and schedules", body: "Save a task that went well and repeat it without the model. Start one from Raycast, Shortcuts or an oxidive:// link, or every day at 08:30." },
      { title: "Your MCP servers", body: "Add local MCP servers and their tools join Oxidive's. Other agents can drive Oxidive through its own MCP server." },
      { title: "Chrome link", body: "Click and fill pages by name, call the tools a page declares through WebMCP, or run web tasks in a Chrome window behind your work.", tag: "Beta" },
      { title: "From your iPhone", body: "An iPhone app that watches and drives your Mac over your own network, paired with a six-digit code.", tag: "Coming soon" },
      { title: "Updates itself", body: "New versions install between tasks, only when signed by the same developer and notarized. Pick Stable or Beta." },
    ] as { title: string; body: string; tag?: string }[],
  },
  faq: { id: "faq" },
  get: {
    id: "get",
    title: "Get Oxidive",
    lead: "Download the app, open it, and a setup window walks you through permissions and a key in about a minute.",
    platformsLabel: "Requirements",
    platforms: [
      { name: "Mac", note: "Apple silicon, macOS 14 or later", pill: "Beta", tone: "go" },
      { name: "A planner", note: "A free Gemini key, any OpenAI-compatible API, or Claude Code or Codex", pill: "Your choice", tone: "go" },
      { name: "Intel Macs, Windows, Linux", note: "No app", pill: "Not yet", tone: "no" },
    ] as { name: string; note: string; pill: string; tone: "go" | "test" | "no" }[],
    download: "Download the DMG",
    downloadNote: "Signed and notarized by Apple. Drag Oxidive to Applications.",
    codeTitle: "Or with Homebrew (Terminal)",
    copy: "Copy",
    copied: "Copied",
    selected: "Selected",
    noteBefore: "Step by step, with the setup window, in ",
    noteLink: "Install",
    noteAfter: ".",
  },
} as const;
