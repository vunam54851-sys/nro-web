$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$OutputEncoding = [Console]::OutputEncoding
Set-Location (Split-Path -Parent $PSScriptRoot)
. "$PSScriptRoot\setup_dashboard.ps1"
$exe = Join-Path (Get-Location) 'target\release\nro-web.exe'
if (!(Test-Path -LiteralPath $exe)) { throw 'Chua co ban build. Chay scripts\build_release.ps1 truoc.' }
if (!(Test-Path -LiteralPath 'data\dashboard.vault')) {
    Write-Host 'Tao tai khoan dashboard admin (khac tai khoan game).'
    Invoke-DashboardSetup -Exe $exe
}
Write-Host 'Mo http://127.0.0.1:8080 trong trinh duyet. Giu cua so nay de Auto tiep tuc chay.'
& $exe
if ($LASTEXITCODE -ne 0) { throw 'May chu da dung do loi.' }
