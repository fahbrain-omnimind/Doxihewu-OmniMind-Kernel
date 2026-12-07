#!/usr/bin/env bash
set -euo pipefail

REPO="/home/fahbrain/projects/omnimind_kernel_staging"
PY="/home/fahbrain/projects/omnimind/.venv/bin/python"

cd "$REPO"
"$PY" "$REPO/scripts/export_kernel_lifetime.py"

if git diff --quiet -- docs/data/kernel_lifetime.json; then
  echo "kernel_lifetime.json unchanged; skipping commit/push."
  exit 0
fi

TODAY="$(date -u +%Y-%m-%d)"
git add docs/data/kernel_lifetime.json
git commit -m "chore(telemetry): daily kernel_lifetime.json sync (${TODAY})"
git push fahbrain main
