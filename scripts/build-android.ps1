param(
    [string]$BuildType = "debug",
    [string]$CargoTargetDir = ""
)
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$sdk = "$env:LOCALAPPDATA\Android\Sdk"
$ndkBin = "$sdk\ndk\28.2.13676358\toolchains\llvm\prebuilt\windows-x86_64\bin"
$jbr = "C:\Program Files\Android\Android Studio\jbr"

if (-not (Test-Path "$ndkBin\aarch64-linux-android26-clang.cmd")) {
    throw "Android NDK 28.2 not found at $ndkBin"
}
if (-not (Test-Path "$jbr\bin\java.exe")) {
    throw "Android Studio JBR (JDK 21) not found at $jbr"
}

$env:JAVA_HOME = $jbr
$env:ANDROID_HOME = $sdk
$env:ANDROID_SDK_ROOT = $sdk
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = "$ndkBin\aarch64-linux-android26-clang.cmd"
$env:CC_aarch64_linux_android = "$ndkBin\aarch64-linux-android26-clang.cmd"

Write-Host "=== 1. Compiling shared Rust core (slate-ffi) for arm64-v8a ==="
if ($CargoTargetDir -ne "") {
    cargo build --manifest-path "$repoRoot\Cargo.toml" -p slate-ffi --target aarch64-linux-android --release --offline --target-dir $CargoTargetDir
    $soPath = "$CargoTargetDir\aarch64-linux-android\release\libslate_jni.so"
} else {
    cargo build --manifest-path "$repoRoot\Cargo.toml" -p slate-ffi --target aarch64-linux-android --release --offline
    $soPath = "$repoRoot\target\aarch64-linux-android\release\libslate_jni.so"
}
if ($LASTEXITCODE -ne 0) { throw "Rust Android build failed!" }

$jniOut = "$repoRoot\android\app\src\main\jniLibs\arm64-v8a"
New-Item -ItemType Directory -Force -Path $jniOut | Out-Null
Copy-Item -Force $soPath "$jniOut\libslate_jni.so"
Write-Host ("Copied libslate_jni.so: " + (Get-Item "$jniOut\libslate_jni.so").Length + " bytes")

Write-Host "=== 2. Building Android APK ($BuildType) via cached Gradle 8.13 ==="
$gradleExe = (Get-ChildItem "$env:USERPROFILE\.gradle\wrapper\dists\gradle-8.13-all\*\gradle-8.13\bin\gradle.bat" | Select-Object -First 1).FullName
if (-not $gradleExe) { throw "Gradle 8.13 distribution not found in ~/.gradle/wrapper/dists" }

$task = if ($BuildType -eq "release") { ":app:assembleRelease" } else { ":app:assembleDebug" }
& $gradleExe -p "$repoRoot\android" $task --offline --no-daemon
if ($LASTEXITCODE -ne 0) { throw "Gradle Android build failed!" }

$apkName = if ($BuildType -eq "release") { "app-release.apk" } else { "app-debug.apk" }
$apkPath = "$repoRoot\android\app\build\outputs\apk\$BuildType\$apkName"
Get-Item $apkPath | Select-Object FullName, Length
