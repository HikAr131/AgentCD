<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="AgentCD 圖示">

# AgentCD

**AI 程式設計助手的額度，一眼看清。**

Codex、Claude、Antigravity 的用量還剩多少、什麼時候恢復，<br>
在 Windows 通知區域或 macOS 選單列就能看到，不必逐一打開各個 App。

[![最新版本](https://img.shields.io/github/v/release/HikAr131/AgentCD?style=flat-square&label=release&color=5b5bd6)](https://github.com/HikAr131/AgentCD/releases/latest)
[![平台](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20%C2%B7%20macOS%2011%2B-555?style=flat-square)](#下載)
[![授權：MIT](https://img.shields.io/github/license/HikAr131/AgentCD?style=flat-square&color=555)](LICENSE)
[![以 Tauri 建置](https://img.shields.io/badge/built%20with-Tauri%202-555?style=flat-square)](https://tauri.app)

[English](README.md) · **繁體中文** · [日本語](README.ja.md)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-zh-dark.png">
  <img src="docs/images/hero-zh-light.png" width="880" alt="AgentCD 的額度面板、設定視窗與懸浮窗">
</picture>

<br>
<br>

[**下載 Windows 版**](https://github.com/HikAr131/AgentCD/releases/latest) &nbsp;·&nbsp; [**下載 macOS 版**](https://github.com/HikAr131/AgentCD/releases/latest)

</div>

<br>

## 功能

- **所有額度集中在一個面板。** 點通知區域圖示查看各週期的剩餘比例與重設時間。開啟總覽還能看到消耗速度、預計耗盡時間和每日建議用量。
- **懸浮窗。** 可常駐桌面，或只在對應的 AI 程式位於前景時顯示。開啟貼邊收起後，把懸浮窗拖到螢幕邊緣，指標靠近就能展開。
- **歷史趨勢。** 依來源、模型及週期切換 7、14、30 天。點選熱力圖上的日期，查看當天觀測到的新增消耗、缺口和換期。累積足夠樣本後，預測會考慮平常的休息時段。
- **分享戰績。** 在托盤圖示或懸浮窗按右鍵，從「分享战绩…」選擇日報、週報、月報、年報或生涯紀錄。可切換期間和來源，再複製、另存或分享 PNG。開啟預覽才會讀取已啟用來源留在本機的用量記錄，不必開啟額度歷史。能回看多久取決於本機仍保留的記錄。可隱藏按 API 價格估算的費用，部分記錄缺少費率時，只顯示能估算的費用小計。
- **工作列與選單列。** Windows 上可以把剩餘額度直接顯示在工作列；macOS 的選單列圖示會顯示最緊的那一項。
- **通知。** 各來源、模型和週期都能設定多級低額度提醒，以及重設前 5、15、30 分鐘的提醒。相近的通知會合併。勿擾可定時或手動結束，不補發錯過的提醒。
- **重視隱私。** 只讀取這些 App 原本就留在你電腦上的記錄；不讀帳號憑證、不呼叫廠商的用量 API、不把任何資料送出去。
- **融入你的系統。** 跟隨系統的淺色／深色外觀；介面目前提供簡體中文與英文，中文系統會顯示簡體中文。
- **自動更新。** 更新檔帶有簽章；Windows 版更新失敗時會自動換回舊版。

## 支援的助手

| 助手 | 數字從哪裡來 |
| --- | --- |
| **Codex**（CLI 與桌面 App） | Codex 寫在工作階段記錄裡的 `rate_limits`，位於 `~/.codex/sessions` |
| **Claude**（桌面 App） | 本機快取的用量回應或 `plan-usage-history.json` 的最新記錄。後者可能只有每週用量，沒有重設時間或個別模型的額度；這時每週重設時間由這台電腦讀過的真實重設時間按週推算，且要與用量記錄對得上才顯示，並標為「預計」。 |
| **Claude Code**（CLI） | `~/.claude.json` 裡的 `cachedUsageUtilization` |
| **Antigravity** | `agy -p /usage --output-format json`（agy 自己的報告，不呼叫模型、不消耗額度），或正在執行的 App 的本機伺服器 |

這些都是其他 App 的私有格式。格式一旦改變，AgentCD 會顯示「沒有資料」，絕不顯示錯誤的數字。讀取規則參考 [zoefix/agent-speed](https://github.com/zoefix/agent-speed)（MIT）的額度規格。

## 下載

請到 [Releases](https://github.com/HikAr131/AgentCD/releases/latest) 下載。

**Windows 10／11（64 位元）：** `AgentCD.exe`，單一檔案，免安裝。請放在你有寫入權限的資料夾（例如「文件」或桌面，不要放進 Program Files），它才能自動更新；設定與記錄檔存放在 `%APPDATA%\AgentCD`。

- 沒有程式碼簽章，第一次打開時 SmartScreen 可能顯示「Windows 已保護您的電腦」，請按「其他資訊」→「仍要執行」。
- 需要 Microsoft Edge WebView2 Runtime（Windows 11 與已更新的 Windows 10 都已內建）。缺少時，AgentCD 會用微軟官方的安裝程式自動裝好（Windows 會要求一次系統管理員權限）。

**macOS 11 或以上：** `AgentCD-macOS.zip`，同時支援 Apple 晶片與 Intel。解壓縮後把 `AgentCD.app` 移到「應用程式」檔案夾。

- 未經 Apple 公證。第一次打開時，按住 Control 鍵並按一下 App，選擇「打開」（macOS 15 以上：先嘗試打開一次，再到「系統設定」→「隱私權與安全性」按「強制打開」），或執行 `xattr -dr com.apple.quarantine /Applications/AgentCD.app`。
- macOS 版由 GitHub Actions 編譯，尚未在實機上測試。遇到問題請到 [Issues](https://github.com/HikAr131/AgentCD/issues) 回報。

## 隱私權

**本機歷史預設關閉。** 在「通用」開啟後才開始記錄新讀數。可保留 7、14 或 30 天，預設 30 天，也可清除單一來源或全部。關閉後停止記錄，已有資料仍會到期清理。資料夾中的 `history.sqlite3` 由作業系統的使用者權限保護，不記錄帳號、對話或視窗標題。同一台電腦切換帳號，可能會混合相同來源的讀數。

**戰績資料來源。** 依每份記錄的首個 `entrypoint` 區分 Claude Code 與 Claude Desktop。一般桌面聊天不在這些記錄裡。往期優先採用本機 Agent Speed 已存的每日統計，今天和缺少的日期使用原始記錄。只有請求次數時，Token 顯示「—」。分享圖會使用本機已安裝的 Agent Speed 角色預覽（繪師 [ZipZipPipe](https://genderswapai.com/)），沒有時顯示廠商 Logo。AgentCD 不會下載或散布角色包。

消耗倍率會比較已用比例與週期已過的比例。熱力圖以百分點顯示觀測到的新增消耗，跳過缺口、換期和無法確認的區間。缺少重設時間或樣本不足時，部分估算無法提供。到達重設時刻後會等待新讀數。

AgentCD 只讀取這些 App 原本就留在你電腦上的記錄，或執行它們自己的官方指令。它不讀取帳號憑證（密碼、登入或重新整理權杖、API 金鑰、Cookie），不自行呼叫廠商的用量 API，讀到的內容也不會傳送到任何地方。

唯一的本機例外：Antigravity 開著時，AgentCD 會使用該伺服器寫給本機程式的工作階段 CSRF 權杖，向它在 `127.0.0.1` 的本機伺服器查詢額度摘要與方案名稱。這個權杖不是帳號憑證，只在那一次請求中保存在記憶體裡，不會離開你的電腦。

它唯一的網路連線是向 GitHub 檢查更新（見下方），以及缺少 WebView2 時微軟安裝程式的下載。

## 更新

啟動約八秒後，以及你在「關於」裡按「檢查更新」時，AgentCD 會讀取本倉庫的 [`update.json`](update.json)。這個檔案帶有 Ed25519 簽章；只有由 App 內建金鑰簽署、格式正確且比目前版本新的，才會被採用。

- **Windows** 會從本倉庫的 Releases 下載 `AgentCD.exe`，核對簽章、大小與 SHA-256 後替換檔案並啟動新版。新版若在 30 秒內沒有回報啟動成功，就會換回舊版並重新啟動。
- **macOS** 會打開版本頁面，由你自行下載並替換 App。

檢查更新只會連線到 GitHub（`raw.githubusercontent.com`，以及下載用的 `github.com` Releases）。Windows 版會依照系統的 Proxy 設定連線。

## 從原始碼建置

工具鏈：Rust 1.98.0（固定於 `rust-toolchain.toml`）、Node.js 24、npm 11。Windows 另需 Visual Studio 2022 C++ 建置工具；macOS 需要 Xcode 命令列工具。

```sh
npm ci
npm run tauri dev       # 開發模式，即時重新載入
npm run tauri build     # 正式建置：target/release/AgentCD(.exe)
cargo test --workspace  # Rust 測試
npm test                # 前端測試
node --test "tools/*.test.mjs"   # 發版工具測試
npm run test:update     # Windows：以本機測試伺服器端對端驗證更新流程
```

`npm run dev` 會在一般瀏覽器裡用範例資料打開介面（`?view=panel`、`orb` 或 `settings`；`&lang=en`、`&appearance=dark`），上方的截圖就是這樣產生的。

重新產生素材（產物已提交；原始檔不在倉庫裡）：

- App 圖示：`python scripts/make_icons.py <logo.png>`，再執行 `npx tauri icon assets/icon/icon-macos-1024.png -o src-tauri/icons`，並把 `assets/icon/icon-windows.ico` 複製到 `src-tauri/icons/icon.ico`。
- 介面字型子集：見 `docs/font-rebuild.md`。

發版步驟見 [`docs/releasing.md`](docs/releasing.md)。

## 授權

MIT © 2026 Hikari。第三方元件與其授權列在 App 內（「關於」→「免責聲明」）以及 `LICENSES/` 資料夾。
