// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef } from "react";

const RISE = 0.03;
const FALL = 0.16;
const SYLLABLES = 4.6; // a second

const rand = (n: number) => {
  const x = Math.sin(n * 127.1) * 43758.5453;
  return x - Math.floor(x);
};

/** A made-up voice: syllables of uneven loudness, with a short gap now and then. */
function voice(t: number): number {
  const s = t * SYLLABLES;
  const k = Math.floor(s);
  if (rand(k + 0.5) < 0.14) return 0;
  return (0.35 + 0.65 * rand(k)) * Math.sin(Math.PI * (s - k)) ** 0.6;
}

interface Props {
  /** Odd, so there is a middle bar. */
  bars: number;
  height: number;
  barWidth?: number;
  pitch?: number;
  /** Someone is speaking; otherwise the bars breathe. "loop" alternates by itself. */
  speaking: boolean | "loop";
}

/**
 * The app's voice wave (as in its VoiceMeter): bars open from the middle, the
 * newest sound is in the centre and runs outwards, and in silence they
 * breathe. Decorative. Draws only while on screen; still with reduced motion.
 */
export function VoiceWave({ bars, height, barWidth = 2.5, pitch = 4.5, speaking }: Props) {
  const ref = useRef<HTMLCanvasElement>(null);
  const talk = useRef(speaking);
  const width = (bars - 1) * pitch + barWidth;

  useEffect(() => {
    talk.current = speaking;
  }, [speaking]);

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const dpr = Math.min(3, window.devicePixelRatio || 1);
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    ctx.scale(dpr, dpr);
    const color = getComputedStyle(canvas).color;
    const middle = (bars - 1) / 2;
    const glow = ctx.createLinearGradient(0, 0, width, 0);
    glow.addColorStop(0, color);
    glow.addColorStop(0.5, getComputedStyle(canvas).getPropertyValue("--amber").trim() || color);
    glow.addColorStop(1, color);

    const draw = (level: (away: number) => number, breath: (away: number) => number) => {
      ctx.clearRect(0, 0, width, height);
      for (let i = 0; i < bars; i++) {
        const away = Math.abs(i - middle);
        const l = level(away) * (1 - (0.55 * away) / Math.max(middle, 1));
        const h = Math.min(height, barWidth + breath(away) + l * (height - barWidth));
        ctx.globalAlpha = 0.45 + 0.55 * Math.min(1, l * 1.6);
        ctx.fillStyle = l > 0.55 && away < 2 ? glow : color;
        ctx.beginPath();
        ctx.roundRect(i * pitch, (height - h) / 2, barWidth, h, barWidth / 2);
        ctx.fill();
      }
    };

    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      draw((away) => 0.35 + 0.5 * rand(away + 3), () => 0);
      return;
    }

    let past: { at: number; level: number }[] = [];
    let frame = 0;
    const at = (t: number) => {
      for (let i = past.length - 1; i >= 0; i--) if (past[i].at <= t) return past[i].level;
      return 0;
    };
    const tick = (ms: number) => {
      const now = ms / 1000;
      const on = talk.current === "loop" ? now % 4.8 < 3.3 : talk.current;
      const target = on ? voice(now) : 0;
      const last = past[past.length - 1] ?? { at: now - 0.016, level: 0 };
      const dt = Math.min(0.1, now - last.at);
      past.push({ at: now, level: last.level + (target - last.level) * (1 - Math.exp(-dt / (target > last.level ? RISE : FALL))) });
      if (past.length > 240) past = past.slice(-180);
      draw((away) => at(now - away * 0.045), (away) => (height / 26) * 0.8 * (1 + Math.sin(now * 2.6 - away * 0.55)));
      frame = requestAnimationFrame(tick);
    };
    const seen = new IntersectionObserver(([e]) => {
      cancelAnimationFrame(frame);
      if (e.isIntersecting) frame = requestAnimationFrame(tick);
    });
    seen.observe(canvas);
    return () => {
      seen.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [bars, height, barWidth, pitch, width]);

  return <canvas ref={ref} className="voice-wave" style={{ width, height }} aria-hidden="true" />;
}
