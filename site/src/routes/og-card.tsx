// SPDX-License-Identifier: Apache-2.0

import { createFileRoute } from "@tanstack/react-router";
import { strings } from "@/content/strings";

const t = strings.ogCard;

// The share card, 1200×630, rendered with the site's tokens and fonts and
// captured to public/og.png by `npm run og` (test/og-capture.mjs). Not linked
// from anywhere, not in the sitemap or llms.txt, and noindex.
export const Route = createFileRoute("/og-card")({
  head: () => ({ meta: [{ title: `${strings.site.name} share card` }, { name: "robots", content: "noindex" }] }),
  component: OgCard,
});

function OgCard() {
  return (
    <main id="main" className="og-card" data-og-card="">
      <div className="og-brand">
        <img className="brand-mark" src="/favicon.svg" alt="" width={56} height={56} />
        {strings.site.name}
      </div>
      <h1>{t.headline}</h1>
      <p className="og-sub">{t.sub}</p>
      <div className="og-bar">
        <span className="og-dot" aria-hidden="true" />
        <span>{t.ask}</span>
        <span className="og-send" aria-hidden="true">
          ↑
        </span>
      </div>
      <span className="og-repo">{t.repo}</span>
    </main>
  );
}
