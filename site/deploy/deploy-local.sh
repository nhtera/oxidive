#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Needs a full clone (sync-docs reads git history for page dates).
# Build, check and deploy the site from a Mac where `wrangler whoami` shows the
# erai.dev account. No API token needed. Then smoke-test the live domain.
#
#   site/deploy/deploy-local.sh            # build + checks + deploy + smoke
#   DRY_RUN=1 site/deploy/deploy-local.sh  # everything but the upload
set -euo pipefail
site="$(cd "$(dirname "$0")/.." && pwd)"
cd "$site"
npm ci --ignore-scripts --no-audit --no-fund
npm run check:install-scripts
npm audit --audit-level=high
npm run lint
npm run typecheck
npm test
npm run build:site
npm run check-links
dry=()
[ -n "${DRY_RUN:-}" ] && dry=(--dry-run)
npx -y wrangler@4 deploy --config deploy/wrangler.jsonc ${dry[@]+"${dry[@]}"}
[ -n "${DRY_RUN:-}" ] || { sleep 20; deploy/smoke.sh https://oxidive.erai.dev 1; }
