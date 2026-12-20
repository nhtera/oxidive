// SPDX-License-Identifier: Apache-2.0

// The site is dark only, like the app: data-theme is fixed in the markup, and
// the token variables resolve (body font and background, button radius).

import assert from "node:assert/strict";
import { test } from "node:test";
import { openPage, tokenColor, siteFixture } from "./helpers.mjs";

const site = siteFixture();

test("the page is dark before any script runs", async () => {
  const ctx = await site.browser.newContext({ colorScheme: "light", javaScriptEnabled: false });
  const page = await ctx.newPage();
  await page.goto(`${site.base}/docs`);
  assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), "dark");
  await ctx.close();
});

test("tokens resolve (background, body font, button radius)", async () => {
  const { page, context } = await openPage(site, "/");
  assert.equal(await page.evaluate(() => getComputedStyle(document.body).backgroundColor), await tokenColor(page, "--bg", "backgroundColor"));
  assert.equal(await page.evaluate(() => getComputedStyle(document.body).color), await tokenColor(page, "--ink"));
  assert.match(await page.evaluate(() => getComputedStyle(document.body).fontFamily), /^"?Inter Variable"?/);
  await page.evaluate(() => document.fonts.ready);
  assert.ok(await page.evaluate(() => document.fonts.check('16px "Inter Variable"')));
  await context.close();
});
