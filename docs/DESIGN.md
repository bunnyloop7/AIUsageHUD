# AIUsageHUD 설계 문서

- 작성일: 2026-12-28 (KST)
- 상태는 M1 완료, M2 진행 중입니다. 추세·알림·창 동작·캐시·새로고침 개선을 반영했으며 P-09 공개 스키마와 P-12 공개 배포는 미구현입니다. OS별 실측 범위와 남은 실기 검증은 §6에 기록합니다.
- 대상 플랫폼: **Windows 10/11 (x64 / arm64)** 및 **macOS 14+ (Apple Silicon 우선)** 공용
- 본 문서는 제품·아키텍처·검증 기준의 단일 설계 문서(SSOT)이며, M0 실측 및 구현 중 변경되는 결정은 이 문서에 반영합니다.

---

## 0. 결론 및 아키텍처 판정

| 항목 | 결정 |
| --- | --- |
| 제품 | Windows와 macOS에서 5개 AI 코딩 도구(`Claude Code`, `Codex`, `Antigravity`, `Kiro`, `OpenCode Go`)의 사용량·리셋·소진 페이스를 초소형 항상-위(Always-on-Top) HUD로 상시 확인하는 데스크톱 유틸리티 |
| 핵심 원칙 | ① 화면 점유 최소화 ② 작업 창 포커스·우측 상단 버튼 비침해 ③ 공식 CLI · 0-토큰 · 무(無)자격증명 스크래핑 ④ Windows·macOS 동일 핵심 경험 |
| 기술 스택 | **순수 Rust 공통 코어(`crates/aiusage-core`, `crates/aiusage-shell`) + Windows Tauri v2(`apps/desktop`, Vanilla TS/CSS) + macOS 네이티브 AppKit/SwiftUI `NSPanel`(`apps/macos`, C-ABI `crates/aiusage-ffi`)** |
| 코어/UI 경계 | 도메인·CLI 실행·파서·폴러·페이스·추천·알림·캐시는 전부 `aiusage-core`가 소유하고, UI 셸은 직렬화 가능한 `SnapshotDTO` / `HudCommand` / `HudConfig` 계약만 소비 |
| 상태 저장 | OS 표준 로컬 앱 데이터 경로(`%LOCALAPPDATA%\com.aiusagehud.desktop` / `~/Library/Application Support/com.aiusagehud.desktop`). 계정·텔레메트리·외부 서버 전송 없음 |
| 배포 | MIT 오픈소스, GitHub Releases(Windows 설치기/포터블, macOS `.dmg`) + macOS Homebrew Tap Cask. 로컬 CLI 실행이 필요해 macOS App Sandbox 및 Mac App Store 배포는 제외 |

**아키텍처 판정: `채택(Windows Tauri v2 + macOS 네이티브 NSPanel 하이브리드)`.**
- **전환 근거 (2026-12-29 M0 게이트 결과)**: Windows에서는 Tauri v2(WebView2)가 한글 IME 유지와 유휴 메모리(82~85 MB) 기준을 모두 통과해 유지했습니다. 반면 macOS 27.4 실기에서 Tauri `TaoWindow`(`NSWindow` 서브클래스)는 `object_setClass(NSPanel)` 패치 이후에도 클릭 시 WindowServer가 `-[NSApplication _handleActivatedEvent:]`를 보내 한글 IME 조합이 끊기고(`'간ㅏ'`), WebKit 자식 프로세스 포함 유휴 메모리가 ~93 MB(5프로세스)에 달했습니다. 애초 §0 롤백 조건에 따라 순수 Rust 코어(`aiusage-core`, `aiusage-shell`)를 100% 유지하고 macOS UI 셸만 AppKit/SwiftUI `NSPanel`(`apps/macos`) + 얇은 C-ABI(`crates/aiusage-ffi`)로 교체한 결과, 한글 IME 5단계 전부 유지(`'가나'`) 및 2분 유휴 메모리 **21.0 MB(1프로세스)**를 달성했습니다.

### 기각한 대안 요약

| 대안 | 장점 | 기각 사유 |
| --- | --- | --- |
| macOS 전용 Swift 6 앱 | macOS에서 최소 메모리(~25 MB)와 직관적 AppKit 제어 | Windows 미지원 — 공용 요구사항 위배 |
| Rust 코어 + OS별 네이티브 UI 2벌 (처음부터) | 양 OS 최저 메모리(15~30 MB) | Windows·macOS 교대 개발 시 UI/레이아웃/i18n을 처음부터 2벌 유지해야 하는 복잡도 과다 (M0 실패 시 롤백 경로로 유보) |
| Electron | 크로스플랫폼 단순성 | 상시 floating 초소형 HUD 대비 150~300 MB RAM 및 100 MB+ 번들 크기 과다 |

---

## 1. 제품 정의 및 경쟁 프로그램 분석

### 1.1 경쟁 프로그램 비교 (2026년 12월 공개 자료 기준)

*주의: 경쟁 앱의 가격·지원 도구 수는 변동될 수 있으므로 외부 홍보 문구에 인용할 때는 공식 페이지에서 재확인해야 합니다.*

| 프로그램 | 지원 OS / 형태 | 주요 지원 도구 | 수집·인증 방식 | 가격 / 라이선스 | AIUsageHUD 대비 한계 |
| --- | --- | --- | --- | --- | --- |
| **CodexBar** (`steipete/CodexBar`) | macOS(메뉴바) + Linux CLI | 60+ (Codex, Claude, Cursor, Gemini, Antigravity 등) | 로컬 CLI·세션·쿠키·API 재사용 | 무료 / MIT | Windows GUI 없음, 메뉴바 팝오버 중심이라 상시 떠 있는 이동식 미니 HUD가 아님 |
| **AI Usage Menubar** (`burakgon/ai-usage-menubar`) | macOS 메뉴바 | Claude, Codex, Cursor, Antigravity, Kiro 등 | 로컬 CLI 로그인 재사용 | 무료 / 오픈소스 | macOS 전용, 메뉴바 클릭형이라 상시 시야 유지 불가 |
| **TokenEater** | macOS 메뉴바 + 위젯 + 에이전트 오버레이 | Claude Code, Codex 중심 | 로컬 `.jsonl` 로그 파싱 | 무료 / 오픈소스 | macOS 전용, 5종(Antigravity 모델 그룹·Kiro·OpenCode Go 포함) 통합 및 추천 도구 부재 |
| **SessionWatcher** | macOS + Windows, 메뉴바/트레이 + 플로팅 위젯 | 20+ (Claude, Codex, Cursor, Copilot, Gemini 등) | 로컬 도구 자동 감지 | 유료 (약 \$6.99~8.99+, 구독/평생 플랜) | 유료 상용, Antigravity·Kiro·OpenCode Go 공식 0-토큰 조합 및 오픈소스 확장성 부재 |
| **UsageBar** | macOS 메뉴바 (크로스플랫폼 확장) | Claude, Codex, Cursor, Gemini CLI, Copilot 등 | 로컬 자격증명/키체인 | 부분유료 (단일 무료 / Pro 유료) | 멀티 도구 유료, 메뉴바 중심 UI |
| **Notchy / Vibe Island / QuotaView** | macOS 노치(Dynamic Island) HUD | Claude, Codex, Gemini 등 | 로컬 CLI / 키체인 | 무료(일부) / 유료 번들 | macOS 노치 의존 — Windows 및 외장 모니터에서 일관된 경험 불가 |
| **quota-float** (`change-42-yhmm/quota-float`) | Windows + macOS 플로팅 위젯 | Codex, Claude, API 중심 | 로컬/API | 오픈소스 | 5종 공식 0-토큰 파서·균등 페이스 마크·소진 예측(`▲`)·추천 도구 부재 |

### 1.2 핵심 차별점 (M1 우선순위)

1. **Windows·macOS 공용 초소형 이동식 HUD가 기본 형태**: 노치나 메뉴바 공간에 종속되지 않고, 작업 창 우측 상단 버튼을 피한 위치에 상시 표시되며 자유 이동·2단 최소화를 양 OS에서 동일하게 지원합니다.
2. **5개 AI 도구 100% 공식 CLI · 0-토큰 수집**: `Claude Code`, `Codex`, `Antigravity`(모델 그룹별), `Kiro`(월간 크레딧), `OpenCode Go`(5h/7d/월간)를 비밀번호·브라우저 쿠키·비공개 API 없이 조회합니다.
3. **행동 결정을 돕는 페이스·추천 인텔리전스**: 균등 소진 페이스 마크, 현재 소진 속도 기반 예상 소진 시점(`▲`), 지금 가장 여유가 큰 다음 추천 도구(`★`), 상위 한도 차단(`blockedBy`), 임계치/리셋 엣지 알림을 한 화면에 압축합니다.
4. **오픈소스(MIT) · 100% 로컬 · 단일 인스턴스**: 텔레메트리·계정·외부 중계 서버가 없고, 중복 실행 방지와 전원/절전 감지로 상시 구동 부담을 낮춥니다.

---

## 2. UX · 윈도우 · 위치 · 최소화 상세 설계

### 2.1 3가지 UI 밀도 상태 (화면 점유 최소화)

```text
[1. 기본 초소형 HUD (264 × ~194 DIP, 우측 상단 앵커 고정)]
┌────────────────────────────────────────┐  ← 제목 줄: 사용량은 남은량 표시일 때 "남은량"
│    이름      주기 사용량   리셋 예상 소진 │
├────────────────────────────────────────┤
│ ●  Claude     5h   42%   3h05           │  ← 5시간 한도는 예상 소진을 표시하지 않음
│ ⚠  Codex      7d   78%   2d4h     1d2h  │  ← 상태 점·아이콘 + 행 아래 3px 막대
│ ✓  AG·Gem     5h    3%   4h51           │  ← 방금 리셋(15분): 초록 + 체크
│ ●  Kiro       Mo   41%   3d8h     여유   │  ← 고른 주기가 없으면 있는 주기로 표시
└────────────────────────────────────────┘
  호버 시 패널 바깥 24 DIP 띠에 [핀][알약][숨김][새로고침][설정] 표시

[2. 알약 접기 / Compact Pill (내용 너비 × 28 DIP, 우측 상단 앵커 유지)]
┌──────────────────────────────────────────┐
│ Cl 42% | ⚠ Cx 78% | ✓ AG 3% | Ki 41%     │  ← 켜진 도구 모두, 한 줄 보기와 같은 주기·색
└──────────────────────────────────────────┘

[3. 인라인 상세 확장 (도구 행 클릭 시 아래쪽으로만 확장, 우측 상단 앵커 고정)]
  - 해당 도구의 5h / 7d / modelWeekly / extraUsage / monthly 전체 바 및 리셋 시각
  - 현재 페이스 기준 예상 소진 시점(▲) 및 크레딧 잔량(Kiro `2989/10000`)
  - 사용량 기록이 두 구간 이상이면 24 DIP 추세 그래프를 표시합니다. 점선은 균등 소진 기준이며 배지에는 기준과의 차이를 %p로 표시합니다.
  - Antigravity 모델 그룹 선택 전환 및 (M2) 1클릭 텍스트 요약 복사 버튼
  - 오류 3등급 분리 안내: ① 일시 네트워크/타임아웃(자동 재시도 예정, 직전값 유지) ② 인증 만료(로그인 명령 복사 / 1클릭 로그인) ③ CLI 미설치·구버전(경로 지정·업데이트 안내)
```

- **최초 실행 자동 감지 및 도구 구성**:
  - 시작 시 5개 CLI 설치 여부를 비파괴 경로 탐색으로 자동 감지해 **설치된 도구만 기본 활성화**합니다(미설치 도구는 빈 오류 행을 만들지 않고 설정에서 언제든 활성화·커스텀 경로 지정 가능; 5개 모두 미설치일 때만 1줄 온보딩 안내 표시).
  - 도구 행 드래그 순서 변경과 개별 숨김을 지원하며, 알약 모드는 **켜진 도구를 모두 표시 순서대로** 보여 주며, 작업 영역보다 넓어지면 뒤쪽을 `+n`으로 줄입니다. 트레이·메뉴바 아이콘은 경고 목적이므로 가장 높은 사용률을 씁니다.
- **레이아웃 모드 2종**:
  - **초압축 1줄/도구 (기본)**: 설정 `compactWindows`에서 **도구마다 따로 고른 주기**(`5h` 기본 / `7d` / 월간 / 자동 = 사용률이 가장 높은 주기)를 표시합니다. 고른 주기가 없는 도구는 가까운 주기로 대체하고, 다른 주기가 100%로 소진되면 도구를 실제로 막는 그 주기를 대신 표시합니다. 도구 사이에는 헤어라인 구분선을 넣습니다(두 줄 보기에서는 같은 도구의 두 줄 사이에 넣지 않음). 5개 도구 기준 높이 ~194 DIP.
  - **2줄/도구 (옵션)**: 첫 줄은 가장 짧은 주기(`5h`), 둘째 줄은 도구를 막는 한도 중 **가장 긴 주기**(월간 > `7d`)입니다. 보이지 않는 한도가 100%로 소진되면 둘째 줄에 그 한도를 대신 표시합니다. 월간만 있는 도구는 한 줄입니다. Claude의 추가 사용량은 별도 과금이라 가장 긴 주기로 치지 않습니다.
- **주기 색**: 5시간은 하늘색(`--short`), 7일·월간은 보라색(`--long`)입니다. 주기 글자는 상태와 관계없이 항상 이 색이고, 점과 막대는 보통 상태에서만 이 색을 쓰며 임박·소진·방금 리셋은 상태 색이 우선합니다. 알약은 보통 상태에서 도구 약칭에 주기 색을 씁니다.
- **표시 옵션**: 사용률(`used`) / 잔여율(`remaining`) 전환, 리셋 카운트다운(`3h05`) / 날짜시각(`12/28 21:00`) 전환, 경고 임계치(기본 75% 주의 / 90% 위험), 시스템 외관(Light / Dark / Auto), 배경 틴트 불투명도 조절(M2, 텍스트·아이콘 불투명도 비침해).

### 2.1.1 시각 디자인 시스템 (애플형 네이티브 미감 · 타이포 · 모션 · 접근성)

1. **OS 적응형 네이티브 머티리얼 (M0 검증 후 승격 전략)**:
   - **안전 기본선**: 양 OS 공통으로 **경량 반투명 프로스티드 표면**을 보장 기본선으로 두고, OS 네이티브 글래스/아크릴 소재는 **M0 비활성 10분 유지·성능 실측을 통과한 플랫폼/빌드에서만 기본 승격**합니다(실측 미달 시 즉시 프로스티드 기본선으로 자동 폴백).
   - **macOS 26+**: 네이티브 글래스 머티리얼(`NSGlassEffectView`, 창 모서리 반경 연동) 우선 검증·승격, **macOS 14~15**에서는 `NSVisualEffectView`(`.hudWindow`, `behindWindow` 블렌딩)로 자동 폴백합니다.
   - **Windows 11 22H2+**: 상시 비활성 플로팅 창에서 DWM 시스템 백드롭(Mica 및 Transient Acrylic 모두)이 포커스 부재로 단색 평탄화되는지 M0에서 먼저 실측합니다. 비활성 유지가 확인될 때만 Win11 22H2+ DWM Transient Acrylic을 승격하며, **Windows 10 및 Win11 22H2 미만**은 드래그·리사이즈 지연을 유발하는 구형 `SetWindowCompositionAttribute`를 쓰지 않고 경량 프로스티드 표면으로 고정합니다.
   - **M0 판정 (2026-12-28)**: Windows 11에서 Acrylic은 HUD가 비활성인 동안 단색 회색으로 평탄화되어 **Windows는 프로스티드로 확정**하고 네이티브 경로를 제거했습니다. macOS도 실기 검증 전까지 프로스티드가 기본이며, `AIUSAGEHUD_MATERIAL=native`일 때만 `.hudWindow` 소재를 씁니다.
   - macOS 투명·네이티브 소재 적용에는 Tauri `transparent: true`와 `macOSPrivateApi: true`가 필요하며, §0에서 Mac App Store 배포를 제외했으므로 배포 정책과 충돌하지 않습니다.
   - **외관·투명도·접근성**. `backgroundOpacity`를 지정하지 않으면 기존 배경을 유지합니다. 75~100%로 직접 조절하면 배경만 바뀌고 마우스를 올린 동안 100%가 됩니다. 투명도 줄이기나 고대비가 켜지면 배경을 불투명하게 고정하고 조절을 잠급니다.
2. **단일 모서리 클리핑 · 동심원 지오메트리 & 스페큘러 헤어라인 보더**:
   - 중첩 곡률은 동심원 공식 `R_out = R_in + P`를 따릅니다. 단, OS 창 클리핑(`DWMWCP_ROUND`, 고정 ~8px)과 CSS 외곽 반경(`14 DIP`)이 **이중 클리핑되지 않도록 OS별로 클리핑 주체를 하나로 고정**합니다(예: 프레임리스 투명 CSS 클리핑 선택 시 외곽 `14 DIP` / 패딩 `6 DIP` / 내부 `8 DIP`, Windows DWM 라운드 선택 시 OS 반경에 맞춰 외곽 `8 DIP` / 패딩 `4 DIP` / 내부 `4 DIP`로 정렬; 알약 모드는 높이 기준 완전 캡슐).
   - 투명 배경 위에서 윤곽이 뭉개지지 않도록 다크·라이트별 **`0.5pt / 1px` 내측 스페큘러 헤어라인 보더**(다크: 미세 밝은 테두리, 라이트: 미세 어두운 테두리)와 절제된 앰비언트 그림자를 적용하되, 프레임리스 웹뷰에서 그림자·둥근 모서리 클리핑이 생기지 않도록 여백/네이티브 프레임 규칙을 M0에서 확정합니다.
3. **타이포그래피 · 수치 정밀도 · 감산 디자인 · 모노크롬 SVG**:
   - **플랫폼 네이티브 글꼴**: macOS `-apple-system, "SF Pro Text", "Apple SD Gothic Neo"`, Windows `"Segoe UI Variable", "Malgun Gothic"`.
   - **고정폭 숫자 강제**: 모든 `%`, 카운트다운, 크레딧 수치에 `font-variant-numeric: tabular-nums`를 적용해 수치 갱신 시 수평 지터 `0px`를 보장합니다.
   - **가독 크기와 위계**: 최소 `10 DIP` 하한을 지키고 주요 라벨·수치는 `11~12 DIP`, Regular·Medium·Semibold 위계만 사용합니다(Thin/UltraLight 금지).
   - **감산 디자인 & 벡터 아이콘**: 장식용 그라데이션·네온·중첩 박스·도구 경계와 무관한 구분선·시스템 이모지를 전면 배제하고, 모든 컨트롤과 상태 표시는 **`1.5px` 단일 선 두께의 12~14 DIP 모노크롬 SVG 아이콘**으로 양 OS에서 동일하게 렌더링합니다.
4. **시맨틱 4단 상태 색상 & 색각·고대비 접근성**:
   - `정상`(중립/차분한 단일 액센트) → `주의`(기본 75% 앰버) → `위험`(기본 90% 코랄 레드) → `차단/고갈`(적색 + 잠금/차단 형태 아이콘) 4단계로 구분하며, 색각 이상 사용자를 위해 **색상 단독 의존을 금지**(아이콘·기호·텍스트 병행)합니다.
   - OS **`대비 증가(Increase Contrast)`** 또는 앱 내 **고대비(High Contrast)** 프리셋 활성 시 배경 불투명화, 헤어라인 테두리 명도 강화, 본문·지표 텍스트 대비 **WCAG AA(4.5:1) 이상**을 강제합니다.
5. **절제된 스프링 마이크로 인터랙션 & 비활성 호버 크롬**:
   - **Idle Zero-Chrome**: 평상시 상단 툴바를 완전히 숨겨 데이터만 표시하고, 커서 진입 시 150ms 페이드/미세 슬라이드로 노출합니다.
   - **우측 상단 앵커 고정 스프링 전환**: 알약 ↔ 기본 HUD ↔ 인라인 상세 확장에 180~220ms 감쇠 스프링 곡선(`cubic-bezier`)을 적용하고, 게이지 바 변화는 부드럽게 보간합니다.
   - **OS `동작 줄이기(Reduce Motion)` 준수**: `prefers-reduced-motion: reduce` 활성 시 스프링·크기 변화 모션을 100ms 이하 크로스페이드 또는 즉시 전환으로 대체합니다.
   - **비활성 창 호버 보장**: macOS 비활성 `NSPanel` 내 `WKWebView`에서 CSS `:hover`가 정상 발화하지 않을 수 있으므로, 필요 시 `NSTrackingArea(.activeAlways)` 기반 마우스 진입/이탈 이벤트를 UI로 브리지하는 구조를 두고 M0에서 실측 검증합니다.

### 2.2 OS별 윈도우 · 항상 위 · 포커스 비침해 · 최소화 모델

| 항목 | Windows 10/11 구현 | macOS 14+ 구현 | 공통 사용자 동작 |
| --- | --- | --- | --- |
| **항상 위 (기본 ON)** | `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE)` / 해제 시 `HWND_NOTOPMOST` | `NSPanel` `level = .floating` ↔ `.normal` | 실행 시 기본 ON. HUD 핀 버튼·트레이/메뉴바·단축키로 즉시 해제/복원 |
| **포커스 비침해 & 비활성 호버** | M0에서 Tauri `focusable(false)` 우선 점검 → 부족 시 `WS_EX_NOACTIVATE` + `WM_MOUSEACTIVATE` → `MA_NOACTIVATE` | M0에서 Tauri `focusable(false)` 우선 점검 → 부족 시 `NSPanel` `.nonactivatingPanel` (`canBecomeKey = false`) + 호버 미발화 시 `NSTrackingArea(.activeAlways)` 브리지 | HUD 클릭·드래그 시 IDE/브라우저 입력 포커스와 **한글 IME 조합 유지**, 비활성 상태에서도 호버 툴바 정상 노출 |
| **작업표시줄 / Dock** | `skip_taskbar(true)` (`WS_EX_TOOLWINDOW`) | `ActivationPolicy::Accessory` (Dock 미표시) | 작업표시줄/Dock 공간을 점유하지 않음 |
| **2단 최소화 & 동적 트레이/메뉴바** | ① **알약 접기** (제자리 1줄 축소)<br>② **시스템 트레이 숨김** (`window.hide()`, 16×16 동적 컬러/도넛 배지 아이콘 + 요약 툴팁 + 우클릭 빠른 메뉴) | ① **알약 접기** (제자리 1줄 축소)<br>② **메뉴바 숨김** (`window.hide()`, 모노크롬 템플릿 미니 게이지 또는 최고 사용률 `%`·경고 점 + 좌클릭 토글/우클릭 빠른 메뉴) | OS 표준 Dock/Taskbar 최소화 대신 일관된 2단 최소화 채택; 숨김 상태에서도 클릭 없이 핵심 잔량 확인 및 빠른 조작(표시·핀·화면공유 제외·새로고침·기본위치 복귀) |
| **화면 공유·캡처 제외 (프라이버시, best-effort)** | `window.set_content_protection(true)` (`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`, Win10 2004/Build 19041+ 지원; 미만 빌드에서는 검은 박스 폴백을 피하기 위해 토글 비활성화) | `window.set_content_protection(true)` (`NSWindow.sharingType = .none`, macOS 15+ ScreenCaptureKit 기반 일부 캡처 앱에서는 무시될 수 있음) | 기본 `OFF`(일반 스크린샷 편의), 설정·트레이/메뉴바에서 1클릭 토글. UI 툴팁에 OS·캡처 도구별 best-effort 한계를 명시 |
| **핀 해제 시 창 찾기** | 트레이 아이콘 클릭 또는 전역 단축키 → `show()` + `SetWindowPos(HWND_TOP)` (또는 일시적 topmost 토글 후 복귀) | 메뉴바 아이콘 클릭 또는 전역 단축키 → `orderFrontRegardless()` | 핀 해제 후 다른 창 뒤로 숨어도 즉시 최전면 복귀 |
| **설정 창** | 별도 일반 활성화 Tauri 창 (열 때 생성, 닫을 때 파괴) | 별도 일반 활성화 `NSWindow` (열 때 `NSApp.activate`, 닫을 때 파괴) | 키보드 입력·한글 IME·경로 입력 시 비활성 HUD 창과 충돌 원천 제거 |
| **전역 단축키** | `tauri-plugin-global-shortcut` (`RegisterHotKey`), 기본 예: `Ctrl+Alt+U` | `tauri-plugin-global-shortcut` (Carbon `RegisterEventHotKey`), 기본 예: `Ctrl+Option+U` | macOS 접근성(TCC) 권한 불필요, 설정에서 변경/해제 가능 |
| **단일 인스턴스** | `tauri-plugin-single-instance` | `tauri-plugin-single-instance` | 중복 실행 방지(기존 인스턴스 HUD 표시/앞으로 가져오기, 중복 폴링·캐시 경합 차단) |
| **전체 화면 자동 숨김** | HUD가 있는 모니터를 덮는 다른 앱이 대상입니다. 일반 최대화와 직접 숨긴 HUD는 제외합니다. | 전체 화면 Space에 참여하지 않도록 패널을 교체합니다. 직접 다시 표시하면 다음 Space 전환까지 유지합니다. | `hideInFullscreen`은 기본 꺼짐이며 직접 숨김을 자동으로 취소하지 않습니다. |

### 2.3 기본 위치(우측 상단 살짝 아래) · 자유 드래그 · 멀티모니터

- **기본 위치 계산 (논리 DIP / pt 단위)**:
  - **Windows**: 대상 모니터 작업영역(`rcWork`, 작업표시줄 제외) 기준 `x = rcWork.right - width - 14`, `y = rcWork.top + topOffset` (기본값 **`topOffset = 120 DIP`**, M0 캡처로 92에서 조정 — 최대화 창 우측 상단의 `— □ ✕` 타이틀바 ~32 DIP + Chrome/Edge/VS Code 탭·주소창·액션바 ~76~88 DIP 회피).
  - **macOS**: 대상 화면 `visibleFrame`(메뉴바·노치 제외) 기준 `x = visibleFrame.maxX - width - 14`, `y = visibleFrame.maxY - topOffset - height` (기본값 **`topOffset = 112 pt`**, 실기 캡처 전 추정값 — 타이틀바 + Chrome/VS Code 탭·우측 툴바 회피).
  - 초기 기본값은 M0에서 양 OS 주요 앱(Chrome/Edge, VS Code, Finder/Explorer) 최대화 캡처로 최종 조정하며, 설정에서 `상단 여백(Top Offset)` 조절 및 **"기본 위치로 복귀 (Reset Position)"** 버튼을 항상 제공합니다.
- **우측 상단 앵커 고정 리사이즈**:
  - 알약 ↔ 기본 HUD ↔ 인라인 상세 확장으로 높이나 너비가 변할 때 **우측 상단 꼭짓점 좌표를 고정**해 창이 엉뚱한 방향으로 튀지 않게 합니다(특히 좌하단 원점을 쓰는 macOS에서 `origin.x`/`origin.y`를 역산).
  - **호버 툴바 띠**: 툴바는 패널 바깥 24 DIP 띠에 두고 호버 중에만 창을 넓힙니다. 평소 창 크기는 패널과 같아 뒤 창의 클릭을 막지 않습니다. 아래 공간이 모자라면 위쪽에 표시합니다.
  - **저장 위치와 표시 위치 분리**: 내용이 늘어 작업영역을 벗어나면 표시 위치만 안으로 옮기고, 줄어들면 사용자가 놓은 자리로 돌아갑니다.
- **자석 스냅**은 `edgeSnap`을 켜면 작동합니다. 기본값은 꺼짐입니다.
  - 자유 드래그 시 현재 모니터 작업영역(`rcWork`/`visibleFrame`) 가장자리와 기본 상단 오프셋 가이드 라인 기준 `12 DIP` 이내로 접근하면 부드럽게 흡착합니다. `Shift` 키를 누른 채 드래그하면 스냅을 일시 해제해 자유 배치할 수 있습니다.
- **모니터별 영구 위치 기억 및 폴백 키**:
  - **1순위 영구 키**: macOS `CGDisplayCreateUUIDFromDisplayID` UUID, Windows `DISPLAYCONFIG` 모니터 디바이스 경로/EDID 식별자.
  - **2순위 폴백 키** (동일 모델 듀얼 모니터에서 EDID 시리얼이 `0`이거나 영구 ID가 없을 때): `모니터이름 + 논리해상도 + 작업영역원점버킷` 조합 키로 충돌 방지.
  - 저장값은 절대 좌표가 아니라 작업영역 우측 상단 기준 **논리 DIP 상대 오프셋**으로 저장하며, 모니터 연결/해제·DPI 변경 시 현재 작업영역 안으로 자동 클램핑합니다.

---

## 3. 프로바이더 × OS 매트릭스 및 CLI 실행 계약

### 3.1 5개 프로바이더 × OS 매트릭스

모든 프로바이더는 **비대화형 출력(JSON / JSONL / JSON-RPC / stdout 테이블)**을 사용하므로 PTY(ConPTY / `openpty`)나 키체인 직접 읽기, 브라우저 쿠키 스크래핑이 필요 없습니다. 단, 실제 OS별 CLI 동작 여부는 **M0 실측 항목**으로 검증합니다.

| 프로바이더 | 조회 명령 및 방식 | PTY 필요 | Windows 탐색 경로 (`.exe` 직접, `.cmd` 회피) | macOS 탐색 경로 | 인증 주체 | 0-토큰 근거 | 검증 상태 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Claude Code** | `claude -p /usage --output-format stream-json --verbose --model haiku --effort low --tools "" --strict-mcp-config --setting-sources project --no-session-persistence` (`CLAUDE_CODE_DISABLE_CLAUDE_MDS=1`, `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`, `DISABLE_AUTOUPDATER=1`). 미보고 구버전 CLI에서만 수동 갱신 시 단발 Haiku 폴백(백그라운드 자동 갱신은 `/usage` 전용). 선택적 status line 캐시. | 불필요 | `claude.exe`, `%USERPROFILE%\.local\bin\claude.exe` | `~/.local/bin/claude`, `/opt/homebrew/bin/claude`, `/usr/local/bin/claude`, `PATH` | `claude` CLI 자체 로그인(앱이 키체인 직접 미접근) | 내장 `/usage` 리포트는 모델 호출 없이 `usage_report` 반환 | M0 양 OS 실측 필요 |
| **Codex (OpenAI)** | ① 원샷 `codex app-server` (stdio JSON-RPC: `initialize` → `initialized` → `account/rateLimits/read` → stdin 종료) ② `%USERPROFILE%\.codex\sessions` / `~/.codex/sessions`의 `rollout-*.jsonl` tail(512 KB) 파싱(Windows 오픈 파일 mtime 지연을 피하기 위해 이벤트 JSON `timestamp` 우선). ① 성공 시 즉시 사용하고, 실패하거나 CLI가 없을 때만 ②를 읽습니다. 미래 시각을 제외하고 파일별 마지막 유효 기록 중 가장 최근 값을 고릅니다. | 불필요 | `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe`, `codex.exe`, `%APPDATA%\npm\node_modules\@openai\codex\node_modules\@openai\codex-win32-<arch>\vendor\<triple>\bin\codex.exe` | `~/.local/bin/codex`, `/opt/homebrew/bin/codex`, `/usr/local/bin/codex`, `PATH` | `codex` CLI 자체 로그인 + 로컬 세션 로그 | `account/rateLimits/read` RPC 및 로컬 로그 읽기(모델 호출 없음) | M0 양 OS 실측 필요 |
| **Antigravity** | `agy usage --json` (`AGY_CLI_DISABLE_AUTO_UPDATE=true`), 구버전 CLI에서 미지원 오류 시 `agy --print /usage --print-timeout 20s --output-format json` 폴백. | 불필요 | `ANTIGRAVITY_CLI_PATH`, `%LOCALAPPDATA%\agy\bin\agy.exe`, `agy.exe` | `ANTIGRAVITY_CLI_PATH`, `~/.local/bin/agy`, `/opt/homebrew/bin/agy`, `/usr/local/bin/agy`, `PATH` | `agy` CLI 자체 로그인 | 내장 usage 명령 JSON 응답(모델 호출 없음) | M0 양 OS 실측 필요 |
| **Kiro** | `kiro-cli whoami`로 로그인 확인 후 `kiro-cli chat --no-interactive --v2 /usage` (`--v2` 미지원 시 `--v2` 제외 재시도). 사용량 테이블 정규식 일치 시에만 성공 처리하며, 미인식 응답/타임아웃 시 크레딧 오소모를 막기 위해 수동 새로고침 전까지 자동 재시도 잠금(safety lock). | 불필요 | `%LOCALAPPDATA%\Kiro-Cli\kiro-cli.exe`, `kiro-cli.exe` | `~/.local/bin/kiro-cli`, `/opt/homebrew/bin/kiro-cli`, `/usr/local/bin/kiro-cli`, `PATH` | `kiro-cli` 자체 로그인 | `--no-interactive --v2 /usage` 내장 크레딧 테이블(모델 호출 0 크레딧) | M0 양 OS 실측 필요 |
| **OpenCode Go** | `opencode --version`(v2+ 확인) → 백그라운드 폴링 시 `opencode service status` 확인(미실행이면 자동 기동 안 함) → `opencode api experimental.usage.limits` JSON 파싱. | 불필요 | `%USERPROFILE%\.opencode\bin\opencode.exe`, `%APPDATA%\npm\node_modules\@opencode\cli\bin\opencode.exe`, `opencode.exe` | `~/.opencode/bin/opencode`, `/opt/homebrew/bin/opencode`, `/usr/local/bin/opencode`, `PATH` | `opencode` CLI 자체 인증(`opencode auth login`) | 로컬 서비스 usage API 조회(모델 호출 없음) | M0 양 OS 실측 필요 |

### 3.2 크로스OS CLI 실행·프로세스·전원 계약

1. **셸 인젝션 금지 및 실행 경로 해석**:
   - 모든 CLI는 셸 문자열이 아닌 **절대 경로 + 인자 배열**로 직접 실행합니다(`os::temp_dir()`을 작업 디렉터리로 사용해 프로젝트 설정 오염 방지).
   - **macOS GUI 환경 PATH 보완**: Finder/LaunchServices에서 실행된 앱은 최소 PATH만 받으므로, 시작 시 1회 사용자의 `$SHELL`(미설정 시 `/bin/zsh`)으로 `env -0`를 **로그인 비대화형(`-l -c 'env -0'`, `-i` 금지, 3초 타임아웃)**으로 캡처해 캐시하고, 알려진 표준 경로(`/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`, `~/.opencode/bin`)를 병합합니다. `.zshrc` 등에만 있는 버전 매니저(`nvm`/`volta`/`mise`) 경로를 보완하기 위해 **설정 창에서 프로바이더별 CLI 실행 파일 경로를 직접 지정**할 수 있습니다.
   - **Windows 무콘솔 실행**: 모든 자식 프로세스에 `CREATE_NO_WINDOW`(`0x08000000`) 플래그를 적용해 백그라운드 폴링 시 콘솔 창 깜빡임을 원천 차단합니다.
2. **비동기 파이프 읽기 및 프로세스 트리 정리**:
   - `stdout`과 `stderr`는 프로세스 종료를 기다리기 전에 **비동기 태스크로 동시 수집**하며 최대 버퍼(4 MB)를 제한해 64 KB 파이프 버퍼 교착(deadlock)을 방지합니다.
   - **프로세스 트리 강제 정리**: 타임아웃 또는 취소 시 직계 자식만 죽이면 Node 하위 프로세스가 잔류할 수 있습니다.
     - **Windows**: 실행마다 Windows Job Object(`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`)에 프로세스를 연결해 핸들 종료 시 프로세스 트리 전체를 회수.
     - **macOS**: `pre_exec`에서 `setpgid(0, 0)`으로 독립 프로세스 그룹을 생성하고 타임아웃 시 `kill(-pgid, SIGTERM)` → 유예(2초) → `kill(-pgid, SIGKILL)` 수행.
   - `stderr` 요약은 경로와 토큰 패턴(`Bearer ...`, `sk-...`, JWT 등)을 마스킹한 120자 이내로만 UI 진단 메시지에 노출합니다.
3. **활동 기반 스마트 폴링 및 전원/잠금 감지**:
   - **파일 mtime 활동 감지** (내용 미읽음): Claude(`~/.claude/projects/*/*.jsonl` 턴 종료 30초 후), Antigravity(`~/.gemini/antigravity*/conversations`), Kiro(`~/.kiro/sessions`) 파일 변경 시각을 관찰해 사용 직후에만 빠르게 갱신하고, 미사용 시에는 긴 유휴 간격(15~30분)으로 전환합니다.
   - **절전·화면 잠금 일시중지**:
     - Windows: `WM_POWERBROADCAST`(`PBT_APMSUSPEND`/`PBT_APMRESUMEAUTOMATIC`) + `WTSRegisterSessionNotification`(`WTS_SESSION_LOCK`/`UNLOCK`).
     - macOS: `NSWorkspace.willSleepNotification` / `didWakeNotification` / `screensDidSleepNotification` / `com.apple.screenIsLocked`.
     - 잠자기·잠금·디스플레이 꺼짐 중에는 새 조회와 주기적인 활동 파일 탐색을 멈춥니다. 마지막 중단 원인이 해제되면 활동을 다시 확인하고 조회는 5초 뒤부터 허용합니다. 복귀만으로 안전 잠금을 풀거나 오류 재시도 시각을 앞당기지 않습니다.
4. **런타임 데이터 경로, 실패 내성("Never Blank") 및 로컬 연동 계약**:
   - 설정(`config.json`), 캐시(`cache.json`), 안전 잠금(`locks.json`), 페이스 이력(`pace.json`), 알림 메모리(`alerts.json`, M2)는 반드시 OS 표준 로컬 앱 데이터 폴더의 번들 식별자 폴더에 저장합니다. Windows 설치 폴더(`%LOCALAPPDATA%\AIUsageHUD`)와 분리하며, 제거 프로그램의 "앱 데이터 삭제"가 지우는 폴더와 같습니다.
   - **안전 잠금**: CLI 응답이 내장 사용량 보고가 아니라 모델 응답처럼 보이면 그 도구의 자동 조회를 멈추고 재시작 뒤에도 유지합니다. 사용자가 설정에서 다시 시도하거나 CLI 실행 파일이 바뀌면 풀립니다. CLI 형식이 바뀐 직후의 첫 1회 모델 호출은 막을 수 없습니다.
   - **활동 감지**: 세션 파일의 수정 시각만 읽고 내용은 읽지 않습니다. Kiro는 조회할 때마다 자체 세션 파일을 쓰므로 조회 시작부터 종료 5초 뒤까지의 쓰기는 활동으로 보지 않습니다.
     - Windows: `%LOCALAPPDATA%\com.aiusagehud.desktop\`
     - macOS: `~/Library/Application Support/com.aiusagehud.desktop/`
   - JSON 저장은 임시 파일 작성 후 원자적 `rename`으로 교체합니다.
   - **실패 시 마지막 정상값 유지("Never Blank")**: 백그라운드 CLI 조회가 네트워크 오류·타임아웃·임시 오류로 실패하더라도 직전 정상 스냅샷을 지우지 않고 보존하며 `stale: true`와 직전 관측 시각(`observedAt`)을 유지합니다. UI는 해당 행의 채도를 미세 저하하고 경과 시각(예: `12m 전`)을 표시해 빈 화면이나 깜빡임을 방지합니다.
   - *M2 로컬 읽기 전용 `snapshot.json`*: **폴링으로 스냅샷이 실제 갱신될 때만**(유휴 시 쓰기 0회) 버전(`schemaVersion`, 하위 호환 필드 추가만 허용·삭제/타입 변경 시 메이저 상승)이 명시된 읽기 전용 `snapshot.json`을 앱 데이터 폴더에 원자적으로 기록합니다. Windows에서 외부 리더가 `FILE_SHARE_DELETE` 없이 파일을 열어 `MoveFileEx(REPLACE_EXISTING)` 공유 위반이 발생할 경우 짧은 백오프 재시도(최대 3회: 25/50/100ms) 후 실패하면 HUD 동작을 막지 않고 다음 갱신 주기로 조용히 건너뜁니다. 파일에는 시크릿·토큰·로컬 사용자 경로를 일절 배제해 로컬 스크립트·터미널 상태바가 별도 서버나 중복 CLI 실행 없이 안전하게 읽을 수 있게 합니다.
   - **세션 로그와 직전 관측(P-17)**. §3.1의 세션 기록은 CLI 실패 시 오래된 값으로 표시하며, CLI가 없으면 관측 후 5분을 넘긴 값에 오래됨 표시를 붙입니다. 더 최근의 정상값이 있으면 그 수치와 시각을 유지하고 새 오류를 표시합니다. 일시 오류는 자동 재시도 간격을 따릅니다. 해당 도구의 미래 관측은 캐시 복원·리셋 판정·알림에서 제외합니다. 저장된 미래 알림 기록은 유효한 관측이 들어올 때 정리합니다.
   - **상태 표시줄 입력(P-20)**. 직전 관측보다 오래됐거나 아직 유효한 5시간·7일 한도 중 하나라도 빠진 입력은 건너뜁니다. 공유 캐시를 켰다면 먼저 확인한 뒤 필요할 때만 CLI를 실행합니다. 첫 관측에는 한 주기만 있어도 됩니다. 모델별 주간 한도와 추가 사용량은 이 입력에서 제공하지 않습니다.
   - **P-10 로컬 캐시 재사용**. `sharedUsageCache`는 기본 꺼짐입니다. 같은 계정이라는 전제로 홈 아래 `.streamdeck-aiusage`의 도구별 고정 파일 5개만 읽습니다. 계정 일치 여부는 자동 판별하지 않습니다. 지정된 상태 표시줄 입력이 우선이며 수동 조회와 별도 실행 경로 또는 감지된 계정 설정이 있는 도구는 이 캐시를 건너뜁니다.
   - 256 KiB 이하 일반 파일에서 최근 5분 이내의 더 새로운 관측값만 채택합니다. 직전 한도 누락, 링크, 형식·범위 오류, 미래 관측, 이미 지난 리셋 등은 기존 조회 절차로 넘깁니다. 원래 관측 시각과 안전 잠금을 유지하고 외부 파일에 쓰지 않습니다.

---

## 4. 아키텍처 경계 및 도메인 인텔리전스 (`crates/aiusage-core`)

```mermaid
flowchart TD
    WUI["apps/desktop UI (Windows - Tauri v2 Vanilla TS/CSS)"] <-->|"JSON IPC"| TSHELL["apps/desktop/src-tauri (Windows Tauri Shell)"]
    MUI["apps/macos (macOS - Native AppKit/SwiftUI NSPanel)"] <-->|"C-ABI Staticlib"| FFI["crates/aiusage-ffi (C-ABI Bridge)"]
    TSHELL <-->|"Pure Rust API"| RSHELL["crates/aiusage-shell (Hub, Placement, Donut, i18n)"]
    FFI <-->|"Pure Rust API"| RSHELL
    RSHELL <-->|"Pure Rust API"| CORE["crates/aiusage-core (UI-Agnostic)"]

    CORE --> POL["PollingCoordinator (Backoff, Cooldown, Wake/Lock)"]
    CORE --> DOM["Domain Engine (PaceEngine, HeadroomPicker, AlertTracker, Troubles)"]
    CORE --> STORE["Atomic Local Store (AppData / Application Support)"]

    POL --> P["5 Official CLI Providers (Claude, Codex, Antigravity, Kiro, OpenCode)"]
    P --> RUN["ProcessRunner (Async Pipe, Job Object / Process Group, Login Env)"]
```

### 4.1 코어 ↔ UI 경계 계약 (UI 셸 교체 가능성 보장)

- `crates/aiusage-core`는 `tauri`, Win32 UI, AppKit에 **일절 의존하지 않습니다**.
- 외부 노출 계약은 다음 3가지(+ 순수 포맷 헬퍼)로 고정하며, OS 클립보드 쓰기·창 속성(`set_content_protection`)·OS 알림 발송 같은 플랫폼 UI 액션은 코어가 아니라 얇은 UI 셸 어댑터가 소유합니다:
  1. `SnapshotDTO`: 도구별 상태(`ok`/`loading`/`setup`/`no-data`/`unsupported`/`error`), `installed`(최초 자동 감지 여부), 윈도우(`fiveHour`/`sevenDay`/`modelWeekly`/`extraUsage`/`monthly`/`slots`), `usedPercent`, `resetsAt`, `runsOutAt`, `paceExpectedPercent`, `paceDeltaPercent`(M2), `paceSeries`(M2 스파크라인 정규화 버킷), `blockedBy`, `stale`, `observedAt`, `alertKind`, `recommendedNext`, `trouble`, `troubleSeverity`(`transient`/`auth`/`setup`)
  2. `HudCommand`: `RefreshAll`, `RefreshProvider(id)`, `AcknowledgeAlert(id)`, `TriggerClaudeLogin`, `UpdateConfig(HudConfig)`, `SetPowerState(Active | Suspended)` *(요약 문자열 생성은 코어 순수 함수 `format_summary(&SnapshotDTO, lang) -> String`으로 제공하고 셸이 클립보드에 기록; 화면 공유 제외는 `UpdateConfig`로 `HudConfig.contentProtection`을 저장하고 셸이 창 속성에 즉시 반영)*
  3. `HudConfig`: 활성 도구 목록 및 표시 순서(`enabledProviders`/`providerOrder`), 레이아웃(`compact1Line` / `dual2Line`), 도구별 표시 주기(`compactWindows`, 옛 `compactWindow` 값은 모든 도구의 처음 값으로 이어받음), 표시 방식(`used` / `remaining`), 리셋 포맷(`countdown` / `datetime`), 외관(`auto` / `light` / `dark`), `highContrast`, `contentProtection`(기본 `false`), `edgeSnap`, `hideInFullscreen`, `sharedUsageCache`, 임계치(`warnAt`/`critAt`), OS 알림 모드(`off` / `whenHidden` / `always`, M2) 및 `quietHours`(M2), Antigravity 모델 그룹, 커스텀 CLI 경로, 언어(`ko` / `en`), `backgroundOpacity`, `topOffset`, 모니터별 위치 맵
- Tauri `#[tauri::command]` 핸들러는 입력을 `HudCommand`로 전달하고 `SnapshotDTO`를 직렬화 반환하는 얇은 어댑터로 제한하며, 트레이·메뉴바 동적 아이콘은 스냅샷 수치가 실제 변경될 때만 재생성합니다.

### 4.2 도메인 로직 명세

- **관측 시각(P-19)**. 수치가 있는 도구의 인라인 상세에 해당 도구가 마지막으로 관측된 뒤 지난 시간과 오래된 값 여부를 표시합니다. 시각이 없거나 미래 또는 음수이면 시각 미상으로 표시합니다. 하단의 전체 갱신 시각은 가장 최근에 관측한 도구를 기준으로 합니다.
- **한도 경계(P-21)**. 사용률과 잔여율이 0% 초과 1% 미만이면 `<1%`, 99% 초과 100% 미만이면 `>99%`로 표시합니다. 그 외에는 가장 가까운 정수로 반올림하며 정확히 절반이면 올립니다. 게이지와 차단·추천·알림 판정에는 반올림 전 수치를 씁니다.

- **균등 소진 페이스 마크 (`PaceEngine`)**: 현재 윈도우 경과 비율에 해당하는 지점을 게이지 위 세로 마크로 표시.
- **소진 시점 예측 (`runsOutAt`)**: 7일·월간 한도에만 표시합니다(5시간 한도는 주기가 짧아 표시하지 않음). 7일 한도는 12~36시간 전 표본 중 24시간 전에 가장 가까운 값으로 최근 속도를 재고, 표본이 없거나 최근 사용이 없으면 주기 시작부터의 평균을 씁니다. 월간은 항상 평균입니다. 사용률 10% 미만이거나 주기의 5%가 지나기 전에는 `—`, 리셋보다 주기 길이의 2% 이상 빨리 소진될 예상이면 남은 시간(노랑), 그 시간이 주기 길이의 10% 이하이면 빨강과 `!`, 그 외에는 `여유`를 표시합니다.
- **방금 리셋 표시**: 10% 이상 쓴 한도가 실제로 리셋되면 리셋 시각부터 15분 동안 초록과 체크로 표시하고, 재시작해도 남은 시간만큼 이어집니다.
- **추세와 페이스 편차**. `pace.json`에 5시간·주간·월간 한도를 각각 5분·30분·6시간 간격으로 기록합니다. 한도별 상한은 336개입니다. 현재 주기를 48구간으로 나누고 구간마다 마지막 값만 남깁니다. 추가 조회 없이 인라인 상세에 선과 균등 기준을 그립니다.
- **다음 추천 도구 (`HeadroomPicker`, `★`)**: 2개 이상 도구가 정상 수치를 보고하고 최상위 후보가 경고 임계치 미만·비차단 상태이며 다른 도구 대비 여유 점수(남은 비율 ÷ 남은 기간 비율; 장기 한도 우선, 5시간 한도 부족 시 감점)가 1.2배 이상 뚜렷하게 높을 때 추천 마크를 표시합니다.
- **상위 한도 차단 (`blockedBy`)**: 7일 또는 월간 한도가 100%에 도달하면 5시간 한도가 남아 있어도 차단 상태와 실제 재사용 가능 시각을 표시합니다.
- **실패 내성 및 오류 3등급 분류**: 백그라운드 갱신 실패 시 직전 정상 수치를 유지(`Never Blank`, `stale=true` + 경과 시각 노출)하고, 오류를 `transient`(네트워크·타임아웃, 지수 백오프 자동 재시도) · `auth`(인증 만료, 로그인 명령 복사/1클릭 로그인) · `setup`(CLI 미설치·구버전, 경로·업데이트 안내) 3등급으로 분류합니다.
- **알림**. 위험 임계치에 도달하거나 실제 리셋으로 한도가 회복될 때 한 번씩 알립니다. 중복 방지 상태를 `alerts.json`에 저장하며 HUD와 아이콘 배지는 직접 해제할 수 있습니다. 오래된 관측, 중복 관측과 비활성 도구의 늦은 응답은 제외합니다.
- **OS 알림**. 기본값은 `off`입니다. `whenHidden` 또는 `always`를 선택하면 조용한 시간 밖에서 트레이 알림(`Shell_NotifyIconW`) 또는 `UNUserNotificationCenter`로 전달을 요청합니다. OS 설정이나 권한, 서명에 따라 표시되지 않아도 앱 배지는 유지합니다.
- **트레이·메뉴 막대**. 현재 수치에는 정상이며 오래되지 않은 잠금 해제 상태의 값만 포함합니다. 전부 제외되면 수치 미상으로 표시하고 직전 값은 도구 설명에서 구분합니다. 전체 새로고침이 끝날 때까지 진행 상태를 표시하고 중복 요청을 합칩니다.

---

## 5. 저장소 구조 및 크로스OS 개발 규약

```text
AIUsageHUD/
├── .gitattributes              # LF 기본, .bat/.cmd/.ps1 CRLF, 바이너리 명시
├── .gitignore                  # 비밀, 빌드 산출물(target/node_modules/dist/src-tauri/gen), 임시/충돌 파일
├── LICENSE                     # MIT
├── README.md                   # 한국어 · English
├── docs/
│   └── DESIGN.md               # 본 설계 문서
├── Cargo.toml                  # (M0) Rust 워크스페이스 + Cargo.lock 커밋
├── package.json                # (M0) 프론트엔드 빌드 스크립트 + package-lock.json 커밋
├── crates/
│   ├── aiusage-core/           # 순수 Rust 코어 + 골든 픽스처 단위 테스트
│   ├── aiusage-shell/          # 양 OS 공유 순수 Rust 셸 상태(Hub, Placement, Donut, i18n)
│   └── aiusage-ffi/            # macOS 네이티브 셸용 C-ABI 정적 라이브러리 브리지
├── apps/
│   ├── desktop/                # Windows Tauri v2 셸 + Vanilla TS/CSS HUD UI
│   └── macos/                  # macOS 네이티브 AppKit/SwiftUI NSPanel 앱(SwiftPM)
├── scripts/
│   └── macos/build-app.sh      # macOS 네이티브 .app / .dmg 빌드·ad-hoc 서명 스크립트
└── tests/
    └── fixtures/               # (M0) 익명화된 5개 CLI 출력 골든 픽스처
```

- **크로스OS Git 위생**:
  - 저장소 로컬 설정: `core.filemode false`, `core.autocrlf false`.
  - `.sh` 스크립트를 추가할 때는 `git update-index --chmod=+x`로 실행 비트를 명시 기록합니다.
  - `Cargo.lock`과 `package-lock.json`은 커밋해 Windows·macOS 양쪽에서 동일한 의존성 트리를 보장합니다.
  - OS별 생성물(`target/`, `node_modules/`, `dist/`, `apps/desktop/src-tauri/gen/`)은 커밋하지 않으며, 로컬 도구 동기화 환경에서도 제외합니다.
- **배포 및 서명 정책**:
  - **Windows**: NSIS / MSI 설치 파일 + 포터블 `.zip` (GitHub Releases). 코드 서명 인증서 도입 전까지 Windows SmartScreen 안내를 README에 명시합니다.
  - **macOS**: Apple Silicon `.dmg` + `.sha256` (GitHub Releases, ad-hoc 서명) + Homebrew Tap Cask (`brew install --cask bunnyloop7/tap/aiusagehud`). 공증 전까지 해당 `.app` 경로에 한정된 Gatekeeper quarantine 해제 명령을 Cask caveats와 README에 명시합니다.

---

## 6. 단계별 로드맵 및 측정 가능한 M0 검증 기준 (M0 → M3)

### M0: 크로스OS 기술 스파이크 (Go / No-Go 게이트)

본격 기능 개발 전에 가장 위험한 5가지 가설을 **Windows와 macOS 양쪽에서 실측**합니다.

| 검증 영역 | 측정 시나리오 | 통과 기준 (Pass) | 실패 시 조치 |
| --- | --- | --- | --- |
| **1. 포커스 비침해 · 한글 IME · 비활성 호버** | Windows(메모장·VS Code) 및 macOS(VS Code·메모)에서 **한글 IME 조합 중** HUD 마우스 호버(상단 툴바 노출/해제), 핀/접기/새로고침 클릭 및 HUD 드래그 | 원 앱의 활성 상태·캐럿·한글 조합 문자열이 끊기지 않고, 비활성 상태에서도 호버 툴바가 정상 노출·해제됨 (Tauri `focusable(false)` 우선 측정 → 미흡 시 OS 훅/`NSTrackingArea` 브리지 적용 후 재측정) | WebView2/WKWebView 자식 뷰가 포커스 탈취 또는 호버 불능으로 우회 불가 시 UI 셸을 OS 네이티브로 전환 |
| **2. 유휴 메모리 & CPU (네이티브 소재·동적 아이콘 포함)** | 네이티브 머티리얼 활성(또는 프로스티드 기본선) 상태의 HUD 1창 + 동적 트레이/메뉴바 아이콘(변경 시만 갱신) + `snapshot.json` 기록 조건으로 **유휴 10분 후 / 유휴 1시간 후** 측정 (Windows: PowerShell/Process Explorer로 `AIUsageHUD.exe` + 모든 자식 `msedgewebview2.exe` Private Working Set 합계; macOS: `footprint`로 `AIUsageHUD` + WebContent/Networking/GPU `phys_footprint` 합계; OS 컴포지터 `DWM`/`WindowServer` 자체 메모리는 별도) | 합계 메모리 **≤ 90 MB**, 유휴 CPU **< 1%**(PC 전체 코어 기준, 코어 1개 기준 수치 병기), 설정 창 닫은 뒤 메모리 회수 확인 | 90 MB 초과가 소재/WebView 구조적 한계로 확인되면 경량 프로스티드 기본선으로 강등 후 재측정 → 미달 시 UI 셸만 OS 네이티브로 전환 |
| **3. 기본 위치 & 멀티모니터** | 노치 맥북 내장 Retina + 외장 모니터, Windows 기본/고DPI(125~150%)에서 Chrome/Edge·VS Code·Finder/Explorer 최대화 화면에 HUD 띄우고 캡처 | 최대화 창 우측 상단 버튼(`— □ ✕`, 툴바/탭)과 겹침 없음, 알약↔펼침 시 우측 상단 앵커 이동 0px, 모니터 분리/재연결 시 화면 밖 유실 없음 | OS별 기본 `topOffset` 상수 보정 후 재캡처 |
| **4. 5개 CLI × 양 OS 실행** | Windows·macOS에서 5개 CLI 실제 조회 + 인위적 짧은 타임아웃 유발 테스트 | 설치된 CLI 0-토큰 파싱 성공, Windows 콘솔 깜빡임 0회, 타임아웃 후 잔여 자식 프로세스 0개, 64 KB 초과 출력에서 교착 없음 | 프로바이더별 탐색 경로·종료 로직 수정 |
| **5. 네이티브 미감 · 비활성 소재 유지 · 접근성 · 캡처 제외** | 양 OS(Win11 22H2+ / Win10 폴백 / macOS 14~15 / 가능 시 macOS 26+)에서 **비활성 상태로 10분 이상 유지**하며 소재 평탄화·모서리 이중 클리핑 확인, Light/Dark·`투명도 줄이기`/`대비 증가`/`동작 줄이기` 전환, `tabular-nums` 정렬 확인, `set_content_protection(true)` ON 후 OS 스크린샷·OBS·브라우저 Meet·Zoom/Teams 각각 캡처 테스트 | 비활성 10분 후에도 채택 소재 유지(평탄화 시 프로스티드 기본선 확정), 이중 클리핑/그림자 잘림 0건, 접근성 토글 시 솔리드/고대비(WCAG AA 4.5:1)/크로스페이드 즉시 반영, 수치 갱신 수평 지터 0px, 캡처 도구별 best-effort 제외 결과 문서화 | 네이티브 소재 미달 OS/빌드는 경량 프로스티드 기본선으로 고정(또는 UI 셸 네이티브 전환); 캡처 도구별 무시 케이스는 설정 툴팁에 명시 |

#### 실측 결과 (Windows 11 2026-12-28 배율 100% / macOS 27.4 arm64 2026-12-29)

| 영역 | Windows | macOS |
| --- | --- | --- |
| 1. 포커스·한글 IME·호버 | 통과: 조합 중 호버·클릭·드래그에도 포커스와 조합 유지 | **통과**: 네이티브 `NSPanel([.borderless, .nonactivatingPanel])` + `FirstMouseHostingView` 전환 후 TextEdit `'간'+'ㅏ'` 5단계(기준·호버·패널 클릭·우측 정렬 새로고침 클릭·드래그) 전부 `'가나'`·TextEdit 포커스 유지. 비활성 호버 `194↔218pt` 정상 |
| 2. 유휴 메모리·CPU | M0 빌드 10분 81.9 MB, 1시간 39.6 MB. CPU 전체 0.08~0.10%(코어 1개 기준 0.92~1.17%). **통과**: v0.1.0 최종 빌드(`5b4ef0f`, 설치본, 5개 도구·두 줄 보기) 10분 82.3 MB, 1시간 84.9 MB. CPU 전체 0.011~0.013%(코어 1개 기준 0.13~0.16%). 개발 중간 빌드에서 한 번 나온 95.7 MB는 최종 빌드에서 재현되지 않음 | **이전 2분 실측** 네이티브 `NSPanel` 빌드(`processes: 1`, 5개 실도구) 120초 연속 유휴 **`21.0 MB`**(`phys-footprint`), CPU 전체 **`0.004%`**(1코어 `0.050%`). Tauri `WKWebView`(93.4 MB·5프로세스) 대비 약 77% 절감 <br>**2026-12-30 실행 통과** 10분 22 MB, CPU 전체 0.0029%(1코어 0.0350%). 1시간 20 MB, CPU 전체 0.0020%(1코어 0.0242%). 설치본 `f954034`의 동일 프로세스에서 측정했습니다. 시작·10분·1시간의 화면 상태는 각각 잠금·해제·잠금이었습니다. 연속 화면 켜짐이나 절전 복귀 검증은 포함하지 않습니다. [측정 방법](MACOS_TEST.md) |
| 3. 기본 위치·멀티모니터 | 통과: 앵커 이동 0px, 두 번째 모니터 이동, 재시작 위치 복원. 고DPI 실화면은 미검증(계산 테스트만) | **통과**: 기본 위치 `X=1234, Y=145`(노치 메뉴바 33pt·최대화 창 툴바 회피), 알약 접기/펼치기 우측 상단 `0.0px` 유지(`274×28`, 아래 빈 곳 클릭 통과), Sidecar 외장 모니터 `(2311, 110)` 복원, 미연결·범위 이탈 `(1248, 806)` 클램핑, 전체 화면 Space(`428`) 위 `layer 3` 표시 |
| 4. 5개 CLI | 통과: 5개 모두 조회. 강제 타임아웃 후 잔여 프로세스 0개(Claude·Codex·Antigravity·OpenCode, Kiro는 미확인) | **통과**: 일반 셸·최소 PATH·LaunchServices(`open -n`) 모두 5개 CLI 조회 성공. 400ms 강제 타임아웃 후 잔여 자식 프로세스 0개 |
| 5. 소재·접근성·캡처 제외 | 프로스티드 확정, 라이트·다크·고대비 확인, `WDA_EXCLUDEFROMCAPTURE` 적용 확인. OBS·화상회의 앱은 미검증 | **통과**: 프로스티드 기본(네이티브 `.hudWindow` 비교 확인), 픽스처·1줄·2줄·한/영·라이트·다크 확인, `NSWorkspace` 알림 연동으로 `투명도 줄이기`·`대비 증가`·`동작 줄이기` 실시간 반영 확인, `NSWindow.SharingType.none` 적용 및 macOS 27.4 `screencapture` 완전 제외 확인(OBS·화상회의 앱은 미검증) |

2026-12-30 추가 확인 범위는 한영 설정, 격리된 HUD의 표시·숨김과 복귀, 설정 저장, 다섯 도구의 합성 캐시 및 가짜 CLI입니다. 최종 설정 검사는 화면 잠금으로 오프스크린 렌더링과 모의 IPC를 사용했습니다. 실제 알림 도착, 전체 화면 전환의 모든 조합과 플랫폼별 설치 형태는 별도 실기 검증 대상입니다.

절전·잠금은 Windows에서 모의 메시지로 중단·재개를 확인했고 macOS는 옵저버 등록·단위 테스트만 확인했으며, 양 OS 모두 실제 절전·잠금 복귀는 미검증입니다. 설치·덮어쓰기·제거·자동 시작은 양 OS 모두 확인했습니다(macOS는 `.app` 삭제 시 `~/Library/LaunchAgents/AIUsageHUD.plist` 잔존 확인). macOS 메뉴바 아이콘 클릭은 상단 메뉴바 정리 앱·노치 가림으로 미실행입니다. 상세 18개 항목 결과는 [MACOS_TEST.md](MACOS_TEST.md)를 참고합니다.

2026-12-31에 M2 기능까지 포함한 Windows 빌드를 실기로 확인했습니다. 유휴 60초 측정은 78.8 MB, CPU 전체 0.035%입니다. 항목별 결과와 남은 범위는 [WINDOWS_TEST.md](WINDOWS_TEST.md)에 있습니다.

### M1: 핵심 MVP (`v0.1.0-alpha`) — 구현 완료

- `crates/aiusage-core`: 5개 프로바이더 파서·폴러·최초 설치 CLI 자동 감지·실패 시 마지막 정상값 유지("Never Blank") 및 3등급 오류 분류·골든 픽스처 `cargo test` 통과
- 애플형 네이티브 UI 시스템(경량 프로스티드 기본선 + M0 통과 OS/빌드에서 macOS Liquid Glass/Vibrancy·Windows 11 Transient Acrylic 승격, 단일 클리핑 동심원 곡률, 헤어라인 보더, Light/Dark 자동 동기화, `tabular-nums`, 모노크롬 SVG 아이콘, 색각·고대비·투명도 줄이기·동작 줄이기 폴백, Idle Zero-Chrome 호버 툴바 및 스프링 전환)
- 초소형 HUD(기본 1줄/도구 + 2줄/도구 전환, 도구 순서 변경·숨김), 핀 토글(기본 항상 위), 알약 접기(켜진 도구 모두), 도구별 표시 주기 선택, 제목 줄, 도구 구분선, 상태·리셋 색상, 2단 최소화 및 동적 메뉴바/트레이 요약·빠른 메뉴, 화면 공유·캡처 제외 프라이버시 토글(best-effort, 기본 OFF), 자유 드래그·모니터별 위치 저장·기본 위치 복귀, 단일 인스턴스, 한/영(KO/EN) UI
- 양 OS 실빌드 실행 및 핵심 흐름 확인 (Windows 완료, macOS 실기 남음)
- 실사용을 위해 앞당겨 구현: 설정 창, 전역 단축키 변경, 절전·잠금 폴링 일시중지, 커스텀 CLI 경로, 7일·월간 예상 소진(이상 M2), 자동 시작, 앱 아이콘, 크로스OS CI, 로컬 NSIS 설치 파일·포터블 zip·ad-hoc 서명 dmg(이상 M3)

### M2: 인텔리전스 & UX 완성 (`v0.1.0-beta`)

- 균등 소진 페이스 마크, 인라인 소진 속도 미니 SVG 스파크라인 및 페이스 편차 배지, 다음 추천 도구(`★`), 상위 한도 차단(`blockedBy`), 엣지 알림(임계치/리셋) 및 옵트인 OS 네이티브 알림(방해금지 존중·조용한 시간·실패 시 배지 폴백; 설치형/포터블·ad-hoc 배포별 검증 포함)
- 인라인 상세 확장, Antigravity 모델 그룹 선택, 1클릭 `claude auth login` 및 진단 명령 복사, 1클릭 텍스트 요약 복사(`format_summary` + 셸 클립보드)
- 자석 스냅(`12 DIP`, `Shift` 일시 해제), 배경 틴트 불투명도 조절(전경 비침해)
- 로컬 읽기 전용 `snapshot.json` 공개 스키마(`schemaVersion` 하위 호환 규칙·Windows 공유 위반 백오프 재시도·시크릿/경로 제외) 및 선택적 외부 Stream Deck 캐시 읽기 연동(옵트인·스키마 검증·자동 폴백)

### M3: 패키징 및 공개 릴리스 (`v0.1.0`)

- 릴리스 승인 후 GitHub Releases (`.exe`/`.msi`/`.zip`, `.dmg`/`.sha256`) 및 `bunnyloop7/homebrew-tap` Cask 배포

### 누적 계획 레지스트리 (Plan Registry)

| ID | 단계 | 출처 | 상태 | 의존 항목 | 요약 · 검증 기준 |
| --- | --- | --- | --- | --- | --- |
| P-01 | MVP | 설계 | 구현완료(a50e8fc) | — | 균등 소진 페이스 마크(`paceExpectedPercent`): 5h·7d·월간 경과 비율 세로 눈금(남은량 반전·양 OS UI·단위/실화면 캡처 확인) |
| P-02 | MVP | 설계 | 구현완료(a50e8fc, 3b5934d) | — | 다음 추천 도구(`HeadroomPicker`, `★`): 정상 도구 2개+·`< warnAt`·비차단·1.2배+ 여유 우위(Antigravity 표시 그룹 기준 적용·양 OS 동기화) |
| P-03 | MVP | 설계 | 구현완료(c614e2c) | — | 상위 한도 차단 명시(`blockedBy`): 소진된 상위 한도(`7d`/`Mo`)와 재사용 가능 시각 메타데이터·툴팁·인라인 차단 배너 |
| P-04 | MVP | 설계 | 구현완료(c614e2c) | P-03 | 인라인 상세 확장(우측 상단 앵커 고정)·전체 윈도우·Kiro 크레딧(`used/total`)·Antigravity 모델 그룹 선택(`antigravityGroup`)·`format_summary` 1클릭 클립보드 복사·오류별 1클릭 로그인 실행/명령 복사 |
| P-05 | 후속 | 설계 | 구현완료(64dec70) | P-04 | 로컬 사용량 추세, 24 DIP 인라인 그래프와 균등 기준 대비 편차 배지 |
| P-06 | MVP | 설계 | 구현완료(051974d) | — | 한도 도달·회복 알림, 중복 방지, 조용한 시간과 선택적 OS 알림, 배지 유지 |
| P-07 | 후속 | 설계 | 구현완료(d6687bf) | — | 드래그 자석 스냅(`edgeSnap`, 작업영역 가장자리·기본 상단 여백 `12 DIP` 흡착, `Shift` 일시 해제) |
| P-08 | 후속 | 설계 | 구현완료(693b621) | — | 배경 틴트 불투명도 조절(`75~100%`, 호버 `100%`, 전경 비침해, `투명도 줄이기` 시 솔리드 고정) |
| P-09 | MVP | 설계 | 미구현 | — | 로컬 읽기 전용 `snapshot.json` 공개 스키마(`schemaVersion`, 갱신 시만 원자적 기록, Windows 공유 위반 백오프, 시크릿·로컬 경로 제외) |
| P-10 | 후속 | 설계 | 구현완료(f954034) | — | 같은 계정의 로컬 캐시 읽기 전용 재사용, 스키마와 시각 검증, 거부 시 기존 조회 유지 |
| P-11 | 후속 | 설계 | 구현완료(36a786e) | — | 전체 화면 자동 숨김과 복귀, 수동 숨김 유지 |
| P-12 | 후속 | 설계 | 미구현 | — | M3 공개 릴리스(GitHub Releases + Homebrew Tap Cask 배포, 별도 사전 승인 필요) |
| P-13 | MVP | 외부보완 | 구현완료(84adedd) | — | 클릭 통과 고스트 모드(`clickThrough`: Windows 확장 창 스타일/macOS `ignoresMouseEvents`, 반투명 시각 표시, 트레이/메뉴바·설정 탈출구) + 위치 잠금(`lockPosition`: 드래그만 차단, 클릭·버튼 유지) |
| P-14 | MVP | 외부보완 | 구현완료(a50e8fc) | — | Claude Code 공식 `statusLine` JSON 캐시 수신(`claudeStatusLine` 옵트인, `<dataDir>/claude-statusline.json` 5분 이내 0-프로세스 반영, 만료·손상·수동 새로고침 시 `/usage` 자동 폴백) |
| P-15 | MVP | 외부보완 | 구현완료(9558110) | — | 트레이·메뉴 막대의 현재 게이지에서 오래되거나 잠긴 값 제외, 전체 제외 시 수치 미상 표시 |
| P-16 | MVP | 외부보완 | 구현완료(c9198e2) | — | 전체 새로고침 진행 표시, 중복 실행 방지와 동작 줄이기 지원 |
| P-17 | MVP | 외부보완 | 구현완료(aa179e3) | P-15 | 세션 로그의 미래·과거 시각을 걸러 정상 조회를 우선합니다. 가짜 CLI가 71%를 반환하면 미래 로그 99%를 무시하고, 다음 조회 실패 시에도 71%와 기존 관측 시각을 유지합니다. |
| P-18 | MVP | 외부보완 | 구현완료(b544cde) | — | 중단 중 주기 탐색을 멈춥니다. 잠금과 절전이 겹치면 모두 해제된 뒤에만 대기 중인 요청을 한 번 실행하고 재시도 대기와 안전 잠금을 유지합니다. |
| P-19 | MVP | 외부보완 | 구현완료(4151800) | P-04 | 인라인 상세의 도구별 관측 경과 시간과 오래됨 표시를 한영으로 검증합니다. 5개 도구 시험 화면은 상세를 닫으면 264×194로 돌아옵니다. |
| P-20 | MVP | 외부보완 | 구현완료(bb560f7) | P-14 | 이전보다 오래됐거나 유효한 주요 한도가 빠진 상태 표시줄 파일을 거부합니다. 정상 입력과 동일 시각의 동일 입력은 CLI 호출 0회를 유지합니다. |
| P-21 | MVP | 외부보완 | 구현완료(92fc50b) | P-04·P-06 | 사용률과 잔여율에서 0.4%와 99.6%를 실제 0% 및 100%와 구분합니다. HUD·알약·상세·요약·툴팁·알림을 검사합니다. |
| P-22 | MVP | 외부보완 | 구현완료(fb9ff49, 0f8cc14, a525cdc) | — | Windows 화면 프로세스가 끝나면 같은 위치와 표시 상태로 복구합니다. 1분 안의 네 번째 실패부터 1분을 기다리고, 다시 만들 수 없으면 앱을 다시 시작합니다. |
| P-23 | MVP | 외부보완 | 구현완료(38a7445) | — | Windows 접근성 텍스트 크기에 맞춰 창 크기를 키웁니다. 배율 1.3에서 패널·상세·알약이 잘리지 않습니다. |
| P-24 | MVP | 외부보완 | 구현완료(fb9ff49) | — | Windows에서 WebView2 런타임이 없거나 시작에 실패하면 이유를 안내 창으로 알리고 종료합니다. |
| P-25 | MVP | 외부보완 | 구현완료(14b180d) | — | Windows 설정 창의 제목 표시줄이 선택한 테마를 따르고, 브라우저 전용 키를 막으며, `Ctrl+W`로 닫힙니다. 편집 키와 단축키 입력은 유지합니다. |
| P-26 | MVP | 외부보완 | 구현완료(c5ebf51) | P-06 | 사용량 알림을 누르면 HUD를 표시합니다(양 OS). Windows는 모의 클릭으로 확인했고 실제 알림 클릭은 양 OS 모두 미확인입니다. |
| P-27 | MVP | 설계 | 구현완료(f432770, b0d0d4b) | P-11·P-13 | Windows에서 클릭 통과를 바꿔도 HUD가 사라지지 않습니다. 전체 화면 앱 다음에 설정 창이 앞으로 와도 HUD가 돌아옵니다. |
| P-28 | MVP | 설계 | 구현완료(문서) | — | Windows 실기 결과를 [WINDOWS_TEST.md](WINDOWS_TEST.md)에 기록합니다. |

---

## 7. 개정 이력

| 날짜 (KST) | 반영 요약 |
| --- | --- |
| 2026-12-28 | 초기 크로스OS 설계 문서 작성 (`v0.1.0` 기준선: Rust 코어 + Tauri v2, 5개 공식 CLI 0-토큰, M0~M3 로드맵) |
| 2026-12-28 | 애플형 네이티브 UI 디자인 시스템(OS 적응형 머티리얼·동심원 곡률·헤어라인 보더·네이티브 글꼴/`tabular-nums`·모노크롬 SVG·접근성 폴백·Zero-Chrome 호버 및 스프링 모션), 화면 공유·캡처 제외 프라이버시 토글, 실패 시 마지막 정상값 유지("Never Blank") 및 3등급 오류 분류, 최초 실행 CLI 자동 감지·알약 규칙·자석 스냅·동적 메뉴바/트레이 요약, M2 인라인 소진 속도 스파크라인·페이스 편차·옵트인 OS 알림·요약 복사·로컬 `snapshot.json` 계약 반영 및 M0 검증 기준 5축으로 보강 |
| 2026-12-28 | M0 Windows 실측 결과와 M1 구현 상태 반영: Windows 프로스티드 확정, 기본 상단 여백 120/112, 호버 툴바를 패널 바깥 띠로 이동, 데이터 폴더를 번들 식별자 폴더로 분리, 안전 잠금·자기 조회 활동 제외 규칙, 유휴 CPU 기준 명시, 설정 창·자동 시작·설치본을 M1로 앞당김 |
| 2026-12-29 | 한 줄 보기 주기 선택(기본 5시간), 제목 줄, 7일·월간 예상 소진, 방금 리셋·빠른 소진 색상, 알약에 켜진 도구 모두 표시, HUD 폭 264 DIP와 행 아래 막대로 디자인 변경 |
| 2026-12-29 | 도구별 표시 주기(`compactWindows`), 도구 사이 구분선(패널·알약), macOS 실기 테스트 안내([MACOS_TEST.md](MACOS_TEST.md)) 추가, 최종 빌드 유휴 메모리·CPU 실측 반영 |
| 2026-12-29 | 5시간(하늘색)과 7일·월간(보라색)의 색 구분, 두 줄 보기 둘째 줄을 가장 긴 주기로 변경 |
| 2026-12-29 | macOS 27.4(arm64) 1차 실기 테스트 결과 반영 및 macOS 전용 수정(비활성 호버 `NSTrackingArea` 브리지, Spaces·전체 화면 `collectionBehavior`, `NSWorkspace` 접근성 실시간 브리지, `accept_first_mouse`, 설정 창 활성화) 적용; 클릭 시 한글 IME 이탈(#3) 미해결 및 #18 장시간 측정 보류 기록 |
| 2026-12-29 | §0 롤백 조건에 따라 순수 Rust 셸(`crates/aiusage-shell`) 추출 및 C-ABI(`crates/aiusage-ffi`) 추가 후 macOS UI 셸을 네이티브 AppKit/SwiftUI `NSPanel`(`apps/macos`, Windows Tauri 동작 불변)로 전환; 실기 검증에서 한글 IME 5단계 전부 유지(`'가나'`) 및 2분 유휴 메모리 21.0 MB(1프로세스·CPU 0.004%) 달성 |
| 2026-12-29 | 누적 계획 레지스트리(P-01~P-14) 신설 및 M2 핵심 6건 구현 반영: 균등 소진 페이스 마크(P-01), 다음 추천 도구 별표(P-02, Antigravity 표시 그룹 기준 보정), 상위 한도 차단 명시(P-03), 인라인 상세 확장·Kiro 크레딧·Antigravity 모델 그룹 선택·요약 복사·1클릭 로그인(P-04), 클릭 통과 고스트 모드 및 위치 잠금(P-13), Claude Code `statusLine` 0-프로세스 캐시 수신(P-14) |
| 2026-12-30 | P-05~P-08·P-10·P-11 구현 및 N-01 → P-15, N-02 → P-16 등록. 기존 설정은 유지하며 새 선택 기능은 기본으로 끕니다. P-09와 P-12는 승인 전까지 보류합니다. |
| 2026-12-30 | 관측 신뢰도와 표시 개선. N-01 → P-17, N-02 → P-18, N-03 → P-19, N-04 → P-20, N-05 → P-21. 전원 상태는 모의 신호로 검증했습니다. P-09와 P-12는 미구현 상태를 유지합니다. |
| 2026-12-31 | Windows와 macOS의 동작 차이를 실기로 대조해 보완. N-01 → P-22, N-02 → P-23, N-03 → P-24, N-04 → P-25, N-05 → P-26, N-06 → P-28 등록. 시험 중 찾은 클릭 통과·전체 화면 복귀 결함은 P-27로 기록했습니다. P-09와 P-12는 미구현 상태를 유지합니다. |
