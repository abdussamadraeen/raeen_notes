param(
    [string]$CargoTargetDir = ""
)
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
Write-Host "=== 1. Testing shared Rust core + FFI + Windows ==="
if ($CargoTargetDir -ne "") {
    cargo test --manifest-path "$repoRoot\Cargo.toml" --workspace --offline --target-dir $CargoTargetDir
    if ($LASTEXITCODE -ne 0) { throw "Workspace tests failed!" }
    Write-Host "=== 2. Building Windows release binary ==="
    cargo build --manifest-path "$repoRoot\Cargo.toml" -p slate --release --offline --target-dir $CargoTargetDir
    if ($LASTEXITCODE -ne 0) { throw "Windows build failed!" }
} else {
    cargo test --manifest-path "$repoRoot\Cargo.toml" --workspace --offline
    if ($LASTEXITCODE -ne 0) { throw "Workspace tests failed!" }
    Write-Host "=== 2. Building Windows release binary ==="
    cargo build --manifest-path "$repoRoot\Cargo.toml" -p slate --release --offline
    if ($LASTEXITCODE -ne 0) { throw "Windows build failed!" }
}

Write-Host "=== 3. Building Android APK (shared Rust core) ==="
& "$PSScriptRoot\build-android.ps1" -BuildType "release" -CargoTargetDir $CargoTargetDir
Write-Host "=== ALL PLATFORMS BUILT SUCCESSFULLY ==="
