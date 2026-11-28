# WebView2 引導安裝程式

`MicrosoftEdgeWebview2Setup.exe` 是微軟官方的 WebView2 Evergreen Bootstrapper，原樣打進 Windows 版 `AgentCD.exe`（`src-tauri/src/app/webview_setup.rs`）。只在電腦缺少 WebView2 Runtime 時用到：

1. AgentCD 平常以一般身分執行。啟動時偵測不到 WebView2，就以 UAC 提權重新啟動自己一次（`--install-webview2`），只跳這一次 UAC。
2. 提權後的那份把引導程式寫進 `C:\Program Files\AgentCD\` 下新建的臨時資料夾（只有管理員能寫，普通程式沒法往旁邊放 DLL），鎖住檔案、核對內容與打包的一致後以 `/install` 執行（顯示微軟自己的安裝進度窗口，替整台電腦安裝），裝完刪掉檔案與資料夾後結束。
3. 原本那份等它結束、再偵測一次，偵測到就照常打開；裝不上或使用者拒絕 UAC，才彈出說明與微軟官方下載頁。

不放 `%APPDATA%` 或 `%TEMP%`：這個安裝程式延遲載入 `version.dll`（不是系統的 KnownDLL，會先從它所在的資料夾找），放在普通使用者寫得進的資料夾裡以管理員身分執行，別的程式可以搶先放一個同名 DLL 進去。

| 項 | 值 |
|---|---|
| 來源 | https://go.microsoft.com/fwlink/p/?LinkId=2124703（2026-10-29 下載，與 HikariTimer 隨附的是同一份檔案） |
| 檔案版本 | 1.3.307.15（產品名「Microsoft Edge Update」） |
| 大小 | 1,889,488 位元組 |
| SHA-256 | `13f6d9cdc8c3e7186e4b180db7f48e199ee97d631480e8391fb3106f338fb21a`（2026-11-27 複製後重新核對一致） |
| 簽章 | Authenticode 有效，Microsoft Corporation（Microsoft Code Signing PCA 2024） |

換新版時：重新下載、核對簽章，改本表、`LICENSES/WebView2-Bootstrapper-*-NOTICE.txt` 與 `webview_setup.rs` 測試裡的大小。
