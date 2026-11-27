function Invoke-SetupProcess {
    param([string]$Exe, [string]$Password)
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $Exe
    $info.Arguments = 'setup --username admin --password-stdin'
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = New-Object System.Text.UTF8Encoding($false)
    $info.StandardErrorEncoding = New-Object System.Text.UTF8Encoding($false)
    $process = New-Object System.Diagnostics.Process
    $process.StartInfo = $info
    $bytes = $null
    try {
        if (!$process.Start()) { throw 'Khong khoi dong duoc buoc thiet lap.' }
        $output = $process.StandardOutput.ReadToEndAsync()
        $errors = $process.StandardError.ReadToEndAsync()
        $bytes = [System.Text.Encoding]::UTF8.GetBytes($Password)
        $process.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
        $process.StandardInput.Close()
        if (!$process.WaitForExit(30000)) {
            $process.Kill()
            $process.WaitForExit()
            throw 'Thiet lap qua thoi gian cho. Hay thu lai.'
        }
        $outText = $output.GetAwaiter().GetResult()
        $errText = $errors.GetAwaiter().GetResult()
        if ($outText) { Write-Host $outText.TrimEnd() }
        if ($errText) { Write-Host $errText.TrimEnd() }
        return $process.ExitCode
    } finally {
        if ($null -ne $bytes) { [Array]::Clear($bytes, 0, $bytes.Length) }
        $process.Dispose()
    }
}

function Invoke-DashboardSetup {
    param(
        [Parameter(Mandatory=$true)][string]$Exe,
        [scriptblock]$ReadSecret = { param($Prompt) Read-Host -Prompt $Prompt -AsSecureString },
        [scriptblock]$RunSetup = { param($Path, $Value) Invoke-SetupProcess -Exe $Path -Password $Value }
    )
    Write-Host 'Tai khoan dashboard: admin'
    Write-Host 'Khi go mat khau se hien dau *. Nhan Enter de xac nhan moi dong.'
    Write-Host 'Neu cua so dang o che do Select/Mark, nhan Esc roi nhap tiep.'
    while ($true) {
        $first = $null; $second = $null
        $firstPtr = [IntPtr]::Zero; $secondPtr = [IntPtr]::Zero
        $password = $null; $confirmation = $null
        try {
            $first = & $ReadSecret 'Mat khau dashboard (it nhat 12 ky tu)'
            if ($first -isnot [System.Security.SecureString]) { throw 'Da huy nhap mat khau.' }
            if ($first.Length -lt 12) {
                Write-Host 'Mat khau can it nhat 12 ky tu. Hay nhap lai.'
                continue
            }
            $second = & $ReadSecret 'Nhap lai mat khau'
            if ($second -isnot [System.Security.SecureString]) { throw 'Da huy nhap mat khau.' }
            $firstPtr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($first)
            $secondPtr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($second)
            $password = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($firstPtr)
            $confirmation = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($secondPtr)
            if ($password -cne $confirmation) {
                Write-Host 'Hai mat khau khong khop. Hay nhap lai.'
                continue
            }
            $code = & $RunSetup $Exe $password
            if ($code -ne 0) { throw 'Thiet lap khong thanh cong. Du lieu hien co duoc giu nguyen.' }
            return
        } finally {
            $password = $null; $confirmation = $null
            if ($firstPtr -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($firstPtr) }
            if ($secondPtr -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($secondPtr) }
            if ($null -ne $first) { $first.Dispose() }
            if ($null -ne $second) { $second.Dispose() }
        }
    }
}
