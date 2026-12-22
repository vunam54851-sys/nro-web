#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
node --check frontend/app.mjs
node --test frontend/model.test.mjs frontend/app.test.mjs
cargo test --locked --workspace
python3 scripts/package.py --check
