// SPDX-License-Identifier: Apache-2.0

import { useState } from "react";
import { Segmented } from "@/components/site/segmented";
import { landing } from "@/content/landing";

const t = landing.shots;
type ShotId = (typeof t.items)[number]["id"];

/** Four real screenshots from the app, one at a time, behind a segmented switch. */
export function ShotsBand() {
  const [id, setId] = useState<ShotId>(t.items[0].id);
  const shot = t.items.find((s) => s.id === id) ?? t.items[0];
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head">
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <Segmented className="shot-tabs" label={t.tabsLabel} options={t.items.map((s) => ({ value: s.id, label: s.label }))} value={id} onChange={setId} />
        <figure className="shot">
          <div className="shot-frame">
            {t.items.map((s) => (
              <img
                key={s.id}
                src={`/media/${s.id}.webp`}
                alt={s.alt}
                width={1920}
                height={1080}
                loading={s.id === t.items[0].id ? "eager" : "lazy"}
                decoding="async"
                hidden={s.id !== id}
              />
            ))}
          </div>
          <figcaption aria-live="polite">{shot.caption}</figcaption>
        </figure>
      </div>
    </section>
  );
}
