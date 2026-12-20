// SPDX-License-Identifier: Apache-2.0

import { landing } from "@/content/landing";

const t = landing.steps;

export function StepsBand() {
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head">
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <ol className="steps">
          {t.items.map((s) => (
            <li className="step" key={s.n}>
              <span className="step-n" aria-hidden="true">
                {s.n}
              </span>
              <h3>{s.title}</h3>
              <p>{s.body}</p>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}
