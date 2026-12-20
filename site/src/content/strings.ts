// SPDX-License-Identifier: Apache-2.0

// The site's shared copy (header, footer, 404, docs chrome). English only.
// The landing page's copy is in landing.ts. Components never hold copy.

export const strings = {
  site: {
    name: "Oxidive",
    title: "Oxidive: tell your Mac what to do, and watch it happen",
    description:
      "Oxidive is a free, open-source macOS app that works your apps for you. Say or type a task and it clicks and types through your real apps, finding each button by its Accessibility name. Gemini Live, any OpenAI-compatible API, or the Claude Code or Codex you already use.",
  },
  release: {
    latest: "https://github.com/nhtera/oxidive/releases/latest",
  },
  llms: {
    summary:
      "Oxidive is an open-source macOS menu-bar app for live computer use. The user says or types a task; Oxidive looks at the screen, lists the front app's controls by their Accessibility names, asks a planner model for the next actions, checks each action locally against the user's safety settings, acts, and waits for the screen to settle. Planners: Gemini Live (default), any OpenAI-compatible API including local models, or the Claude Code or Codex CLI signed in on the Mac (no API key).",
    details: [
      "Status: beta. Signed and notarized DMG for Apple silicon Macs with macOS 14 or later, also as a Homebrew cask. Open source under the Apache 2.0 license: https://github.com/nhtera/oxidive",
      "Modes: Act (does it), Guide (points and draws, the user clicks), Dry run (plans only). Voice: push to talk or hands free, English and Vietnamese. Game mode: local reflexes for real-time games.",
      "Independent project, not affiliated with OpenAI or Anthropic.",
    ],
  },
  ogCard: {
    headline: "Tell your Mac what to do. Watch it happen.",
    sub: "Open source. Free. Voice in English and Vietnamese.",
    ask: "Turn on dark mode",
    repo: "github.com/nhtera/oxidive",
  },
  nav: {
    skip: "Skip to content",
    label: "Site",
    home: "Oxidive home",
    docs: "Docs",
    changelog: "Changelog",
    privacy: "Privacy",
    faq: "FAQ",
    github: "GitHub",
    cta: "Download",
  },
  footer: {
    ctaTitle: "Your Mac can take the clicks from here.",
    primary: "Download for Mac",
    secondary: "Read the docs",
    blurb: "An open-source macOS app that works your apps for you, by voice or by typing. Free, with the model you choose.",
    quiet: "This website has no cookies and no analytics.",
    product: {
      title: "Product",
      links: [
        { label: "How it works", hash: "how" },
        { label: "Point and ask", hash: "point" },
        { label: "Game mode", hash: "games" },
        { label: "Privacy", hash: "privacy" },
        { label: "FAQ", hash: "faq" },
      ],
    },
    docs: {
      title: "Docs",
      label: "Documentation",
      links: [
        { label: "Install", slug: "install" },
        { label: "Your first task", slug: "first-task" },
        { label: "Planners", slug: "planners" },
        { label: "Safety", slug: "safety" },
        { label: "Changelog", slug: "changelog" },
      ],
    },
    project: {
      title: "Project",
      github: "GitHub",
      links: [
        { label: "Releases", href: "https://github.com/nhtera/oxidive/releases" },
        { label: "Report an issue", href: "https://github.com/nhtera/oxidive/issues" },
        { label: "License", href: "https://github.com/nhtera/oxidive/blob/main/LICENSE" },
      ],
    },
    copyright: "Copyright 2026 The Oxidive authors. Licensed under Apache 2.0.",
    status: "Oxidive is beta software. Independent project, not affiliated with OpenAI or Anthropic.",
  },
  notFound: {
    metaTitle: "Page not found · Oxidive",
    code: "404",
    title: "This page isn't here",
    body: "The link may be old, or the page moved. The docs and the home page are a good place to start.",
    home: "Go to the home page",
    docs: "Read the docs",
  },
  docs: {
    titleSuffix: " · Oxidive docs",
    navLabel: "Docs",
    menu: "Docs menu",
    search: "Search docs",
    searchShortcut: "⌘K",
    searchEmpty: (q: string) => `No page matches “${q}”. Try a shorter word.`,
    searchLoading: "Loading…",
    searchError: "Search could not load. Try again.",
    toc: "On this page",
    pager: "Previous and next page",
    previous: "Previous",
    next: "Next",
    edit: "Edit this page on GitHub",
    lastUpdated: "Last updated",
    copy: "Copy",
    copied: "Copied",
    selected: "Selected",
    codeLabel: "Code",
    tableLabel: "Table",
    indexSections: "Sections",
  },
} as const;
