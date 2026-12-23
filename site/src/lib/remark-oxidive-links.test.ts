// SPDX-License-Identifier: Apache-2.0

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { evaluate } from "@mdx-js/mdx";
import { createElement } from "react";
import * as runtime from "react/jsx-runtime";
import { renderToStaticMarkup } from "react-dom/server";
import remarkGfm from "remark-gfm";
import remarkOxidiveLinks, { rewriteUrl, type OxidiveLinksOptions } from "./remark-oxidive-links.ts";

const repoRoot = new URL("../../..", import.meta.url).pathname.replace(/\/$/, "");
const contentDir = `${repoRoot}/site/content/docs`;
const opts: OxidiveLinksOptions = {
  repoRoot,
  contentDir,
  published: new Map([
    ["docs/README.md", ""],
    ["docs/privacy.md", "privacy"],
    ["docs/safety.md", "safety"],
    ["docs/CHANGELOG.md", "changelog"],
    ["test/hostile.md", "hostile"],
  ]),
};

/** Compile Markdown the way the site does (format md + GFM + the plugin) and render it. */
async function render(md: string, contentRel = "privacy.md"): Promise<string> {
  const { default: Content } = await evaluate(
    { value: md, path: `${contentDir}/${contentRel}` },
    { ...runtime, format: "md", remarkPlugins: [[remarkOxidiveLinks, opts], remarkGfm] },
  );
  return renderToStaticMarkup(createElement(Content));
}

test("links resolve from the doc's real location; published docs become site links", () => {
  assert.equal(rewriteUrl("safety.md", "docs/privacy.md", opts), "/docs/safety");
  assert.equal(rewriteUrl("safety.md#always-on", "docs/privacy.md", opts), "/docs/safety#always-on");
  assert.equal(rewriteUrl("CHANGELOG.md", "docs/privacy.md", opts), "/docs/changelog");
  assert.equal(rewriteUrl("README.md", "docs/privacy.md", opts), "/docs");
});

test("links to unpublished docs and repository files go to GitHub", () => {
  assert.equal(rewriteUrl("../LICENSE", "docs/privacy.md", opts), "https://github.com/nhtera/oxidive/blob/main/LICENSE");
  assert.equal(rewriteUrl("../README.md#install", "docs/privacy.md", opts), "https://github.com/nhtera/oxidive/blob/main/README.md#install");
  assert.equal(rewriteUrl("DEVELOPMENT.md", "docs/privacy.md", opts), "https://github.com/nhtera/oxidive/blob/main/docs/DEVELOPMENT.md");
  assert.equal(rewriteUrl("../core/src/", "docs/privacy.md", opts), "https://github.com/nhtera/oxidive/tree/main/core/src");
});

test("anchors and allowed schemes pass; other schemes and missing files fail", () => {
  assert.equal(rewriteUrl("#what-leaves", "docs/privacy.md", opts), "#what-leaves");
  assert.equal(rewriteUrl("https://example.com/a", "docs/privacy.md", opts), "https://example.com/a");
  assert.equal(rewriteUrl("mailto:security@oxidive.erai.dev", "docs/safety.md", opts), "mailto:security@oxidive.erai.dev");
  for (const bad of ["javascript:alert(1)", "JavaScript:alert(1)", "data:text/html,x", "http://example.com", "//evil.example/x", "vbscript:x"]) {
    assert.throws(() => rewriteUrl(bad, "docs/privacy.md", opts), /only https: and mailto:/, bad);
  }
  assert.throws(() => rewriteUrl("nope.md", "docs/privacy.md", opts), /does not exist/);
  assert.throws(() => rewriteUrl("../../../../etc/passwd", "docs/README.md", opts), /outside the repository/);
  assert.throws(() => rewriteUrl("../../x", "docs/privacy.md", opts), /outside the repository/);
});

test("links are rewritten on the tree, never inside code", async () => {
  const html = await render("See [sec](safety.md) and `[x](safety.md)`.\n\n```md\n[y](safety.md)\n```\n\n[ref][r]\n\n[r]: ../LICENSE\n");
  assert.match(html, /href="\/docs\/safety"/);
  assert.match(html, /<code>\[x\]\(safety\.md\)<\/code>/);
  assert.match(html, /\[y\]\(safety\.md\)/);
  assert.match(html, /href="https:\/\/github\.com\/nhtera\/oxidive\/blob\/main\/LICENSE"/);
});

test("the hostile fixture renders inert", async () => {
  const fixture = readFileSync(new URL("../../test/fixtures/hostile.md", import.meta.url), "utf8").replace(/\[javascript link\]\(javascript:alert\(1\)\)\n/, "");
  const html = await render(fixture, "hostile.md");
  assert.match(html, /\{process\.env\.HOME\}/);
  assert.match(html, /\{\{base_url\}\}\/users\/\{\{id\}\}/);
  assert.match(html, /Map&lt;string, number&gt;/);
  for (const bad of ["<script", "onerror", "onclick", "<img", "<div", "a comment"]) assert.ok(!html.includes(bad), bad);
  await assert.rejects(render("[x](javascript:alert(1))", "hostile.md"), /only https: and mailto:/);
});

test("images fail the build", async () => {
  await assert.rejects(render("![logo](logo.png)"), /images are not supported/);
  await render("![The bar](/docs-images/bar.jpg)");
});

test("files outside content/docs are left alone; unknown generated files fail", async () => {
  const { default: Content } = await evaluate({ value: "[x](nope.md)", path: "/elsewhere/page.md" }, { ...runtime, format: "md", remarkPlugins: [[remarkOxidiveLinks, opts]] });
  assert.match(renderToStaticMarkup(createElement(Content)), /href="nope\.md"/);
  await assert.rejects(render("text", "unknown.md"), /not a published doc/);
});
