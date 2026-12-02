#Requires -Version 7
<#
.SYNOPSIS
모눈 안드로이드 앱을 빌드해 USB로 연결한 폰(또는 에뮬레이터)에 설치하고 실행합니다.

.DESCRIPTION
  1. 확인: Android SDK, JDK 17, NDK r27c, 플랫폼 34, Rust 안드로이드 대상, cargo-apk.
     -Setup이면 빠진 것을 설치합니다(SDK Manager로 NDK · 플랫폼 · platform-tools · build-tools,
     rustup으로 대상, cargo로 cargo-apk). Android Studio(그 SDK)와 JDK는 먼저 있어야 합니다.
  2. 서명 키: %USERPROFILE%\.android\debug.keystore. 없으면 keytool로 만듭니다. 폰에 깔린 앱을 덮어
     업데이트하려면 같은 키여야 하므로, 이 파일은 지우지 않습니다.
  3. 빌드: 폰은 arm64 릴리스(target\release\apk\monun.apk), -Emulator는 x86_64 디버그
     (target\debug\apk\monun.apk). 처음 빌드는 10~20분 걸립니다.
  4. 설치와 실행: adb install -r, 그다음 앱을 켭니다. -NoInstall이면 빌드만 합니다.
자세한 안내(폰 준비, 토큰, 덱스)는 docs/ANDROID.md에 있습니다.

.EXAMPLE
pwsh scripts/android.ps1 -Setup

.EXAMPLE
pwsh scripts/android.ps1

.EXAMPLE
pwsh scripts/android.ps1 -Emulator
#>
param(
    # 빌드에 필요한 것 중 빠진 것을 설치합니다.
    [switch]$Setup,
    # 폰 대신 에뮬레이터(x86_64)용으로 빌드합니다.
    [switch]$Emulator,
    # 빌드만 하고 설치하지 않습니다.
    [switch]$NoInstall,
    # 기기가 여러 대일 때 설치할 기기의 일련번호(adb devices의 첫 열).
    [string]$Serial
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$ndkVersion = '27.2.12479018'
$package = 'kr.hulbo.monun'

function Find-Sdk {
    foreach ($p in @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, (Join-Path $env:LOCALAPPDATA 'Android\Sdk'), 'C:\Android\Sdk')) {
        if ($p -and (Test-Path (Join-Path $p 'platforms'))) { return $p }
    }
    return $null
}

function Find-Jdk {
    $candidates = @($env:JAVA_HOME, 'C:\Program Files\Android\Android Studio\jbr')
    $candidates += Get-ChildItem 'C:\Program Files\Java' -Directory -Filter 'jdk-*' -ErrorAction SilentlyContinue | Sort-Object Name -Descending | ForEach-Object FullName
    foreach ($p in $candidates) {
        if ($p -and (Test-Path (Join-Path $p 'bin\keytool.exe'))) { return $p }
    }
    return $null
}

$sdk = Find-Sdk
if (-not $sdk) {
    throw 'Android SDK가 없습니다. Android Studio를 설치하고 처음 실행해 SDK를 받은 뒤 다시 실행하세요(docs/ANDROID.md).'
}
$jdk = Find-Jdk
if (-not $jdk) {
    throw 'JDK 17이 없습니다. Android Studio에 들어 있는 jbr을 쓰거나 JDK 17을 설치하세요(docs/ANDROID.md).'
}
$env:ANDROID_HOME = $sdk
$env:JAVA_HOME = $jdk
Remove-Item Env:ANDROID_SDK_ROOT -ErrorAction SilentlyContinue
"SDK: $sdk"
"JDK: $jdk"

# rustup이 막 설치돼 이 창의 PATH에 아직 없을 때
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path (Join-Path $cargoBin 'cargo.exe'))) {
    $env:Path = "$cargoBin;$env:Path"
}

# Command-line Tools 20 이후에는 sdkmanager 대신 Android CLI(android.exe)를 씁니다. 패키지 이름도
# 'ndk;버전'이 아니라 'ndk/버전'입니다. 옛 Command-line Tools면 sdkmanager를 그대로 씁니다.
$clt = Join-Path $sdk 'cmdline-tools\latest\bin'
$androidCli = Join-Path $clt 'android.exe'
$sdkmanager = Join-Path $clt 'sdkmanager.bat'
if ($Setup) {
    if (-not (Test-Path $androidCli) -and -not (Test-Path $sdkmanager)) {
        throw "SDK Command-line Tools가 없습니다. Android Studio › Settings › Languages & Frameworks › Android SDK › SDK Tools에서 'Android SDK Command-line Tools (latest)'를 켜고 Apply를 누르세요."
    }
    # 이미 있는 것은 건너뜁니다(adb가 돌고 있으면 platform-tools를 덮어쓰지 못합니다).
    $packages = @(
        @{ Dir = "ndk\$ndkVersion"; Old = "ndk;$ndkVersion"; New = "ndk/$ndkVersion" },
        @{ Dir = 'platforms\android-34'; Old = 'platforms;android-34'; New = 'platforms/android-34' },
        @{ Dir = 'platform-tools\adb.exe'; Old = 'platform-tools'; New = 'platform-tools' },
        @{ Dir = 'build-tools\35.0.0'; Old = 'build-tools;35.0.0'; New = 'build-tools/35.0.0' }
    ) | Where-Object { -not (Test-Path (Join-Path $sdk $_.Dir)) }
    if ($packages) {
        "SDK 구성 요소를 설치합니다(NDK는 약 1GB)…"
        if (Test-Path $androidCli) {
            & $androidCli "--sdk=$sdk" sdk install @($packages | ForEach-Object New)
            $licenseHint = '오류 메시지를 보세요'
        } else {
            & $sdkmanager "--sdk_root=$sdk" --install @($packages | ForEach-Object Old)
            $licenseHint = "라이선스 동의가 필요하면 사용자가 직접 `"$sdkmanager`" --licenses 를 실행해 동의한 뒤 다시 실행하세요"
        }
        if ($LASTEXITCODE -ne 0) {
            throw "SDK 구성 요소를 설치하지 못했습니다. $licenseHint."
        }
    }
    rustup target add aarch64-linux-android x86_64-linux-android
    if (-not (Get-Command cargo-apk -ErrorAction SilentlyContinue)) {
        cargo install cargo-apk --locked
    }
}

# 빌드에 필요한 것이 다 있는지
$ndk = Join-Path $sdk "ndk\$ndkVersion"
$missing = @()
if (-not (Test-Path $ndk)) { $missing += "NDK $ndkVersion" }
if (-not (Test-Path (Join-Path $sdk 'platforms\android-34'))) { $missing += '플랫폼 android-34' }
if (-not (Test-Path (Join-Path $sdk 'platform-tools\adb.exe'))) { $missing += 'platform-tools(adb)' }
$targets = rustup target list --installed
$target = if ($Emulator) { 'x86_64-linux-android' } else { 'aarch64-linux-android' }
if ($targets -notcontains $target) { $missing += "Rust 대상 $target" }
if (-not (Get-Command cargo-apk -ErrorAction SilentlyContinue)) { $missing += 'cargo-apk' }
if ($missing) {
    throw ("빌드에 필요한 것이 없습니다: " + ($missing -join ', ') + ". pwsh scripts/android.ps1 -Setup 으로 설치하세요.")
}
$env:ANDROID_NDK_ROOT = $ndk

# 서명 키
$keystore = Join-Path $env:USERPROFILE '.android\debug.keystore'
if (-not (Test-Path $keystore)) {
    New-Item -ItemType Directory -Force (Split-Path $keystore) | Out-Null
    & (Join-Path $jdk 'bin\keytool.exe') -genkeypair -keystore $keystore -storepass android -alias androiddebugkey -keypass android `
        -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Android Debug,O=Android,C=US'
    if ($LASTEXITCODE -ne 0) { throw '서명 키를 만들지 못했습니다.' }
}

# 빌드
Push-Location $root
try {
    if ($Emulator) {
        cargo apk build -p monun-android --target $target
        $apk = Join-Path $root 'target\debug\apk\monun.apk'
    } else {
        $env:CARGO_APK_RELEASE_KEYSTORE = $keystore
        $env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD = 'android'
        cargo apk build -p monun-android --target $target --release
        $apk = Join-Path $root 'target\release\apk\monun.apk'
    }
    if ($LASTEXITCODE -ne 0) { throw '빌드하지 못했습니다(위의 오류를 보세요).' }
} finally {
    Pop-Location
}
"APK: $apk ({0:N1} MB)" -f ((Get-Item $apk).Length / 1MB)
if ($NoInstall) { return }

# 설치와 실행
$adb = Join-Path $sdk 'platform-tools\adb.exe'
$devices = @(& $adb devices | Select-Object -Skip 1 | Where-Object { $_ -match "`tdevice$" } | ForEach-Object { ($_ -split "`t")[0] })
if (-not $devices) {
    throw "연결된 기기가 없습니다. 폰에서 개발자 옵션 › USB 디버깅을 켜고 USB로 연결한 뒤, 폰에 뜨는 'USB 디버깅을 허용하시겠습니까?'에서 허용을 누르세요(docs/ANDROID.md)."
}
if (-not $Serial) {
    if ($devices.Count -gt 1) {
        throw ("기기가 여러 대입니다: " + ($devices -join ', ') + ". -Serial 로 하나를 고르세요.")
    }
    $Serial = $devices[0]
}
"기기: $Serial"
$out = & $adb -s $Serial install -r $apk 2>&1
$out
if ($out -match 'INSTALL_FAILED_UPDATE_INCOMPATIBLE') {
    throw "폰의 모눈이 다른 키로 서명돼 있습니다(다른 PC에서 빌드한 것). 사용자에게 물은 뒤 `"$adb`" -s $Serial uninstall $package 로 지우고 다시 실행하세요. 지우면 앱의 저장소 설정과 토큰도 지워집니다."
}
if ($LASTEXITCODE -ne 0) { throw '설치하지 못했습니다(위의 메시지를 보세요).' }
& $adb -s $Serial shell am start -n "$package/android.app.NativeActivity" | Out-Null
'설치하고 실행했습니다. 앱의 첫 화면에서 저장소와 토큰을 넣으세요(docs/ANDROID.md).'
