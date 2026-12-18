# AgentCD（內部名 AgentCD）工作規則

> 設計與分階段計畫在 `PLAN.md`，開工先讀它；作者所有小工具共用的通用方案不在本倉庫（開發機上層規則會指到它），本專案的偏離寫在 PLAN 第 3 節。PLAN 的設計行不通時，改 PLAN 並告訴使用者，不要默默偏離。
> 讀額度的規則參考 [zoefix/agent-speed](https://github.com/zoefix/agent-speed) 的 `spec/QUOTAS.md`（MIT，使用者參與開發的專案）；本專案的差異以 PLAN 第 4 節為準。

## 前端

- 要求：參考 Apple macOS 的做法、作者既有產品的前端說明與相關技能，加上你的審美；要人性化、專業、優雅、大氣、高級、高可用、完美、細膩，易用性高，頁面風格統一。
- 依據按通用方案第 3 節的順序讀（其中列的前端說明、`apple-design` 技能、Hikari 設計系統），硬規則照第 3.2 節；新頁面沿用已有的頁殼、元件與設計 token，每頁淺色 / 深色截圖給使用者過目。
- 字型：資源圓體 Medium（使用者 2026-11-27 選定，PLAN 決策表）；子集化見 `scripts/subset_fonts.py` 與 `docs/font-rebuild.md`。

## 讀額度的紅線

- 只讀各家 agent 自己留在本機的記錄與快取，或執行 agent 自己的官方命令（agy `/usage`）。**不讀、不存、不轉送任何帳號憑證（登入 token、refresh token、API key、cookie）**，不打廠商的用量 API，不刷新任何 token。
- 唯一例外是本機行程之間的 CSRF 權杖：Antigravity 本機伺服器的 daemon 檔裡的 `csrfToken`（不是帳號憑證，只能向這台電腦上那個行程發請求），只在記憶體裡用於同一次讀取對 `127.0.0.1` 的請求（額度摘要 `RetrieveUserQuotaSummary`，以及只為取方案名稱的 `GetUserStatus`），不寫出、不記錄、不送往別處（PLAN 4.1）。`GetUserStatus` 的回應只取 `userStatus.userTier.name`（「Google AI Pro」；使用者 2026-11-27 要求顯示 Antigravity 的方案），額度摘要不存在（404）時另取 `userStatus.cascadeModelConfigData` 當額度來源；同一份回應裡的姓名、email、頭像網址一律不解析、不保留（用只含這兩個欄位的型別反序列化）。
- 讀到的帳號 id、email 不寫進日誌、不顯示、不送出。
- 格式對不上就當「讀不到」，絕不顯示猜出來的數字。唯一例外：Claude 帳號整體的每週重設時間，可照 PLAN 4.1「Claude 每週重設的推算」從真實讀過的重設時間按週推算，並且要桌面版用量記錄核對得上；介面一律標「預計」（使用者 2026-12-18 同意）。

## 對外動作（權限全開時也必須先問）

- `HikAr131/AgentCD` 是**公開**的開源倉庫（MIT；使用者 2026-11-27 同意公開，從單一初始提交開始）。對它的任何寫操作——推送、改設定、發版、建 Release、傳附件——每次先在對話裡說明要做什麼，等使用者明確同意再做；推完核對 `git rev-list --left-right --count main...origin/main` 為 `0 0`。
- 公開之前的完整開發歷史在私有倉庫 `HikAr131/AgentCD-history`，只作備份、不再更新，也不推到公開倉庫。舊歷史裡有已刪掉的收款海報與其他產品圖示，任何時候都不能進公開倉庫。
- 提交前確認沒有本機絕對路徑、帳號資料、私人收款資訊；收款海報、其他產品的圖示與入口不進本倉庫。
- git 提交身份固定為 `HikAr131 <274424401+HikAr131@users.noreply.github.com>`，只設在倉庫級 `git config --local`，不改全域。
- 更新簽名私鑰只放 `.update-keys/`（gitignore），不進任何倉庫、不貼進對話；離線備份由使用者親手做。
- 刪除只限本專案目錄、`%APPDATA%\AgentCD` 和自己建的暫存目錄；不碰別的專案。

## 只讀的東西

- 其他專案目錄：只讀，不改檔、不做任何 git 寫操作。需要的檔案拷過來用。
- `~/.codex`、`~/.claude`、`~/.claude.json`、`%APPDATA%\Claude`、`~/.gemini`：只讀。

## git

- `git add` 只列明確的檔案，不用 `-A` / `.`；commit message 寫進檔案再 `git commit -F <檔案>`。
- 臨時還原不用 `git checkout -- <檔案>`：先備份或先提交。
- `.gitattributes` 頂部 `* -text`；提交前 `git diff --numstat` 核行數。

## Windows 上工具會騙你的坑

- 含反斜線、正則、Windows 路徑的檔案一律用 Write / Edit 落盤，不用 heredoc、sed、`node -e`。
- 讀中文用 Read 或 `Get-Content -Encoding UTF8`；含中文的檔案不經 PowerShell 字串往返寫回。
- `gh` 不在 Git Bash 的 PATH 裡：先 `export PATH="$PATH:/c/Program Files/GitHub CLI"`。
- 判斷行程在不在用 PowerShell `Get-Process -Id`。

## 開發機測不出來的

- 開發機關了 UAC（`EnableLUA=0`）、以管理員帳號執行：UAC 提權補裝 WebView2、SmartScreen 只能在測試 VM 驗。
- 開發機介面是繁體中文：簡體字形要在別的機器上看。
- macOS 版開發機無法建置與實測：靠 CI 編譯，發版前請有 Mac 的人實測。

## 收尾

- 版本號從 `0.0.1` 起，逢 9 進位。第一次打正式包前，用 AskUserQuestion 逐欄問使用者 exe「詳細資料」與（若有安裝包）「程式和功能」各欄。
- 做完先提交；推公開倉庫前問使用者，推完核對 `0 0`，再照開發機上層規則同步規則備份。

## 匯報

- 如實寫：做了什麼、驗證了什麼（命令與結果）、沒驗證的是什麼、要使用者做什麼。
