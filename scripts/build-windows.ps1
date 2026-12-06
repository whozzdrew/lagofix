param(
    [string]$Configuration = "Release",
    [string]$OutputDir = "dist\PhantomNetwork-win-x64"
)

$ErrorActionPreference = "Stop"
Write-Host "Building Phantom Network for Windows (x64)..." -ForegroundColor Cyan

New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
New-Item -ItemType Directory -Force -Path "$OutputDir\data" | Out-Null

# 1. Build Rust engine daemon & relay node
cargo build --release --bin phantom-cli --bin phantom-node
Copy-Item "target\release\phantom-cli.exe" "$OutputDir\" -Force
Copy-Item "target\release\phantom-node.exe" "$OutputDir\" -Force

# 2. Publish .NET 8 Avalonia Desktop UI (self-contained single-file or framework-dependent)
dotnet publish "ui\Phantom.Desktop\Phantom.Desktop.csproj" `
    -c $Configuration `
    -r win-x64 `
    --self-contained true `
    -p:PublishSingleFile=true `
    -o "$OutputDir"

# 3. Copy modular game database
Copy-Item "data\games.json" "$OutputDir\data\games.json" -Force

# 4. Copy WinDivert binaries if staged in vendor/windivert
if (Test-Path "vendor\windivert\WinDivert.dll") {
    Copy-Item "vendor\windivert\WinDivert.dll" "$OutputDir\" -Force
    Copy-Item "vendor\windivert\WinDivert64.sys" "$OutputDir\" -Force
    Write-Host "Bundled WinDivert kernel driver." -ForegroundColor Green
} else {
    Write-Warning "WinDivert.dll not found in vendor\windivert; package will run in user-space/diagnostics mode until WinDivert is placed alongside phantom-cli.exe."
}

$zipPath = "dist\PhantomNetwork-win-x64.zip"
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path "$OutputDir\*" -DestinationPath $zipPath
Write-Host "Created $zipPath" -ForegroundColor Green
