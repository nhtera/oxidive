// SPDX-License-Identifier: Apache-2.0

// Inline code that is a keyboard shortcut (`⌘⇧R`, `Ctrl+K`) renders as <kbd>.
// A chord has at least one modifier, so a plain `K` or `Esc` stays code.
const KEY = String.raw`(?:[A-Za-z0-9]|F\d{1,2}|Esc|Tab|Space|Enter|Return|Delete|Backspace|Up|Down|Left|Right|[,.;/\\\[\]'=-])`;
const MODIFIER_WORD = String.raw`(?:Ctrl|Control|Alt|Option|Shift|Cmd|Command|Win|Meta)`;
const SYMBOLS = new RegExp(String.raw`^[⌘⇧⌥⌃]+(?:${KEY})?$`);
const WORDS = new RegExp(String.raw`^(?:${MODIFIER_WORD}\+)+${KEY}$`);

export function isKeyChord(text: string): boolean {
  return SYMBOLS.test(text) || WORDS.test(text);
}

// Bold text in the docs that names keys (**Option+Space**, **Esc**,
// **Right Option**, **Command+Comma**) renders as keycaps, one per key.
const BOLD_KEY = String.raw`(?:Command|Option|Control|Shift|Right Option|Left Option|Right Command|Fn|Esc|Escape|Return|Enter|Tab|Space|Delete|Comma|Period|Up|Down|Left|Right|F\d{1,2}|[A-Z0-9])`;
const BOLD_KEYS = new RegExp(String.raw`^${BOLD_KEY}(?:\+${BOLD_KEY})*$`);

/** The keys of a bold key name, or null when the text is not one. */
export function boldKeys(text: string): string[] | null {
  return BOLD_KEYS.test(text) ? text.split("+") : null;
}
