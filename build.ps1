$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$Dist = Join-Path $Root "dist"

$Cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $Cargo) {
    $Candidate = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (Test-Path $Candidate) {
        $env:PATH = "$(Join-Path $env:USERPROFILE '.cargo\bin');$env:PATH"
        $Cargo = Get-Command cargo -ErrorAction SilentlyContinue
    }
}

if (-not $Cargo) {
    Write-Host "Rust toolchain (cargo/rustc) not found." -ForegroundColor Yellow
    Write-Host "Install with:" -ForegroundColor Cyan
    Write-Host "  winget install Rustlang.Rustup" -ForegroundColor White
    Write-Host "  rustup default stable-x86_64-pc-windows-gnu   # (no Visual Studio needed)" -ForegroundColor White
    Write-Host "Then re-run this script." -ForegroundColor Cyan
    exit 1
}

Push-Location $Root
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with code $LASTEXITCODE"
    }

    New-Item -ItemType Directory -Force -Path $Dist | Out-Null
    Copy-Item -Force (Join-Path $Root "target\release\optic-browser.exe") $Dist
    Copy-Item -Force (Join-Path $Root "optic.ini") $Dist
    Copy-Item -Force (Join-Path $Root "startpage.html") $Dist
    Copy-Item -Force (Join-Path $Root "settings.html") $Dist
    Copy-Item -Force (Join-Path $Root "watch.html") $Dist
    $WvLoader = Join-Path (Split-Path -Parent $Root) "optic-browser\lib\wv2\runtimes\win-x64\native\WebView2Loader.dll"
    if (Test-Path $WvLoader) {
        Copy-Item -Force $WvLoader $Dist
    }

    $Exe = Join-Path $Dist "optic-browser.exe"
    Write-Output "BUILD OK: $Exe"
    Get-Item $Exe | Select-Object FullName, Length
}
finally {
    Pop-Location
}
