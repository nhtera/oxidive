// SPDX-License-Identifier: Apache-2.0

import { landing } from "@/content/landing";
import { docLink } from "@/lib/site-links";

const t = landing.measured;

export function MeasuredBand() {
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head center">
          <p className="eyebrow">{t.eyebrow}</p>
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <dl className="stats">
          {t.items.map((s) => (
            <div className="stat" key={s.value}>
              <dt className="mono">{s.value}</dt>
              <dd>{s.label}</dd>
            </div>
          ))}
        </dl>
        <p className="band-more">
          <a className="more" href={docLink("changelog")}>
            {t.link} →
          </a>
        </p>
      </div>
    </section>
  );
}
