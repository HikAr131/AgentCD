# 七個額度工具的實作對照

2026-12-18 UTC 核對各公開倉庫的預設分支。以下連結固定到當時的完整提交，標題連到各自的授權檔。僅閱讀原始碼，沒有執行這些工具。回到 [升級規格](upgrade-plan.md)。

七份根目錄 `LICENSE` 的條款在略過版權行、統一空白與引號後相同，均為 [MIT](https://opensource.org/license/mit)。分發程式副本或實質部分時須保留版權與許可聲明，授權包含免責條款。此次只借鑑行為與設計，演算法、資料模型、文字與圖形由 AgentCD 獨立實作。上游的第三方套件、品牌、字型與素材須各自核對，不能用根目錄授權一概涵蓋。

## CC Meter · `main` · [MIT 345ccbec](https://github.com/silverdolphin863/claude-code-meter/blob/345ccbecf8cb8b0ece8f0d8e038dac86da0c22d3/LICENSE)

- [倍率](https://github.com/silverdolphin863/claude-code-meter/blob/345ccbecf8cb8b0ece8f0d8e038dac86da0c22d3/public/index.html#L322-L329) 與 [緊湊列](https://github.com/silverdolphin863/claude-code-meter/blob/345ccbecf8cb8b0ece8f0d8e038dac86da0c22d3/public/index.html#L392-L401) 將累積已用與經過時間相比。AgentCD 依讀數的觀測時刻算倍率，週期剛開始時顯示資料不足，避免用固定分母製造精確感。
- [螢幕邊緣定位](https://github.com/silverdolphin863/claude-code-meter/blob/345ccbecf8cb8b0ece8f0d8e038dac86da0c22d3/main.mjs#L343-L359) 和 [滑鼠範圍](https://github.com/silverdolphin863/claude-code-meter/blob/345ccbecf8cb8b0ece8f0d8e038dac86da0c22d3/main.mjs#L395-L409) 讓設定彈出時維持展開，動畫開始時固定尺寸。多螢幕另需避免收起後露在鄰近螢幕，並保留原先展開的位置。

## AIUsageTracker · `master` · [MIT 18c0fd69](https://github.com/SysAdminDoc/AIUsageTracker/blob/18c0fd6971c5b7baafcf8f3c8818f61f005e93f7/LICENSE)

- [週曆熱力圖](https://github.com/SysAdminDoc/AIUsageTracker/blob/18c0fd6971c5b7baafcf8f3c8818f61f005e93f7/aiusagetracker/gui/app.py#L884-L938) 用不同狀態呈現未來和缺值。其每日數值取自不同額度的最高累積值，可能連續多天一樣高。AgentCD 每次只統計同一額度序列的當日可證實增量。
- [分項通知與合併](https://github.com/SysAdminDoc/AIUsageTracker/blob/18c0fd6971c5b7baafcf8f3c8818f61f005e93f7/aiusagetracker/gui/app.py#L1094-L1122) 在送出前收集多個事件。採固定上限的短暫合併時間，以免新事件不斷推遲送出。缺少重設時間時不採用[用量下降判定重設](https://github.com/SysAdminDoc/AIUsageTracker/blob/18c0fd6971c5b7baafcf8f3c8818f61f005e93f7/aiusagetracker/reset.py#L42-L50)。

## TokenTray · `main` · [MIT 279f0c1d](https://github.com/messy-snail/tokentray/blob/279f0c1d645746f858b7fa4444c48279b0d26042/LICENSE)

- [建立基準及選最急門檻](https://github.com/messy-snail/tokentray/blob/279f0c1d645746f858b7fa4444c48279b0d26042/src/tokentray/core/alerts.py#L127-L168) 與 [重設前提醒](https://github.com/messy-snail/tokentray/blob/279f0c1d645746f858b7fa4444c48279b0d26042/src/tokentray/core/alerts.py#L210-L225) 都把同次跨過的級別折成一次。AgentCD 要把略過的級別一起記作已處理，也防止小幅回升後重複通知。
- [暫停一小時](https://github.com/messy-snail/tokentray/blob/279f0c1d645746f858b7fa4444c48279b0d26042/src/tokentray/app.py#L336-L343)、[保存狀態](https://github.com/messy-snail/tokentray/blob/279f0c1d645746f858b7fa4444c48279b0d26042/src/tokentray/app.py#L485-L487) 配合暫停期間繼續更新基準。AgentCD 另驗證跨程式重啟、休眠與合併中途開啟勿擾。

## Codex Quota Overlay · `main` · [MIT 337bab9a](https://github.com/cpys/codex-quota-overlay/blob/337bab9af5c813175e8f7f6508a675a1a4f78b19/LICENSE)

- [近期速度](https://github.com/cpys/codex-quota-overlay/blob/337bab9af5c813175e8f7f6508a675a1a4f78b19/src/core/insights.js#L7-L37)、[回落分段](https://github.com/cpys/codex-quota-overlay/blob/337bab9af5c813175e8f7f6508a675a1a4f78b19/src/core/insights.js#L54-L59) 與 [樣本門檻](https://github.com/cpys/codex-quota-overlay/blob/337bab9af5c813175e8f7f6508a675a1a4f78b19/src/core/insights.js#L79-L93) 把預估與資料品質分開。其速度比使用「近期速率／可用速率」。AgentCD 的倍率依需求使用「累積已用比例／週期經過比例」，近期速率專供預測，不把輪詢時間補成新觀測。
- [取得前景 PID](https://github.com/cpys/codex-quota-overlay/blob/337bab9af5c813175e8f7f6508a675a1a4f78b19/native/windows/ActiveWindowHelper.cs#L60-L75) 和 [前景切換](https://github.com/cpys/codex-quota-overlay/blob/337bab9af5c813175e8f7f6508a675a1a4f78b19/src/main.js#L414-L435) 可讓視窗不搶焦點。AgentCD 只傳遞匹配後的來源，保留點擊和拖曳，不取得標題、不傳出路徑、不另啟常駐服務。

## Codex Usage · `main` · [MIT 75cf1eaa](https://github.com/VictorZakharov/codex-usage/blob/75cf1eaad84c5794fdf733157bd443f8d1103800/LICENSE)

- [異動取樣與裁切](https://github.com/VictorZakharov/codex-usage/blob/75cf1eaad84c5794fdf733157bd443f8d1103800/src/CodexUsage.Core/History/UsageHistoryStore.cs#L120-L152) 搭配[持平樣本間隔](https://github.com/VictorZakharov/codex-usage/blob/75cf1eaad84c5794fdf733157bd443f8d1103800/src/CodexUsage.Core/History/UsageHistoryStore.cs#L8-L12)控制資料量。AgentCD 只有在來源真的提供較新時間時才記持平，重讀同一份快取沒有新增觀察時間。
- [有效時數估算](https://github.com/VictorZakharov/codex-usage/blob/75cf1eaad84c5794fdf733157bd443f8d1103800/src/CodexUsage.Core/History/UsageHistory.cs#L233-L321) 與 [每小時觀察覆蓋](https://github.com/VictorZakharov/codex-usage/blob/75cf1eaad84c5794fdf733157bd443f8d1103800/src/CodexUsage.Core/History/UsageHistory.cs#L324-L381) 提供休息時段的處理思路。AgentCD 不把跨長缺口的兩筆相等值當成全程休息，也不用 token 數推回額度百分比。

## Barista · `main` · [MIT 4f12009b](https://github.com/cb-117/barista/blob/4f12009bc9131a1d3b0d0fac74fc378740516161/LICENSE)

- [起始期保護](https://github.com/cb-117/barista/blob/4f12009bc9131a1d3b0d0fac74fc378740516161/rust/barista/src/usage.rs#L990-L1002) 避免週期尚短就顯示預估。AgentCD 另外要求近期實測增量與連續樣本，並以重設時間為預測終點。
- [週期微調與逐級升高](https://github.com/cb-117/barista/blob/4f12009bc9131a1d3b0d0fac74fc378740516161/rust/barista/src/limit_alerts.rs#L140-L183) 可避免重設時間輕微抖動就當新期。AgentCD 以來源實值判定用完，保留低於 1% 的正值，不照搬[提前視為耗盡的門檻](https://github.com/cb-117/barista/blob/4f12009bc9131a1d3b0d0fac74fc378740516161/rust/barista/src/limit_alerts.rs#L64-L75)。

## Agent Speed · `main` · [MIT f98e8221](https://github.com/zoefix/agent-speed/blob/f98e8221935d9083b361a8433bd787619799c4a5/LICENSE)

- [Codex 額度欄位](https://github.com/zoefix/agent-speed/blob/f98e8221935d9083b361a8433bd787619799c4a5/spec/QUOTAS.md#L73-L106) 與 [依每個額度的觀測時間去重](https://github.com/zoefix/agent-speed/blob/f98e8221935d9083b361a8433bd787619799c4a5/windows/src/AgentSpeed.Core/Quota/Estimate/QuotaWindowFeed.cs#L12-L35) 支持將來源、模型、週期分開。保留 AgentCD 自己的 Claude Desktop 歷史樣本讀法與 Antigravity 本機讀取限制。
- [時間刻度](https://github.com/zoefix/agent-speed/blob/f98e8221935d9083b361a8433bd787619799c4a5/windows/src/AgentSpeed.Core/Quota/QuotaWindows.cs#L74-L101) 遇到週期不明就停算。[浮動工作列](https://github.com/zoefix/agent-speed/blob/f98e8221935d9083b361a8433bd787619799c4a5/windows/src/AgentSpeed/Taskbar/TaskbarHost.cs#L410-L429) 在系統工作列收起時隱藏、復原不搶焦點。跳過[費用換算與上報](https://github.com/zoefix/agent-speed/blob/f98e8221935d9083b361a8433bd787619799c4a5/spec/QUOTAS.md#L913-L918)、外部設定橋接和重設後假設用量為零的做法。

## 共同限制

各工具讀資料的方法不隨互動設計引入。保留 AgentCD 的本機讀取器與官方用量命令界線，禁止新增登入憑證存取、廠商用量 API、對話或專案分析、視窗標題辨識、遙測和外部服務。供應商未提供某欄時，相關計算須說明缺什麼。
