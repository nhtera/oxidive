// SPDX-License-Identifier: Apache-2.0

import { useEffect } from "react";

const REVEAL = ".band-head, .show, .flow-step, .tile, .stat, .rules, .compare-scroll, .faq, .get, .apps";
const GLOW = ".tile, .stat, .show-tab, .quick-steps a";

/**
 * The landing page's motion, all progressive: sections below the fold rise in
 * as they scroll into view (nothing already on screen is hidden, and without
 * script everything simply shows), and cards light up under the pointer.
 * Nothing moves for readers who asked for reduced motion.
 */
export function useLandingMotion() {
  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const vh = window.innerHeight;
    const els = Array.from(document.querySelectorAll<HTMLElement>(REVEAL)).filter((el) => el.getBoundingClientRect().top > vh * 0.92);
    const io = new IntersectionObserver(
      (list) => {
        for (const e of list) {
          if (!e.isIntersecting) continue;
          const el = e.target as HTMLElement;
          el.classList.add("is-in");
          io.unobserve(el);
          // Once in, the element is plain again (hover transitions work as usual).
          el.addEventListener("animationend", (ev) => ev.target === el && el.classList.remove("reveal", "is-in"));
        }
      },
      { rootMargin: "0px 0px -4% 0px" },
    );
    for (const el of els) {
      const sibs = el.parentElement ? Array.from(el.parentElement.children).filter((c) => c.matches(REVEAL)) : [];
      const i = Math.max(0, sibs.indexOf(el));
      el.style.animationDelay = `${Math.min(i, 4) * 60}ms`;
      el.classList.add("reveal");
      io.observe(el);
    }

    const move = (ev: PointerEvent) => {
      const card = (ev.target as Element | null)?.closest<HTMLElement>(GLOW);
      if (!card) return;
      const r = card.getBoundingClientRect();
      card.style.setProperty("--mx", `${ev.clientX - r.left}px`);
      card.style.setProperty("--my", `${ev.clientY - r.top}px`);
    };
    document.addEventListener("pointermove", move, { passive: true });
    return () => {
      io.disconnect();
      document.removeEventListener("pointermove", move);
      for (const el of els) el.classList.remove("reveal", "is-in");
    };
  }, []);
}
