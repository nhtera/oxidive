// SPDX-License-Identifier: Apache-2.0

import { useEffect, useState } from "react";
import { landing } from "@/content/landing";

const ASKS = landing.hero.asks;

/**
 * The app's ask bar, drawn in HTML: it types example requests one after
 * another, with the voice wave and a status line, like the real bar.
 * Decorative motion only: every request is also in the HTML as a list for
 * screen readers, and with reduced motion the bar shows the first one still.
 */
export function AskBar() {
  const [i, setI] = useState(0);
  const [n, setN] = useState(ASKS[0].text.length);
  const [phase, setPhase] = useState<"type" | "hold" | "erase">("hold");

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const text = ASKS[i].text;
    let t: number;
    if (phase === "type") t = window.setTimeout(() => (n < text.length ? setN(n + 1) : setPhase("hold")), 38 + Math.random() * 40);
    else if (phase === "hold") t = window.setTimeout(() => setPhase("erase"), 2400);
    else t = window.setTimeout(() => {
      if (n > 0) setN(Math.max(0, n - 3));
      else {
        setI((i + 1) % ASKS.length);
        setPhase("type");
      }
    }, 18);
    return () => window.clearTimeout(t);
  }, [i, n, phase]);

  const ask = ASKS[i];
  const done = phase === "hold";
  return (
    <div className="askbar-wrap">
      <ul className="sr-only" aria-label={landing.hero.barLabel}>
        {ASKS.map((a) => (
          <li key={a.text} lang={a.lang}>
            {a.text}
          </li>
        ))}
      </ul>
      <div className={`askbar${done ? " is-done" : ""}`} aria-hidden="true">
        <span className="askbar-wave">
          {Array.from({ length: 7 }, (_, k) => (
            <i key={k} style={{ animationDelay: `${(k * 0.13) % 0.7}s` }} />
          ))}
        </span>
        <span className="askbar-text" lang={ask.lang}>
          {ask.text.slice(0, n)}
          <span className="askbar-caret" />
        </span>
        <span className="askbar-status">
          <span className="askbar-ring" />
          {ask.status}
        </span>
        <svg className="askbar-cursor" viewBox="0 0 32 32" width="34" height="34">
          <path d="M5 3l22 10-9.5 3.2L14 26z" />
        </svg>
      </div>
    </div>
  );
}
