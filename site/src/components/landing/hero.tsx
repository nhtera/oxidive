// SPDX-License-Identifier: Apache-2.0

import { Link } from "@tanstack/react-router";
import { Icon } from "@/components/site/icons";
import { landing } from "@/content/landing";
import { strings } from "@/content/strings";
import { DemoVideo } from "./demo-video";
import { TrustList } from "./trust-list";

const t = landing.hero;

export function Hero() {
  return (
    <section className="hero" id="top">
      <div className="wrap">
        <div className="hero-copy">
          <a className="announce" href={t.announceHref}>
            <span className="announce-tag">{t.announceTag}</span>
            {t.announce}
          </a>
          <h1>{t.title}</h1>
          <p className="hero-sub">{t.sub}</p>
          <div className="hero-actions">
            <a className="btn btn-primary" href={strings.release.latest}>
              <Icon name="download" />
              {t.primary}
            </a>
            <Link className="btn" to="/docs/$" params={{ _splat: "" }}>
              {t.secondary}
            </Link>
          </div>
          <TrustList />
          <p className="hero-status">{t.status}</p>
        </div>
        <figure className="hero-media">
          <DemoVideo src="/media/demo-33s.mp4" poster="/media/demo-33s-poster.webp" label={t.video.label} width={1280} height={720} />
          <figcaption>{t.video.caption}</figcaption>
        </figure>
      </div>
    </section>
  );
}
