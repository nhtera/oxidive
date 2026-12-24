// SPDX-License-Identifier: Apache-2.0

import { Link } from "@tanstack/react-router";
import { Icon, type IconName } from "@/components/site/icons";
import { docsStrings } from "@/content/docs-strings";
import { nav } from "@/lib/site-links";

const iconOf = (slug: string) => (docsStrings.icons[slug] ?? "code") as IconName;

/** The /docs index: three quick-start steps, then each nav section with a card per page. */
export function IndexCards() {
  return (
    <>
      <section className="quick" aria-labelledby="quick-start">
        <h2 id="quick-start">{docsStrings.quickTitle}</h2>
        <ol className="quick-steps">
          {docsStrings.quick.map((s) => (
            <li key={s.n}>
              <Link to="/docs/$" params={{ _splat: s.slug }}>
                <span className="quick-n" aria-hidden="true">
                  {s.n}
                </span>
                <strong>{s.title}</strong>
                <span>{s.body}</span>
              </Link>
            </li>
          ))}
        </ol>
      </section>
      {nav.sections.map((section) => (
        <section key={section.title} aria-labelledby={`sec-${section.title}`.replace(/\W+/g, "-")}>
          <h2 id={`sec-${section.title}`.replace(/\W+/g, "-")}>{section.title}</h2>
          <ul className="cards">
            {section.pages.map((page) => (
              <li key={page.slug}>
                <Link to="/docs/$" params={{ _splat: page.slug }}>
                  <span className="card-icon" aria-hidden="true">
                    <Icon name={iconOf(page.slug)} />
                  </span>
                  <strong>{page.title}</strong>
                  <span>{page.description}</span>
                </Link>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </>
  );
}
