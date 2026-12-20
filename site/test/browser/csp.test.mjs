// SPDX-License-Identifier: Apache-2.0

// The pages under their production headers: the test server applies the
// build's `_headers` with its own parser (scripts/headers-file.mjs), so a
// script the CSP does not allow (an unhashed inline script, a changed
// hydration payload) shows up here as a violation, and the page must still
// hydrate and work.

import assert from "node:assert/strict";
import { test } from "node:test";
import { siteFixture } from "./helpers.mjs";

const site = siteFixture();

async function open(path) {
  const context = await site.browser.newContext({ reducedMotion: "reduce" });
  await context.addInitScript(() => {
    window.__cspViolations = [];
    document.addEventListener("securitypolicyviolation", (e) => window.__cspViolations.push(`${e.violatedDirective} ${e.blockedURI || "inline"} ${e.sample || ""}`));
  });
  const page = await context.newPage();
  const response = await page.goto(site.base + path);
  await page.waitForLoadState("networkidle");
  return { page, context, response };
}

for (const path of ["/", "/docs", "/docs/privacy", "/docs/changelog", "/docs/first-task", "/nope"]) {
  test(`${path}: served with a CSP, no violation, hydrated`, async () => {
    const { page, context, response } = await open(path);
    const csp = (await response.allHeaders())["content-security-policy"] ?? "";
    // The static 404 has no inline script, so it needs no hash.
    assert.match(csp, path === "/nope" ? /script-src 'self';/ : /script-src 'self'( 'sha256-[A-Za-z0-9+/=]+')+;/);
    assert.ok(!/script-src[^;]*'unsafe-inline'/.test(csp), "no 'unsafe-inline' for scripts");
    assert.equal((await response.allHeaders())["x-frame-options"], "DENY");
    if (path !== "/nope") {
      // Hydrated: React has attached to the header (its handlers are live).
      await page.waitForFunction(() => Object.keys(document.querySelector(".site-head") ?? {}).some((k) => k.startsWith("__reactFiber")));
    }
    assert.deepEqual(await page.evaluate(() => window.__cspViolations), []);
    await context.close();
  });
}

test("docs search loads its code and index under the CSP", async () => {
  const { page, context } = await open("/docs");
  await page.keyboard.press("Control+k");
  await page.locator("dialog[open] input").fill("model");
  await page.locator("dialog[open] .results a").first().waitFor();
  assert.deepEqual(await page.evaluate(() => window.__cspViolations), []);
  await context.close();
});
