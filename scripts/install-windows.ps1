param(
    [switch]$SkipTests,
    [switch]$NoLaunch,
    [string]$CargoTargetDir = ""
)
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $repoRoot "Cargo.toml"
$installDir = Join-Path $env:LOCALAPPDATA "RaeenNotes"
$installExe = Join-Path $installDir "slate.exe"

if ([string]::IsNullOrWhiteSpace($CargoTargetDir)) {
    $CargoTargetDir = Join-Path $repoRoot "target"
}

Write-Host "=== 1. Stopping any running Raeen Notes (slate.exe) instances ==="
Get-Process -Name "slate" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300

if (-not $SkipTests) {
    Write-Host "=== 2. Running workspace verification tests ==="
    cargo test --manifest-path $manifest --workspace --offline --target-dir $CargoTargetDir
    if ($LASTEXITCODE -ne 0) { throw "Workspace tests failed!" }
}

Write-Host "=== 3. Building release binary ==="
cargo build --manifest-path $manifest -p slate --release --offline --target-dir $CargoTargetDir
if ($LASTEXITCODE -ne 0) { throw "Release build failed!" }

$builtExe = Join-Path $CargoTargetDir "release\slate.exe"
if (-not (Test-Path $builtExe)) {
    throw "Expected release executable not found at $builtExe"
}

Write-Host "=== 4. Installing locally to $installDir ==="
New-Item -ItemType Directory -Force -Path $installDir | Out-Null
Copy-Item -Path $builtExe -Destination $installExe -Force

# Add install dir to User PATH cleanly if not already present.
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
$entries = @()
if ($userPath) {
    $entries = $userPath.Split(";") | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
}
$hasEntry = $false
foreach ($e in $entries) {
    if ($e.TrimEnd("\").Equals($installDir.TrimEnd("\"), [StringComparison]::OrdinalIgnoreCase)) {
        $hasEntry = $true
        break
    }
}
if (-not $hasEntry) {
    $newPath = if ($entries.Count -gt 0) { ($entries + $installDir) -join ";" } else { $installDir }
    [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
}

# Create Start Menu & Desktop shortcuts using embedded app icon.
$shell = New-Object -ComObject WScript.Shell
$docsDir = [Environment]::GetFolderPath("MyDocuments")
$shortcutPaths = @(
    (Join-Path ([Environment]::GetFolderPath("Programs")) "Raeen Notes.lnk"),
    (Join-Path ([Environment]::GetFolderPath("Desktop")) "Raeen Notes.lnk")
)
foreach ($scPath in $shortcutPaths) {
    $sc = $shell.CreateShortcut($scPath)
    $sc.TargetPath = $installExe
    $sc.WorkingDirectory = $docsDir
    $sc.IconLocation = "$installExe,0"
    $sc.Description = "Raeen Notes — Local Notes, PDFs & Desktop Sticky Notes"
    $sc.Save()
}

Write-Host "Installed: $installExe"
Write-Host "Shortcuts: Start Menu & Desktop ('Raeen Notes')"
if (-not $NoLaunch) {
    Start-Process -FilePath $installExe
}
