$ErrorActionPreference = "Stop"
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnu"

# Loai bo MinGW 32-bit cu (neu co trong PATH) de khong xung dot voi toolchain 64-bit cua Rust
$rawPath = $env:Path + ";" + [System.Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [System.Environment]::GetEnvironmentVariable("Path", "User")
$cleanEntries = $rawPath -split ";" | Where-Object { $_ -and ($_ -notmatch "(?i)^C:\\MinGW(\\|$)") }
$env:Path = ($cleanEntries -join ";")

$projectRoot = Split-Path -Parent $PSScriptRoot
Push-Location $projectRoot
try {
    $sysroot = (& rustc --print sysroot).Trim()
} finally {
    Pop-Location
}

$sysBin = Join-Path $sysroot "bin"
$gnuBin = Join-Path $sysroot "lib\rustlib\x86_64-pc-windows-gnu\bin"
$selfDir = Join-Path $gnuBin "self-contained"
$gnuLib = Join-Path $sysroot "lib\rustlib\x86_64-pc-windows-gnu\lib"
$selfLib = Join-Path $gnuLib "self-contained"

$toolsDir = Join-Path $projectRoot "target\tools"
New-Item -ItemType Directory -Force $toolsDir | Out-Null

# 1. llvm-dlltool tu llvm-ar (xu ly raw-dylib khong can as.exe ngoai)
$llvmDlltool = Join-Path $toolsDir "llvm-dlltool.exe"
if (!(Test-Path $llvmDlltool)) {
    Copy-Item (Join-Path $gnuBin "llvm-ar.exe") $llvmDlltool -Force
}

# 2. gcc wrapper + libwinpthread
$gccShim = Join-Path $toolsDir "x86_64-w64-mingw32-gcc.exe"
if (!(Test-Path $gccShim)) {
    Copy-Item (Join-Path $selfDir "x86_64-w64-mingw32-gcc.exe") $gccShim -Force
    Copy-Item (Join-Path $selfDir "libwinpthread-1.dll") (Join-Path $toolsDir "libwinpthread-1.dll") -Force
}

# 3. ld.exe shim chuyen tiep sang rust-lld (tuong thich 100% voi llvm-dlltool, link nhanh gap ~8 lan)
$ldShim = Join-Path $toolsDir "ld.exe"
if (!(Test-Path $ldShim)) {
    $ldSrc = Join-Path $toolsDir "ld_shim.rs"
    $gnuLibEsc = $gnuLib.Replace("\", "\\")
    $selfLibEsc = $selfLib.Replace("\", "\\")
    $rustLldEsc = (Join-Path $gnuBin "rust-lld.exe").Replace("\", "\\")
    $code = @'
use std::ffi::OsString;
use std::path::Path;

fn main() {
    let gnu_lib = Path::new("__GNU_LIB__");
    let self_lib = Path::new("__SELF_LIB__");
    let mut args: Vec<OsString> = Vec::new();
    for a in std::env::args_os().skip(1) {
        if a == "-fuse-ld=lld" {
            continue;
        }
        let s = a.to_string_lossy();
        match s.as_ref() {
            "crtbegin.o" => args.push(gnu_lib.join("rsbegin.o").into_os_string()),
            "crtend.o" => args.push(gnu_lib.join("rsend.o").into_os_string()),
            _ if s.ends_with(".o") && !Path::new(s.as_ref()).exists() => {
                let c1 = self_lib.join(s.as_ref());
                let c2 = gnu_lib.join(s.as_ref());
                if c1.exists() {
                    args.push(c1.into_os_string());
                } else if c2.exists() {
                    args.push(c2.into_os_string());
                } else {
                    args.push(a);
                }
            }
            _ => args.push(a),
        }
    }
    let status = std::process::Command::new("__RUST_LLD__")
        .arg("-flavor")
        .arg("gnu")
        .arg("-L")
        .arg(self_lib)
        .args(args)
        .status()
        .expect("khong the chay rust-lld");
    std::process::exit(status.code().unwrap_or(1));
}
'@.Replace("__GNU_LIB__", $gnuLibEsc).Replace("__SELF_LIB__", $selfLibEsc).Replace("__RUST_LLD__", $rustLldEsc)
    Set-Content -Path $ldSrc -Value $code -Encoding ASCII

    $oldPath = $env:Path
    $env:Path = "$sysBin;$gnuBin;$selfDir;$oldPath"
    Push-Location $projectRoot
    try {
        & rustc -O $ldSrc -o $ldShim
        if ($LASTEXITCODE -ne 0) { throw "Khong the bien dich ld_shim.rs" }
    } finally {
        Pop-Location
    }
}

$env:Path = "$sysBin;$gnuBin;$toolsDir;$env:Path"
$env:RUSTFLAGS = "-C dlltool=$llvmDlltool -C linker=$gccShim"
