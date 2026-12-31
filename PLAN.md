# AgentCD 計畫

> 本次升級建議由 Codex xhigh 執行，因為時間判讀、資料保留與通知須跨 Rust、Tauri、Vue 驗證。
> 通用方案：作者所有小工具共用的方案（不在本倉庫）。本檔與它衝突處都列在「偏離通用方案」，其餘照它。
> 寫於 2026-11-27。

## 0.0.3 升級規格

兩份原型獨立完成後，使用者選定 **A 版（Codex）**。正式介面沿用 A 的快速面板、側欄、分段圓環與分頁分析。B 版保留在本機供查閱。

- [12 項功能、資料架構與相容規格](docs/upgrade-plan.md) · [七個參考專案與授權](docs/upgrade-references.md) · [案例與驗收清單](docs/upgrade-acceptance.md)
- 以 `b2b7c0f` 的 Claude 修正為起點。已決定內嵌 SQLite，由使用者主動開啟本機歷史，預設保留 30 天。已到重設時刻但沒有新讀數時顯示「等待更新」，緊湊位置顯示「—」。
- 額度總覽提供均勻進度、倍率和重設前預算。歷史趨勢與熱力圖共用來源、模型、週期和 7／14／30 天範圍。使用習慣按鐘點彙整觀測覆蓋，資料足夠才修正預計耗盡時間。
- 通知依全域、來源、模型與週期逐欄繼承。多級低額度、重設前 5／15／30 分鐘及實際恢復可分開設定。三秒內合併，支援定時或手動結束勿擾，不追發。
- 全部歷史留在本機，啟動後只接收新觀測。啟用、重新啟用、清除及保留期限的具體行為見升級規格第 4 節。診斷只含允許的狀態欄位。

## 分享戰績

- 從托盤、懸浮窗的「分享战绩…」子選單選日報、週報、月報、年報或生涯紀錄。快速面板、額度總覽及歷史趨勢也有入口。沿用設定視窗的對話框，可切換期間和來源、換稱號、隱藏費用，並複製、另存或交給系統分享。週起始日依地區設定，生涯自首筆可用記錄到今天。
- 使用者開啟預覽才讀取已啟用來源的本機用量。Codex 讀取工作階段與封存的 JSONL（含 zstd），Claude Code 讀取 projects 下的 JSONL，Antigravity 以唯讀模式讀取對話資料庫的用量欄位。讀不到或有尚未合併的 WAL 時提示可能不完整。不寫回來源，不呼叫廠商 API，不依賴或擴充自選的額度歷史資料庫。關閉預覽即取消尚未完成的讀取。
- Claude Code 與 Claude Desktop 共用額度開關和去重範圍。戰績依每份記錄第一個頂層 `entrypoint` 分列，以 `claude-desktop` 起頭的歸 Desktop，其餘含無標記的歸 Code。一般桌面聊天不在這類用量檔內。
- 0.0.6 起，Agent Speed 已留在本機的 `history.sqlite` 只讀取啟用來源的每日用量和模型統計。按來源及日期整組使用，不疊加原始記錄。今天、缺少的日期，以及只有請求數但原始檔有 Token 的日期，用原始檔補足。沒有可用 Token 時顯示「—」。不讀帳號、主機、路徑或專案資料表，不建立備份或副本。
- Rust 於本機依回應識別去重，按本地日期、來源、已知模型彙總。未識別的模型不顯示原字串。0.0.7 起依 Agent Speed 的方式加總可核對的金額，缺價請求不抵銷其他金額。未定價或缺少 Token 時標示「API 等值小计」，沒有正金額的項目不列金額。費用開關只控制顯示，與是否有缺價記錄無關。金額取自歷史的 API 估值或內建美元費率，與訂閱帳單無關。平均速度只採計有可用起訖時間的輸出。
- 依 [agent-speed 的 SHARE 規格](https://github.com/zoefix/agent-speed/blob/93a5481d4d847afc45c952e21e8a576588eb25c4/spec/SHARE.md)及 METRICS 製作。取自同一版的 prices v21 與中英文稱號節選依 MIT 授權列入聲明。預覽與匯出共用 1080 × 1350 畫布。依已知 API 等值最高的來源選 MVP，同額按 Token 用量。按模型廠商加總已知金額選擇右側角色，同額按輸出量，無可辨識模型時依 MVP 來源。只讀本機已安裝的 Agent Speed 角色包（Claude、GPT、Gemini）的靜態預覽，無法使用時顯示廠商 Logo。角色圖不下載、不入庫、不隨程式散布。保留 AgentCD 頁尾，只有使用者主動選擇分享對象才會送出。

## 1. 目標

一個常駐托盤的小工具，讓使用者**不用點開三個軟體**就看得到 Codex、Claude、Antigravity（agy）三家的剩餘額度與重置時間：

- 托盤圖示一眼看出最吃緊的那一家；滑過有三家摘要。
- 點托盤彈出面板：每家每個額度視窗（5 小時、每週、單一模型每週）的剩餘百分比與重置倒數。
- 桌面懸浮小膠囊（可關）：三個額度環常駐，不用點。
- 額度恢復（只提醒用掉一半以上的視窗，免得每次重置都打擾）、額度快用完時發系統通知。

形式參考使用者參與開發的 [zoefix/agent-speed](https://github.com/zoefix/agent-speed)（MIT）：懸浮窗 + 托盤 / 選單列 + 面板 + 設定窗。讀額度的規則借它的 `spec/QUOTAS.md`（第 1–9 節），本專案只做「額度」這一件事。

## 2. 已知事實（2026-11-27 在本機實測）

| 來源 | 讀法 | 本機實測 |
|---|---|---|
| Codex（CLI 與桌面版共用 `~/.codex`） | `~/.codex/sessions/**/rollout-*.jsonl`（與 `archived_sessions`）裡 `event_msg` / `token_count` 行的 `payload.rate_limits` | 讀到：`limit_id=codex`，`primary` 每週 60%、`resets_at` 1796108434，`plan_type=prolite`，沒有 5 小時視窗 |
| Claude 桌面版（Microsoft Store 版也寫在 `%APPDATA%\Claude`） | 桌面版自己快取的 `https://claude.ai/api/organizations/<uuid>/usage` 回應。**Windows 是 Chromium blockfile 快取**（`Cache_Data\index`、`data_0..3`、`f_xxxxxx`），macOS / Linux 是 simple cache（`<16 hex>_0`） | blockfile 解析讀到 4 筆，最新一筆 `Date` 13:55 GMT：每週 17%、Fable 每週 0%，重置 2026-12-03T21:00Z，沒有 5 小時視窗；body 是 zstd |
| Claude Code CLI | `~/.claude.json` 的 `cachedUsageUtilization`（Claude Code 自己快取的同一份 usage 回應） | 檔案在，但這台的值停在 2026-09-25（使用者平常用桌面版的 Code 分頁，它不寫這份），只能當格式樣本 |
| Antigravity | `agy -p /usage --output-format json`（agy 自己的用量報告，不開回合、不耗額度） | agy 1.5.18，8.4 秒，`num_turns 0`、`total_tokens 0`；Gemini 每週剩 17.8%、5 小時剩 12.2%；Claude/GPT 每週剩 50%、5 小時 `reset_time` 1970（未開始） |
| Antigravity（桌面版 / IDE 在跑時） | `~/.gemini/antigravity/daemon/hub_*.json`、`ls_*.json` 的 `pid`、`httpPort`、`csrfToken` → loopback `RetrieveUserQuotaSummary`；方案名稱另問 `GetUserStatus`，只取 `userStatus.userTier.name` | 2026-11-27 實測（IDE 開著）：摘要回 `groups`；`GetUserStatus` 的 `userTier` 為 `{"id":"g1-pro-tier","name":"Google AI Pro"}`。agy 的 `/usage`、`/credits` 都不帶方案，所以 IDE 沒開過時不顯示方案 |

不做的路（理由）：
- **不讀任何憑證、不打廠商用量 API**：Anthropic 不允許第三方「收集、儲存或轉介 Claude.ai 憑證或 session token」（agent-speed QUOTAS 第 1 節同一判斷）；Claude 的 `api/oauth/usage` 因此不用。Codex 的 `chatgpt.com/backend-api/wham/usage` 本機實測可用，但要讀 `auth.json` 的 token，且刷新 token 會讓官方 App 被登出；Codex 每用一次就會寫新的 rate_limits，本機記錄已夠用，與 agent-speed 的選擇一致。
- **不改 Claude Code 的 `settings.json`**（agent-speed 的 status line 橋接）：v1 不做，桌面版快取已涵蓋同一帳號；之後有只用 CLI 的使用者再議。
- **不讀 Gemini App（桌面版）的額度**：Windows 桌面版（1.21.1，程式在 `%LOCALAPPDATA%\Google\Gemini`，資料在 `%APPDATA%\Gemini`）是包 `gemini.google.com` 的 Electron 殼。2026-11-28 本機實測：HTTP 快取只有靜態資源、Local Storage 只有統計用的鍵、沒有 IndexedDB 與 Service Worker、`logs\gemini.log` 沒有用量。額度只在 `gemini.google.com/usage`，要帶登入 cookie 向 Google 要，違反第一條；使用者 2026-11-28 選「先不做」。Antigravity 的「Gemini」群組是 Antigravity 自己的額度，不是 Gemini App 的。

## 3. 決策表

| 項目 | 決定 | 理由 / 誰定的 |
|---|---|---|
| 顯示名 / 內部名 | AgentCD / AgentCD | 使用者與 Gemini 討論定名 |
| 平台與授權 | Windows + macOS，MIT 開源 | 使用者 2026-11-27 選定 |
| 框架 | Rust + Tauri 2 + Vue 3 + TypeScript | 使用者偏好；一份程式碼出兩個平台；本機能完整建置 Windows，macOS 靠 CI |
| 形式 | 托盤 / 選單列 + 面板 + 懸浮膠囊 + 設定窗 | 使用者指定參考 agent-speed 的形式 |
| 字型 | 資源圓體 Medium（OFL），子集化 woff2 隨包 | 使用者 2026-11-27 選定 |
| 管理員權限 | 平常 `asInvoker`；缺 WebView2 時才以 UAC 自我提權補裝 | 使用者 2026-11-27 選定 |
| 強調色 | logo 的靛藍，深淺兩套各取一值（見第 6 節） | 通用方案 3.4 |
| 介面語言 | 簡體中文（預設）＋ English，可選跟隨系統 | 開源給海外使用者；繁中之後再加 |
| 顯示「剩餘」還是「已用」 | 剩餘（百分比與條都是剩多少） | 使用者問的是「還有多少額度」；agy 本身也報剩餘 |
| 外部審查 | 做完 codex 冷讀一輪 | 使用者 2026-11-27 選「只冷讀」 |
| Gemini 找洞 | 不叫 | 使用者 2026-11-27 選「這次不用」 |
| 關於頁內容 | 頂部一張卡：AgentCD 與版本、`HikAr131/AgentCD`（「如果覺得好用，歡迎在 GitHub 上給個 Star。」）、「提建議與反饋」（GitHub Issues）；其下日誌與診斷、作者三個平台（抖音、B站、小紅書；不用通用方案的標題「免費公開分享」與「這個軟件免費給大家使用」，只留一句「如有建議或反饋，歡迎通過以下平台或者到 GitHub Issues 告訴我。」）、免責聲明；**不放「請我喝杯咖啡」與其他產品的下載入口**；GitHub 圖示用使用者指定的 Fontisto 圖示（MIT） | 使用者 2026-11-27 定：這是要上傳 GitHub 的開源專案，要能去 GitHub 提建議、引導給 Star（參考 cc-haha 的關於頁） |
| 首發形態 | 單個 `AgentCD.exe` 免安裝（Windows）＋ `AgentCD-macOS.zip`（GitHub Actions 編 universal .app，未經實機測試、未公證）；自動更新這版就做（見 4.4）；只連 GitHub，不加 jsDelivr | 使用者 2026-11-27 選定 |
| exe 詳細資料 | 檔案描述「AI 编程助手额度监控」、產品名稱 `AgentCD`、著作權 `Hikari`、版本 `0.0.1` | 使用者 2026-11-27 逐欄確認 |
| 首發審查 | codex 冷讀 ＋ 找反證一輪，不叫 Gemini | 使用者 2026-11-27 選定 |
| 公開方式 | `HikAr131/AgentCD` 公開（MIT），從單一初始提交開始；公開前的開發歷史改名為私有 `HikAr131/AgentCD-history` 保存，不再更新 | 使用者 2026-11-27 選「乾淨重來」：舊歷史裡有已刪掉的收款海報與其他產品圖示，不能公開 |

### 偏離通用方案（都寫理由）

- **開源、兩個平台**：源碼公開在 `HikAr131/AgentCD`（2026-11-27 起，見決策表「公開方式」），不另建 `-release` 發布倉庫；對公開倉庫的推送、發版逐次問。
- **主視窗**採圖表檔 1200 × 800，最小 960 × 600，可調大小。初次依工作區收縮並置中，後續回復上次視窗位置，顯示器變更時保持可操作。
- **面板與懸浮膠囊不套四檔尺寸**：它們是浮層（托盤彈出面板、桌面小組件），寬度固定 360 / 依內容，高度隨內容。
- **自動更新、安裝形態（單 exe 還是安裝包）、公開發布倉庫**：第 4 階段發版前再問使用者（Windows 系統通知的歸屬、Tauri updater 都受安裝形態影響）。

## 4. 架構

```
AgentCD/
├─ Cargo.toml                 workspace：crates/agentcd-core、src-tauri
├─ crates/agentcd-core/       純邏輯，不依賴 Tauri；全部讀取器與解析、單元測試與樣本
│  └─ src/{model,paths,process,codex,claude_desktop/{blockfile,simple_cache,body,history},claude_code,antigravity/{report,server}}.rs
├─ src-tauri/                 外殼：托盤、三種窗口、排程、設定、通知、開機自啟、單實例、日誌、診斷、外鏈白名單、WebView2 補裝
├─ src/                       Vue 3 介面：一個 index.html，依窗口 label 渲染 panel / orb / settings
├─ scripts/                   圖示生成、字型子集化；第三方許可清單的收集腳本排在 P4（首發前必做）
└─ docs/                      字型來源、第三方組件
```

資料目錄：Windows `%APPDATA%\AgentCD\`，macOS `~/Library/Application Support/AgentCD/`（`settings.json`、`logs/`）。exe 所在目錄不寫檔。

### 4.1 核心模型（`agentcd-core`）

```rust
enum SourceId { Codex, Claude, Antigravity }
enum WindowKind { FiveHour, SevenDay, ModelWeek, Other }
enum Origin { CodexRollout, ClaudeDesktopCache, ClaudeCodeCache, AgyReport, AgyServer }
struct QuotaWindow { kind, name: Option<String>, minutes: Option<u32>, used_percent: f64, resets_at_ms: Option<i64> }
struct Snapshot { source, origin, observed_ms: i64, plan: Option<String>, windows: Vec<QuotaWindow> }
```

規則照 agent-speed QUOTAS 第 2–5、9.1、9.4 節，摘要如下（細節以它為準，本專案的差異寫在這裡）：

- **視窗種類**：分鐘 290–310 → `FiveHour`；10000–10160 → `SevenDay`；具名的每週 → `ModelWeek`（如 `Fable`）；其餘 `Other`。agy 的群組名當 `name`（`Gemini`、`Claude/GPT`），種類照 bucket 的 `window`。
- **排序**：沒名字的按長度（短的先），再按廠商順序列具名群組。
- **重置已過**　舊讀數顯示「等待更新」或「—」。不推算剩餘 100%，不以時間經過當成重設證據。
- **agy 的 `reset_time` 是 1970 / 0**：代表這個視窗還沒開始，剩餘照報（通常 1），重置時間為空。
- **Codex**：只認 `limit_id` 為 `codex`、null 或缺；`primary` / `secondary` 需 `used_percent` 是數字且 `window_minutes > 0`；重置取 `resets_at`（epoch 秒），否則 `resets_in_seconds` + 行時間；`observed_ms` 是行時間；在 `sessions` 與 `archived_sessions` 裡按修改時間從新到舊找，每檔只讀尾端 512 KiB、由後往前找第一筆可用的；`plan_type` 原樣當方案（介面再美化）。
- **Claude 桌面版快取**：
  - blockfile（Windows）：掃 `data_1` 的 256 位元組 entry（`key_len` 在 +32、key 在 +96、`data_size[4]` 在 +40、`data_addr[4]` 在 +56），key 的最後一段 URL 必須符合 `https://claude.ai/api/organizations/<uuid>/usage(?…)?`；stream 0 取 `HTTP/1.1 200` 起的 NUL 分隔標頭，stream 1 是 body。CacheAddr：bit31 已初始化、bit28–30 檔案類型（0 外部 `f_%06x`、2/3/4 為 256/1K/4K 區塊檔）、bit16–23 檔號、bit0–15 起始區塊；區塊偏移 = 8192 + 起始 × 區塊大小。
  - simple cache（macOS）：照 agent-speed QUOTAS 4.2。
  - 2026-12 補充：本機 Windows 桌面版改用 SQLCacheWal3，執行時會獨佔資料庫。另讀 Claude 資料夾的 `plan-usage-history.json`（v2，最多 1 MiB），只取 `samples` 的毫秒時間 `t`、已用百分比 `u.fh`（5 小時）、`u.sd`（每週）。排除未來時間後選最新樣本，百分比須在 0–100。沒有提供的視窗與重設時間留空（每週重設另見下方「Claude 每週重設的推算」）。與 HTTP 快取比較後使用較新的一整份，時間相同優先用完整回應。
  - body：`content-encoding` 支援 zstd、gzip、br、identity；JSON ≤ 1 MiB；`five_hour` / `seven_day` 的 `utilization` 與 `resets_at`；`limits[]` 裡 `weekly_scoped` 帶 `scope.model.display_name` 的 → `ModelWeek`；`seven_day_opus` / `seven_day_sonnet` 補名稱沒出現過的。`observed_ms` 取 `Date` 標頭。多筆取 `Date` 最新的。
- **Claude Code 快取**：`$CLAUDE_CONFIG_DIR/.claude.json`，否則 `~/.claude.json`，只讀 `cachedUsageUtilization`（`fetchedAtMs` 是 2000–2100 年的時間、`utilization` 是物件），body 規則同上；檔案 > 64 MiB 不讀。
- **Claude 兩路合併成一家**：每次輪詢先排除已經過一整個額度週期的讀數（5 小時或 7 天），避免用多週前的記錄顯示滿額。兩路都有時取較新的整份讀數。HTTP 日期只精確到秒，同一秒內優先保留含重設時間和較多額度視窗的完整記錄。介面註明來源。
- **Claude 每週重設的推算**（2026-12-18 使用者選定；`claude_desktop/cadence.rs`）：本機桌面版開著時獨佔 SQL 快取，用量記錄又只有「每週已用 %」，重設時間一直讀不到。帳號整體的每週額度每週同一時刻重設，所以：
  - 錨：最近一次真實讀到的每週 `resets_at`，來自桌面版 HTTP 快取的任一筆（讀到過就留在記憶體）或 Claude Code 快取（不論多舊）。只用組織相符者裡最新的一個；它被用量記錄否定時不退回較舊的錨（兩者可能指向不同的每週時刻）。
  - 錨的重設還在讀數之後：照用，算真實值；但錨讀到之後每週用量若下降、又不是錨那一週開始造成的，就不用。
  - 錨已過：每 7 天往後推到讀數之後的第一個時刻，標為推算（`resetEstimated`）。只在桌面版用量記錄同意時才給：錨那一週開始以後，每次用量下降都要落在推算時刻上（容許樣本晚寫 20 分鐘）；相隔 ≤ 2 小時、之前已用 ≥ 10% 的兩筆樣本跨過推算時刻卻沒下降就不給；錨自己那次重設之後的第一週靠錨本身即可，再往後要至少一次下降發生在相隔 ≤ 24 小時的兩筆樣本之間。
  - 組織：桌面版樣本的 `org`、快取網址裡的組織、Claude Code 的 `oauthAccount.organizationUuid` 只在記憶體裡雜湊後比對，兩邊都有且不同就不用；讀數本身（用量記錄或快取回應）的組織和用量記錄不同時，那份記錄不算佐證；`org` 不是非空字串的樣本不進核對。不存、不顯示、不寫日誌。
  - 範圍：只有帳號整體的每週額度；5 小時與單一模型的每週不推算。從沒讀過真實重設時間的電腦照舊顯示「未提供重置时间」。
  - 介面：完整句子標「预计」（英文加 `(est.)`）：額度列、分析頁、懸浮窗說明、通知；緊湊讀數（懸浮窗圓環下方、工作列、托盤提示）不加標記。本機歷史照常記下這個重設時間（不帶推算標記），預測與週期判斷才接得上。
- **agy 報告**：執行檔依序找 `%LOCALAPPDATA%\agy\bin\agy.exe`（本機實測位置）、`~/.local/bin/agy(.exe)`、PATH 上的 `agy`；先跑 `agy --version`（3 秒、≥ 1.1.11 才繼續，舊版會把斜線命令當提示詞送出、會花額度）；再跑 `agy -p /usage --output-format json --print-timeout 90s`：工作目錄是新建的私有暫存資料夾（跑完刪）、`AGY_CLI_DISABLE_AUTO_UPDATE=true`、標準輸入接空裝置、標準錯誤丟棄、標準輸出上限 1 MiB、100 秒逾時；Windows 用 Job Object 確保子孫行程一起結束，暫存資料夾放擋開瀏覽器的 `open.cmd`、`xdg-open.cmd`（`@exit /b 1`）並設 `BROWSER`；macOS 放 `open`、`xdg-open`（`exit 1`）。輸出要 `status == "SUCCESS"`、`command.name == "usage"`、`command.data.groups[].buckets[]`。
- **agy 本機伺服器**：daemon 檔的 `pid` 還活著才用；`POST http://127.0.0.1:<httpPort>/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary`，標頭 `Connect-Protocol-Version: 1`、`Content-Type: application/json`、`X-Codeium-Csrf-Token`，body `{"forceRefresh":true}`，2 秒逾時，只連 127.0.0.1、不跟隨轉址。有伺服器就不跑報告。
- **行程偵測**（只看名稱與路徑，不讀環境變數或記憶體）：`codex`（含桌面版 `Codex.exe` / `Codex.app`）、`claude`、`agy` / `language_server*`（路徑含 antigravity）；自己啟動的 agy 不算。

### 4.2 排程（外殼）

| 來源 | 何時讀 |
|---|---|
| Codex | 每 30 秒看最新幾個 rollout 檔的修改時間，有變才解析 |
| Claude 桌面版 | 每 60 秒檢查 HTTP 快取和 `plan-usage-history.json` 的變化；有變才重掃（記住上次命中的區塊，先看它們）；至少每 10 分鐘全掃一次 |
| Claude Code | 每 60 秒看 `.claude.json` 修改時間 |
| agy | 啟動時一次；之後只在「有 agy / Antigravity 行程在跑」時每 5 分鐘一次、面板打開且上次超過 2 分鐘時一次、某個視窗的重置時間剛過時一次、都沒有時每 3 小時保底一次；失敗後等 15 分鐘；同時只跑一個（`src-tauri/src/app/agy_schedule.rs`） |

手動「重新整理」：Codex / Claude 立即重讀；agy 立即重新查詢本機伺服器。需改用 `/usage` 時，兩次執行間隔至少 30 秒。

### 4.3 前後端契約（JSON 一律 camelCase）

```ts
type SourceId = 'codex' | 'claude' | 'antigravity';
type WindowKind = 'fiveHour' | 'sevenDay' | 'modelWeek' | 'other';
interface QuotaWindow { kind: WindowKind; name: string | null; minutes: number | null; usedPercent: number; resetsAtMs: number | null }
interface SourceState {
  id: SourceId;
  enabled: boolean;
  status: 'ok' | 'loading' | 'notInstalled' | 'noData' | 'error';
  running: boolean;
  refreshing: boolean;
  plan: string | null;            // 已美化：Codex `prolite`→'Pro 5x'；Claude `claude_max`＋`organizationRateLimitTier` 的 `default_claude_max_20x`→'Ultra'（2026-10 由 Max 20x 改名）、其餘 'Max'；Antigravity 照本機伺服器 `userTier.name` 原樣（'Google AI Pro'），只在 IDE 開著時問得到，本次執行期間記住最後一次；沒有就 null
  origin: 'codexRollout' | 'claudeDesktopCache' | 'claudeCodeCache' | 'agyReport' | 'agyServer' | null;
  observedMs: number | null;
  error: { kind: 'app' | 'environment' | 'unknown'; code: string } | null;
  windows: QuotaWindow[];         // 已排序；重置已過的由前端依 now 判斷
}
interface AppState { sources: SourceState[]; updatedMs: number }   // 順序固定 codex、claude、antigravity
interface Settings {
  schemaVersion: 2;
  appearance: 'system' | 'light' | 'dark';
  language: 'system' | 'zh-CN' | 'en';
  launchAtLogin: boolean;
  orbVisible: boolean;
  taskbarVisible: boolean;        // Windows 工作列讀數
  resetStyle: 'weekday' | 'date';   // 一天以外的重置時間寫法
  sources: Record<SourceId, boolean>;
  orbMode: 'always' | 'foreground';
  edgeAutoHide: boolean;
  historyEnabled: boolean;
  historyDays: 7 | 14 | 30;
  alerts: AlertSettings;
  pause: AlertPause;
  lowThreshold: 10 | 20 | 30;     // Display only
}
```

命令（Tauri `invoke`）：`state_get`、`refresh(source?)`、`settings_get`、`settings_patch(patch)`、`window_show(target: 'panel'|'settings', page?: 'overview'|'history'|'habits'|'notifications'|'general'|'sources'|'about')`、`panel_hide`、`panel_fit(height)`、`orb_fit(width,height)`、`orb_menu`、`external_open(id)`、`logs_open`、`diagnostics_save(note)`、`diagnostics_reveal`、`data_reset`、`app_info`、`app_quit`。
新增命令與事件見 [升級規格第 8 節](docs/upgrade-plan.md#8-設定與前後端契約)。主視窗可用 `insights_get`、`history_query`、`history_clear` 及 `agentcd://history-changed`。懸浮窗專用 `orb_interaction`、`agentcd://orb`。

事件：`agentcd://state`（`AppState`）、`agentcd://settings`（`Settings`）、`agentcd://navigate`（`{ page }`）、`agentcd://panel-shown`。
外鏈白名單 id：`douyin`、`bilibili`、`xiaohongshu`、`issues`（`https://github.com/HikAr131/AgentCD/issues`）、`repo`、`agent-speed`（其他產品的 id 隨決策表拿掉）。

### 4.4 自動更新（P4；使用者 2026-11-27 定「這版就做」「只連 GitHub」）

照通用方案第 5 節；實作以作者另一個工具 Reforge（Tauri + Vue 單 exe，已發到 0.1.7；不在本倉庫）的 `src-tauri/src/updater/`、`tools/` 為藍本，**清單格式、簽名方式、payload 欄位名與它完全一致**（`manifest.rs`、`tools/release.mjs`）。

- **兩檔**：Windows 單 exe 走 B 檔（下載 → 驗簽 → 核大小與 SHA-256 → 改名替換 → 等新版就緒 → 舊版退出；失敗自動換回）；macOS 是 .app 走 A 檔（同一份清單驗簽後只打開發布頁）。
- **地址**：清單 `https://raw.githubusercontent.com/HikAr131/AgentCD/main/update.json`（倉庫根目錄的 `update.json`，每次發版最後才推）；發布頁 `https://github.com/HikAr131/AgentCD/releases/latest`；下載只認 `https://github.com/HikAr131/AgentCD/releases/download/…` 及其轉到 `release-assets` / `objects` / `github-releases.githubusercontent.com` 的跳轉。附件名固定：`AgentCD.exe`（Windows x64）、`AgentCD-macOS.zip`（universal .app）。不加 jsDelivr。
- **金鑰**：`src-tauri/update-keys-public.json` 內建 `f1`（主）、`f2`（備用，私鑰由使用者離線保管）；私鑰只在 `.update-keys/`。開發版才有測試鑰 `t1`（`src-tauri/src/app/updater/test-key-public.json`）與 `--update-manifest-url <127.0.0.1 位址>`；正式版不含兩者，`tools/release.mjs` 掃產物釘住。產生金鑰：`node tools/update-keygen.mjs --production | --test`（不覆寫、不輪換）。
- **聯網**：Windows 用 WinHTTP（`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`，跟隨系統代理）；macOS 用系統的 `/usr/bin/curl`（只許 https、限跳轉與大小、有逾時）。介面 CSP 照舊禁一切外部請求。
- **何時查**：每次啟動、設定好約 8 秒後在背景查一次（失敗一律靜默）；關於頁「检查更新」手動查（失敗把原因寫在狀態列）。清單壞、驗簽不過、版本不比目前高，都絕不當成有新版本。
- **提醒**：自動查到新版本且 `promptedVersion` 不是它 → 先記 `promptedVersion` 再打開更新視窗；同一版本不再自動彈，更高版本會再彈；手動查到照常彈。之後關於頁狀態列常顯「有新版本 v{新}」，側欄「关于」帶強調色小圓點。文案與版式照通用方案 5.1 與參考頁 `update-prompt.html`。
- **替換（Windows）**：照通用方案 5.3 與 Reforge `transaction.rs`：下載到 `%APPDATA%\AgentCD\updates\`；`<主名>.new.exe` → 執行中的改名 `<主名>.old.exe` → 新檔改回原名；交棒前舊版收起工作列讀數、托盤與視窗，在主執行緒呼叫 `tauri_plugin_single_instance::destroy` 放掉單實例鎖，再以 `--after-update <舊 pid>` 拉起新版，等命名事件就緒訊號最多 30 秒：收到就退出；逾時就結束新版、換回舊檔、以 `--update-failed` 重新拉起舊版。新版在設定完成（托盤與讀取器都起來）後發就緒訊號，舊版退出後刪 `.old.exe`，並發通知「AgentCD 已更新到 v{新}」；`--update-failed` 啟動時發「更新没成功，已恢复旧版」。啟動自癒：自己叫 `X.new.exe` / `X.old.exe` 而 `X.exe` 不在，就改回 `X.exe`。主名取執行中的檔名，不寫死。

```ts
type UpdateState = 'idle' | 'checking' | 'upToDate' | 'available' | 'downloading' | 'installing' | 'error';
type UpdateError = 'network' | 'manifest' | 'signature' | 'download' | 'verify' | 'replace' | 'busy' | 'unknown';
interface UpdateStatus {
  state: UpdateState;
  current: string;                // 執行中的版本，'0.0.1'
  version: string | null;         // 查到的新版本；available 之後的 downloading / installing / error 都保留
  notes: string[];                // payload 的 notes 按行切開、去空行
  mode: 'install' | 'download';   // Windows 自己替換；macOS 打開發布頁
  error: UpdateError | null;      // 只在手動檢查或安裝失敗時有；自動檢查失敗為 null
  cancelled: boolean;             // 上一次下載是使用者取消的（state 回到 available）
}
```

命令：`update_status()`、`update_check()`（手動，async）、`update_install()`（async；Windows 成功時本行程直接退出，失敗或取消回傳狀態；macOS 打開發布頁後回傳）、`update_cancel(): boolean`、`update_fit(height)`（更新視窗依內容調高）、`window_show(target: 'update')`。事件：`agentcd://update`（`UpdateStatus`）。`Settings` 加唯讀欄位 `promptedVersion: string | null`（不接受 patch）。
更新視窗：label `update`、`index.html?view=update`、無邊框自繪、不可縮放、置於主螢幕工作區正中、出現在工作列；關閉或 Esc 等於「稍后再说」，進行中不響應 Esc。
自動彈出的更新視窗不搶焦點（`windows::show_update(app, false)`）：從背景要焦點會被 Windows 拒絕（工作列按鈕閃爍），WebView2 頁面接著吞掉視窗上的第一下點擊（測試 VM 實錄：頁面連 pointerdown 都沒收到）。改成不要焦點後，Win11 / Win10 VM 單擊成功 5 / 6 次（改前 0 / 2），第二下一定有效；使用者在關於頁手動檢查時照常要焦點、沒有這個問題。剩下的偶發吞點擊是已知問題，之後再查（2026-11-28）。
錯誤文案照三類：`network` / `download` 是環境問題（給一個能做的檢查：網路或代理）、`replace` 是環境問題（檔案所在資料夾是否唯讀或被占用）、`manifest` / `signature` / `verify` 說明「已停止更新，沒有改動任何檔案」、`unknown` 給「反馈问题…」。

## 5. 介面

這一屏在回答什麼：**三家各還剩多少、什麼時候恢復。**

- **托盤 / 選單列**：Windows 托盤圖示是動態畫的額度環（三家中最吃緊的那個視窗的剩餘），剩 ≤ 門檻時環變琥珀、用完時只剩灰環；依工作列深淺選白或黑。macOS 用模板圖示，標題文字顯示最低剩餘（如 `12%`）。提示文字列三家各一行。左鍵開關面板，右鍵選單「打開面板 / 顯示懸浮窗 / 設定… / 退出 AgentCD」。
- **面板**（浮層）：寬 360，高隨內容（上限 560，超出捲動），貼托盤彈出、失焦收起。上：「AgentCD」+ 重新整理；中：每家一段（名稱 + 方案小標 + 每個視窗一行：標籤、剩餘條、剩餘百分比、重置時間），段與段用細分隔線，不畫卡；下：「懸浮窗」開關、總覽、設定、退出。
- **工作列讀數**（Windows，使用者 2026-11-27 要求、參考 agent-speed）：嵌在工作列裡、通知區左邊 4 px 的分層子視窗（`src-tauri/src/app/taskbar/`），每家一組「圓環＋剩餘百分比＋名稱／重置時間」，文字顏色跟工作列深淺；點一下開關面板（點擊不讓工作列搶焦點，免得面板先收起又打開），右鍵快捷選單；嵌不進去時改成浮在工作列上的置頂小窗；每 2 秒自我校正位置並檢查工作列深淺（托盤圖示一起換色）、避開其他程式放在工作列上的視窗（寬過工作列一半的當成覆蓋層不避）、左端不伸進工作列起點那四分之一；直立工作列暫不顯示；不支援拖動（之後再做）。設定「在任务栏显示额度」可關。macOS 沒有工作列，選單列項目即對應。
  - Antigravity 的工作列讀數從 Gemini 額度選剩餘最少且尚未重置的視窗，百分比和重置時間取自同一個視窗。只有其他模型額度時，從面板查看。
- **重置時間格式**（使用者 2026-11-27 要求）：設定「重置时间」二選一——星期（`周五`，預設；第七天起改寫日期，免得和今天同名）、日期（一律寫具體日期 `1月10日` / `Jan 10`）；一天以內一律 `42m` / `3h`。面板、膠囊、工作列、托盤提示與通知一起套用。
- **懸浮膠囊**（浮層，可拖、置頂、記位置）：每家一個額度環（剩餘、環內百分比），下面家名與短重置時間（`42m`、`3h`、`周五`）；用完時環內改倒數。點一下開面板，右鍵原生選單。可設定只跟隨已啟用的前景 AI 桌面程式。開啟自動收起時，拖到螢幕邊緣放手後吸附，靠近或取得鍵盤焦點展開。
- **主視窗**　保留自繪標題列與回饋入口。側欄依序為「额度总览 / 历史趋势 / 使用习惯 / 通知 / 额度来源 / 通用 / 关于」。新裝預設簡體中文，可切英文或跟隨系統。
- **關於頁**：版本與「日誌與診斷」、作者平台（不帶標題，只有一句邀請提建議的說明，見決策表）、免責聲明；不放咖啡與其他產品入口（決策表）。免責聲明裁成本工具自己的 3–6 條，「軟件性質」照 MIT 開源寫（不寫禁止轉售，與 MIT 衝突）；第三方組件列 Tauri、Vue、Lucide、資源圓體、agent-speed（規格參考）等。
- **文案**：Apple 中文介面用詞；百分比 `83%`；重置長格式「42 分钟后重置」「3 小时 12 分钟后重置」「周五 09:00 重置」（第七天起同一星期幾改寫日期 `12月4日 09:00`；設定選「日期」時一律寫日期）；英文時鐘照面板用 12 小時制（`5:30 PM`），通知與面板一致；資料超過 1 小時加「N 小时前的数据」。

## 6. 設計 token

骨架照 Hikari 設計系統的 tokens（不在本倉庫）；強調色取 logo 靛藍。狀態色：不足用 warning 族（琥珀），錯誤用 danger 族；成功不另用綠。實測對比度由 `tests/frontend/contrast.test.ts` 釘住：

| | 淺色 | 深色 |
|---|---|---|
| 強調色 | `#4F5BD5`（面板底 5.13、白底 5.54） | `#8B95FF`（面板底 5.64） |
| 淡底上的強調文字 | `#3F49C0` | `#A9B0FF` |
| 主按鈕 / 開關底（白字） | `#4F5BD5` | `#5763DB`（`#8B95FF` 上白字只有 2.68） |
| 次要文字 | `#67676C` | 設計系統原值 |
| 琥珀填色 | `#AD6E00` | 設計系統原值 |

## 7. 階段與退出標準

| 階段 | 內容 | 退出標準（要實跑） |
|---|---|---|
| P0 | 倉庫、PLAN、CLAUDE.md、骨架、私有倉庫 | `cargo check --workspace`、`npm run build` 通過；推上 `HikAr131/AgentCD`，`rev-list` 為 `0 0` |
| P1 | `agentcd-core` 全部讀取器 + 測試 + 讀數範例 | `cargo test -p agentcd-core` 全過（含空資料夾、壞檔、超大檔、重置已過、1970 重置、未知欄位、0 分鐘視窗、多筆取新）；`cargo run -p agentcd-core --example dump` 在本機印出三家真實額度 |
| P2 | 外殼 + 介面 | 托盤、面板、膠囊、設定三頁可用；深淺兩套截圖；單實例、無瀏覽器右鍵、F5 / Ctrl+R / Ctrl+P / 縮放無反應；預設與最小尺寸不截字 |
| P3 | 通知、開機自啟、回饋與診斷包、關於頁、WebView2 補裝、日誌 | 單元測試；開機自啟在 Win10 / Win11 測試 VM 實測；通知實測 |
| P4（要授權；2026-11-28 發布 v0.0.1） | 第三方許可清單收集腳本（照 HikariTimer `scripts/build-notices.mjs`，cargo + npm 依賴逐個列進免責聲明與 `LICENSES/`）、GitHub Actions 雙平台建置、更新、公開倉庫、README、首發 | 逐次問使用者；許可清單與 exe 匯入表檢查在首發前必過（2026-11-27 實測：沒有 `VCRUNTIME*`／`MSVCP*`；有 `api-ms-win-crt-*`，來自 webview2-com-sys 0.39 連進的微軟 `WebView2LoaderStatic.lib`，是 Windows 10 起系統自帶的 UCRT，不需另裝執行庫） |
| P5（0.0.3） | A 版七頁主視窗、本機歷史、額度分析、獨立提醒與智慧懸浮 | [整合結果及未驗證範圍](docs/upgrade-acceptance.md#7-a-版整合結果2026-12-18-utc)。本次免 VM，升版、打包、簽名與公開動作另行確認。 |

## 8. 風險

- **三個來源都是各家未公開的本機格式**：任何一家更新都可能讓讀取失效。所有檢查都嚴格，讀不到就顯示「讀不到」，絕不顯示錯的數字；樣本釘住目前觀察到的格式。
- **Claude 桌面版只在前景使用時才刷新快取**：背景放著時資料會舊，介面要誠實標出資料時間。
- **agy 報告每跑一次約 8 秒、160 MB 暫態記憶體**：只在需要時跑（4.2）。
- **macOS 這台無法建置與實測**：macOS 路徑全標「未驗證」，靠 CI 編譯，發版前請有 Mac 的人實測。
