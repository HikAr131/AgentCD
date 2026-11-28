# 資源圓體子集（AgentCD Sans）

只打包 Resource Han Rounded CN **Medium 0.990** 的子集：`public/fonts/AgentCDSans-Medium.woff2`，附 OFL 全文 `public/fonts/Resource-Han-Rounded-0.990-OFL.txt`。子集與授權檔都入庫；一般建置不需要原始字型。

## 來源與授權

- [上游 v0.990 Release](https://github.com/CyanoHao/Resource-Han-Rounded/releases/tag/v0.990)，壓縮包 `RHR-CN-0.990.7z` SHA-256 `e7005f7b4a7a0b8352d32c4a1358ff47564eb73be7fdb2db00d9f792755e9dc7`。
- `ResourceHanRoundedCN-Medium.ttf`：14,423,652 位元組，SHA-256 `b2ec1727fbc04b70255db6cb71be0eca3b7a7167ef11655059c5576cc920143f`（與作者本機的原稿逐位元組相同，2026-11-27 核對）。
- SIL OFL 1.1 允許內嵌、再散布與子集化；每份都附版權與 OFL 全文。子集改名為 AgentCD Sans（不用保留名稱），不單獨販售字型。

## 重新產生

PowerShell，在專案根目錄；`<venv>` 換成倉庫外的任一暫存資料夾：

```powershell
python -m venv <venv>
<venv>\Scripts\python.exe -m pip install fonttools==4.61.1 brotli==1.2.0
<venv>\Scripts\python.exe scripts\subset_fonts.py <ResourceHanRoundedCN-Medium.ttf>
<venv>\Scripts\python.exe scripts\subset_fonts.py --check
```

子集內容：GB2312 一級 3,755 字、可列印 ASCII、常用標點，以及 `src/` 與 `src-tauri/src/` 裡出現的所有字元。介面文案改了就重跑一次（`--check` 會報缺字）。CSS 只有一個 `font-weight: 500` 的 face，`font-synthesis: none` 禁止假粗體；層級靠字號、顏色與間距。
