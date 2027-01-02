<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer 로고">

# rs-explorer

**Rust + GPUI로 바닥부터 다시 만든 정통 Windows 11 감성, 초고속, 절대 멈추지 않는 파일 탐색기**

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · **한국어** · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer`는 Microsoft 공식 [`windows-rs`](https://github.com/microsoft/windows-rs)와 [GPUI](https://www.gpui.rs/)(Direct3D 11 / DirectWrite / DirectComposition)를 사용하여 초저메모리·초고속 응답·무프리징을 실현한 자유 오픈소스 Windows 파일 탐색기입니다.

## ⚡ 성능 벤치마크 (`release` `bench-probe` + E2E)

| 항목 | rs-explorer | 기본 Windows 파일 탐색기 |
| --- | --- | --- |
| `C:\Windows\System32` 스트리밍 로드 (4,726개) | **9.80 ms** (3회 중앙값) | 점진적 끊김 및 열 지연 |
| 10만 항목 자연 정렬 / 빠른 필터 | **156.8 ms** / **19.5 ms** | 수 초간 멈춤 또는 응답 없음 |
| UI 메인 스레드 블로킹 (I/O, COM, 느린 SMB/USB) | **0 ms** (완전 백그라운드 + 세대 취소) | COM/Shell 결합으로 창 전체 멈춤 |
| 유휴 CPU / 데스크톱 메모리 사용량 | **0%** / **약 62.6 MB** | 다중 프로세스 및 WinUI 오버헤드 |
| `C:\` 무권한 고속 검색 (Everything 불필요) | 첫 냉검색 첫 결과 **4.00 ms** / 3-Gram 재검색 **0.35 ms** (10.99 MB) | 느린 시스템 색인·재귀 탐색 |

## ✨ 주요 기능

<table>
<tr>
<td width="50%" valign="top"><b>⚡ 절대 멈추지 않는 응답성</b><br>디렉터리 열거·썸네일·미리 보기·Shell 확장을 모두 백그라운드에서 비동기 처리하며, 느린 드라이브에서도 창이 멈추지 않습니다.</td>
<td width="50%" valign="top"><b>🪟 Windows 11 1:1 네이티브 경험</b><br>기존 탐색기 설정, 빠른 액세스, 라이브러리, 즐겨찾기, OneDrive 동기화 배지, WSL 배포판을 읽기 전용으로 그대로 계승합니다.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🔍 1ms 미만 초고속 전체 검색</b><br>관리자 권한이나 외부 앱 없이 내장 경량 인덱스로 1 ms 미만 검색을 제공하며, Everything 문법과 퍼지 검색을 지원합니다.</td>
<td width="50%" valign="top"><b>🖱️ 2단 Fluent 우클릭 메뉴와 탭</b><br>1단 메뉴 0ms 즉시 표시, "더 많은 옵션 표시"에서 BitLocker·7-Zip·Git 확장 완전 렌더링, 탭 분리 및 <code>.lnk</code> 앱 내 바로 이동 지원.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>📦 압축 해제 없는 탐색과 고속 전송</b><br><code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code>를 더블클릭으로 바로 탐색하고, 일시정지·충돌 해결·속도 그래프를 갖춘 비동기 복사/이동 엔진을 내장했습니다.</td>
<td width="50%" valign="top"><b>👁️ 8가지 기본 보기와 풍부한 미리 보기</b><br>그룹화, 드래그 다중 선택, 128px 고해상도 아이콘과 함께 EXIF·미디어 메타데이터·20+ 언어 구문 강조·Markdown·<kbd>Space</kbd> 퀵룩을 제공합니다.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🎨 스킨·전용 설정 탭·7개 언어</b><br>제목 표시줄에서 테마와 JSON 스킨을 원클릭 전환하고 고대비 모드를 자동 감지하며, 재시작 없이 7개 언어를 즉시 바꿀 수 있습니다.</td>
<td width="50%" valign="top"><b>🛡️ 초경량·충돌 격리·제로 텔레메트리</b><br>약 65 MB 메모리 사용, 독립 썸네일 샌드박스로 코덱 충돌 차단, 원자적 설정 저장 및 100% 로컬 동작(<a href="../../PRIVACY.md">개인정보 처리방침</a>).</td>
</tr>
</table>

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
