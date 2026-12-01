# 모눈 안드로이드 앱 설치 안내 (조회용)

폰에서 GitHub 저장소의 파일(엑셀 · Markdown · 텍스트 · PDF · Word · 한글)을 읽기 전용으로 보는 앱입니다.
Play 스토어에 내지 않고, PC에서 빌드한 APK를 USB로 폰에 직접 설치합니다. 기능은
[FEATURES.md](FEATURES.md)의 "13. 안드로이드", 만든 방식은 [DEVELOPMENT.md](DEVELOPMENT.md)의 "안드로이드"에
있습니다.

## Claude에게 맡길 때

집 PC의 Claude에게 이렇게 말하면 됩니다.

> 모눈 저장소의 docs/ANDROID.md를 읽고, 안드로이드 앱을 빌드해서 USB로 연결한 내 폰에 설치해 줘.

Claude가 지킬 것:

- 프로그램 설치(Android Studio)와 약관 · 라이선스 동의, 폰의 화면 조작(USB 디버깅 켜기와 허용)은 **사용자가
  직접** 합니다. Claude는 무엇을 누르면 되는지 알려 주고 기다립니다.
- 폰에서 앱을 지우는 일(`adb uninstall`)은 앱의 저장소 설정과 토큰까지 지우므로, 먼저 사용자에게 묻습니다.
- 토큰은 사용자가 폰의 앱에 직접 넣습니다. 토큰을 채팅이나 파일에 적지 않습니다.

## 1. 저장소 최신으로

저장소 폴더(예: `C:\Project\monun`)에서 `update.cmd`를 실행하거나:

```powershell
git -C C:\Project\monun pull --ff-only origin main
```

## 2. PC 준비물 (처음 한 번)

| 준비물 | 어떻게 |
|---|---|
| Rust | 모눈을 빌드하던 PC라면 이미 있음 |
| PowerShell 7 | `pwsh`가 실행되면 있음. 없으면 `winget install Microsoft.PowerShell` |
| Android Studio | https://developer.android.com/studio 에서 받아 **사용자가 직접** 설치하고 한 번 실행해 기본 SDK를 받습니다(`%LOCALAPPDATA%\Android\Sdk`). JDK 17도 함께 들어 있습니다(`jbr`). |
| SDK Command-line Tools | Android Studio › Settings › Languages & Frameworks › Android SDK › **SDK Tools** 탭 › "Android SDK Command-line Tools (latest)"를 켜고 Apply |

그다음 나머지(NDK r27c 약 1GB, 플랫폼 34, platform-tools, build-tools, Rust 안드로이드 대상, cargo-apk)를
스크립트가 설치합니다.

```powershell
pwsh C:\Project\monun\scripts\android.ps1 -Setup -NoInstall
```

라이선스 동의를 묻고 멈추면, 사용자가 직접
`%LOCALAPPDATA%\Android\Sdk\cmdline-tools\latest\bin\sdkmanager.bat --licenses`를 실행해 동의한 뒤 다시
실행합니다. 처음 빌드는 10~20분 걸립니다.

## 3. 폰 준비 (처음 한 번, 사용자가 직접)

1. 설정 › 휴대전화 정보 › 소프트웨어 정보 › **빌드번호**를 일곱 번 누릅니다("개발자 모드를 켰습니다").
2. 설정 › 개발자 옵션 › **USB 디버깅**을 켭니다.
3. USB로 PC에 연결하고, 폰에 뜨는 "USB 디버깅을 허용하시겠습니까?"에서 **허용**을 누릅니다
   ("이 컴퓨터에서 항상 허용"을 켜 두면 다음부터 묻지 않습니다).
4. 연결 확인: `%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe devices`에 `device`로 나오면 됩니다
   (`unauthorized`면 3을 다시).

## 4. 빌드하고 설치

```powershell
pwsh C:\Project\monun\scripts\android.ps1
```

폰용(arm64) 릴리스 APK(`target\release\apk\monun.apk`, 약 40MB)를 만들어 설치하고 앱을 켭니다. 서명 키는
`%USERPROFILE%\.android\debug.keystore`이며 없으면 만듭니다. 다음에 업데이트할 때도 같은 PC(같은 키)에서
빌드해야 앱을 덮어쓸 수 있으니 이 파일은 지우지 않습니다.

- 기기가 여러 대면 `-Serial <adb devices의 첫 열>`
- 빌드만: `-NoInstall` (APK를 다른 방법으로 폰에 옮겨 설치할 수도 있습니다. 그때는 폰에서 '출처를 알 수 없는 앱
  설치'를 그 앱에 허용해야 합니다.)
- 에뮬레이터용: `-Emulator`

## 5. 앱 처음 쓰기

1. 앱의 첫 화면에 소유자 · 저장소 · 브랜치(비우면 `main`) · 토큰을 넣고 **연결**.
2. 토큰은 GitHub › Settings › Developer settings › Personal access tokens › **Fine-grained tokens** ›
   Generate new token:
   - Repository access: **Only select repositories** › 볼 저장소 하나
   - Permissions › Repository permissions › **Contents: Read-only** (Metadata 읽기는 자동)
   - 만료일을 정해 둡니다. 만료되면 새로 만들어 앱의 설정(⚙)에서 바꿉니다.
3. 토큰은 폰의 앱 전용 저장소(`github.json`)에만 남고, 저장소에는 아무것도 쓰지 않습니다.
4. 파일을 여럿 열었으면 폰의 뒤로 제스처(뒤로 버튼)로 좀 전에 보던 파일로 돌아갑니다.

## 6. 덱스(DeX) 모드

삼성 덱스에서도 씁니다. 목표는 Windows판과 같은 사용입니다.

- **창:** 덱스 창은 크기를 바꾸고 최대화할 수 있습니다. 폭이 넓으면(600pt 이상) PC와 같은 배치가 됩니다.
  리본이 펼쳐지고 수식 입력줄 · 옆 그룹 패널 · 상태 표시줄의 보기 단추와 확대 막대가 나옵니다. 좁게 줄이면
  폰 배치로 돌아갑니다. 창 크기를 바꾸거나 덱스를 켜고 꺼도 앱이 처음부터 다시 시작하지 않습니다.
- **마우스:** PC와 같습니다. 끌면 범위를 선택하고, 휠로 스크롤하고(Shift+휠은 가로, Ctrl+휠은 확대),
  오른쪽 클릭으로 메뉴를 열고, 올려 두면 풍선 도움말과 강조가 나옵니다. 터치패드는 노트북처럼 눌러 끌면 선택,
  두 손가락으로 밀면 스크롤입니다. 터치 화면은 덱스에서도 손가락대로입니다(끌면 스크롤, 두 손가락으로 확대).
  마우스의 뒤로 · 앞으로 버튼은 PC처럼 좀 전에 보던 파일로 오갑니다.
- **키보드:** Shift+화살표로 선택하고, Ctrl+화살표 · Ctrl+Home 같은 단축키가 PC처럼 됩니다. Ctrl · Shift를
  누른 채 클릭하는 것도 PC처럼 됩니다.
- **아직 안 되는 것:** 복사 · 붙여넣기(클립보드).

## 문제 해결

| 증상 | 할 일 |
|---|---|
| 기기가 안 보임 | 케이블 · USB 디버깅 · 허용 창 확인. `adb kill-server` 후 다시 연결 |
| `INSTALL_FAILED_UPDATE_INCOMPATIBLE` | 다른 PC(다른 키)에서 빌드한 앱이 깔려 있음. 사용자에게 물은 뒤 `adb uninstall kr.hulbo.monun` (설정 · 토큰도 지워짐) |
| 앱이 바로 꺼짐 · 이상함 | `adb logcat -s monun` 으로 앱의 로그를 봄 |
| 목록이 안 뜸(401 · 404) | 토큰 만료, 저장소 이름 · 브랜치, 토큰의 저장소 권한 확인 |
| 한글이 □로 나옴 | 폰에 Noto CJK 글꼴이 없는 경우(거의 없음). 로그에 "no Noto Sans CJK"가 있는지 확인 |
