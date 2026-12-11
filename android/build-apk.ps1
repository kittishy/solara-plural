param(
    [switch]$SkipRustTest,
    [ValidateSet("webview", "rustui")]
    [string]$Flavor = "rustui"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path

# --- Toolchain: local SDK/NDK + JDK + cargo (no downloads beyond rustup
# target stdlib components and AGP/Gradle artifacts, both already cached
# on this machine). Mirrors the reference build-apk.ps1 conventions. ---

if (-not $env:JAVA_HOME -or -not (Test-Path "$env:JAVA_HOME\bin\javac.exe")) {
    $studioJbr = "C:\Program Files\Android\Android Studio\jbr"
    if (Test-Path "$studioJbr\bin\javac.exe") {
        $env:JAVA_HOME = $studioJbr
    }
}
if (-not $env:JAVA_HOME) {
    throw "JAVA_HOME not set and Android Studio JBR not found."
}

if (-not $env:ANDROID_HOME) {
    $env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA "Android\Sdk"
}
$env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$env:PATH = "$env:JAVA_HOME\bin;$env:ANDROID_HOME\platform-tools;$cargoBin;$env:PATH"
# Host-target build scripts of TLS dependencies need dlltool on this machine
# (MSYS2 mingw64); harmless elsewhere when absent. --no-daemon below keeps
# the PATH that Exec tasks inherit.
$mingwBin = "C:\msys64\mingw64\bin"
if (Test-Path (Join-Path $mingwBin "dlltool.exe")) {
    $env:PATH = "$mingwBin;$env:PATH"
}

function Invoke-Native([string]$Banner, [scriptblock]$Block) {
    Write-Host "=== $Banner ===" -ForegroundColor Cyan
    $ErrorActionPreference = "Continue"
    & $Block
    $code = $LASTEXITCODE
    $ErrorActionPreference = "Stop"
    if ($code -ne 0) {
        throw "$Banner failed with exit code $code"
    }
}

# local.properties (gitignored): AGP + the Rust Gradle tasks resolve the SDK/NDK from it.
$sdkForProps = $env:ANDROID_HOME -replace '\\', '\\' -replace ':', '\:'
Set-Content -Path (Join-Path $root "local.properties") -Value "sdk.dir=$sdkForProps" -Encoding ASCII

Set-Location $root
Invoke-Native "Install Rust Android targets" {
    rustup target add aarch64-linux-android x86_64-linux-android
}

if (-not $SkipRustTest) {
    Invoke-Native "Rust native unit tests (host)" {
        cargo test --manifest-path native\Cargo.toml
    }
}

$gradleTask = if ($Flavor -eq "rustui") { "assembleRustuiDebug" } else { "assembleWebviewDebug" }
Invoke-Native "Build homologation APK (Gradle $gradleTask)" {
    .\gradlew.bat $gradleTask --no-daemon
}

$apk = Join-Path $root "app\build\outputs\apk\$Flavor\debug\app-$Flavor-debug.apk"
if (-not (Test-Path $apk)) {
    throw "APK not found: $apk"
}
# Separate destination per flavor: the webview QA APK already distributed
# (Solara-QA2-homolog.apk) is never overwritten by a rustui build.
$destName = if ($Flavor -eq "rustui") { "Solara-QA2-RustUI.apk" } else { "Solara-QA2-homolog.apk" }
$dest = Join-Path $root $destName
Copy-Item $apk $dest -Force

Write-Host "OK APK generated: $dest ($([math]::Round((Get-Item $dest).Length / 1MB, 2)) MB)" -ForegroundColor Green
Write-Host "SHA-256: $((Get-FileHash $dest -Algorithm SHA256).Hash.ToLower())"

$buildTools = Get-ChildItem (Join-Path $env:ANDROID_HOME "build-tools") |
    Where-Object { $_.Name -match '^\d+\.' } | Sort-Object { [version]$_.Name } | Select-Object -Last 1
$ErrorActionPreference = "Continue"
& (Join-Path $buildTools.FullName "apksigner.bat") verify --print-certs $dest
& (Join-Path $buildTools.FullName "aapt.exe") dump badging $dest | Select-String "package:|sdkVersion|targetSdkVersion|application-label:"
Write-Host "Native libraries in APK:"
& (Join-Path $buildTools.FullName "aapt.exe") list $dest | Select-String "^lib/"
$ErrorActionPreference = "Stop"
