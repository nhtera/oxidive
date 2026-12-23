// SPDX-License-Identifier: Apache-2.0

import { landing } from "@/content/landing";

const t = landing.bento;

/** Features as a bento grid: each tile has a small picture of the feature drawn in HTML. */
export function Bento() {
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head center">
          <p className="eyebrow">{t.eyebrow}</p>
          <h2>{t.title}</h2>
        </div>
        <div className="bento">
          <article className="tile tile-voice">
            <div className="tile-art wave-art" aria-hidden="true">
              {Array.from({ length: 28 }, (_, k) => (
                <i key={k} style={{ animationDelay: `${((k * 7) % 11) / 10}s` }} />
              ))}
            </div>
            <h3>{t.voice.title}</h3>
            <p>{t.voice.body}</p>
            <ul className="seg" aria-label="Voice modes">
              {t.voice.modes.map((m, k) => (
                <li key={m} className={k === 1 ? "on" : undefined}>
                  {m}
                </li>
              ))}
            </ul>
          </article>
          <article className="tile tile-safety">
            <div className="tile-art" aria-hidden="true">
              <div className="mini-card">
                <b>{t.safety.cardTitle}</b>
                <span>{t.safety.cardBody}</span>
                <span className="mini-actions">
                  <em>{t.safety.cancel}</em>
                  <strong>{t.safety.go}</strong>
                </span>
              </div>
            </div>
            <h3>{t.safety.title}</h3>
            <p>{t.safety.body}</p>
          </article>
          <article className="tile tile-planners">
            <h3>{t.planners.title}</h3>
            <p>{t.planners.body}</p>
            <ul className="chips">
              {t.planners.chips.map((c) => (
                <li key={c}>{c}</li>
              ))}
            </ul>
          </article>
          <article className="tile tile-page">
            <h3>{t.page.title}</h3>
            <p>{t.page.body}</p>
            <ul className="chips chips-mono">
              {t.page.chips.map((c) => (
                <li key={c} lang={c === "cuộn xuống" ? "vi" : undefined}>
                  “{c}”
                </li>
              ))}
            </ul>
          </article>
          <article className="tile">
            <h3>{t.undo.title}</h3>
            <p>{t.undo.body}</p>
          </article>
          <article className="tile">
            <h3>{t.memory.title}</h3>
            <p>{t.memory.body}</p>
          </article>
          <article className="tile">
            <h3>{t.links.title}</h3>
            <p>{t.links.body}</p>
          </article>
          <article className="tile tile-iphone">
            <span className="tag">{t.iphone.tag}</span>
            <h3>{t.iphone.title}</h3>
            <p>{t.iphone.body}</p>
          </article>
        </div>
      </div>
    </section>
  );
}
