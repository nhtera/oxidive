// SPDX-License-Identifier: Apache-2.0

import { useRef } from "react";
import quickstart from "../../../content/generated/quickstart.json" with { type: "json" };
import { Icon } from "@/components/site/icons";
import { landing } from "@/content/landing";
import { strings } from "@/content/strings";
import { docLink } from "@/lib/site-links";
import { CopyButton } from "./copy-button";

const t = landing.get;
// One source for the commands: the README's Install section.
const COMMANDS: string = quickstart.commands;

/** What Oxidive needs, the download, and the Homebrew commands. */
export function GetBand() {
  const pre = useRef<HTMLPreElement>(null);
  return (
    <section className="band band-get" id={t.id}>
      <div className="get-glow" aria-hidden="true" />
      <div className="wrap">
        <div className="band-head center">
          <img className="get-logo" src="/favicon.svg" alt="" width={72} height={72} />
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <div className="get">
          <div className="platforms" aria-label={t.platformsLabel}>
            {t.platforms.map((p) => (
              <div className="platform" key={p.name}>
                <b>{p.name}</b>
                <small>{p.note}</small>
                <span className={`pill pill-${p.tone}`}>{p.pill}</span>
              </div>
            ))}
          </div>
          <div className="get-actions">
            <div>
              <a className="btn btn-primary btn-lg" href={strings.release.latest}>
                <Icon name="download" />
                {t.download}
              </a>
              <p className="get-note">{t.downloadNote}</p>
            </div>
            <div className="code">
              <div className="code-head">
                <span>{t.codeTitle}</span>
                <CopyButton text={COMMANDS} target={pre} />
              </div>
              {/* Scrolls sideways on a phone: focusable, named. */}
              <pre ref={pre} tabIndex={0} role="group" aria-label={t.codeTitle}>
                {COMMANDS}
              </pre>
            </div>
            <p className="get-note">
              {t.noteBefore}
              <a href={docLink("install")}>{t.noteLink}</a>
              {t.noteAfter}
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
