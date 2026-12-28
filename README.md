# AIUsageHUD

[한국어](#한국어) · [English](#english)

> [!NOTE]
> **개발 중입니다. 공개 릴리스는 아직 없고, 소스에서 직접 빌드할 수 있습니다.**
> **In development. There is no public release yet; you can build it from source.**

## 한국어

Windows 10/11과 macOS 14 이상에서 AI 코딩 도구의 5시간·7일·월간 사용량 한도를 화면 한쪽에 띄워 확인하는 초소형 HUD(Heads-Up Display)입니다.

### 무엇을 만드나요

- **항상 위 고정(해제 가능)**: 실행 시 기본적으로 다른 창 위에 떠 있으며, 핀 버튼·트레이/메뉴바·전역 단축키로 언제든 일반 창 수준으로 해제할 수 있습니다.
- **작업 방해 최소화**: 기본 위치는 화면 우측 상단에서 살짝 아래로 잡아, 최대화된 브라우저나 IDE의 우측 상단 버튼(`— □ ✕`, 툴바, 탭 액션)을 가리지 않습니다. HUD를 클릭해도 현재 작업 창의 입력 포커스를 뺏지 않도록 설계합니다.
- **자유 이동과 2단 최소화**: 드래그로 원하는 모니터와 위치에 둘 수 있고, 모니터별로 위치를 기억합니다. 더 줄이고 싶을 때는 1줄 알약(Compact Pill)으로 접거나 시스템 트레이/메뉴바로 숨길 수 있습니다.
- **공식 CLI · 0-토큰 조회**: 비밀번호나 브라우저 쿠키, 비공개 API를 읽지 않고 각 도구의 공식 CLI와 로컬 세션 로그만 사용합니다.
- **단순 `%` 이상의 판단 정보**: 한 줄 보기와 알약에 나올 주기(5시간·7일·월간)를 도구마다 따로 고를 수 있고, 7일·월간 한도는 현재 속도 기준 예상 소진 시점을, 한도 임박·소진·방금 리셋은 색과 아이콘으로 보여 줍니다. 균등 소진 페이스 마크, 다음 추천 도구(`★`), 알림도 추가할 예정입니다.

> 페이스 마크·추천 도구·알림은 아직 구현 전(M2)입니다.

### 지원 도구

| 도구 | 조회 방식 | 표시 한도 |
| --- | --- | --- |
| Claude Code | 공식 CLI `/usage` 비대화형 조회 (0 토큰) 및 선택적 status line 캐시 | 5시간, 7일, 모델별 주간, 추가 사용량 |
| Codex (OpenAI) | 공식 CLI `codex app-server` JSON-RPC 조회 (0 토큰) 및 로컬 세션 로그 | 5시간, 7일 |
| Antigravity | 공식 CLI `agy usage --json` 조회 (0 토큰) | 모델 그룹별 5시간, 7일 |
| Kiro | 공식 CLI `kiro-cli whoami` 및 비대화형 `/usage` 조회 (0 크레딧) | 월간 크레딧 |
| OpenCode Go | 공식 CLI `opencode api experimental.usage.limits` 조회 (0 토큰) | 5시간, 7일, 월간 |

### 플랫폼 및 구조

| 항목 | 계획 |
| --- | --- |
| 지원 OS | Windows 10/11 (x64/arm64), macOS 14 이상 (Apple Silicon 우선) |
| 아키텍처 | Rust 공통 코어(`aiusage-core`) + Tauri v2 경량 데스크톱 셸 (M0 실측 검증 통과 조건) |
| 언어 | 한국어, English |
| 배포 형태 | GitHub Releases (Windows 설치 파일/포터블, macOS `.dmg`) 및 Homebrew Tap Cask (예정). 로컬 CLI 실행 특성상 macOS App Store 샌드박스 배포는 지원하지 않습니다. |

### 진행 상황

- [x] Windows·macOS 공용 설계 ([docs/DESIGN.md](docs/DESIGN.md))
- [x] M0 (Windows): 비활성 클릭(한글 IME 유지)·기본 위치·5개 CLI 실측·유휴 메모리/CPU 검증
- [ ] M0 (macOS): 실제 Mac에서 같은 항목 검증 (현재 CI 빌드·테스트만 통과, [테스트 안내](docs/MACOS_TEST.md))
- [x] M1: 핵심 MVP (5개 도구 폴링, 초소형 HUD, 알약 접기, 트레이/메뉴바 최소화, 자유 이동, 설정 창, 자동 시작)
- [ ] M2: 페이스 마크, 다음 추천 도구, 알림, 상세 확장, 진단·로그인 실행
- [ ] M3: 공개 릴리스와 Homebrew Cask (로컬 설치 파일 생성은 가능)

### 소스에서 빌드

Rust(stable)와 Node.js 24가 필요합니다.

```bash
npm ci
npm run build
```

설치 파일은 `target/release/bundle/`에 생깁니다(Windows `nsis/*-setup.exe`, macOS `dmg/*.dmg`). 코드 서명이 없어 처음 실행할 때 OS가 경고할 수 있습니다.

자세한 아키텍처, 경쟁 프로그램 비교, M0 검증 기준은 [설계 문서](docs/DESIGN.md)에 있습니다.

---

## English

A compact desktop HUD for Windows 10/11 and macOS 14+ that keeps 5-hour, 7-day, and monthly usage limits of your AI coding tools visible without taking over your screen.

### What it is built to do

- **Always on top by default (toggleable)**: Starts pinned above other windows and can be unpinned anytime from the HUD pin button, tray/menu bar, or a global shortcut.
- **Stays out of your way**: Defaults to the top-right area slightly shifted downward so top-right window controls (`— □ ✕`, browser toolbars, IDE actions) remain clickable. Clicking or dragging the HUD is designed not to steal keyboard focus from the active app.
- **Free positioning and two-stage minimize**: Drag anywhere across monitors with per-monitor position memory. Collapse in place into a single-line pill or hide completely into the Windows system tray / macOS menu bar.
- **Official CLIs only, zero tokens**: Queries each tool's official CLI or local session logs without scraping browser cookies, reading passwords, or calling private endpoints.
- **Actionable pacing signals**: Choose per tool which limit the one-line view and the pill show (5-hour, 7-day, or monthly). The 7-day and monthly limits show a projected run-out time, and near-limit, used-up, and just-reset states get their own color and icon. An even-use pace mark, a recommended next tool (`★`), and alerts are planned.

> The pace mark, next-tool recommendation, and alerts are not implemented yet (M2).

### Supported tools

| Tool | Data source | Windows tracked |
| --- | --- | --- |
| Claude Code | Official CLI non-interactive `/usage` (0 tokens) and optional status-line cache | 5-hour, 7-day, model-scoped weekly, extra usage |
| Codex (OpenAI) | Official CLI `codex app-server` JSON-RPC (0 tokens) and local session logs | 5-hour, 7-day |
| Antigravity | Official CLI `agy usage --json` (0 tokens) | Per-model-group 5-hour, 7-day |
| Kiro | Official CLI `kiro-cli whoami` and non-interactive `/usage` (0 credits) | Monthly credits |
| OpenCode Go | Official CLI `opencode api experimental.usage.limits` (0 tokens) | 5-hour, 7-day, monthly |

### Platform and architecture

| Area | Plan |
| --- | --- |
| Platforms | Windows 10/11 (x64/arm64), macOS 14+ (Apple Silicon primary) |
| Architecture | Shared Rust core (`aiusage-core`) + lightweight Tauri v2 desktop shell (gated on M0 measurements) |
| Languages | Korean, English |
| Distribution | GitHub Releases (Windows installer/portable, macOS `.dmg`) and Homebrew Tap Cask (planned). Non-sandboxed because it invokes user-installed local CLIs, so Mac App Store distribution is out of scope. |

### Status

- [x] Cross-OS design document ([docs/DESIGN.md](docs/DESIGN.md), Korean)
- [x] M0 (Windows): Non-activating focus/IME check, default position, live 5-CLI verification, idle RAM/CPU benchmarks
- [ ] M0 (macOS): The same checks on a real Mac (only CI build and tests pass so far; [test guide](docs/MACOS_TEST.md), Korean)
- [x] M1: Core MVP (5 providers, compact HUD, pill collapse, tray/menu-bar minimize, drag & per-display positioning, settings window, autostart)
- [ ] M2: Pace mark, next-tool recommendation, alerts, inline details, troubleshooting & sign-in triggers
- [ ] M3: Public release and Homebrew Cask (local installers can already be built)

### Build from source

Requires Rust (stable) and Node.js 24.

```bash
npm ci
npm run build
```

Installers are written to `target/release/bundle/` (Windows `nsis/*-setup.exe`, macOS `dmg/*.dmg`). They are not code-signed, so the OS may warn on first launch.

## License

[MIT](LICENSE)
