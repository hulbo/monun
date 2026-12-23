# 모눈 개발 가이드

모눈을 직접 빌드하고, 고치고, 릴리스하는 방법입니다. 만든 배경과 설계 원칙은 [기획서](PLANNING.md)에 있습니다.

## 준비물

| 도구 | 용도 |
|---|---|
| [Rust](https://rustup.rs/) (rustup, stable) | 빌드 |
| Visual Studio Build Tools (C++ 데스크톱 개발) | Windows 링커 |
| [Inno Setup](https://jrsoftware.org/isinfo.php) 6.7 이상 | 설치 파일 만들기 (릴리스할 때만) |
| [GitHub CLI](https://cli.github.com/) | GitHub 릴리스 만들기 (릴리스할 때만) |

```powershell
winget install Rustlang.Rustup
winget install JRSoftware.InnoSetup
winget install GitHub.cli
```

## 빌드와 실행

```powershell
cargo build --release -p monun -p monun-cli   # target\release\monun.exe, monun-cli.exe
cargo run --release -p monun                  # 바로 실행
```

- exe는 C 런타임을 정적으로 링크하므로(`.cargo/config.toml`) Visual C++ 재배포 패키지가 필요 없습니다.
- 실행 중인 exe는 Windows가 잠그므로, 빌드 전에 모눈을 닫습니다.
- 릴리스 빌드를 보통 실행하면 모눈이 엑셀 · 문서 · 소스 파일의 '연결 프로그램'에 등록됩니다(현재 사용자만, 기본 앱은 바꾸지 않음, `apps/monun/src/file_types.rs`). 디버그 빌드와 `--control` 실행은 등록하지 않습니다.

### 소스로 쓰는 PC의 업데이트

저장소 폴더의 `update.cmd`는 `scripts/update.ps1`을 실행합니다. origin `main`을 빨리감기로 받아 릴리스 exe를 다시 빌드하고, 모눈이 켜져 있으면 닫을 때까지 기다립니다. 소스에서 빌드한 모눈은 아래의 앱 안 업데이트를 하지 않습니다.

### 앱 안 업데이트 (설치한 모눈)

NanoGit의 방식과 같습니다(`crates/ui-egui/src/update.rs`).

- 설치본(exe 옆에 설치 프로그램의 `unins000.exe`가 있는 것, `apps/monun/src/main.rs`의 `installed`)만 스스로 업데이트합니다. 디버그 빌드, 소스 빌드, `--control`·`MONUN_NO_PREFS` 실행은 확인하지 않습니다.
- 켠 뒤 15초, 그다음 6시간마다 `https://github.com/hulbo/monun/releases/latest/download/latest.json`을 읽습니다(옵션의 '새 버전 자동 확인'으로 끔). `latest.json`이 없는 릴리스(1.1.8까지)는 새 버전이 없는 것으로 봅니다.
- '지금 업데이트': 설치 파일을 `%TEMP%\monun-update`에 받으며 SHA-256을 확인합니다. 주소가 이 저장소의 릴리스(`https://github.com/hulbo/monun/releases/download/`)가 아니거나 SHA-256이 맞지 않으면 실행하지 않습니다. 그다음 끝내기와 같이 저장 질문을 하고, 모눈이 끝날 때(`on_exit`) 설치 파일을 `/SILENT /SUPPRESSMSGBOXES /NORESTART /RELAUNCH=1`로 실행합니다. 설치 프로그램은 `/RELAUNCH=1`이면 설치 뒤 모눈을 다시 켭니다(`packaging/monun.iss`의 `Relaunch`).
- 끝나기 전 버전을 `%APPDATA%\Monun\updated-from.txt`에 적어 두고, 새 버전이 켜질 때 한 번 읽어 '업데이트했습니다'를 알립니다.
- 바탕화면의 '모눈 업데이트' 바로가기는 설치 프로그램이 만듭니다(`monun.exe --update`, 작업 `updateicon`). 묻지 않고 받아 설치합니다. 모눈이 이미 켜져 있으면 single instance가 `update`를 넘겨받아 그 모눈이 업데이트합니다.
- 서명 대신 HTTPS와 SHA-256으로 확인합니다. 설치 파일과 `latest.json`이 같은 GitHub 릴리스에 있으므로, 저장소 권한을 가진 사람만 바꿀 수 있습니다.

### 맥 (시험 중)

맥이 없어도 GitHub의 맥 빌드 서버(Actions, `.github/workflows/mac.yml`)로 만듭니다. 공개 저장소라 무료이고, 보통의 main 푸시에는 돌지 않습니다.

- **언제 도나:** Actions › Mac › Run workflow(또는 `gh workflow run mac.yml`), `mac-build` 브랜치에 푸시할 때(맥 쪽을 고쳐 볼 때), 릴리스 태그(`v*`)를 올릴 때.
- **하는 일:** Apple Silicon 맥(`macos-15`)에서 릴리스 빌드 → `THIRD-PARTY-LICENSES.txt` → `scripts/mac-bundle.sh --dmg`로 `dist/Monun.app`과 `dist/Monun-<버전>-mac.dmg` → `scripts/mac-look.sh`로 앱을 `--control`로 띄워 통합 문서 · 문서 · 웹 페이지(위에 대화 상자를 띄운 것도) · 프레젠테이션 화면을 찍습니다(웹 보기는 앱 스크린샷에 나오지 않아 화면 전체를 찍고, 그때의 `ui.inspect`를 옆에 둡니다). 결과는 실행의 아티팩트 `Monun-mac`(dmg, `look/`의 스크린샷과 앱 로그)에 있고, `gh run download <실행 번호> -n Monun-mac`으로 받습니다. 처음 빌드는 30분쯤, 캐시가 있으면 더 짧습니다.
- **릴리스:** 태그로 돈 실행은 릴리스가 만들어지기를 기다렸다가 dmg를 그 릴리스에 붙입니다(`release.ps1`은 그대로).
- **앱 묶음:** `packaging/macos/Info.plist`(버전은 `@VERSION@`)의 문서 형식은 Windows가 등록하는 형식(`apps/monun/src/file_types.rs`)과 같아야 하고, 테스트 `the_mac_app_opens_the_same_types`가 확인합니다. Apple 개발자 서명 없이 ad hoc 서명만 하므로, 받은 앱은 처음 한 번 '그래도 열기'가 필요합니다. 맥에서 직접 빌드한 앱은 그냥 열립니다.
- **맥에서 직접:** Xcode Command Line Tools와 Rust를 설치하고 `cargo build --release -p monun -p monun-cli && bash scripts/mac-bundle.sh`.
- **웹 탭:** 맥은 WebKit 보기(WKWebView)를 Windows와 같은 `wry`로 띄웁니다(`apps/monun/src/web/mac.rs`). 보기에 구멍을 낼 수 없어, 페이지를 제 `NSView` 안에 넣고 위에 뜬 메뉴 · 대화 상자 · 그룹 패널을 비켜 난 가장 넓은 부분만 보여 줍니다(`web_view::open_part`). WebKit이 읽지 못하는 주소는 `%XX`로 바꾸거나 열지 않습니다(`wry`는 그런 주소에서 멈춥니다).
- **아직 없는 것:** 앱 안 업데이트(`installed`가 Windows 설치본만 봄), 인텔 맥 빌드.

### 안드로이드 (만드는 중)

설치 안내(집 PC에서 폰에 설치하기, 폰 준비, 토큰, 덱스)는 [ANDROID.md](ANDROID.md), 빌드와 설치는 `pwsh scripts/android.ps1`(`-Setup`, `-Emulator`, `-NoInstall`, `-Serial`)입니다.

`apps/monun-android`는 같은 모눈을 안드로이드의 NativeActivity에서 eframe(OpenGL ES)으로 띄웁니다. 다른 대상에서는 빈 라이브러리라 작업 공간의 빌드와 테스트에 끼지 않습니다(`default-members`에도 없음).

- 준비물: Android SDK(플랫폼 · build-tools · platform-tools), NDK r27(`sdkmanager "ndk;27.2.12479018"`), JDK 17, `rustup target add aarch64-linux-android x86_64-linux-android`, `cargo install cargo-apk --locked`.
- 환경 변수: `ANDROID_HOME`(SDK), `ANDROID_NDK_ROOT`(NDK 폴더), `JAVA_HOME`.

```powershell
cargo apk build -p monun-android --target x86_64-linux-android            # 에뮬레이터용, target\debug\apk\monun.apk
cargo apk build -p monun-android --target aarch64-linux-android --release  # 폰용, target\release\apk\monun.apk
adb install -r target\debug\apk\monun.apk
adb shell am start -n kr.hulbo.monun/android.app.NativeActivity
adb logcat -s monun                                                          # 앱의 로그
```

- 서명: 디버그 빌드는 `cargo apk`가 `%USERPROFILE%\.android\debug.keystore`로 서명합니다. 릴리스 빌드는 키를 저장소에 적지 않고 환경 변수로 넘깁니다: `CARGO_APK_RELEASE_KEYSTORE`(키 파일, 혼자 쓰는 동안은 같은 debug.keystore)와 `CARGO_APK_RELEASE_KEYSTORE_PASSWORD`(debug.keystore는 `android`). 폰에 깔린 앱을 덮어 업데이트하려면 같은 키로 서명해야 하므로 그 파일을 지우지 않습니다.
- 접근성(accesskit)은 eframe이 NativeActivity에서 지원하지 않아 뺐습니다.
- 화면: 대상 SDK는 34입니다. 35 이상이면 안드로이드 15가 앱을 상태 표시줄 · 내비게이션 바 밑까지 그리게 하는데, NativeActivity는 그 크기를 알 수 없습니다. 테마는 액션바가 없는 것(`Theme.DeviceDefault.Light.NoActionBar`)이라야 액션바 자리가 비지 않습니다. 셸이 활동의 콘텐츠 영역(`AndroidApp::content_rect`)을 egui의 `safe_area_insets`로 넘기고 그 안에 앱을 그리며, 상태 표시줄 밑은 강조색으로 칠합니다.
- 아이콘: `apps/monun-android/res`(`[package.metadata.android] resources`, `application.icon = "@mipmap/ic_launcher"`)의 적응형 아이콘입니다. 배경은 앱 아이콘의 초록(`values/colors.xml`), 전경은 `assets/app-icon/monun.svg`의 경로를 그대로 옮긴 벡터 드로어블(`drawable/ic_launcher_foreground.xml`)로, 108dp 판의 가운데 48dp에 모눈종이를 두어 런처가 원 · 둥근 사각형으로 잘라도 다 보입니다. 테마 아이콘(안드로이드 13)용 한 색 그림은 `drawable/ic_launcher_monochrome.xml`입니다. 최소 SDK가 26이라 PNG는 없습니다.
- GitHub에서 읽기: 시작 화면 자리에 저장소의 파일 목록이 나옵니다(`crates/ui-egui/src/github.rs`, 기능 `github`, `SheetApp::github`). `git/trees`로 목록을 한 번에 받고, 누른 파일은 `contents`(raw)로 받아 앱 저장소의 `github/<소유자>/<저장소>/<브랜치>/…`에 사본으로 둡니다. 사본마다 어디서 왔는지와 받은 블롭의 이름(`github::Origin`: 소유자 · 저장소 · 브랜치 · 경로와, 받은 내용의 git 블롭 SHA-1 `blob_sha`)을 `github/copies.json`에 적어 둡니다. 셸이 창 폭에 따라 `State::editable`을 정하고(넓으면 참), `github::tick`이 매 프레임 사본 문서의 `DocState::read_only`를 맞춥니다. 좁으면 읽기 전용(변경됨으로 치지 않고 `writable`과 `word_view` · `hwp_view::command`가 저장 · 내보내기 · 인쇄 거부), 넓으면 쓸 수 있고, 넓다가 좁아지면 저장한 뒤에 읽기 전용이 됩니다. 제목 표시줄의 'GitHub에 올리기'(`github::ask_upload`, 대화 상자 `github::dialog`)는 커밋 메시지를 묻고, 바뀐 문서를 `file.save`로 저장한 뒤 사본 파일을 읽어 `PUT /repos/{소유자}/{저장소}/contents/{경로}`에 `message` · base64 `content` · `branch` · `sha`(받은 블롭)를 보냅니다. 파일 하나에 커밋 하나이고, 성공하면 답의 `content.sha`가 새 출처가 됩니다. 사본의 블롭이 받은 것과 같으면 보내지 않습니다. 409("does not match") · 422(sha)는 GitHub에서 바뀐 것이라 덮어쓰지 않고 '다시 내려받기'(사본을 GitHub 것으로 바꿈)와 '이 사본 유지'를 묻고, 403은 토큰이 읽기 전용이라는 뜻으로 알립니다. 목록에서 다시 누른 파일의 사본이 받은 블롭과 다르거나 문서가 저장되지 않았으면(`changed_here`) 받지 않고 묻습니다(`State::held`). 인증서는 안드로이드에서 내장 루트(webpki-roots)로 확인합니다. 저장소 · 브랜치 · 토큰은 앱 전용 저장소의 `github.json`에 둡니다(다른 앱은 읽지 못함). 받기 · 올리기 상태: `git/trees`의 각 블롭 이름(`Entry::sha`)을 사본의 출처(`Origin::sha`)와 견주어 GitHub 쪽이 바뀌었는지(`State::remote`), 사본 파일의 블롭을 크기 · 시각이 바뀔 때만 다시 셈해(`State::file_changed`) 이 기기의 변경을 알고, 출처에 받은 때 · 올린 때(`fetched` · `pushed`)를 적습니다. 열린 사본이면 제목 표시줄에 GitHub 단추(`github::bar_button`: 진행 중 스피너, 새 판 · 변경 점)가 나오고, 누르면 GitHub 창(`sync_dialog`)이 목록을 다시 읽어(`State::check`, 30초) 상태를 보이고 다시 받기(`pull`, 올리지 않은 변경은 물은 뒤)를 합니다. 받은 결과는 `downloaded`가 알림으로, 실패는 목록이 보이면 목록에, 아니면 메시지 상자로 알립니다. 뒤로는 GitHub 창 · 올리기 창부터 닫고(`back_to_files`), 앱 화면 안에 그려진 다이어그램 창은 `file_history::hold_back`으로 뒤로를 받아 닫습니다(도구 막대의 닫기는 `ViewportClass::EmbeddedWindow`일 때만). GitHub가 우선입니다: 앱이 켜질 때와 앞으로 돌아올 때(마지막 프레임에서 `State::away`(30초) 넘게 지나 그려짐: 안드로이드는 뒤에 있는 동안 창을 없애 그리지 않고, 돌려주는 포커스는 새 창보다 먼저 와서 egui에 닿지 않음. 오래 손대지 않다가 만져도 같음) `github::tick`이 목록을 다시 읽고(`State::list_due`), 그 목록으로 `github::refresh`가 출처를 아는 사본마다 스레드에서 파일을 읽어 블롭이 목록과 다르면 받아 덮어씁니다(올리지 않은 변경도. 저장하지 않은 문서, 올릴 줄에 서 있거나 올리는 중인 사본, 스레드가 읽은 뒤 바뀐 사본은 빼고, 올리기에 실패한 사본(`State::unsent`)은 대신 다시 올림). 열린 텍스트 사본은 `file.reload`, 다른 사본은 닫았다 다시 엽니다(`show_again`). 저장하면 바로 올립니다(`github::auto_push`): 매 프레임 저장하지 않은 사본의 목록(`State::unsaved`)을 견주어 거기서 빠진 사본(저장 · 닫기 · 되돌리기)을 줄 세우고, 파일이 출처와 다르면 메시지 "<이름> 수정"으로 하나씩 `PUT`합니다(`Upload::quiet`: 대화 상자 없이 GitHub 단추의 스피너와 알림만, 409 · 실패면 대화 상자). 올리기 대화 상자가 직접 저장한 것은 그 올리기가 가져가므로 줄 세우지 않습니다. 앱에서는 자동 저장을 하지 않습니다(`autosave`). 앱에서는 그룹 패널을 직접 정한 순서로 두지 않습니다(`groups::fixed_order`: 그룹은 이름 · 최근, 파일은 이름 · 종류, 줄은 끌리지 않아 손가락으로 밀면 스크롤). 고른 순서는 사본 폴더의 `orders.json`(`github::keep_orders`)에 남깁니다. 테스트(`crates/ui-egui/tests/it/github.rs`)는 이 PC의 가짜 서버(`api`)에 대고 목록 · 열기 · 올리기 · 충돌 · Word 문서 올리기 · 켤 때 새로 받기 · 저장하면 올리기 · 정렬을 확인합니다.
- 저장소의 프로젝트: 목록에 `.monun/<이름>.json`이 있으면 함께 받아 사본 폴더의 꼭대기(`github::copy_root`, 저장소의 최상위에 해당)의 `.monun`에 두고, 그 폴더를 작업 루트(`ui.root`)로 삼습니다. 그래서 PC의 프로젝트 코드(`projects::list` · `open` · `resolve`)가 그대로 읽고, 프로젝트의 상대 경로가 곧 사본 경로가 됩니다. 처음 받을 때 연 파일이 없으면 첫 프로젝트로 바꿉니다(`github::take_projects`). 저장소의 프로젝트를 쓰는 동안(`github::repo_project`)은 보기 전용입니다:
  - `projects::save_current` · `watch`는 아무것도 하지 않습니다.
  - `groups::sync`는 그룹의 파일을 탭에 맞추지 않습니다.
  - `groups::open_group`은 파일을 열지 않습니다. 그룹 패널이 열리지 않은 파일도 나열하고, 누르면 `github::open_listed`가 받아 엽니다.
  - 패널은 그룹 · 폴더 · 파일을 바꾸는 메뉴와 끌기를 뺍니다(`Rows::fixed`).
  - 저장소 트리에 없는 파일은 `Item::unavailable`로 흐리게, 누를 수 없게 그립니다.
  - 알림(`tell_missing`)은 안드로이드에서 띄우지 않습니다.
  - 루트의 메모(`memos::root_file`)는 안드로이드에서 쓰지 않습니다. 메모는 설정(`ui.memos`)에 두는데 안드로이드는 `ui.json`을 남기지 않으므로, 메모를 고칠 때마다(`memos::persist`) 사본 폴더의 `memos.json`에 쓰고(`github::keep_memos`) 다음 실행의 첫 프레임에 읽습니다(`github::load_kept`). 사본의 경로로 묶이므로 다시 받아도 그대로 남고, GitHub에는 올라가지 않습니다.
  - 사본으로 연 문서는 어떻게 열었든(그룹의 파일이 다시 열릴 때도) 매 프레임 읽기 전용으로 둡니다. 넓은 창에서 출처(`copies.json`)를 아는 사본만 쓸 수 있습니다(`github::tick`).
  - 폰(좁은 화면)에서도 프로젝트 단추를 제목 표시줄에 둡니다.
- 문서 뷰어: 기능 `github`, `pdf`, `word`, `hwp`, `diagrams`를 켭니다(`slides`는 WebView2, `api`는 데스크톱 전용). 안드로이드에는 PC의 글꼴 폴더가 없어서, 한글 문서(`hwp_view::render`)는 `/system/fonts`의 Noto CJK · Roboto · Droid Sans Mono를 읽고 대체 글꼴을 Noto Serif/Sans CJK KR로 두며, Word 문서(`word_view::android_fonts`)는 `NotoSansCJK-Regular.ttc`를 WordCraft의 `FontDb::add_font`로 넣습니다(WordCraft의 대체 목록이 Noto Sans CJK SC/JP를 찾음). Mermaid 다이어그램(`monun_markdown::diagram`)은 fontdb가 안드로이드의 글꼴 폴더를 모르므로 `/system/fonts`의 `NotoSansCJK-Regular.ttc` · `Roboto-Regular.ttf`를 파일로 넣어 그리고, 글자 폭은 mermaid-rs-renderer가 글꼴을 찾지 못해 어림셈(한글 한 글자 1em)으로 잽니다. PDF가 품지 않은 CJK 글꼴의 대체는 PdfCraft가 Windows · macOS의 정해진 글꼴로만 하므로, 안드로이드에서는 빠집니다. 앱 화면의 글꼴(`theme::font_setup`): 안드로이드에는 굵은 · 기울인 글꼴 파일이 따로 없고 `Roboto-Regular.ttf`와 `NotoSansCJK-Regular.ttc`가 가변 글꼴(`wght` · `ital` 축)이므로, 인터페이스 · 셀 역할의 후보 끝에 Roboto를 두고(`ANDROID_SANS`), 굵은 · 기울인 역할의 가변 글꼴을 `FontTweak::coords`로 굵기 700 · 기울임 1에 둡니다(`set_style`, 고정 글꼴은 그대로). 대체 글꼴 중 가변인 것(Noto CJK)은 같은 바이트를 나눠 쓰는 굵은 사본을 굵은 역할의 대체 글꼴 앞에 넣습니다(`bind_styled_fallbacks`). 전에는 egui의 가는 기본 글꼴과 보통 굵기의 Noto CJK만 있어 굵은 글씨가 보통으로 나왔습니다.
- 에뮬레이터에서 시험하기: 앱 저장소의 `github.json`에 `"api": "http://10.0.2.2:<포트>"`를 넣으면 이 PC에서 띄운 가짜 API 서버(`git/trees`와 `contents`만 답하면 됨)의 파일을 엽니다. `adb push`로 `/data/local/tmp`에 둔 뒤 `adb shell run-as kr.hulbo.monun cp /data/local/tmp/github.json files/github.json`. 같은 항목이 GitHub Enterprise 서버(`https://호스트/api/v3`)에도 쓰입니다. 마우스는 `adb shell input mouse tap x y`, `adb shell input mouse scroll x y --axis VSCROLL,-3`으로 누르고 굴리며, 호버 · 오른쪽 클릭은 `adb shell uinput <스크립트.json>`으로 가짜 USB 마우스(`register`에 `EV_KEY` · `EV_REL`, `BTN_LEFT` · `BTN_RIGHT`, `REL_X` · `REL_Y` · `REL_WHEEL`, 이어서 `inject`)를 만들어 시험합니다. 장치는 스크립트가 끝나면 사라지고, 커서는 가속 때문에 보낸 거리의 약 2.5배를 움직입니다. 터치패드는 `EV_ABS`(`ABS_MT_SLOT` · `ABS_MT_TRACKING_ID` · `ABS_MT_POSITION_X/Y`, `abs_info`의 `minimum` · `maximum` · `resolution`), `BTN_LEFT` · `BTN_TOUCH` · `BTN_TOOL_FINGER` · `BTN_TOOL_DOUBLETAP`, `UI_SET_PROPBIT` 0 · 2(포인터 · 버튼패드)로 만들면 `dumpsys input`에 `TOUCHPAD`로 잡힙니다. 단축키는 `adb shell input keycombination 113 31`(Ctrl+C) · `113 50`(Ctrl+V)로 보내고, 다른 앱과 주고받는 클립보드는 설정 검색 칸(`adb shell am start -a com.android.settings.action.SETTINGS_SEARCH`)에서 복사 · 붙여넣어 봅니다.
- 덱스 · 넓은 창: 폭이 `ribbon::NARROW_W`(600pt)를 넘나들 때 셸이 배치를 바꿉니다(넓으면 리본 펼침 · 그룹 패널 옆 · 수식 입력줄, 좁으면 그 반대). 매니페스트의 `configChanges`가 크기 · 밀도 · 키보드 변화를 받아 창 크기를 바꾸거나 덱스를 켜고 꺼도 활동이 다시 시작되지 않고, `com.samsung.android.keepalive.density`로 덱스 전환 때 앱이 살아 있습니다. 마우스는 winit 포크(hulbo/winit의 `android-mouse` 브랜치: storytold/winit의 craft/0.30.13 위에 `PATCHES.md`의 W48, 루트 `Cargo.toml`의 `[patch.crates-io]`)가 PC처럼 넘깁니다. 도구 유형이 마우스인 포인터와 터치패드의 클릭(소스가 마우스이고 버튼을 누른 손가락, 누를 때 정해 뗄 때까지 유지)의 이벤트를 커서 이동(`CursorMoved` · `CursorEntered` · `CursorLeft`) · 버튼(`MouseInput`, 이벤트의 버튼 상태로 왼쪽 · 오른쪽 · 가운데. 뒤로 · 앞으로 버튼은 안드로이드가 `KEYCODE_BACK` · `KEYCODE_FORWARD` 키로 보내 egui의 `Key::BrowserBack` · `BrowserForward`가 되며, 파일 오가기(`file_history::input`)는 `PointerButton::Extra1` · `Extra2`와 함께 그 키도 받음. 폰의 뒤로 제스처도 같은 키이고, 파일 위에 저장소 목록이 떠 있으면 뒤로는 그 목록부터 닫음(`github::back_to_files`). 눌러서 연 제목 목록과 그룹 패널도 `file_history::hold_back`으로 뒤로를 먼저 받음. 제스처는 화면 끝을 누른 터치가 앱에 먼저 오고 시스템이 가져가며 취소되므로(손을 뗀 이벤트가 없음), 그 누름에 닫힌 것은 `file_history::closed_by_press`로 알려 이어 오는 뒤로가 파일까지 바꾸지 않게 함. `adb shell input keyevent 4`로는 이 순서가 재현되지 않으니 `input swipe`로 화면 끝에서 밀어 확인) · 휠(`MouseWheel`, `AXIS_VSCROLL` · `AXIS_HSCROLL`)로 바꾸고, 손가락과 펜, 터치패드의 두 손가락 밀기는 터치 그대로 둡니다. 키와 포인터 이벤트의 meta state는 `ModifiersChanged`가 됩니다. 호버는 앱에 넘긴 뒤 처리하지 않은 것으로 돌려줘, 활동의 뷰가 커서 모양을 정합니다(커서가 창에 들어오면 화살표로 돌아감. NativeActivity가 호버를 다 가져가던 때는 덱스 창 가장자리나 화면 분할 구분선의 크기 조절 화살표가 앱 위에 남았음. winit의 Android `set_cursor`는 아무것도 하지 않아 egui의 커서 모양(글자 위 I자 등)은 나오지 않음). 그래서 셸은 마우스 입력을 손대지 않습니다(예전의 보조키 추적과 덱스에서 터치를 빼던 우회는 없앰).
- 클립보드: egui-winit은 안드로이드에 클립보드가 없어(복사한 것을 앱 안에서만 기억) 셸이 안드로이드의 `ClipboardManager`를 직접 씁니다(`apps/monun-android/src/clipboard.rs`). `NativeOptions::clipboard_shortcuts`를 꺼 Ctrl+C · X · V가 키로 오게 하고, `raw_input_hook`에서 `clipboard_keys::translate`(ui-egui)가 egui의 `Copy` · `Cut` · `Paste`(안드로이드 클립보드의 글자)로 바꿉니다. 한 패스에서 복사한 글자(`OutputCommand::CopyText`: 입력 칸이나 라벨의 선택 등)는 egui 플러그인의 `output_hook`이 안드로이드에 쓰고(패스가 끝나며 라벨의 선택을 복사한 것까지 보려고 `ui` 끝이 아니라 여기서), 셀 복사와 리본 · 메뉴 붙여넣기는 `Services`의 `copy_html`(`ClipData.newHtmlText`) · `paste_html` · `paste_text`(`coerceToText`)로 갑니다. JNI는 android-activity가 쓰는 `jni` 0.22의 검사하는 호출만 씁니다. VM은 `JavaVM::singleton()`, 앱 `Context`는 `ActivityThread.currentApplication()`(SDK 밖이지만 앱이 부를 수 있는 프레임워크 메서드)이라 원시 포인터를 감쌀 `unsafe`가 없고, 자바 예외는 `attach_current_thread`가 잡아 오류로 돌려주며 오류는 로그에 남기고 빈 클립보드로 칩니다. 안드로이드 10부터 클립보드는 초점을 가진 앱만 읽습니다. 키보드 없는 폰을 위해 입력 칸을 길게 누르면 메뉴가 뜹니다(`field_menu`, ui-egui: 플랫폼을 가리지 않고 터치 입력이면 열림). egui는 길게 누르기를 그 위젯의 클릭과 `InteractionSnapshot::long_touched`로 알리고, `TextEditState`가 있는 위젯이면 입력 칸입니다. 고른 것은 다음 프레임 `ui`가 시작할 때 egui 입력에 Ctrl+A · `Cut` · `Copy` · `Paste`로 넣고, 메뉴를 누르느라 잃은 초점은 `request_focus`로 돌려줍니다. 길게 누르기가 클릭이라 선택이 풀리므로 잘라내기 · 복사는 모두 선택한 뒤에 나옵니다.
- 한글 입력(입력기): NativeActivity의 뷰는 `InputConnection`이 없어 입력기가 키만 받고 글자를 조합하지 못합니다(덱스에서 Ctrl+Space로 한글을 골라도 영문이 들어가고, 폰 키보드도 한글을 못 씀). winit은 안드로이드에서 화면 키보드를 띄우고 숨기기만 합니다. 그래서 자바 뷰 하나(`apps/monun-android/java/kr/hulbo/monun/TextInput.java`)를 활동의 콘텐츠에 1×1로 넣어 초점을 쥐게 합니다(그리는 것은 없음). cargo-apk는 자바를 싸지 않으므로 `build.rs`가 안드로이드 대상일 때만 JDK의 `javac`와 SDK의 `android.jar`(가장 새 플랫폼) · `d8`(가장 새 build-tools)로 `$OUT_DIR/classes.dex`를 만들고(`JAVA_HOME` · `ANDROID_HOME`, `scripts/android.ps1`이 둠), 라이브러리(`src/text_input.rs`)가 `include_bytes!`로 품었다가 켤 때 `InMemoryDexClassLoader`로 읽습니다. 활동은 `ActivityThread`의 `mActivities`에서 찾고, 앞으로 돌아올 때(`ActivityLifecycleCallbacks`) 다시 붙입니다. egui에 글 쓰는 초점이 있으면(`platform_output.ime`: 입력 칸 · 셀 편집 · 텍스트 편집기 · Word · 한글 문서) 플러그인(`ImeOut`)이 `TextInput.edit`으로 뷰를 글 편집기로 바꿔 입력기를 새로 시작하고(암호 칸은 암호 입력으로), 화면 키보드는 EditText처럼 `showSoftInput`으로 띄웁니다. 입력기의 조합 · 확정 · 지우기 · 커서 옮기기는 연결(`BaseInputConnection`)이 제 글자에 적용하면서 큐에 넣고, 앱의 스레드가 `waitForText`로 기다렸다 다시 그리게 하며, `raw_input_hook`이 맨 앞에서 egui의 `Ime(Preedit/Commit)`과 Enter · Tab · Backspace · Delete · 화살표 키로 바꿉니다(Word · 한글 문서는 `DeleteSurrounding`을 받지 않으므로 키로). 연결의 글자는 EditText처럼 egui가 알린 입력 칸의 글자(`IMESurroundingText`, UTF-16 위치로 바꿈)를 받아 두고(`TextInput.sync`: 입력기가 보낸 것을 앱이 아직 다 가져가지 않았거나 조합 중이면 무시) 바뀐 선택을 `updateSelection`으로 알리므로, 키보드가 확정한 단어를 고치려 다시 조합해도(`setComposingRegion`, 백스페이스로 자동 고침 되돌리기) 맞게 지웁니다. 하드웨어 키보드에서 Gboard는 조합 중에도 화살표를 키로 넘기므로, 조합 중에 앱이 키 · 클릭 · 복사 · 잘라내기 · 붙여넣기를 받으면 그 앞에 조합한 글자를 확정해 넣고 `TextInput.finish`로 입력기를 새로 시작합니다. 셀을 고른 표도 글을 받으므로(`grid::typing`, PC와 같음) 표가 소유자(`grid::ime_owner`)이면 화면 키보드는 띄우지 않고(`TextInput.edit`의 `keyboard`), 키보드가 꽂혀 있을 때만 글 편집기가 됩니다(`Configuration.keyboard` · `hardKeyboardHidden`, 꽂고 뺄 때 `onConfigurationChanged`). 표가 친 글자를 셀 편집기에 넘길 때(소유자가 표에서 다른 칸으로 바뀌고 중단 표시가 없음)는 입력기를 다시 시작하지 않습니다(`TextInput.handOver`: 다시 시작하는 동안 Gboard가 하드웨어 키를 흘림). 표나 글 쓰는 초점이 없는 곳으로 돌아오면 화면 키보드를 내립니다(`hideSoftInputFromWindow`). egui의 중단 표시(`should_interrupt_composition`)는 `ImeOut`이 가져가 egui-winit에 넘기지 않습니다: egui-winit은 그것을 활동 창의 키보드 숨기기 · 띄우기로 바꾸는데, 그 숨기기가 뷰가 막 띄운 화면 키보드를 취소합니다(표에서 텍스트 편집기로 옮길 때 키보드가 안 뜸). 에뮬레이터에서는 `uinput`의 가짜 USB 키보드(`EV_KEY`, 리눅스 키 이름 `KEY_A` · `KEY_LEFTCTRL` · `KEY_SPACE` · `KEY_ESC`)와 Gboard(하드웨어 키보드에서 Ctrl+Space로 한/영)로 시험합니다.
- 좁은 화면: 폭이 600pt(`ribbon::NARROW_W`)보다 좁으면 제목 표시줄에서 프로젝트 · 그룹 단추, 메모, 테마 전환, 자동 저장, 홈 · 저장, 실행 취소 목록, 리본 접기를 뺍니다(PC 창은 최소 640). 폰에서는 리본을 접고 그룹 패널을 가장자리 손잡이로 넣어 두며(누르면 열리고 바깥을 누르면 닫힘. 손가락은 떼면 포인터가 남지 않으므로, 손가락으로 열거나 만진 패널은 바깥을 누르거나 Escape, 또는 안에서 파일을 고를 때까지 나와 있음: `panes::tucked`, `panes::tuck_after_pick`), 수식 입력줄을 끕니다. 손가락 끌기 스크롤과 두 손가락 확대는 시트가 원래 합니다.
- `android_main`은 안드로이드가 이름으로 찾아 부르므로 `#[unsafe(no_mangle)]`이 필요합니다. 이 크레이트만 `unsafe_code`를 `deny`로 두고 그 속성 하나만 허용합니다.

## 저장소 구조

Cargo 작업 공간이며, 아래 층이 위 층을 모르도록 나눠져 있습니다(`cargo xtask layers`로 검사).

```
core · numfmt · markdown · pptx   기본 값, 숫자 서식, Markdown · 코드 색, PowerPoint → HTML
        ↓
formula · functions               수식 파서, 워크시트 함수
        ↓
model · calc · xlsx               통합 문서 모델, 계산, XLSX · CSV 읽기/쓰기
        ↓
chart                             차트 그리기
        ↓
engine                            세션 · 문서 · 명령(모든 사용자 동작), 파일 입출력
        ↓
ui-egui · mcp                     화면(egui), AI 에이전트용 MCP 서버
        ↓
apps/monun · monun-cli · monun-web · monun-android   데스크톱 앱, 명령줄 도구, 웹 빌드, 안드로이드
```

| 위치 | 내용 |
|---|---|
| `crates/functions/src/*.rs` | 워크시트 함수(`f!(...)` 행과 테스트) |
| `crates/engine/src/cmd/*` | 사용자가 하는 모든 동작(명령). 메뉴 · 단축키 · 매크로 · CLI · MCP가 같은 명령을 씁니다 |
| `crates/ui-egui/src/` | 리본, 그리드, 그룹 패널(`groups.rs`, `group_folders.rs`), 프로젝트(`projects.rs`), 문서 화면(`doc_view/`) |
| `crates/ui-egui/src/{pdf,word,hwp,api}_view/` | PDF · Word · 한글 · API 요청 탭 |
| `crates/ui-egui/src/i18n/ko.rs` | 한국어 번역 |
| `crates/markdown/src/code/` | 코드 색칠과 소스 파일 표(`source.rs`) |
| `packaging/monun.iss` | 설치 파일(Inno Setup) |
| `scripts/` | 업데이트 · 릴리스 스크립트 |
| `xtask/` | 검사 도구(계층, 자산, 번역, 제3자 라이선스) |

파일 종류마다 엔진은 문서 탭 하나로만 알고, 화면이 전용 라이브러리로 그립니다.

| 종류 | 화면 쪽 | 라이브러리 |
|---|---|---|
| PDF | `pdf_view` | [PdfCraft](https://github.com/storytold/pdfcraft) 렌더러(고정 커밋) |
| Word | `word_view` | [WordCraft](https://github.com/storytold/wordcraft) 엔진(고정 커밋) |
| 한글 | `hwp_view` | [rhwp](https://github.com/edwardkim/rhwp) 0.9.0 |
| PowerPoint | `slides_view` | 자체 `crates/pptx` → HTML, 웹 보기(WebView2, 맥은 WebKit)로 표시 |
| 웹 페이지 | `web_view` | `wry`(WebView2, 맥은 WKWebView) |
| API 요청 | `api_view` | `ureq` |

## 검사와 테스트

커밋하기 전에 다음을 통과시킵니다.

```powershell
cargo fmt --all
cargo clippy --workspace --lib --bins -- -D warnings
cargo xtask layers        # 층 구조
cargo xtask assets        # 모든 그림 · 아이콘 파일이 ATTRIBUTION.md에 있는지
cargo xtask i18n-report   # 번역 누락
cargo test -p monun-ui-egui   # 고친 크레이트마다
```

- `monun-ui-egui`의 통합 테스트(`crates/ui-egui/tests/it/`)는 egui_kittest로 화면을 실제로 그리고 누릅니다. 테스트 화면에는 기본 글꼴만 있어 한글을 그리지 못하므로, 화면 테스트의 문자열은 영어로 씁니다.
- 테스트 · 예제 · 문서 · 커밋 메시지에는 **지어낸 이름**만 씁니다. 실제 회사 · 고객 · 업무 이름이나 경로를 넣지 않습니다.

## 앱을 명령으로 다루기

```powershell
$env:MONUN_NO_PREFS = 1
target\release\monun.exe --control 7979
```

```powershell
monun-cli send 7979 engine.execute '{"command":"file.new"}'
```

```powershell
monun-cli send 7979 ui.screenshot '{"path":"shot.png"}'
```

- `MONUN_NO_PREFS=1`이면 사용자 설정(`%APPDATA%\Monun`)을 읽지도 쓰지도 않고, `--control` 실행은 이미 켜진 모눈에 파일을 넘기지 않습니다.
- 쓸 수 있는 메서드는 `crates/ui-egui/src/control.rs`에 있습니다(`ui.click`, `ui.text`, `ui.key`, `ui.dialog`, `ui.screenshot`, `engine.execute` 등).
- 화면 없이: `monun-cli eval '=NUMBERSTRING(1500000,1)'`, `monun-cli run --cmd 'cell.set={"cell":"A1","input":"1"}' --out book.xlsx`.

## 지키는 규칙

- **멈추지 않기:** 제품 코드에 `unwrap()`, `expect()`, `panic!`, 입력에서 온 값으로 인덱싱, `unsafe`를 쓰지 않습니다. 오류는 `Result`로 돌려줍니다.
- **남의 자산 넣지 않기:** Microsoft 등 다른 회사의 아이콘 · 그림 · 글꼴 · 서식 파일을 넣지 않습니다. 글꼴 파일은 커밋하지 않고 시스템 글꼴을 씁니다. 모든 자산 파일은 `ATTRIBUTION.md`에 출처를 적습니다.
- **문서 보안(DRM):** DRM 파일을 풀거나 다른 프로그램인 척하지 않습니다.
- **새 문구**는 `lang.tr("...")`로 감싸고 `ko.rs`에 번역을 넣습니다.

## 릴리스 만들기

origin `main`에 올라간 깨끗한 상태에서 실행합니다.

```powershell
pwsh scripts/release.ps1 -Version 1.2.0
```

1. 루트 `Cargo.toml`의 버전을 올립니다.
2. 릴리스 빌드를 하고 `cargo xtask third-party`로 `THIRD-PARTY-LICENSES.txt`를 만듭니다.
3. Inno Setup으로 `dist\Monun-1.2.0-Setup.exe`를 만듭니다(백신이 아이콘 쓰기를 막으면 다시 시도합니다).
4. "모눈 1.2.0" 커밋과 `v1.2.0` 태그를 main에 올리고, 지난 릴리스 뒤의 커밋 목록으로 GitHub 릴리스를 만듭니다.
5. 릴리스에 설치 파일과 함께 `latest.json`(버전, 설치 파일 주소, SHA-256, 변경 목록, 날짜)을 올립니다. 설치한 모눈은 이것을 보고 업데이트합니다.

- 태그가 올라가면 맥 빌드 서버(`.github/workflows/mac.yml`)가 맥용 `Monun-1.2.0-mac.dmg`를 만들어 같은 릴리스에 붙입니다(30분쯤 뒤).
- `-BuildOnly`는 설치 파일만 만들고 버전 · git · GitHub는 건드리지 않습니다.
- `target\release`의 모눈이 실행 중이면 `target\installer`에서 따로 빌드합니다.
- 설치 파일은 사용자 단위로 `%LOCALAPPDATA%\Programs\Monun`에 설치되고, 라이선스 파일(`LICENSE-*`, `NOTICE`, `ATTRIBUTION.md`, `THIRD-PARTY-LICENSES.txt`)을 함께 넣습니다. 제거할 때는 자기가 등록한 연결 프로그램 항목만 지우고 `%APPDATA%\Monun`은 남깁니다.

## 디스크 관리

빌드 결과물이 빨리 커집니다(`target\debug\incremental`이 수십 GB가 되기도 합니다). 커밋한 뒤에는 `target\debug\incremental`을 지우고, 쓰지 않는 작업 폴더의 `target`도 지웁니다.
