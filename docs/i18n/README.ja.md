<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer ロゴ">

# rs-explorer

**Rust + GPUI でゼロから再構築した、純正の使い心地・超高速・決してフリーズしない Windows エクスプローラー**

[简体中文](../../README.md) · [English](README.en.md) · [繁體中文](README.zh-TW.md) · **日本語** · [한국어](README.ko.md) · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](README.en.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer` は Microsoft 公式の [`windows-rs`](https://github.com/microsoft/windows-rs) と [GPUI](https://www.gpui.rs/)（Direct3D 11 / DirectWrite / DirectComposition）を用い、純正 Windows 11 エクスプローラーの操作感・超高速応答・低メモリ・完全ノンブロッキングを両立する自由ソフトウェアです。

## ⚡ パフォーマンス実測（`release` 版 `bench-probe` + E2E）

| 指標 | rs-explorer | 標準 Windows エクスプローラー |
| --- | --- | --- |
| `C:\Windows\System32` ストリーミング読込（4,730 件） | **11.55 ms**（3回中央値） | 段階的な引っかかり・列表示遅延 |
| 10 万件の自然順ソート / 高速フィルタ | **200.4 ms** / **36.0 ms** | 数秒の応答停止 |
| UI メインスレッドのブロック（I/O・COM・低速 SMB/USB） | **0 ms**（完全バックグラウンド＋世代キャンセル） | COM/Shell 結合によるウィンドウ固まり |
| アイドル CPU / デスクトップ実メモリ使用量 | **0%** / **約 62.6 MB** | 複数プロセス＋WinUI オーバーヘッド |
| `C:\` 非管理者高速検索（Everything 不要） | 初回先頭ヒット **4.00 ms** / 3-Gram 再検索 **0.48 ms**（10.99 MB） | 遅いシステム検索・再帰走査 |

## ✨ 主な機能

- **決してフリーズしない設計**：`FindFirstFileExW(FIND_FIRST_EX_LARGE_FETCH)`、`ReadDirectoryChangesW`、専用 COM STA スレッド、タブ別世代トークンによる即時キャンセル。
- **純正 Windows 11 再現と既存設定の読み取り専用継承**：隠しファイル・拡張子・クイックアクセス・最近使用したファイル・OneDrive・Linux (WSL) を破壊せず継承。8 種の表示モード、プレビュー/詳細ペイン、GPUI 自前描画の 2 層右クリックメニュー、7 言語外部 JSON 辞書に対応。
- **Everything 超え＋Flow Launcher 融合の 4 層検索**：NTFS `$MFT`＋Everything IPC＋内蔵純 Rust 3-Gram 転置インデックス（`< 1 ms`）＋低優先度並列スキャン；詳細検索パネル（`Ctrl+Shift+F`/`Ctrl+K`）で `ext:`・`!除外`・`a|b`・`size:`・`dm:`・`path:`・`regex:`・あいまい頭文字スコアに対応。
- **着せ替えスキンとプライバシー重視**：純正 `MicaAlt`、テレメトリ一切なし（[PRIVACY.md](../../PRIVACY.md)）、[コード署名ポリシー](../../docs/CODE_SIGNING.md)、[更新ガイド](../../docs/guide/settings/updates.md)、[THIRD-PARTY-NOTICES.txt](../../THIRD-PARTY-NOTICES.txt)。

## 🔧 ビルドと検証

```powershell
cargo run -p rs-explorer-app
cargo t
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
```

## 📄 ライセンス

`rs-explorer` は [GNU Affero General Public License](../../LICENSE) v3.0 以降（`AGPL-3.0-or-later`）の自由ソフトウェアです。Issue や Pull Request を歓迎します（[CONTRIBUTING.md](../../CONTRIBUTING.md)）。
