// SPDX-License-Identifier: Apache-2.0

import { landing } from "@/content/landing";
import { docLink } from "@/lib/site-links";

const t = landing.privacy;

export function PrivacyBand() {
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head center">
          <p className="eyebrow">{t.eyebrow}</p>
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <div className="rules">
          {t.rules.map((rule) => (
            <div className="rule" key={rule.what}>
              <p className="rule-what">
                {rule.what}
                {rule.small ? <small>{rule.small}</small> : null}
              </p>
              <p className="rule-how">
                <span className={`verdict v-${rule.tone}`}>{rule.verdict}</span>
                {rule.how}
              </p>
            </div>
          ))}
        </div>
        <p className="footnote band-more">
          {t.footnote}{" "}
          <a href={docLink("privacy")}>{t.link}</a>.
        </p>
      </div>
    </section>
  );
}
