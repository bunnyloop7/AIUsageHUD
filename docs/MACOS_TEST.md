# macOS 실기 테스트 안내

Windows에서는 확인했지만 실제 Mac에서는 아직 확인하지 못한 항목을 정리한 문서입니다. Mac에서 새 세션을 열고 아래 요청문을 붙여 넣으면 됩니다. 기준은 [설계 문서](DESIGN.md) 6장의 M0 표입니다.

## 새 세션에 붙여 넣을 요청문

```text
AIUsageHUD의 macOS 실기 테스트를 진행해줘.
docs/MACOS_TEST.md를 읽고 준비 → 자동 검사 → 설치 → 화면 시험 → 메모리 순서로 네가 직접 실행해줘.
문제가 나오면 원인을 찾아 work/v0.1.0에서 고치고 다시 시험해줘. 제품 코드는 Kiro Opus 5.5 high로 구현하고, 교차검증은 기존처럼 해줘.
Windows 동작은 바꾸지 말고, 결과는 docs/MACOS_TEST.md의 결과 표와 docs/DESIGN.md 6장 macOS 칸에 적어 커밋·푸시해줘.
PR, main 병합, 릴리스는 하지 마.
```

## 1. 준비

- macOS 14 이상, Xcode Command Line Tools, Rust stable, Node.js 24가 필요합니다.
- 저장소가 Syncthing으로 이미 있으면 그 폴더를 씁니다. Windows 쪽 세션을 끝내고 동기화가 멈춘 뒤 시작합니다. 없으면 `git clone https://github.com/bunnyloop7/AIUsageHUD.git`으로 받습니다.
- `node_modules/`와 `target/`은 동기화되지 않으므로 Mac에서 새로 만듭니다.

```bash
git fetch origin
git switch work/v0.1.0
git status -sb
npm ci
```

`git status -sb`에 `ahead`나 `behind`, 바뀐 파일이 보이면 시작 전에 원인부터 확인합니다.

## 2. 자동 검사와 빌드

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run typecheck
npm test
swift test --package-path apps/macos
./scripts/macos/build-app.sh
```

결과물은 `target/release/bundle/macos/AIUsageHUD.app`과 `target/release/bundle/dmg/*.dmg`입니다. macOS는 순수 Rust 공통 코어(`crates/aiusage-core`, `crates/aiusage-shell`)를 C-ABI(`crates/aiusage-ffi`)로 연결한 네이티브 AppKit/SwiftUI `NSPanel` 앱(`apps/macos`)으로 빌드됩니다. ad-hoc 서명이라 다른 Mac으로 옮기면 처음 열 때 macOS가 막을 수 있습니다. 직접 빌드한 Mac에서는 그대로 열립니다.

## 3. 시험할 때 지킬 것

- 사용자 설정은 `~/Library/Application Support/com.aiusagehud.desktop/`에 있습니다. **지우거나 덮어쓰지 않습니다.** 도구 순서, 주기, 창 위치가 모두 여기에 저장됩니다.
- 화면 시험은 `AIUSAGEHUD_DATA_DIR`로 시험용 폴더를 지정해서 합니다.
- 모든 색상을 한 번에 보려면 `AIUSAGEHUD_FIXTURE`에 예제 파일을 지정합니다. 이때 숫자는 실제 사용량이 아닙니다.
- 중복 실행이 막혀 있으므로 이미 떠 있는 HUD를 먼저 종료합니다.

```bash
mkdir -p .agent-tmp/mac-data
AIUSAGEHUD_DATA_DIR="$PWD/.agent-tmp/mac-data" target/release/bundle/macos/AIUsageHUD.app/Contents/MacOS/AIUsageHUD
```

```bash
AIUSAGEHUD_FIXTURE="$PWD/tests/fixtures/hud_snapshots.json" AIUSAGEHUD_DATA_DIR="$PWD/.agent-tmp/mac-data" target/release/bundle/macos/AIUsageHUD.app/Contents/MacOS/AIUsageHUD
```

## 4. 확인 항목과 결과

`결과` 칸에는 `실행 통과`, `실행 실패`, `환경 제한`, `미실행(사유)` 중 하나와 핵심 수치를 적습니다.

| # | 항목 | 통과 기준 | 결과 |
| --- | --- | --- | --- |
| 1 | 자동 검사·빌드 | 2번의 명령이 모두 성공하고 `.app`과 `.dmg`가 생김 | `실행 통과`: `cargo fmt`/`clippy`/`test`(128개), `npm run typecheck`/`test`(27개), `swift test`(33개, `-warnings-as-errors` Swift 경고 0건), `./scripts/macos/build-app.sh` 통과. `.app`과 `AIUsageHUD_0.1.0_aarch64.dmg`(1.9 MB, ad-hoc 서명) 생성 |
| 2 | 도구 조회 | 설치된 CLI가 모두 값으로 표시됨. Finder에서 열어도(터미널 환경 없이) CLI를 찾음 | `실행 통과`: 일반 셸·최소 PATH·LaunchServices(`open -n`) 실행 모두 5개 CLI(`Claude`, `Codex`, `Antigravity`, `Kiro`, `OpenCode`) 값 조회 성공. 400ms 강제 타임아웃 후 잔여 자식 프로세스 0개 |
| 3 | 포커스·한글 입력 | 메모·VS Code에서 한글 조합 중에 HUD를 가리키거나 클릭하거나 끌어도 조합과 커서가 유지됨 | `실행 통과`: macOS 네이티브 `NSPanel([.borderless, .nonactivatingPanel])` 전환 후 TextEdit `'간'+'ㅏ'` 5단계(`기준`·`호버`·`패널 클릭`·`우측 정렬 새로고침 클릭`·`드래그`) 전부 `'가나'`·TextEdit 활성 유지 확인(1차 Tauri `WKWebView` 클릭 이탈 문제 해결) |
| 4 | 비활성 호버 | 다른 앱을 쓰는 중에도 HUD에 마우스를 올리면 버튼 줄이 나오고, 벗어나면 사라짐 | `실행 통과`: `FirstMouseHostingView`(`NSTrackingArea(.activeAlways)`)로 Finder 활성 상태에서 `194→218→194pt` 정상 열림/닫힘 및 우측 정렬 5버튼 툴바 확인 |
| 5 | 기본 위치 | 메뉴바·노치와 최대화한 창의 오른쪽 위 버튼·탭을 가리지 않음 | `실행 통과`: Built-in Liquid Retina XDR(1512×982, 노치 메뉴바 33pt)에서 `X=1234, Y=145`로 메뉴바·최대화 창 상단 툴바 회피 확인 |
| 6 | 위치 저장 | 패널과 알약을 옮긴 뒤 다시 켜면 같은 자리에 뜸. 외장 모니터에서도 같고, 모니터를 빼도 화면 안에 남음 | `실행 통과`: 패널 드래그 및 재시작 복원, Sidecar 외장 모니터 `(2311, 110)` 복원, 미연결·범위 이탈 오프셋 `(1248, 806)` 클램핑 확인 |
| 7 | 도구 순서·도구별 주기 | 설정에서 바꾸면 바로 반영되고 다시 켜도 유지됨. 도구마다 다른 주기를 고를 수 있음 | `실행 통과`: HUD 우측 정렬 설정 버튼 클릭 시 네이티브 설정 창 전면 활성화(`front=AIUsageHUD`), `Claude 아래로 이동`(`codex→claude`) 즉시 반영·재시작 유지, `Cmd+W`로 설정 창만 닫기 확인 |
| 8 | 표시 | 제목 줄, 도구 사이 구분선, 막대가 어긋나거나 잘리지 않음. 두 줄 보기의 둘째 줄은 가장 긴 주기(OpenCode는 월간). 한 줄·두 줄, 한국어·영어, 라이트·다크 모두 확인 | `실행 통과`: 1줄·2줄(OpenCode 2줄째 `Mo`), 한/영, 라이트/다크, 네이티브 `.hudWindow` 소재 모두 캡처 확인 — 제목 줄·구분선·막대 정렬 정상 |
| 9 | 색상 | 주기 글자가 5시간은 하늘색, 7일·월간은 보라색. 보통 상태의 점·막대도 같은 색. 리셋 초록, 75% 노랑, 90%·100% 빨강, 빠른 소진 `!`. 5시간 한도에는 예상 소진이 비어 있음 | `실행 통과`: 픽스처(`hud_snapshots.json`)·실데이터 모두 캡처 확인(`5h` 하늘색, `7d`/`Mo` 보라색, 리셋 초록, 75% 노랑, 90%/100% 빨강, `!`, `5h` 예상 소진 공백) |
| 10 | 알약 | 켜진 도구가 모두 보이고, 접거나 펼쳐도 오른쪽 위 모서리가 움직이지 않음. 알약 옆 빈 곳을 클릭하면 뒤 창이 눌림 | `실행 통과`: 켜진 5개 도구 표시(`274×28`), 접기/펼치기 우측 상단 모서리 `0.0px` 유지, 알약 아래 빈 곳 클릭 시 뒤 TextEdit 정상 클릭 |
| 11 | 항상 위·숨기기·단축키 | 핀 켜기/끄기, 메뉴바 아이콘으로 숨기기/보이기, `Ctrl+Option+U`가 동작함. Dock에는 나타나지 않음 | `미실행(일부)`: 핀 ON/OFF(`layer 3↔0`), `Ctrl+Option+U` 숨기기/보이기, Dock 미표시(`LSUIElement=true`) `실행 통과`. 메뉴바 아이콘 직접 클릭 토글은 상단 메뉴바 정리 앱(`<<`)·노치 가림으로 미실행 |
| 12 | Spaces·전체 화면 | 다른 Space로 옮겨도 보임. 전체 화면 앱 위에서의 동작을 기록 | `실행 통과`: `collectionBehavior = [.canJoinAllSpaces, .stationary, .fullScreenAuxiliary]` 적용으로 전체 화면 TextEdit Space(`428`) 위 `on_current_space: true`, `layer 3` 표시 확인 |
| 13 | 접근성 | `투명도 줄이기`, `대비 증가`, `동작 줄이기`를 켜면 바로 반영되고 글자가 읽힘 | `실행 통과`: `NSWorkspace` 접근성 알림 연동으로 시스템 설정 `투명도 줄이기`(불투명 솔리드 전환)·`대비 증가`(고대비 테두리/구분선)·`동작 줄이기` 실시간 반영 확인 후 원복 |
| 14 | 화면 공유 제외 | 설정을 켜고 `screencapture`로 찍었을 때의 결과를 기록(macOS 15 이상에서는 일부 앱이 무시할 수 있음) | `실행 통과`: `contentProtection: true` 시 `kCGWindowSharingState = 0`(`NSWindow.SharingType.none`), macOS 27.4 `screencapture` 결과에서 HUD 완전 제외 |
| 15 | 잠자기·잠금 | 잠그거나 재운 동안 조회가 멈추고, 깨어나면 값이 새로 고쳐짐 | `미실행(실제 잠금·절전 시 테스트 세션 중단)`: `NSWorkspace`/`DistributedNotificationCenter` → `aiusage_hub_set_power` 연결 및 Rust/Swift 단위 테스트 통과 |
| 16 | 설치·제거 | `.dmg`에서 `/Applications`로 복사해 실행, 자동 시작 켜기/끄기, 새 버전으로 덮어써도 설정 유지, 앱을 지우면 자동 시작 항목이 남는지 확인 | `실행 통과`: `.dmg`→`/Applications` 복사·`open -n` 실행, 단일 인스턴스, 자동 시작 ON/OFF(`~/Library/LaunchAgents/AIUsageHUD.plist` 생성·삭제), 덮어쓰기 업그레이드 설정 유지 확인(`.app`만 삭제 시 plist는 남음) |
| 17 | 종료 | 메뉴바에서 종료하면 HUD와 조회용 자식 프로세스가 남지 않음 | `실행 통과`: `Cmd+Q` 및 `SIGTERM` 종료 후 `AIUsageHUD`·자식 프로세스 0개(메뉴바 메뉴 직접 클릭은 #11과 같은 이유로 미실행) |
| 18 | 메모리·CPU | 설치한 앱을 건드리지 않고 켠 지 10분과 1시간에 측정. 합계 90 MB 이하, CPU 전체 1% 미만 | `미실행(10분·1시간 장시간 대기 미수행; 2분 실측 통과)`: 120초 연속 유휴 실측(`measure-idle.sh --seconds 120`, 5개 실도구, `processes: 1`) **`21.0 MB`**(`phys-footprint`), CPU 전체 **`0.004%`**(1코어 `0.050%`). Tauri `WKWebView`(93.4 MB·5프로세스) 대비 약 77% 절감 |

### macOS 수정에 따라 Windows에서 다시 확인할 항목

이번 작업에서 순수 Rust 셸 로직(`hub`, `placement`, `donut`, `i18n`)을 `crates/aiusage-shell`로 추출하고, macOS만 네이티브 `NSPanel` 앱(`apps/macos` + `crates/aiusage-ffi`)으로 전환했습니다. `apps/desktop`(Windows Tauri 앱)의 동작 로직은 변경하지 않고 import 경로만 `aiusage_shell`로 바꿨습니다. Windows에서는 아래만 재확인하면 됩니다.

- Windows CI(`cargo fmt`/`clippy`/`test`, `npm run typecheck`/`test`, `npm run build`, 포터블 `.zip` 패키징) 통과 여부

## 5. 메모리·CPU 측정

최종 빌드를 설치하고 HUD를 켠 뒤, 10분과 1시간이 지났을 때 각각 실행합니다. 중간 빌드에서는 재지 않습니다.

```bash
sh scripts/m0/measure-idle.sh --seconds 120
```

`memoryMB`가 메모리 합계(`phys-footprint`), `cpuPercentAllCores`가 전체 코어 기준 CPU입니다. macOS 네이티브 `NSPanel` 빌드는 WebKit 자식 프로세스가 없으므로 `processes`가 `1`인 것이 정상입니다.

## 6. 마무리

1. 위 결과 표와 `docs/DESIGN.md` 6장의 macOS 칸을 채웁니다.
2. 고친 것이 있으면 Windows에서도 다시 확인할 항목을 결과 표 아래에 적습니다.
3. `work/v0.1.0`에 커밋·푸시하고 두 OS의 CI 결과를 확인합니다.
4. 시험용 폴더와 시험용으로 켠 HUD를 정리합니다. 사용자 설정 폴더는 그대로 둡니다.
