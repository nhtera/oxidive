// SPDX-License-Identifier: Apache-2.0

import { Link } from "@tanstack/react-router";
import { Icon } from "@/components/site/icons";
import { landing } from "@/content/landing";
import { strings } from "@/content/strings";
import { AskBar } from "./ask-bar";
import { DemoVideo } from "./demo-video";

const t = landing.hero;

export function Hero() {
  return (
    <section className="hero" id="top">
      <div className="hero-glow" aria-hidden="true" />
      <div className="wrap hero-inner">
        <a className="announce" href={t.announceHref}>
          <span className="announce-tag">{t.announceTag}</span>
          <span className="announce-text">{t.announce}</span>
          <span aria-hidden="true">→</span>
        </a>
        <h1>
          {t.title} <span className="grad">{t.titleAccent}</span>
        </h1>
        <p className="hero-sub">{t.sub}</p>
        <AskBar />
        <div className="hero-actions">
          <a className="btn btn-primary btn-lg" href={strings.release.latest}>
            <Icon name="download" />
            {t.primary}
          </a>
          <Link className="btn btn-ghost btn-lg" to="/docs/$" params={{ _splat: "" }}>
            {t.secondary}
          </Link>
        </div>
        <p className="hero-note">{t.primaryNote}</p>
        <ul className="trust" aria-label={t.trustLabel}>
          {t.trust.map((item) => (
            <li key={item.label}>
              <Icon name={item.icon} />
              {item.label}
            </li>
          ))}
        </ul>
      </div>
      <div className="wrap">
        <figure className="hero-media">
          <div className="window">
            <div className="window-bar" aria-hidden="true">
              <i />
              <i />
              <i />
            </div>
            <DemoVideo src="/media/demo-33s.mp4" poster="/media/demo-33s-poster.webp" label={t.video.label} width={1280} height={720} />
          </div>
          <figcaption>{t.video.caption}</figcaption>
        </figure>
      </div>
    </section>
  );
}
