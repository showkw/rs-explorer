<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer 로고">

# rs-explorer

**Rust + GPUI로 바닥부터 다시 만든 정통 Windows 11 감성, 초고속, 절대 멈추지 않는 파일 탐색기**

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · **한국어** · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)
[![Follow @ishowkw](https://img.shields.io/badge/Build%20in%20Public-%40ishowkw-000000?logo=x&logoColor=white)](https://x.com/ishowkw)

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/hero-dark.png">
  <img src="../images/hero-light.png" width="820" alt="rs-explorer 화면 미리보기">
</picture>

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
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/stream-scroll.gif"><img src="../images/demos/stream-scroll-light.gif" width="380" alt="9.8ms 로드 및 부드러운 스크롤"></picture><br><b>⚡ 절대 멈추지 않는 응답성</b><br>디렉터리·썸네일·Shell 확장을 백그라운드 처리해 System32 4,726개 항목을 9.80 ms 만에 표시합니다.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/search-studio.gif"><img src="../images/demos/search-studio-light.gif" width="380" alt="0.35ms 고속 검색"></picture><br><b>🔍 0.35 ms 전체 드라이브 검색</b><br>관리자 권한·Everything 없이 내장 3-Gram 인덱스와 Everything 문법, 원클릭 검색 팁을 제공합니다.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/quicklook.gif"><img src="../images/demos/quicklook-light.gif" width="380" alt="Space 퀵룩 미리보기"></picture><br><b>👁️ 퀵룩 &amp; 샌드박스 실시간 썸네일</b><br>격리된 이미지/동영상/PDF 썸네일, EXIF, 20+ 언어 코드 강조, Markdown과 <kbd>Space</kbd> 퀵룩 지원.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/archive-browse.gif"><img src="../images/demos/archive-browse-light.gif" width="380" alt="압축 해제 없는 탐색"></picture><br><b>📦 압축 해제 없는 다중 아카이브 탐색</b><br><code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code>를 일반 폴더처럼 탐색하고 안전하게 단일 파일을 엽니다.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/context-menu.gif"><img src="../images/demos/context-menu-light.gif" width="380" alt="밀림 없는 Fluent 메뉴"></picture><br><b>🖱️ 0px 밀림 없는 메뉴 &amp; 창 간 OLE 드래그</b><br>0ms 앵커 고정 Fluent 우클릭 메뉴, 8가지 네이티브 보기 및 창 간 파일 드래그 앤 드롭을 지원합니다.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/undo-transfer.gif"><img src="../images/demos/undo-transfer-light.gif" width="380" alt="휴지통 Ctrl+Z 복원"></picture><br><b>♻️ 휴지통 <code>Ctrl+Z</code> 복원 &amp; 트레이 상주</b><br>원자적 휴지통 복원, 비동기 고속 전송, 시스템 트레이 상주 및 무-UAC 자동 시작을 제공합니다.</td>
</tr>
<tr>
<td colspan="2" align="center" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/settings-themes.gif"><img src="../images/demos/settings-themes-light.gif" width="780" alt="설정·스킨·7개 언어 즉시 전환"></picture><br><b>🎨 스킨·전용 설정 탭·7개 언어 즉시 전환·제로 텔레메트리</b><br>재시작 없이 7개 언어와 JSON 스킨을 전환하며 기존 Windows 설정을 읽기 전용으로 보존합니다(<a href="../../PRIVACY.md">개인정보 처리방침</a>).</td>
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
