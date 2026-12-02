# 모눈 안드로이드 앱 (조회용)

폰과 삼성 덱스(DeX)에서 GitHub 저장소의 파일을 읽기 전용으로 보는 모눈입니다. Windows판과 같은 코드로 만들어
같은 화면으로 엽니다. 아직 만드는 중입니다.

- **배포:** Play 스토어나 릴리스에는 올리지 않습니다.
- **설치:** PC에서 빌드한 APK를 USB로 폰에 직접 설치합니다(아래 1~5절).

기능은 [FEATURES.md](FEATURES.md)의 "13. 안드로이드"에, 만든 방식은 [DEVELOPMENT.md](DEVELOPMENT.md)의
"안드로이드"에 있습니다.

## 할 수 있는 것

- **여는 파일:** 엑셀 · Markdown · 텍스트 · PDF · Word · 한글 문서를 Windows판과 같은 화면으로 봅니다.
- **저장소 둘러보기:** 폴더를 눌러 들어가고, 파일 이름으로 저장소 전체를 찾습니다. 파일을 누르면 받아서 엽니다.
- **프로젝트 그룹:** 저장소가 PC 모눈의 작업 루트 폴더라면(`.monun` 폴더에 프로젝트가 있으면) 그 프로젝트의
  그룹 · 폴더 · 파일이 그룹 패널에 PC처럼 나옵니다(5절).
- **보기 전용:** 필터 · 정렬처럼 보는 데 필요한 조작은 됩니다. 저장 · 내보내기 · 인쇄는 하지 않고, 저장소에도
  아무것도 쓰지 않습니다.
- **폰:** 리본은 접고 그룹 패널은 오른쪽 손잡이로 넣어 둡니다(누르면 나오고, 파일을 고르거나 바깥을 누르면 들어감). 손가락으로 밀어 스크롤하고 두 손가락으로
  확대합니다. 뒤로 제스처를 하면 좀 전에 보던 파일로 돌아갑니다.
- **덱스 · 넓은 화면:** PC와 같은 배치가 되고, 마우스와 키보드가 PC처럼 동작합니다(6절).
- **복사 · 붙여넣기:** 셀과 입력 칸의 글자를 안드로이드 클립보드로 다른 앱과 주고받습니다(키보드의
  Ctrl+C · X · V, 리본의 복사 · 붙여넣기). 키보드가 없으면 입력 칸을 길게 눌러 나오는 메뉴로 붙여넣습니다
  (붙여넣기 · 모두 선택, 모두 선택한 뒤에는 잘라내기 · 복사 · 붙여넣기).
- **아직 안 되는 것:**
  - 글꼴을 품지 않은 PDF의 한글은 빠질 수 있습니다.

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

1. 앱의 첫 화면에 소유자 · 저장소 · 브랜치(비우면 `main`) · 토큰을 넣고 **연결**. 토큰은 브라우저에서 복사해 두고
   토큰 칸을 길게 눌러 **붙여넣기**로 넣으면 됩니다.
2. 토큰은 GitHub › Settings › Developer settings › Personal access tokens › **Fine-grained tokens** ›
   Generate new token:
   - Repository access: **Only select repositories** › 볼 저장소 하나
   - Permissions › Repository permissions › **Contents: Read-only** (Metadata 읽기는 자동)
   - 만료일을 정해 둡니다. 만료되면 새로 만들어 앱의 설정(⚙)에서 바꿉니다.
3. 토큰은 폰의 앱 전용 저장소(`github.json`)에만 남고, 저장소에는 아무것도 쓰지 않습니다.
4. 파일을 여럿 열었으면 폰의 뒤로 제스처(뒤로 버튼)로 좀 전에 보던 파일로 돌아갑니다. 파일 목록을 열어
   두었으면 먼저 목록이 닫히고 보던 파일이 나옵니다.
5. 저장소에 PC 모눈의 프로젝트(`.monun/<이름>.json`)가 있으면 목록과 함께 받아, 처음에는 첫 프로젝트를 씁니다.
   - **그룹 패널:** 오른쪽 손잡이(넓은 화면은 옆)에 그 프로젝트의 그룹 · 폴더 · 파일이 PC처럼 나옵니다.
     파일을 누르면 그때 받아서 엽니다.
   - **저장소에 없는 파일:** PC의 디스크에만 있는 파일이나 저장소에서 지운 파일은 흐리게 나오고 누를 수
     없습니다. 알림도 없고 그룹에서 빠지지도 않습니다.
   - **다른 프로젝트:** 제목 표시줄의 프로젝트 단추에서 고릅니다.
   - **보기 전용:** 프로젝트는 여기서 보기만 합니다. 그룹 · 폴더를 만들거나 고치는 일은 PC에서 하고 git으로
     올리면, 앱에서 ↻로 다시 읽을 때 반영됩니다.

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
- **복사 · 붙여넣기:** Ctrl+C · X · V가 안드로이드 클립보드를 씁니다. 다른 앱에서 복사한 글자를 붙여넣고,
  모눈에서 복사한 셀은 다른 앱에 붙여넣습니다(셀은 글자와 함께 표(HTML)로도 넘깁니다).

## 문제 해결

| 증상 | 할 일 |
|---|---|
| 기기가 안 보임 | 케이블 · USB 디버깅 · 허용 창 확인. `adb kill-server` 후 다시 연결 |
| `INSTALL_FAILED_UPDATE_INCOMPATIBLE` | 다른 PC(다른 키)에서 빌드한 앱이 깔려 있음. 사용자에게 물은 뒤 `adb uninstall kr.hulbo.monun` (설정 · 토큰도 지워짐) |
| 앱이 바로 꺼짐 · 이상함 | `adb logcat -s monun` 으로 앱의 로그를 봄 |
| 목록이 안 뜸(401 · 404) | 토큰 만료, 저장소 이름 · 브랜치, 토큰의 저장소 권한 확인 |
| 한글이 □로 나옴 | 폰에 Noto CJK 글꼴이 없는 경우(거의 없음). 로그에 "no Noto Sans CJK"가 있는지 확인 |
