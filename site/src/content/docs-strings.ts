// SPDX-License-Identifier: Apache-2.0

// Copy for the docs chrome that strings.ts does not carry. English only.
export const docsStrings = {
  searchPlaceholder: "Search docs",
  searchResults: "Search results",
  searchHint: "Type to search titles, headings and text.",
  searchStatus: (n: number) => (n === 1 ? "1 result" : `${n} results`),
  sidebar: "Docs",
  copyFailed: "Copy failed",
  quickTitle: "Start in three steps",
  quick: [
    { n: "1", title: "Install", body: "Download the DMG or use Homebrew, then open Oxidive.", slug: "install" },
    { n: "2", title: "Allow and pick a planner", body: "The setup window asks for two permissions and a planner, in about a minute.", slug: "install" },
    { n: "3", title: "Ask", body: "Press Option+Space and type, or hold Right Option and say it.", slug: "first-task" },
  ],
  icons: {
    overview: "eye",
    install: "download",
    "first-task": "cursor",
    modes: "apps",
    voice: "mic",
    planners: "key",
    automation: "play",
    "game-mode": "room",
    shortcuts: "search",
    safety: "shield",
    privacy: "lock",
    troubleshooting: "nobot",
    changelog: "moon",
    development: "code",
  } as Record<string, string>,
} as const;
