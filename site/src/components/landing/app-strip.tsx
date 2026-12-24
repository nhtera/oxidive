// SPDX-License-Identifier: Apache-2.0

import { landing } from "@/content/landing";

const t = landing.apps;

/** App names drifting by (twice, for a seamless loop; the copy is hidden from screen readers). */
export function AppStrip() {
  return (
    <section className="apps" aria-label={t.label}>
      <p className="apps-label">{t.label}</p>
      <div className="apps-track">
        <ul className="apps-row">
          {t.items.map((a) => (
            <li key={a}>{a}</li>
          ))}
        </ul>
        <ul className="apps-row" aria-hidden="true">
          {t.items.map((a) => (
            <li key={a}>{a}</li>
          ))}
        </ul>
      </div>
    </section>
  );
}
