$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
. "$PSScriptRoot\setup_rust_env.ps1"
& "$PSScriptRoot\..\tests\setup_flow.ps1"
node --check frontend/app.mjs
if ($LASTEXITCODE -ne 0) { throw 'JavaScript syntax failed.' }
node --test frontend/model.test.mjs frontend/app.test.mjs
if ($LASTEXITCODE -ne 0) { throw 'Frontend tests failed.' }
cargo test --locked --workspace
if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed.' }
python scripts/package.py --check
if ($LASTEXITCODE -ne 0) { throw 'Deployment verification failed.' }
