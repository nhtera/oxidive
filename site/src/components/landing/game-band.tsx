// SPDX-License-Identifier: Apache-2.0

import { landing } from "@/content/landing";
import { docLink } from "@/lib/site-links";
import { DemoVideo } from "./demo-video";

const t = landing.game;

export function GameBand() {
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head">
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <div className="split split-media">
          <figure className="game-media">
            <DemoVideo src="/media/dino-42s.mp4" poster="/media/dino-42s-poster.webp" label={t.label} width={1280} height={720} />
            <figcaption>{t.caption}</figcaption>
          </figure>
          <div className="game-copy">
            <ul className="ticks">
              {t.points.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ul>
            <a className="more" href={docLink("game-mode")}>
              {t.link} →
            </a>
          </div>
        </div>
      </div>
    </section>
  );
}
