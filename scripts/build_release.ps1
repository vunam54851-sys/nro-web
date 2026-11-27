$ErrorActionPreference = 'Stop'
& "$PSScriptRoot\run_tests.ps1"
if ($LASTEXITCODE -ne 0) { throw 'Tests must pass before build.' }
cargo build --locked --release -p nro-web
if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
python tests/release_smoke.py
if ($LASTEXITCODE -ne 0) { throw 'Release executable verification failed.' }
python tests/bootstrap_smoke.py
if ($LASTEXITCODE -ne 0) { throw 'First-boot/redeploy verification failed.' }
& "$PSScriptRoot\..\tests\setup_flow.ps1" -Binary (Join-Path (Get-Location) 'target\release\nro-web.exe')
python scripts/package.py
if ($LASTEXITCODE -ne 0) { throw 'Packaging failed.' }
