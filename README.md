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
- **로컬 조회**. 기본적으로 각 도구의 공식 CLI와 로컬 세션 기록에서 사용량을 읽습니다. 비밀번호나 브라우저 쿠키는 읽지 않습니다. 기존 `statusLine` 입력 외에 설정의 도구 섹션에서 다른 로컬 도구의 캐시를 재사용할 수 있습니다. 같은 계정을 쓸 때만 켜세요. 5분 이내의 더 새 값만 읽고 수동 새로고침은 CLI로 조회합니다.
- **수치 읽기**. 도구 행을 열면 해당 수치를 언제 읽었는지, 오래된 값인지 볼 수 있습니다. 남은 양이 0%를 초과하고 1% 미만이면 `<1%`로 표시합니다. 사용량이 99%를 넘었지만 아직 소진되지 않았다면 `>99%`로 표시합니다.
- **갱신이 늦어질 때**. 조회에 실패하면 더 최근의 정상값을 유지합니다. 상태 표시줄 입력이 그보다 오래됐거나 유효한 5시간·7일 한도를 누락하면 다른 조회 경로를 사용합니다. 절전이나 화면 잠금 중에는 주기적인 파일 탐색을 멈춥니다.
- **추세와 알림**. 도구 행을 열면 기록이 쌓인 한도의 사용 추세와 균등 소진 기준을 비교할 수 있습니다. 위험 수준에 도달하거나 리셋으로 회복되면 배지가 붙습니다. OS 알림은 기본으로 꺼져 있으며 숨긴 동안만 받거나 조용한 시간을 정할 수 있습니다.
- **5시간 타이머 자동 시작 (Claude Code · Codex · Antigravity Gemini)**: 5시간 한도가 100% 남아 있고 타이머가 멈춰 있으면 각 CLI에서 동적으로 조회한 최경량 모델·최저 추론(모델·추론 하드코딩 없음: `claude` `/model`·`/effort`, `codex` `models_cache.json`/`model/list`, `agy models` 카탈로그 순서·추론 접미사)으로 1회 응답을 보내 5시간 타이머를 바로 시작합니다. 다중 기기 중복을 막기 위해 Stream Deck(+1분) → macOS AIUsageHUD(+2분30초) → Windows AIUsageHUD(+4분) 순서로 시차를 두고, rolling 5시간 방식(Codex·Antigravity Gemini)은 전송 직전 25초 간격 2회 조회로 타이머 정지를 확인합니다. 구독 로그인만 사용하며(API 키 환경변수 제거), 주간·월간 100% 소진이나 계정 차단 시 건너뜁니다. Antigravity의 Claude/GPT 그룹과 Kiro·OpenCode Go에는 적용하지 않으며 설정의 알림 섹션에서 끌 수 있습니다.
- **화면과 새로고침**. 설정에서 전체 화면 자동 숨김, 배경 불투명도(75~100%), 가장자리 자석 스냅을 조절합니다. Shift를 누르고 끌면 스냅을 잠시 끕니다. 트레이와 메뉴 막대 게이지에서는 오래된 값을 제외합니다. 전체 새로고침 중 다시 눌러도 중복 실행되지 않습니다.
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
- [x] M0 (Windows): 비활성 클릭(한글 IME 유지)·기본 위치·5개 CLI 실측·유휴 메모리/CPU 검증. 최근 결과는 [Windows 실기 기록](docs/WINDOWS_TEST.md)에 있습니다.
- [x] M0 (macOS) 네이티브 셸 실기 검증과 [유휴 측정](docs/MACOS_TEST.md). 10분에 22 MB, 1시간에 20 MB를 기록했습니다. 측정 중 화면 잠금 상태가 달라졌으며 실제 절전·잠금 복귀 후의 조회 동작은 미확인입니다.
- [x] M1: 핵심 MVP (5개 도구 폴링, 초소형 HUD, 알약 접기, 트레이/메뉴바 최소화, 자유 이동, 설정 창, 자동 시작)
- [ ] M2 (진행 중)
  - [x] 페이스·추천·상위 한도 차단, 인라인 상세와 추세, 알림, 클릭 통과·위치 잠금, 스냅·투명도·전체 화면 자동 숨김, 로컬 캐시, 게이지와 새로고침 개선
  - [ ] 로컬 읽기 전용 `snapshot.json` 공개 스키마
- [ ] M3: 공개 릴리스와 Homebrew Cask (로컬 설치 파일 생성은 가능)

### 소스에서 빌드

#### Windows

Rust(stable)와 Node.js 24가 필요합니다.

```powershell
npm ci
npm run build
```

설치 파일은 `target/release/bundle/nsis/*-setup.exe`에 생깁니다. 포터블 `.zip`은 `.\scripts\package-portable.ps1 -SkipBuild`로 만들 수 있습니다. 실행에는 Microsoft Edge WebView2 런타임이 필요합니다. 포터블판은 런타임이 없으면 설치 안내를 띄우고 종료합니다.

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
- **Local usage checks**. By default the HUD reads official CLI output and local session activity without accessing passwords or browser cookies. Alongside the existing `statusLine` option, you can reuse another local tool’s cache under Tools. Enable this only for the same account. Only newer readings up to five minutes old qualify. Manual refresh still uses the CLI.
- **Reading the numbers**. Open a row to see the age of that tool’s reading and whether it is stale. A positive balance below 1% appears as `<1%`. Usage above 99% appears as `>99%` until the limit is exhausted.
- **Delayed updates**. If a check fails, the HUD keeps the more recent successful reading. It falls back to other sources when a status line is older or omits a previously reported, active 5-hour or 7-day limit. Periodic file scans pause during sleep and screen lock.
- **Trends and alerts**. Open a row to compare recorded usage with the even-use line. A badge marks critical usage or recovery after a reset. OS notifications are off by default. You can limit them to times when the HUD is hidden and set quiet hours.
- **5-hour idle timer auto-start (Claude Code, Codex, Antigravity Gemini)**: Whenever a 5-hour window sits at 100% remaining with its timer stopped, the HUD dynamically discovers each CLI's lightest available model and lowest supported reasoning effort (zero hardcoded model names or efforts: `claude` via `/model` & `/effort`, `codex` via `models_cache.json` / `app-server model/list`, `agy` via `agy models` catalog order & effort suffixes) and sends one minimal reply so the 5-hour countdown starts right away. Multi-device priority is staggered: Stream Deck (+1m) → macOS AIUsageHUD (+2m30s) → Windows AIUsageHUD (+4m), with a 25-second two-probe confirmation for rolling `now + 5h` providers (Codex and Antigravity Gemini). API-key environment variables are stripped so only subscription sign-in is used, weekly/monthly-capped or blocked accounts are skipped, and failures back off (15m → 1h → 4h; paused on auth errors). Not used for Antigravity Claude/GPT groups, Kiro, or OpenCode Go; configurable under Alerts in Settings.
- **Display and refresh**. Settings include automatic hiding in full screen, 75–100% background opacity and edge snapping. Hold Shift while dragging to suspend snapping. Tray and menu bar gauges exclude stale readings. Repeated clicks during a full refresh share the same request.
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
- [x] M0 (Windows): Non-activating focus/IME check, default position, live 5-CLI verification, idle RAM/CPU benchmarks. See the latest [Windows test record](docs/WINDOWS_TEST.md) (Korean).
- [x] M0 (macOS) Native shell checks and [idle measurements](docs/MACOS_TEST.md) of 22 MB at 10 minutes and 20 MB at one hour. Screen lock state changed during sampling. Refresh after sleep or unlock remains unverified.
- [x] M1: Core MVP (5 providers, compact HUD, pill collapse, tray/menu-bar minimize, drag & per-display positioning, settings window, autostart)
- [ ] M2 (in progress)
  - [x] Pacing, recommendations, upper-limit warnings, inline details and trends, alerts, click-through, position lock, snapping, opacity, full-screen hiding, local caches, gauge and refresh updates
  - [ ] Public schema for the local read-only `snapshot.json` file
- [ ] M3: Public release and Homebrew Cask (local installers can already be built)

### Build from source

#### Windows

Requires Rust (stable) and Node.js 24.

```powershell
npm ci
npm run build
```

The installer is written to `target/release/bundle/nsis/*-setup.exe`. Run `.\scripts\package-portable.ps1 -SkipBuild` to package a portable `.zip`. The app needs the Microsoft Edge WebView2 Runtime. The portable build shows install instructions and exits if the runtime is missing.

#### macOS

Requires macOS 14+, Rust (stable), and Xcode Command Line Tools.

```bash
./scripts/macos/build-app.sh
```

Outputs are written to `target/release/bundle/macos/AIUsageHUD.app` and `target/release/bundle/dmg/*.dmg`. Builds are not notarized or signed with a paid certificate (ad-hoc signed on macOS, unsigned on Windows), so the OS may warn on first launch on another machine.

## License

[MIT](LICENSE)
