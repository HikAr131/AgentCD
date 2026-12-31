<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="AgentCD アイコン">

# AgentCD

**AI コーディングエージェントの使用枠を、ひと目で。**

Codex・Claude・Antigravity の使用量があとどれだけ残っていて、いつ回復するのか。<br>
Windows の通知領域や macOS のメニューバーから、アプリをひとつずつ開かずに確認できます。

[![最新リリース](https://img.shields.io/github/v/release/HikAr131/AgentCD?style=flat-square&label=release&color=5b5bd6)](https://github.com/HikAr131/AgentCD/releases/latest)
[![対応プラットフォーム](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20%C2%B7%20macOS%2011%2B-555?style=flat-square)](#ダウンロード)
[![ライセンス：MIT](https://img.shields.io/github/license/HikAr131/AgentCD?style=flat-square&color=555)](LICENSE)
[![Tauri 製](https://img.shields.io/badge/built%20with-Tauri%202-555?style=flat-square)](https://tauri.app)

[English](README.md) · [繁體中文](README.zh-TW.md) · **日本語**

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-en-dark.png">
  <img src="docs/images/hero-en-light.png" width="880" alt="AgentCD の使用枠パネル、設定ウインドウ、フローティングゲージ">
</picture>

<br>
<br>

[**Windows 版をダウンロード**](https://github.com/HikAr131/AgentCD/releases/latest) &nbsp;·&nbsp; [**macOS 版をダウンロード**](https://github.com/HikAr131/AgentCD/releases/latest)

</div>

<br>

## 特長

- **残量をまとめて確認。** トレイのアイコンをクリックすると、各利用枠の残量とリセット時刻を確認できます。概要には消費ペース、使い切る時刻の予測、1 日あたりの利用目安が表示されます。
- **フローティングゲージ。** 常に表示するか、対応する AI アプリが手前にあるときだけ表示するかを選べます。画面の端にドラッグして折りたたみ、ポインターを近づけて展開できます。
- **利用履歴。** アプリ、モデル、利用枠を指定して 7、14、30 日間の推移を確認できます。ヒートマップの日付を選ぶと、その日の消費量、欠測、リセットが表示されます。記録が十分に集まると、普段の休憩時間も予測に反映します。
- **利用実績の共有。** トレイアイコンまたはフローティングウィンドウを右クリックし、「Share Your Stats…」から日別、週別、月別、年別、全期間のいずれかを選びます。期間やアプリを切り替え、PNG 画像をコピー、保存、共有できます。利用枠の履歴がオフでも、プレビューを開くと有効なアプリの端末内に残っている利用記録を集計します。API 料金に基づく概算額は非表示にできます。単価が不明な項目がある場合は、概算できる分だけを小計として表示します。
- **タスクバーとメニューバー。** Windows では残量をタスクバーに直接表示でき、macOS ではメニューバーの項目がいちばん厳しい枠を示します。
- **通知。** アプリ、モデル、利用枠ごとに複数の残量しきい値とリセットの 5、15、30 分前の通知を設定できます。同時の通知はまとめて届きます。一時停止中の通知は再開後に届きません。
- **プライバシー重視。** 読み取るのは、各アプリがもともとコンピュータに残している記録だけ。アカウントの認証情報は読まず、ベンダーの使用量 API も呼び出さず、何も外部に送信しません。
- **システムになじむ外観。** システムのライト／ダークに追従します。画面表示は現在、英語と簡体字中国語に対応しています。
- **自動アップデート。** 更新ファイルには署名があり、Windows 版はアップデートに失敗すると自動で前のバージョンに戻ります。

## 対応エージェント

| エージェント | 数値の取得元 |
| --- | --- |
| **Codex**（CLI とデスクトップアプリ） | Codex がセッションログ `~/.codex/sessions` に書き込む `rate_limits` |
| **Claude**（デスクトップアプリ） | キャッシュされた使用量の応答、または `plan-usage-history.json` の最新の記録。後者は週間使用量のみの場合があり、リセット時刻やモデル別の上限は含まれません。その場合、週間のリセット時刻はこのコンピュータで読み取った実際のリセット時刻から週単位で推定し、記録と矛盾しないときだけ「推定」として表示します。 |
| **Claude Code**（CLI） | `~/.claude.json` の `cachedUsageUtilization` |
| **Antigravity** | `agy -p /usage --output-format json`（agy 自身のレポート。モデルは呼び出さず、使用枠も消費しません）、または起動中のアプリのローカルサーバ |

これらはいずれも他のアプリの非公開フォーマットです。形式が変わった場合、AgentCD は誤った数値ではなく「データなし」と表示します。読み取りのルールは [zoefix/agent-speed](https://github.com/zoefix/agent-speed)（MIT）の使用枠仕様に基づいています。

## ダウンロード

[Releases](https://github.com/HikAr131/AgentCD/releases/latest) から入手してください。

**Windows 10／11（x64）：** `AgentCD.exe`。インストール不要の単一ファイルです。自動アップデートできるよう、書き込み可能なフォルダ（「ドキュメント」やデスクトップなど。Program Files は不可）に置いてください。設定とログは `%APPDATA%\AgentCD` に保存されます。

- コード署名をしていないため、SmartScreen に「Windows によって PC が保護されました」と表示されることがあります。「詳細情報」→「実行」をクリックしてください。
- Microsoft Edge WebView2 Runtime が必要です（Windows 11 と最新の Windows 10 には標準で入っています）。見つからない場合は、AgentCD が Microsoft 公式のインストーラで自動的にインストールします（管理者権限の確認が一度表示されます）。

**macOS 11 以降：** `AgentCD-macOS.zip`。Apple シリコンと Intel の両方に対応した 1 つのアプリです。展開して `AgentCD.app` を「アプリケーション」フォルダに移動してください。

- Apple の公証を受けていません。初回は Control キーを押しながらアプリをクリックして「開く」を選ぶか（macOS 15 以降：一度開こうとしてから「システム設定」→「プライバシーとセキュリティ」で「このまま開く」）、`xattr -dr com.apple.quarantine /Applications/AgentCD.app` を実行してください。
- macOS 版は GitHub Actions でビルドしており、まだ実機ではテストしていません。問題があれば [Issues](https://github.com/HikAr131/AgentCD/issues) でお知らせください。

## プライバシー

**履歴の記録は初期設定でオフです。** 「一般」で有効にすると、新しい測定値から記録します。保存期間は 7、14、30 日から選べます（初期値は 30 日）。アプリ別または一括で削除できます。記録を停止しても保存期間を過ぎたデータは削除されます。データフォルダーの `history.sqlite3` は OS のユーザー権限で保護されます。アカウント情報、会話、ウィンドウのタイトルは記録しません。同じアプリでアカウントを切り替えると記録が混在することがあります。

**共有画像のデータ。** 各記録の最初の `entrypoint` から Claude Code と Claude Desktop を区別します。通常のデスクトップチャットは含みません。過去の日付は端末内の Agent Speed の日別集計を優先し、当日と欠けている日付には元の記録を使います。リクエスト数しかない場合、トークン数は「—」と表示します。端末内の Agent Speed のキャラクター画像（[ZipZipPipe](https://genderswapai.com/) 作）がなければ、提供元のロゴを表示します。キャラクターのダウンロードや再配布は行いません。

消費ペースは、使用済みの割合と期間の経過率を比較したものです。ヒートマップには確認できた増加分だけをパーセントポイントで表示します。リセット時刻が不明な場合や記録が少ない場合には、予測できないことがあります。リセット予定時刻を過ぎたら新しい測定値を待ちます。

AgentCD が読み取るのは、各アプリがもともとコンピュータに残しているものか、各アプリ自身の公式コマンドの出力だけです。アカウントの認証情報（パスワード、ログイン／リフレッシュトークン、API キー、Cookie）は読み取らず、ベンダーの使用量 API を自ら呼び出すこともなく、読み取った内容をどこにも送信しません。

ローカルでの例外がひとつだけあります。Antigravity アプリの起動中、AgentCD はそのサーバがローカルクライアント向けに書き出すセッション単位の CSRF トークンを使い、`127.0.0.1` 上のローカルサーバに使用枠の概要とプラン名を問い合わせます。このトークンはアカウントの認証情報ではなく、そのリクエストの間だけメモリに保持され、コンピュータの外に出ることはありません。

ネットワーク通信は、GitHub へのアップデート確認（下記）と、WebView2 がない場合の Microsoft インストーラのダウンロードだけです。

## アップデート

起動の約 8 秒後と、設定の「About」で「Check for Updates」をクリックしたときに、AgentCD はこのリポジトリの [`update.json`](update.json) を読み込みます。このファイルには Ed25519 署名があり、アプリに組み込まれた鍵で署名され、形式が正しく、実行中のバージョンより新しい場合にのみ採用されます。

- **Windows** では、このリポジトリの Releases から `AgentCD.exe` をダウンロードし、署名・サイズ・SHA-256 を確認したうえでファイルを置き換え、新しいバージョンを起動します。新しいバージョンが 30 秒以内に起動を報告しなければ、元のバージョンに戻して再起動します。
- **macOS** ではリリースページを開きます。ダウンロードとアプリの置き換えはご自身で行ってください。

アップデート確認で接続するのは GitHub（`raw.githubusercontent.com` と、ダウンロード用の `github.com` Releases）だけです。Windows 版はシステムのプロキシ設定に従います。

## ソースからビルド

ツールチェーン：Rust 1.98.0（`rust-toolchain.toml` で固定）、Node.js 24、npm 11。Windows では Visual Studio 2022 C++ ビルドツール、macOS では Xcode コマンドラインツールも必要です。

```sh
npm ci
npm run tauri dev       # ライブリロード付きで実行
npm run tauri build     # リリースビルド：target/release/AgentCD(.exe)
cargo test --workspace  # Rust のテスト
npm test                # フロントエンドのテスト
node --test "tools/*.test.mjs"   # リリースツールのテスト
npm run test:update     # Windows：ローカルのテストサーバでアップデートを端から端まで検証
```

`npm run dev` を使うと、サンプルデータで画面を通常のブラウザに表示できます（`?view=panel`・`orb`・`settings`、`&lang=en`、`&appearance=dark`）。上のスクリーンショットもこの方法で作成しています。

アセットの再生成（生成物はコミット済み。元データはリポジトリ外にあります）：

- アプリアイコン：`python scripts/make_icons.py <logo.png>` を実行し、続けて `npx tauri icon assets/icon/icon-macos-1024.png -o src-tauri/icons` を実行、`assets/icon/icon-windows.ico` を `src-tauri/icons/icon.ico` にコピーします。
- UI フォントのサブセット：`docs/font-rebuild.md` を参照してください。

リリース手順は [`docs/releasing.md`](docs/releasing.md) にあります。

## ライセンス

MIT © 2026 Hikari。サードパーティ製コンポーネントとそのライセンスは、アプリ内（About → Disclaimer）と `LICENSES/` に記載しています。
