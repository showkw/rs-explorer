<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer ロゴ">

# rs-explorer

**Rust + GPUI でゼロから再構築した、純正の使い心地・超高速・決してフリーズしない Windows エクスプローラー**

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · **日本語** · [한국어](README.ko.md) · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer` は Microsoft 公式の [`windows-rs`](https://github.com/microsoft/windows-rs) と [GPUI](https://www.gpui.rs/)（Direct3D 11 / DirectWrite / DirectComposition）を用い、純正 Windows 11 エクスプローラーの操作感・超高速応答・低メモリ・完全ノンブロッキングを両立する自由ソフトウェアです。

## ⚡ パフォーマンス実測（`release` 版 `bench-probe` + E2E）

| 指標 | rs-explorer | 標準 Windows エクスプローラー |
| --- | --- | --- |
| `C:\Windows\System32` ストリーミング読込（4,726 件） | **9.80 ms**（3回中央値） | 段階的な引っかかり・列表示遅延 |
| 10 万件の自然順ソート / 高速フィルタ | **156.8 ms** / **19.5 ms** | 数秒の応答停止 |
| UI メインスレッドのブロック（I/O・COM・低速 SMB/USB） | **0 ms**（完全バックグラウンド＋世代キャンセル） | COM/Shell 結合によるウィンドウ固まり |
| アイドル CPU / デスクトップ実メモリ使用量 | **0%** / **約 62.6 MB** | 複数プロセス＋WinUI オーバーヘッド |
| `C:\` 非管理者高速検索（Everything 不要） | 初回先頭ヒット **4.00 ms** / 3-Gram 再検索 **0.35 ms**（10.99 MB） | 遅いシステム検索・再帰走査 |

## ✨ 主な機能

<table>
<tr>
<td width="50%" valign="top"><b>⚡ 決してフリーズしない</b><br>一覧取得・サムネイル・プレビュー・Shell 拡張をすべて非同期処理。古い読み込みを即座にキャンセルし、低速ドライブでも固まりません。</td>
<td width="50%" valign="top"><b>🪟 純正 Windows 11 の操作感</b><br>既存のフォルダ設定・クイックアクセス・ライブラリ・OneDrive 状態・WSL を読み取り専用でそのまま継承し、システムデータを書き換えません。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🔍 ミリ秒クラスの高速検索</b><br>管理者権限や外部ツール不要。内蔵軽量インデックスで 1 ms 未満の再検索を実現し、Everything 構文やあいまい検索に対応します。</td>
<td width="50%" valign="top"><b>🖱️ 2 層 Fluent メニューとタブ操作</b><br>第 1 層メニューを 0ms で表示し、「その他のオプション」で BitLocker・7-Zip・Git 等を完全描画。タブ分離や <code>.lnk</code> のアプリ内遷移に対応。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>📦 解凍不要アーカイブ閲覧と高速転送</b><br><code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> をダブルクリックで直接閲覧。一時停止・競合解決・速度グラフ付きの非同期コピー/移動エンジンを内蔵。</td>
<td width="50%" valign="top"><b>👁️ 8 種の表示モードと豊富なプレビュー</b><br>グループ化・範囲選択・128px 高精細アイコンに加え、EXIF・音声/動画メタデータ・20+ 言語の構文ハイライト・Markdown・<kbd>Space</kbd> クイックルックを搭載。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🎨 スキン切替・設定タブ・7 言語対応</b><br>タイトルバーからワンクリックでテーマと JSON スキンを切替、高コントラストにも自動追従。再起動なしで 7 言語を即時切替可能。</td>
<td width="50%" valign="top"><b>🛡️ 軽量・高耐障害・完全ゼロテレメトリ</b><br>約 65 MB の省メモリ設計とサムネイル用サンドボックス分離でクラッシュを遮断。設定のアトミック保存と完全ローカル動作（<a href="../../PRIVACY.md">プライバシー</a>）。</td>
</tr>
</table>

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
