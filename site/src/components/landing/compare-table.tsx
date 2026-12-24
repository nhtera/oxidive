// SPDX-License-Identifier: Apache-2.0

import { landing } from "@/content/landing";

const t = landing.compare;

/**
 * Oxidive next to the two big assistants that drive a computer. Below 640 px
 * every row stacks into one block (the cells carry data-label).
 */
export function CompareTable() {
  return (
    <section className="band" id={t.id}>
      <div className="wrap">
        <div className="band-head center">
          <p className="eyebrow">{t.eyebrow}</p>
          <h2>{t.title}</h2>
          <p className="band-lead">{t.lead}</p>
        </div>
        <div className="compare-scroll">
          <table className="compare">
            <thead>
              <tr>
                <th scope="col">
                  <span className="sr-only">{t.question}</span>
                </th>
                {t.cols.map((c, i) => (
                  <th scope="col" key={c} className={i === 0 ? "ours" : undefined}>
                    {c}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {t.rows.map((row) => (
                <tr key={row.q}>
                  <th scope="row">{row.q}</th>
                  {row.cells.map((cell, i) => (
                    <td key={t.cols[i]} className={i === 0 ? "ours" : undefined} data-label={t.cols[i]}>
                      {cell}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="compare-sources footnote">
          <p>{t.extras}</p>
          <p>{t.note}</p>
        </div>
      </div>
    </section>
  );
}
