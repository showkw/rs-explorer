<div align="center">

# rs-explorer

**Windows 기본 파일 탐색기의 감각을 그대로 살린, 초고속·무프리징 Rust + GPUI 파일 탐색기**

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-blue.svg)](../../LICENSE)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)

[English](../../README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | **한국어** | [Deutsch](README.de.md) | [Русский](README.ru.md)

</div>

---

## 왜 rs-explorer인가?

기본 Windows 파일 탐색기는 수십 년간 누적된 COM/Shell 결합과 WinUI 오버헤드로 인해 탭 전환 시 빈 화면, 느린 컨텍스트 메뉴, 네트워크 드라이브·USB 지연 시 전체 창 멈춤, 느린 검색이라는 고질적인 문제를 안고 있습니다. 반면 많은 서드파티 도구들은 무거운 WebView/Electron을 쓰거나 작업 표시줄을 과도하게 침범합니다.

`rs-explorer`의 유일한 목표는 분명합니다: **순수 Rust + GPUI(Direct3D 11 / DirectWrite / DirectComposition)로 학습 비용이 전혀 없고, 가장 빠르고 부드러우며, 절대 멈추지 않고, 리소스 점유를 최소화한 정통 Windows 파일 탐색기를 처음부터 다시 만드는 것입니다.**

## 핵심 설계 원칙

- **절대 멈추지 않는 UI (메인 스레드 블로킹 0)**: 디렉터리 열거, 드라이브 조회, 실시간 감시, 설정 저장, 스킨 스캔, COM/Shell 호출을 모두 백그라운드 스레드로 격리합니다. 탭별 세대 토큰(Generation Token)으로 이전 작업을 즉시 취소하고 `crossbeam_channel::Select::ready`로 유휴 CPU 사용률 0%를 유지합니다.
- **극한의 성능과 저메모리**: Win32 `FindFirstFileExW`(`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`) 스트리밍 열거와 GPUI `uniform_list` 가상화로 10만 개 이상 항목이 있는 폴더에서도 고주사율로 부드럽게 스크롤합니다.
- **충실한 Windows 11 23H2 UI + 교체 가능한 스킨**: 네이티브 DWM `MicaAlt` 재질(원격 데스크톱 및 화면 녹화 호환), `Segoe Fluent Icons`, 캐시된 실제 Win32 파일/드라이브 아이콘, 통합 탭 바, 편집 가능한 브레드크럼 주소창, 드라이브 용량 바, 시스템 라이트/다크 자동 전환을 기본 제공합니다. `%APPDATA%\rs-explorer\themes\`에 JSON 스킨을 넣어 실시간으로 외관을 바꿀 수 있습니다([docs/THEMING.md](../THEMING.md)).
- **Everything 핵심 방식을 접목한 듀얼 검색 엔진**: 현재 폴더 즉시 필터링과 `Enter` 심층 검색을 모두 지원합니다. 볼륨 읽기 권한이 있는 NTFS 드라이브에서는 `FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA` + `FSCTL_READ_USN_JOURNAL` 증분 동기화 기반의 초경량 FRN 인덱스로 밀리초 단위 검색을 수행하며, 일반 권한이나 exFAT/네트워크 공유에서는 스트리밍 재귀 검색으로 자연스럽게 전환됩니다(다중 키워드 AND, `ext:pdf` / `*.rs` 지원).
- **절제된 비침투 설계와 장애 복구**: 작업 표시줄이나 기본 파일 연결을 가로채지 않습니다. 설정은 `.tmp` + `sync_all` + `.bak` 원자적 교체로 예기치 않은 전원 차단에서도 안전하며, Release 빌드에서도 `panic = "unwind"`를 유지해 백그라운드 오류가 메인 창을 종료시키지 않습니다.

## Workspace 아키텍처

자세한 계층 규칙은 [ARCHITECTURE.md](../../ARCHITECTURE.md) 및 [AGENTS.md](../../AGENTS.md)를 참고하세요.

| Crate | 역할 |
| :--- | :--- |
| `crates/rs-explorer-core` | Win32 스트리밍 열거, 탭별 세대 로더, 후행 디바운스 감시, 자연 정렬, 원자적 설정, 교체형 스킨, NTFS `$MFT` + 스트리밍 듀얼 검색 |
| `crates/rs-explorer-view` | GPUI 비의존 순수 상태 머신(다중 탭, 탐색 기록, 브레드크럼, 정렬/필터, 다중 선택) 및 밀리초 단위 테스트 |
| `crates/rs-explorer-shell` | 전용 COM STA 스레드: 네이티브 `IContextMenu`, `CF_HDROP` 클립보드 연동, 휴지통/영구 삭제, 속성 창, 터미널 실행, Win32 아이콘 추출 |
| `crates/rs-explorer-app` | 초경량 GPUI D3D11 + DirectComposition Windows 데스크톱 클라이언트 |
| `crates/rs-explorer-e2e` | 전 기능 자동 E2E 검증 스위트(FS·검색·COM STA 클립보드/삭제/아이콘·실제 `rs-explorer.exe` 창/메모리/정상 종료 검증) |
| `tools/bench-probe` | 실제 디렉터리 열거 처리량 및 10만 항목 정렬/필터 지연 측정 벤치마크 도구 |

## 빠른 시작

- 요구 사항: Windows 10 22H2 / Windows 11 (x64), Rust `1.100+` (MSVC), Windows SDK(빌드 가속 가이드: [docs/BUILD.md](../BUILD.md)).

```powershell
cargo run -p rs-explorer-app
cargo t
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo probe -- --dir C:\Windows\System32 --synthetic 100000
cargo build --release -p rs-explorer-app
```

## 주요 단축키

| 단축키 | 동작 |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Tab` | 새 탭 / 탭 닫기 / 다음 탭 |
| `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace` | 뒤로 / 앞으로 / 상위 폴더 |
| `Ctrl+L` / `Alt+D` / `Ctrl+F` | 주소창 편집 / 실시간 필터 및 심층 검색 |
| `F5` / `Ctrl+Shift+N` / `F2` / `Enter` | 새로 고침 / 새 폴더 / 이름 바꾸기(확장자 제외 자동 선택) / 열기 |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+A` | 복사 / 잘라내기 / 붙여넣기(`CF_HDROP`) / 전체 선택 |
| `Delete` / `Shift+Delete` / `Alt+Enter` | 휴지통으로 이동 / 영구 삭제 / 속성 |
| `Ctrl+H` / `Ctrl+Shift+T` | 숨김 항목 표시 전환 / 현재 위치에서 터미널 열기 |

## 로드맵 · 기여 · 라이선스

- 로드맵: [ROADMAP.md](../../ROADMAP.md) · 기여 안내: [CONTRIBUTING.md](../../CONTRIBUTING.md)
- 이 프로젝트는 **MIT + NO CLAUDE License (MITNC-1.0)** 하에 배포됩니다. 전문은 [LICENSE](../../LICENSE)를 확인하세요.
