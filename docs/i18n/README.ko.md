<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer 로고">

# rs-explorer

**Rust + GPUI로 바닥부터 다시 만든 정통 Windows 11 감성, 초고속, 절대 멈추지 않는 파일 탐색기**

[简体中文](../../README.md) · [English](README.en.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · **한국어** · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](README.en.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer`는 Microsoft 공식 [`windows-rs`](https://github.com/microsoft/windows-rs)와 [GPUI](https://www.gpui.rs/)(Direct3D 11 / DirectWrite / DirectComposition)를 사용하여 초저메모리·초고속 응답·무프리징을 실현한 자유 오픈소스 Windows 파일 탐색기입니다.

## ⚡ 성능 벤치마크 (`release` `bench-probe` + E2E)

| 항목 | rs-explorer | 기본 Windows 파일 탐색기 |
| --- | --- | --- |
| `C:\Windows\System32` 스트리밍 로드 (4,730개) | **11.55 ms** (3회 중앙값) | 점진적 끊김 및 열 지연 |
| 10만 항목 자연 정렬 / 빠른 필터 | **200.4 ms** / **36.0 ms** | 수 초간 멈춤 또는 응답 없음 |
| UI 메인 스레드 블로킹 (I/O, COM, 느린 SMB/USB) | **0 ms** (완전 백그라운드 + 세대 취소) | COM/Shell 결합으로 창 전체 멈춤 |
| 유휴 CPU / 데스크톱 메모리 사용량 | **0%** / **약 62.6 MB** | 다중 프로세스 및 WinUI 오버헤드 |
| `C:\` 무권한 고속 검색 (Everything 불필요) | 첫 냉검색 첫 결과 **4.00 ms** / 3-Gram 재검색 **0.48 ms** (10.99 MB) | 느린 시스템 색인·재귀 탐색 |

## ✨ 주요 기능

- **절대 멈추지 않는 구조**: `FindFirstFileExW(FIND_FIRST_EX_LARGE_FETCH)`, `ReadDirectoryChangesW`, 전용 COM STA 워커, 탭별 원자적 세대 토큰 즉시 취소.
- **Windows 11 1:1 재현 및 기존 설정 읽기 전용 유지**: 숨김 파일·확장자·즐겨찾기(빠른 액세스)·최근 파일·OneDrive·Linux (WSL)를 훼손 없이 그대로 계승. 8가지 보기 모드, 미리 보기/세부 정보 창, 2단 Fluent 컨텍스트 메뉴, 7개 언어 외부 JSON 사전 지원.
- **Everything + Flow Launcher 4단 초고속 검색 엔진**: NTFS `$MFT` + 선택적 Everything IPC + 내장 순수 Rust 3-Gram 역인덱스(`< 1 ms`) + 저우선순위 병렬 스캔; 고급 검색 패널(`Ctrl+Shift+F`/`Ctrl+K`)에서 `ext:`, `!제외`, `a|b`, `size:`, `dm:`, `path:`, `regex:`, Flow 퍼지 이니셜 점수 지원.
- **교체 가능한 JSON 스킨 & 프라이버시 우선**: 네이티브 `MicaAlt`, 텔레메트리 제로([PRIVACY.md](../../PRIVACY.md)), [코드 서명 정책](../../docs/CODE_SIGNING.md), [업데이트 안내](../../docs/guide/settings/updates.md), [THIRD-PARTY-NOTICES.txt](../../THIRD-PARTY-NOTICES.txt).

## 🔧 빌드 및 테스트

```powershell
cargo run -p rs-explorer-app
cargo t
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
```

## 📄 라이선스

`rs-explorer`는 [GNU Affero General Public License](../../LICENSE) v3.0 이상(`AGPL-3.0-or-later`) 자유 소프트웨어입니다. Issue와 Pull Request를 환영합니다([CONTRIBUTING.md](../../CONTRIBUTING.md)).
