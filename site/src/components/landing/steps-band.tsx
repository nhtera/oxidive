// SPDX-License-Identifier: Apache-2.0

import { Icon } from "@/components/site/icons";
import { landing } from "@/content/landing";

const t = landing.steps;

export function StepsBand() {
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head center">
          <p className="eyebrow">{t.eyebrow}</p>
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <ol className="flow">
          {t.items.map((s) => (
            <li className={`flow-step${s.n === "4" ? " is-check" : ""}`} key={s.n}>
              <span className="flow-icon" aria-hidden="true">
                <Icon name={s.icon} />
              </span>
              <span className="flow-n">{s.n}</span>
              <h3>{s.title}</h3>
              <p>{s.body}</p>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}
