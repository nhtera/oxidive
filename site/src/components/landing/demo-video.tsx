// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef, useState } from "react";
import { Icon } from "@/components/site/icons";

/**
 * A muted demo video that plays only while it is on screen, and not at all
 * for readers who asked for reduced motion (they get the poster and a Play
 * button). Pause and Play are always one click away (WCAG 2.2.2).
 */
export function DemoVideo({ src, poster, label, width, height }: { src: string; poster: string; label: string; width: number; height: number }) {
  const video = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  const [userPaused, setUserPaused] = useState(false);

  useEffect(() => {
    const el = video.current;
    if (!el) return;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (reduce) return;
    let visible = false;
    // A play() during the first load can be refused; try again once the
    // video can play, if it is still on screen.
    const play = () => {
      el.play().catch(() => {
        setPlaying(false);
        el.addEventListener("canplay", () => visible && !userPaused && el.play().catch(() => setPlaying(false)), { once: true });
      });
    };
    const obs = new IntersectionObserver(
      ([e]) => {
        visible = e.isIntersecting;
        if (userPaused) return;
        if (visible) play();
        else el.pause();
      },
      { threshold: 0.2 },
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, [userPaused]);

  function toggle() {
    const el = video.current;
    if (!el) return;
    if (el.paused) {
      setUserPaused(false);
      el.play().catch(() => setPlaying(false));
    } else {
      setUserPaused(true);
      el.pause();
    }
  }

  return (
    <div className="video-frame">
      <video
        ref={video}
        poster={poster}
        width={width}
        height={height}
        muted
        loop
        playsInline
        preload="metadata"
        aria-label={label}
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
      >
        {/* VP9 first (every current browser), H.264 for older Safari. */}
        <source src={src.replace(/\.mp4$/, ".webm")} type="video/webm" />
        <source src={src} type="video/mp4" />
      </video>
      <button type="button" className="video-toggle" onClick={toggle} aria-label={playing ? "Pause video" : "Play video"}>
        <Icon name={playing ? "pause" : "play"} />
      </button>
    </div>
  );
}
