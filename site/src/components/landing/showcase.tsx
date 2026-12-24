// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef, useState } from "react";
import { landing } from "@/content/landing";
import { DemoVideo } from "./demo-video";

const t = landing.showcase;

/** Demos behind a tab list: the text on the left, the clip in a window on the right. */
export function Showcase() {
  const [id, setId] = useState(t.items[0].id);
  const item = t.items.find((s) => s.id === id) ?? t.items[0];
  // A tour: the next demo every few seconds while the section is on screen,
  // until the reader picks one (or asked for reduced motion).
  const [touring, setTouring] = useState<boolean | null>(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = box.current;
    if (!el || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const io = new IntersectionObserver(([e]) => setTouring((was) => (was === null ? null : e.isIntersecting)), { threshold: 0.4 });
    io.observe(el);
    return () => io.disconnect();
  }, []);
  const next = () => {
    const i = t.items.findIndex((s) => s.id === id);
    setId(t.items[(i + 1) % t.items.length].id);
  };
  const pick = (to: string) => {
    setTouring(null);
    setId(to);
  };
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head center">
          <p className="eyebrow">{t.eyebrow}</p>
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <div className="show" ref={box}>
          <div className="show-tabs" role="tablist" aria-label={t.tabsLabel}>
            {t.items.map((s) => (
              <button
                key={s.id}
                type="button"
                role="tab"
                id={`tab-${s.id}`}
                aria-selected={s.id === id}
                aria-controls="show-panel"
                className="show-tab"
                onClick={() => pick(s.id)}
              >
                <span className="show-tab-label">{s.label}</span>
                <span className="show-tab-title">{s.title}</span>
                <span className="show-tab-body">{s.body}</span>
                {s.id === id && touring ? <span className="show-tab-progress" aria-hidden="true" onAnimationEnd={next} /> : null}
              </button>
            ))}
          </div>
          <div className="show-panel" id="show-panel" role="tabpanel" aria-labelledby={`tab-${item.id}`}>
            <div className="window">
              <div className="window-bar" aria-hidden="true">
                <i />
                <i />
                <i />
                <span>{item.title}</span>
              </div>
              {item.kind === "video" ? (
                <DemoVideo key={item.id} src={item.src} poster={item.poster ?? ""} label={item.alt} width={1280} height={720} />
              ) : (
                <img key={item.id} className="show-img" src={item.src} alt={item.alt} width={1920} height={1080} decoding="async" />
              )}
            </div>
            <div className="show-mobile-body">
              {t.items.map((s) => (
                <p key={s.id} className={s.id === id ? "on" : undefined}>
                  {s.body}
                </p>
              ))}
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
