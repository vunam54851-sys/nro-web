param([string]$Binary = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
. "$root\scripts\setup_dashboard.ps1"
function Assert-True($Value, $Message) { if (!$Value) { throw $Message } }

# All strings below are disposable fixtures, never real dashboard/game passwords.
$script:answers = New-Object 'System.Collections.Generic.Queue[string]'
@('short', 'synthetic-First-password', 'synthetic-first-password', 'synthetic-valid-password', 'synthetic-valid-password') | ForEach-Object { $script:answers.Enqueue($_) }
$script:called = 0
$reader = { param($Prompt) ConvertTo-SecureString -String $script:answers.Dequeue() -AsPlainText -Force }
Invoke-DashboardSetup -Exe 'unused-fixture' -ReadSecret $reader -RunSetup {
    param($Path, $Value)
    Assert-True ($Value -ceq 'synthetic-valid-password') 'Mismatch or short password reached setup.'
    $script:called++
    return 0
}
Assert-True ($script:called -eq 1 -and $script:answers.Count -eq 0) 'Retry flow did not consume the expected prompts.'

$reader = { param($Prompt) ConvertTo-SecureString -String 'synthetic-valid-password' -AsPlainText -Force }
$failed = $false
try { Invoke-DashboardSetup -Exe 'unused-fixture' -ReadSecret $reader -RunSetup { param($Path,$Value) return 1 } }
catch { $failed = $true }
Assert-True $failed 'Failed CLI setup must stop launcher.'
$script:called = 0; $cancelled = $false
try { Invoke-DashboardSetup -Exe 'unused-fixture' -ReadSecret { param($Prompt) return $null } -RunSetup { $script:called++; return 0 } }
catch { $cancelled = $true }
Assert-True ($cancelled -and $script:called -eq 0) 'Cancelled prompt started setup.'

# Parse scripts without executing run_local (it may point at real runtime data).
foreach ($file in @('scripts/run_local.ps1','scripts/setup_dashboard.ps1','tests/setup_flow.ps1')) {
    $tokens=$null; $parseErrors=$null
    [void][System.Management.Automation.Language.Parser]::ParseFile((Join-Path $root $file),[ref]$tokens,[ref]$parseErrors)
    Assert-True ($parseErrors.Count -eq 0) "PowerShell syntax failed: $file"
}
Assert-True ((Get-Content -Raw "$root\start_web.cmd") -match 'chcp 65001') 'UTF-8 console initialization missing.'
if ($Binary) {
    $fixture = Join-Path $root ('target\setup-flow-' + [Guid]::NewGuid().ToString('N'))
    $previousData = $env:NRO_DATA_DIR; $previousKey = $env:NRO_KEY_FILE
    $script:fixturePassword = 'synthetic-' + [char]0x0111 + '-fixture-password'
    try {
        $env:NRO_DATA_DIR = Join-Path $fixture 'data'
        $env:NRO_KEY_FILE = Join-Path $fixture 'secrets\key'
        Invoke-DashboardSetup -Exe $Binary -ReadSecret { param($Prompt) ConvertTo-SecureString -String $script:fixturePassword -AsPlainText -Force }
        Assert-True (Test-Path -LiteralPath (Join-Path $env:NRO_DATA_DIR 'dashboard.vault')) 'Real helper did not create fixture vault.'
        Assert-True (Test-Path -LiteralPath $env:NRO_KEY_FILE) 'Real helper did not create fixture key.'
        $code = Invoke-SetupProcess -Exe $Binary -Password $script:fixturePassword
        Assert-True ($code -ne 0) 'Real helper allowed existing vault overwrite.'
        Write-Host 'Setup process PASS: real executable, Unicode password through stdin, UTF-8 output, overwrite protection.'
    } finally {
        $env:NRO_DATA_DIR = $previousData; $env:NRO_KEY_FILE = $previousKey
        $script:fixturePassword = $null
    }
}
Write-Host 'Setup flow PASS: masked prompt, short password retry, case-sensitive confirmation, CLI failure, cancellation, launcher syntax and UTF-8 code page.'
