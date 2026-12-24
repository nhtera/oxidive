// SPDX-License-Identifier: Apache-2.0

// Every variable the site's CSS uses is defined in tokens.css (or is one of
// the site's few layout variables), and the palette lives only there: no hex
// colours in the other stylesheets.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const here = new URL(".", import.meta.url);
const read = (rel: string) => readFileSync(new URL(rel, here), "utf8");

const tokens = read("./tokens.css");
const defined = new Set([...tokens.matchAll(/(--[a-z0-9-]+)\s*:/g)].map((m) => m[1]));

/** The only variables the site defines outside tokens.css (src/styles/site.css). */
export const SITE_VARIABLES = ["--wrap", "--gutter", "--show-light", "--show-dark", "--bezel"];

const FILES = ["./site.css", "./landing.css", "./docs.css", "../lib/shiki.ts"];
const used = (source: string) => [...new Set([...source.matchAll(/var\((--[a-z0-9-]+)/g)].map((m) => m[1]))];

for (const file of FILES) {
  test(`tokens used by ${file} exist in tokens.css`, () => {
    const undefinedNames = used(read(file)).filter((name) => !defined.has(name) && !SITE_VARIABLES.includes(name));
    assert.deepEqual(undefinedNames, [], `not defined in tokens.css: ${undefinedNames.join(", ")}`);
  });
}

test("the site defines only its layout variables outside tokens.css", () => {
  for (const file of ["./site.css", "./landing.css", "./docs.css"]) {
    const own = [...read(file).matchAll(/^\s*(--[a-z0-9-]+)\s*:/gm)].map((m) => m[1]);
    assert.deepEqual(own.filter((n) => !SITE_VARIABLES.includes(n)), [], file);
  }
});

test("tokens.css defines the dark theme and the font and radius variables", () => {
  assert.match(tokens, /:root,\s*\[data-theme="dark"\]\s*\{/);
  for (const name of ["--font-sans", "--font-mono", "--radius-seg", "--radius-ctl", "--radius-row", "--radius-panel", "--radius-dialog", "--accent", "--amber"]) {
    assert.ok(defined.has(name), name);
  }
});

test("the app's teal and amber are the accent colours", () => {
  // app/Sources/Oxidive/Theme.swift: teal (0.18, 0.80, 0.74), amber (1.0, 0.72, 0.24).
  assert.match(tokens, /--accent: #2ECCBD;/);
  assert.match(tokens, /--amber: #FFB83D;/);
});

test("no palette outside tokens.css: no hex colours in the other stylesheets", () => {
  for (const file of ["./site.css", "./landing.css", "./docs.css"]) {
    assert.deepEqual(read(file).match(/#[0-9a-fA-F]{3,8}\b/g) ?? [], [], file);
  }
});
