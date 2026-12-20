// SPDX-License-Identifier: Apache-2.0

import { landing } from "@/content/landing";

const t = landing.point;

export function PointBand() {
  return (
    <section className="band" id={t.id}>
      <div className="wrap split">
        <div className="band-head">
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
          <p className="stat-line">{t.stat}</p>
        </div>
        <div className="card-frame">
          <img src="/media/pointer-ask.webp" alt={t.alt} width={1600} height={900} loading="lazy" decoding="async" />
        </div>
      </div>
    </section>
  );
}
