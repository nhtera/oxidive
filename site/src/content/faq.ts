// SPDX-License-Identifier: Apache-2.0

// The landing page's questions. Plain text only: the page renders them as
// <details>, and the structured data (FAQPage) reuses the same list.

export interface Faq {
  q: string;
  a: string;
}

export const FAQ_TITLE = "Questions people ask first";

export const FAQ: readonly Faq[] = [
  {
    q: "Is it free?",
    a: "Yes. Oxidive is open source under the Apache 2.0 license. The planner is yours: a free Gemini API key works, so does any OpenAI-compatible API, and so does the Claude Code or Codex already signed in on your Mac, on the plan you already have.",
  },
  {
    q: "Does it need an API key?",
    a: "No. With Claude Code or Codex installed and signed in, Oxidive plans with them and needs no key. Gemini Live is the fastest choice, and its key is free to get.",
  },
  {
    q: "What does it send, and where?",
    a: "While a task runs, a small screenshot and the names of the on-screen controls go to the planner you chose. Nothing is sent between tasks. Secrets on screen are replaced before sending, password fields are never read, and your runs and logs stay on your Mac.",
  },
  {
    q: "Can it do something I didn't want?",
    a: "It acts on your real Mac, so start with things you can undo. Esc twice stops it anywhere. You can have it ask before send, delete or pay, keep it out of chosen apps, or limit it to one app. Text on screen that gives orders to an AI makes risky clicks ask you first.",
  },
  {
    q: "Does it speak Vietnamese?",
    a: "Yes. You can speak or type tasks in Vietnamese, it answers in Vietnamese, the whole interface is available in Vietnamese, and Vietnamese speech can be recognized on the Mac itself.",
  },
  {
    q: "What do I need to run it?",
    a: "A Mac with Apple silicon and macOS 14 or later. It asks for Accessibility and Screen Recording, and for voice, the microphone and speech recognition.",
  },
  {
    q: "Is there a Windows, Linux or Intel Mac version?",
    a: "Not yet. Oxidive is built for Apple silicon Macs first.",
  },
];
