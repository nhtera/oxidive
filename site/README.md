# Oxidive website

The landing page and the docs at https://oxidive.erai.dev. Same stack as
Ghira's and Sonde's sites: TanStack Start (Vite 8) with `fumadocs-core` +
`fumadocs-mdx` for the docs, Tailwind 4 for tokens, built with the Cloudflare
Vite plugin and the `cf` CLI. Every page is prerendered to HTML; a tiny Worker
answers only the requests no file matches (the 404 page) and cannot render a
page.

## Run it

Node 22.19 or later. The site is a standalone npm project in `site/`.

```sh
npm --prefix site ci --ignore-scripts
npm --prefix site run dev         # http://localhost:3100
npm --prefix site run build:site  # sync + cf build + finalize; output in site/.cloudflare/output/v1/
npm --prefix site run preview     # the built site, served by the Workers runtime
npm --prefix site test            # unit tests
npm --prefix site run lint
npm --prefix site run typecheck
npm --prefix site run check-links # on the build output
npm --prefix site run test:browser # Playwright checks on the build (a11y, CSP, docs)
```

## Where the content comes from

- **Docs:** `docs/README.md` is the nav. Each `## Section` heading is followed
  by a table of pages (`| [Label](file.md) | Contents |`), in sidebar order.
  Only table rows under a `##` heading are published; a file that is not
  listed is not published (default-deny). `docs/CHANGELOG.md` and
  `docs/DEVELOPMENT.md` publish as `/docs/changelog` and `/docs/development`.
- `npm run sync` (`scripts/sync-docs.mjs`) copies the published docs into
  `content/` (generated, git-ignored) with frontmatter (title from the H1,
  description from the nav row, `source` for the Edit link, `lastUpdated` from
  git unless `OXIDIVE_SITE_NO_DATES=1`) and writes
  `content/generated/{nav,quickstart,inputs}.json`.
- **Install commands** have one source: the single `sh` block under the
  repository README's `## Install`. The landing page shows it.
- **Links** in docs are rewritten at build time
  (`src/lib/remark-oxidive-links.ts`): a published doc becomes its site URL,
  any other repository file its GitHub page; a missing target fails the build.
- **Look:** dark only, like the app. Colours come from the app's `Theme.swift`
  (teal `#2ECCBD`, amber `#FFB83D`) and the demo videos posted on X (near-black
  with a teal glow top-left and an amber glow bottom-right). All colours live in
  `src/styles/tokens.css` (a test keeps hex codes out of every other file).
  Fonts are Inter and Geist Mono, self-hosted. Site copy is in
  `src/content/*.ts`.
- **Media:** `public/media/` holds the demo videos (H.264 mp4 + VP9 webm,
  posters as webp) and screenshots, taken from the release notes and X posts.
  `public/og.png` is captured from the `/og-card` route by
  `node test/og-capture.mjs` after a build.

## Deploy

**From a Mac (no token):** on a Mac where `npx wrangler whoami` shows the
erai.dev account, run `site/deploy/deploy-local.sh`. It installs, checks and
builds the site, deploys it with `deploy/wrangler.jsonc` (Worker
`oxidive-site`, custom domain oxidive.erai.dev, DNS made by Wrangler), then
runs the smoke checks. `DRY_RUN=1` stops before the upload.

**From CI (optional):**

`.github/workflows/site.yml` builds and checks every change to `site/`,
`docs/` or `README.md`. Deploying is off until the owner sets it up once:

1. In Cloudflare, create an API token with **Workers Scripts: Edit** for the
   account (no zone permissions needed).
2. In GitHub, create the environment `site` with secrets
   `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`, and set the repository
   variable `SITE_CI_DEPLOY=1`.
3. After the first deploy, attach `oxidive.erai.dev` to the Worker
   `oxidive-site` (Workers & Pages → oxidive-site → Settings → Domains &
   Routes → Add custom domain). Then set the repository variable
   `SITE_LIVE=1` so the smoke checks run against the domain.

From a Mac instead: `npm --prefix site run build:site`, then
`cd site && npx cf deploy` signed in to the erai.dev account.

`deploy/smoke.sh [base] [live]` checks a deployed copy: status codes, security
headers, no cookies or injected scripts, the 404 page, cache headers.

## Rollback

Workers & Pages → oxidive-site → Deployments → pick the previous one →
Rollback. Or re-run the deploy job of an earlier commit.
