# AIUsageHUD

[한국어](#한국어) · [English](#english)

> [!NOTE]
> **개발 중입니다. 공개 릴리스는 아직 없고, 소스에서 직접 빌드할 수 있습니다.**
> **In development. There is no public release yet; you can build it from source.**

## 한국어

Windows 10/11과 macOS 14 이상에서 AI 코딩 도구의 5시간·7일·월간 사용량 한도를 화면 한쪽에 띄워 확인하는 초소형 HUD(Heads-Up Display)입니다.

### 주요 기능

- **항상 위 고정 · 클릭 통과 · 위치 잠금**: 실행 시 다른 창 위에 떠 있으며, 핀 버튼·트레이/메뉴바·전역 단축키로 일반 창 수준으로 전환할 수 있습니다. HUD가 뒤 창을 가릴 때는 클릭 통과(고스트 모드)로 마우스 입력을 그대로 넘기고, 실수로 끌리는 것을 막으려면 위치 잠금을 켤 수 있습니다.
- **작업 방해 최소화**: 기본 위치는 화면 우측 상단에서 살짝 아래로 잡아 최대화한 브라우저나 IDE의 우측 상단 버튼(`— □ ✕`, 툴바, 탭 액션)을 가리지 않습니다. HUD를 클릭하거나 끌어도 현재 작업 창의 입력 포커스와 한글 IME 조합을 뺏지 않습니다.
- **자유 이동과 2단 최소화**: 드래그로 원하는 모니터와 위치에 둘 수 있고, 모니터별로 위치를 기억합니다. 더 줄이고 싶을 때는 1줄 알약(Compact Pill)으로 접거나 시스템 트레이/메뉴바로 숨길 수 있으며, 화면 공유·캡처 제외 토글(OS 지원 범위 내)도 제공합니다.
- **공식 CLI · 0-토큰 조회**: 비밀번호나 브라우저 쿠키, 비공개 API를 읽지 않고 각 도구의 공식 CLI와 로컬 세션 로그만 사용합니다. Claude Code는 공식 `statusLine` JSON 캐시 읽기(옵트인)를 켜면 5분 이내 값을 CLI 실행 없이 바로 반영합니다.
- **페이스 · 추천 · 인라인 상세**: 한 줄 보기와 알약에 나올 주기(5시간·7일·월간·자동)를 도구마다 따로 고를 수 있습니다. 막대 위 세로 눈금으로 균등 소진 기준을 보여 주고, 7일·월간 한도의 예상 소진 시점, 지금 가장 여유가 큰 다음 추천 도구(`★`), 상위 한도 차단(`blockedBy`), 방금 리셋(15분) 상태를 구분합니다. 도구 행을 클릭하면 아래쪽으로 인라인 상세가 열려 전체 한도, Kiro 크레딧 잔량, Antigravity 모델 그룹 전환, 1클릭 요약 복사, 로그인 실행과 명령 복사를 바로 처리할 수 있습니다.

### 지원 도구

| 도구 | 조회 방식 | 표시 한도 |
| --- | --- | --- |
| Claude Code | 공식 CLI `/usage` 비대화형 조회 (0 토큰) 및 선택적 공식 `statusLine` 캐시 | 5시간, 7일, 모델별 주간, 추가 사용량 |
| Codex (OpenAI) | 공식 CLI `codex app-server` JSON-RPC 조회 (0 토큰) 및 로컬 세션 로그 | 5시간, 7일 |
| Antigravity | 공식 CLI `agy usage --json` 조회 (0 토큰) | 모델 그룹별 5시간, 7일 |
| Kiro | 공식 CLI `kiro-cli whoami` 및 비대화형 `/usage` 조회 (0 크레딧) | 월간 크레딧 |
| OpenCode Go | 공식 CLI `opencode api experimental.usage.limits` 조회 (0 토큰) | 5시간, 7일, 월간 |

### 플랫폼 및 구조

| 항목 | 구성 |
| --- | --- |
| 지원 OS | Windows 10/11 (x64/arm64), macOS 14 이상 (Apple Silicon 우선) |
| 아키텍처 | Rust 공통 코어(`aiusage-core`, `aiusage-shell`) + Windows Tauri v2(`apps/desktop`) + macOS 네이티브 AppKit/SwiftUI `NSPanel`(`apps/macos`, C-ABI `aiusage-ffi`) |
| 언어 | 한국어, English |
| 배포 형태 | GitHub Releases (Windows 설치 파일/포터블 `.zip`, macOS `.dmg`) 및 Homebrew Tap Cask (예정). 로컬 CLI 실행 특성상 macOS App Store 샌드박스 배포는 지원하지 않습니다. |

### 진행 상황

- [x] Windows·macOS 공용 설계 및 누적 계획 레지스트리 ([docs/DESIGN.md](docs/DESIGN.md))
- [x] M0 (Windows): 비활성 클릭(한글 IME 유지)·기본 위치·5개 CLI 실측·유휴 메모리/CPU 검증
- [x] M0 (macOS): 네이티브 `NSPanel` 셸 실기 검증(한글 IME 유지·비활성 호버·멀티모니터·5개 CLI·접근성·캡처 제외·2분 유휴 21.0 MB, [상세 결과](docs/MACOS_TEST.md); 10분/1시간 장시간 대기와 실제 절전·잠금 복귀는 미실행)
- [x] M1: 핵심 MVP (5개 도구 폴링, 초소형 HUD, 알약 접기, 트레이/메뉴바 최소화, 자유 이동, 설정 창, 자동 시작)
- [ ] M2 (진행 중)
  - 완료: 균등 소진 페이스 마크, 다음 추천 도구(`★`), 상위 한도 차단(`blockedBy`), 인라인 상세 확장(Kiro 크레딧·Antigravity 모델 그룹 전환·요약 복사·1클릭 로그인/명령 복사), 클릭 통과(고스트 모드)·위치 잠금, Claude Code 공식 `statusLine` 캐시
  - 남음: 엣지·OS 알림, 인라인 스파크라인·페이스 편차 배지, 로컬 `snapshot.json` 공개 스키마, 자석 스냅, 배경 틴트 불투명도, 전체화면 자동 숨김
- [ ] M3: 공개 릴리스와 Homebrew Cask (로컬 설치 파일 생성은 가능)

### 소스에서 빌드

#### Windows

Rust(stable)와 Node.js 24가 필요합니다.

```powershell
npm ci
npm run build
```

설치 파일은 `target/release/bundle/nsis/*-setup.exe`에 생깁니다. 포터블 `.zip`은 `.\scripts\package-portable.ps1 -SkipBuild`로 만들 수 있습니다.

#### macOS

macOS 14 이상, Rust(stable), Xcode Command Line Tools가 필요합니다.

```bash
./scripts/macos/build-app.sh
```

결과물은 `target/release/bundle/macos/AIUsageHUD.app`과 `target/release/bundle/dmg/*.dmg`에 생깁니다. 코드 서명 인증서가 없어(macOS ad-hoc 서명, Windows 미서명) 다른 기기에서 처음 실행할 때 OS가 경고할 수 있습니다.

자세한 아키텍처, 검증 기준, 누적 계획 레지스트리는 [설계 문서](docs/DESIGN.md)에 있습니다.

---

## English

A compact desktop HUD for Windows 10/11 and macOS 14+ that keeps 5-hour, 7-day, and monthly usage limits of your AI coding tools visible without taking over your screen.

### What it does

- **Always on top, click-through, and position lock**: Starts pinned above other windows and can be unpinned anytime from the HUD pin button, tray/menu bar, or a global shortcut. Turn on Click-Through (ghost mode) to let mouse clicks pass straight to windows underneath, or Lock Position to stop accidental drags while keeping clicks and buttons working.
- **Stays out of your way**: Defaults to the top-right area slightly shifted downward so top-right window controls (`— □ ✕`, browser toolbars, IDE actions) remain clickable. Clicking or dragging the HUD keeps keyboard focus and Korean IME composition intact in the active app.
- **Free positioning and two-stage minimize**: Drag anywhere across monitors with per-monitor position memory. Collapse in place into a single-line pill or hide into the Windows system tray / macOS menu bar, and toggle best-effort exclusion from screen sharing and captures.
- **Official CLIs only, zero tokens**: Queries each tool's official CLI or local session logs without scraping browser cookies, reading passwords, or calling private endpoints. For Claude Code, an opt-in official `statusLine` JSON cache refreshes 5-hour and 7-day limits under 5 minutes old without spawning the CLI.
- **Pacing, recommendations, and inline details**: Choose per tool which limit the one-line view and the pill show (5-hour, 7-day, monthly, or auto). Each bar marks the even-use pace line, 7-day and monthly limits project run-out times, a star (`★`) marks the recommended next tool, and upper-limit blocks (`blockedBy`) and just-reset windows get clear visual cues. Clicking any row expands an inline detail card downward (keeping the top-right corner anchored) with all limits, Kiro credit balance, Antigravity model-group switching, one-click summary copy, and one-click sign-in or command copy.

### Supported tools

| Tool | Data source | Windows tracked |
| --- | --- | --- |
| Claude Code | Official CLI non-interactive `/usage` (0 tokens) and optional official `statusLine` cache | 5-hour, 7-day, model-scoped weekly, extra usage |
| Codex (OpenAI) | Official CLI `codex app-server` JSON-RPC (0 tokens) and local session logs | 5-hour, 7-day |
| Antigravity | Official CLI `agy usage --json` (0 tokens) | Per-model-group 5-hour, 7-day |
| Kiro | Official CLI `kiro-cli whoami` and non-interactive `/usage` (0 credits) | Monthly credits |
| OpenCode Go | Official CLI `opencode api experimental.usage.limits` (0 tokens) | 5-hour, 7-day, monthly |

### Platform and architecture

| Area | Stack |
| --- | --- |
| Platforms | Windows 10/11 (x64/arm64), macOS 14+ (Apple Silicon primary) |
| Architecture | Shared Rust core (`aiusage-core`, `aiusage-shell`) + Windows Tauri v2 (`apps/desktop`) + macOS native AppKit/SwiftUI `NSPanel` (`apps/macos`, C-ABI `aiusage-ffi`) |
| Languages | Korean, English |
| Distribution | GitHub Releases (Windows installer/portable `.zip`, macOS `.dmg`) and Homebrew Tap Cask (planned). Non-sandboxed because it invokes user-installed local CLIs, so Mac App Store distribution is out of scope. |

### Status

- [x] Cross-OS design document and plan registry ([docs/DESIGN.md](docs/DESIGN.md), Korean)
- [x] M0 (Windows): Non-activating focus/IME check, default position, live 5-CLI verification, idle RAM/CPU benchmarks
- [x] M0 (macOS): Native `NSPanel` live verification on Mac (IME focus, inactive hover, multi-monitor, live 5-CLI, accessibility, capture exclusion, 2-min idle 21.0 MB; [details](docs/MACOS_TEST.md), Korean; 10-min/1-hr idle and real sleep/lock wake not yet run)
- [x] M1: Core MVP (5 providers, compact HUD, pill collapse, tray/menu-bar minimize, drag & per-display positioning, settings window, autostart)
- [ ] M2 (in progress)
  - Done: Even-use pace mark, next-tool recommendation (`★`), upper-limit `blockedBy` notice, inline detail card (Kiro credits, Antigravity model-group switcher, summary copy, one-click sign-in and command copy), click-through ghost mode & position lock, Claude Code official `statusLine` cache
  - Remaining: Edge & OS notifications, inline sparkline & pace delta badge, local read-only `snapshot.json` schema, magnetic edge snap, background tint opacity, fullscreen auto-hide
- [ ] M3: Public release and Homebrew Cask (local installers can already be built)

### Build from source

#### Windows

Requires Rust (stable) and Node.js 24.

```powershell
npm ci
npm run build
```

The installer is written to `target/release/bundle/nsis/*-setup.exe`. Run `.\scripts\package-portable.ps1 -SkipBuild` to package a portable `.zip`.

#### macOS

Requires macOS 14+, Rust (stable), and Xcode Command Line Tools.

```bash
./scripts/macos/build-app.sh
```

Outputs are written to `target/release/bundle/macos/AIUsageHUD.app` and `target/release/bundle/dmg/*.dmg`. Builds are not notarized or signed with a paid certificate (ad-hoc signed on macOS, unsigned on Windows), so the OS may warn on first launch on another machine.

## License

[MIT](LICENSE)
