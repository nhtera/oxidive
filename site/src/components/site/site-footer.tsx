// SPDX-License-Identifier: Apache-2.0

import { strings } from "@/content/strings";
import { docLink } from "@/lib/site-links";
import { REPO_URL } from "@/lib/urls";
import { Brand } from "./brand";
import { Icon } from "./icons";

const t = strings.footer;

/** Grouped links. The landing page ends with its own call to action. */
export function SiteFooter() {
  return (
    <footer className="site-foot">
      <div className="wrap foot-grid">
        <div className="foot-brand">
          <Brand />
          <p>{t.blurb}</p>
          <p className="foot-quiet">
            <Icon name="lock" />
            {t.quiet}
          </p>
        </div>
        <nav className="foot-col" aria-label={t.product.title}>
          <p>{t.product.title}</p>
          {t.product.links.map((l) => (
            <a key={l.hash} href={`/#${l.hash}`}>
              {l.label}
            </a>
          ))}
        </nav>
        <nav className="foot-col" aria-label={t.docs.label}>
          <p>{t.docs.title}</p>
          {t.docs.links.map((l) => (
            <a key={l.slug} href={docLink(l.slug)}>
              {l.label}
            </a>
          ))}
        </nav>
        <nav className="foot-col" aria-label={t.project.title}>
          <p>{t.project.title}</p>
          <a href={REPO_URL}>{t.project.github}</a>
          {t.project.links.map((l) => (
            <a key={l.href} href={l.href}>
              {l.label}
            </a>
          ))}
        </nav>
      </div>
      <div className="wrap foot-bottom">
        <span>{t.copyright}</span>
        <span>{t.status}</span>
      </div>
    </footer>
  );
}
