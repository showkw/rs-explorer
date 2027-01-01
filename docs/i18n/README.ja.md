<div align="center">

# rs-explorer

**Windows 標準エクスプローラーの使い心地を忠実に再現した、超高速・フリーズゼロの Rust + GPUI ファイルマネージャー**

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-blue.svg)](../../LICENSE)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)

[English](../../README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | **日本語** | [한국어](README.ko.md) | [Deutsch](README.de.md) | [Русский](README.ru.md)

</div>

---

## なぜ rs-explorer を作るのか？

標準の Windows エクスプローラーは長年の COM/Shell の負債と WinUI のオーバーヘッドにより、タブ切り替え時の白画面、コンテキストメニューの遅延、遅いネットワークドライブや USB メモリによる画面フリーズ、遅いファイル検索が大きな不満となっています。一方、サードパーティ製ツールの多くは WebView/Electron による重いメモリ消費や、タスクバーへの過度な介入を伴います。

`rs-explorer` の目的はただ一つ：**純粋な Rust + GPUI（Direct3D 11 / DirectWrite / DirectComposition）で、学習コストゼロ・最高速レスポンス・フリーズゼロ・最小リソース消費の「正統派 Windows ファイルエクスプローラー」をゼロから再構築することです。**

## 主な設計と機能

- **完全ノンブロッキング（フリーズゼロ）**：ディレクトリ列挙、ドライブ容量取得、ファイル監視、設定保存、スキン読み込み、COM/Shell 呼び出しをすべてバックグラウンドスレッドに分離。タブ単位の世代トークン（Generation Token）で古い処理を即時キャンセルし、`crossbeam_channel::Select::ready` により待機時は CPU 使用率 0% を実現します。
- **圧倒的なパフォーマンスと省メモリ**：Win32 `FindFirstFileExW`（`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`）によるストリーミング列挙と GPUI `uniform_list` 仮想化レンダリングにより、10 万件超のフォルダでも高リフレッシュレートで滑らかにスクロールできます。
- **忠実な Windows 11 23H2 UI + 着せ替えスキン対応**：標準の `MicaAlt` マテリアル（リモートデスクトップや画面録画を阻害しません）、`Segoe Fluent Icons`、キャッシュ済み Win32 実アイコン、統合タブバー、編集可能なパンくずアドレスバー、ドライブ容量バー、システム連動ライト／ダークモードを標準搭載。`%APPDATA%\rs-explorer\themes\` に JSON スキンを置くだけで自由に外観を変更できます（詳細：[docs/THEMING.md](../THEMING.md)）。
- **Everything 方式を取り入れた高速デュアル検索エンジン**：現在フォルダの即時フィルタに加え、`Enter` で深層検索を実行。権限がある NTFS ボリュームでは `FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA` + `FSCTL_READ_USN_JOURNAL` 増分同期による軽量 FRN インデックスでミリ秒検索を行い、一般権限や exFAT / ネットワーク共有では自動的にストリーミング再帰検索へフォールバックします（複数語 AND、`ext:pdf` / `*.rs` 対応）。
- **安全・非破壊設計**：タスクバーや既定の関連付けを乗っ取りません。設定ファイルは `.tmp` + `sync_all` + `.bak` によるアトミック置換で電源断からも保護され、Release ビルドでも `panic = "unwind"` を維持してワーカー異常によるプロセス全体のクラッシュを防ぎます。

## Workspace 構成

詳細は [ARCHITECTURE.md](../../ARCHITECTURE.md) および [AGENTS.md](../../AGENTS.md) をご覧ください。

| Crate | 役割 |
| :--- | :--- |
| `crates/rs-explorer-core` | Win32 ストリーミング列挙、タブ別世代ローダー、末尾デバウンス監視、自然順ソート、アトミック設定、着せ替えスキン、NTFS `$MFT` + 再帰デュアル検索 |
| `crates/rs-explorer-view` | GPUI 非依存の純粋な状態マシン（マルチタブ、履歴、パンくず、ソート／フィルタ、複数選択）と高速単体テスト |
| `crates/rs-explorer-shell` | 専用 COM STA スレッドによるネイティブ `IContextMenu`、`CF_HDROP` クリップボード連携、ごみ箱／完全削除、プロパティ、ターミナル起動、Win32 アイコン抽出 |
| `crates/rs-explorer-app` | 軽量な GPUI D3D11 + DirectComposition Windows デスクトップクライアント |
| `crates/rs-explorer-e2e` | 全機能自動 E2E テストスイート（FS・検索・COM STA クリップボード／削除／アイコン・実ウィンドウ起動／メモリ／正常終了検証） |
| `tools/bench-probe` | 実ディレクトリ列挙スループットと 10 万件ソート／フィルタ遅延の定量ベンチマーク |

## クイックスタート

- 要件：Windows 10 22H2 / Windows 11 (x64)、Rust `1.100+` (MSVC)、Windows SDK（ビルド高速化ガイド：[docs/BUILD.md](../BUILD.md)）。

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

## 主なショートカット

| ショートカット | 動作 |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Tab` | 新しいタブ / タブを閉じる / タブ切り替え |
| `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace` | 戻る / 進む / 上の階層へ |
| `Ctrl+L` / `Alt+D` / `Ctrl+F` | アドレスバー編集 / フィルタ・深層検索へフォーカス |
| `F5` / `Ctrl+Shift+N` / `F2` / `Enter` | 更新 / 新しいフォルダ / 名前変更（拡張子を除く本体を選択） / 開く |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+A` | コピー / 切り取り / 貼り付け（`CF_HDROP`） / すべて選択 |
| `Delete` / `Shift+Delete` / `Alt+Enter` | ごみ箱へ移動 / 完全削除 / プロパティ |
| `Ctrl+H` / `Ctrl+Shift+T` | 隠しファイルの表示切替 / ここでターミナルを開く |

## ロードマップ・コントリビュート・ライセンス

- ロードマップ：[ROADMAP.md](../../ROADMAP.md) ・ コントリビュート規約：[CONTRIBUTING.md](../../CONTRIBUTING.md)
- 本プロジェクトは **MIT + NO CLAUDE License (MITNC-1.0)** のもとで公開されています（詳細は [LICENSE](../../LICENSE)）。
