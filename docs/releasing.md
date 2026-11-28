# 發版流程

Windows 版在本機建置與簽名，macOS 版由 GitHub Actions（`.github/workflows/macos.yml`）建置。自動更新的格式與規則見 `PLAN.md` 4.4；工具都在 `tools/`，它們只在本機產生檔案，不會上傳任何東西。

前提：Windows 開發機、Node.js 24、Rust（`rust-toolchain.toml`）、已登入的 `gh`；跑測試前先結束正在執行的 AgentCD。

## 1. 更新簽名金鑰（只做一次）

```powershell
node tools/update-keygen.mjs --production
```

- 產生主鑰 `f1` 與備用鑰 `f2`：私鑰在 `.update-keys/`（git 忽略），公鑰寫進 `src-tauri/update-keys-public.json`（入庫，編進 App）。工具不覆寫、不輪換已有的金鑰。
- 立刻把整個 `.update-keys/` 離線備份（至少兩份），然後把 `f2.pk8.pem` 從這台電腦移走，只留在離線備份裡。`f1` 遺失或外洩時，從備份取回 `f2`，下一版用 `--kid f2` 簽。
- 開發用的測試鑰 `t1`：`node tools/update-keygen.mjs --test`。只有開發版認它；新 checkout 沒有 `t1` 時，`npm run test:update` 會在副本裡自己產生一把，不動原本的檔案。

## 2. 改版本號

版本每段只用 0–9，逢 9 進位（0.0.9 → 0.1.0）。四處要一致，`npm run release` 會逐一核對，不一致就停：

- `src-tauri/tauri.conf.json` 的 `version`（以它為準，exe 的版本資訊也取自它）
- `package.json` 與 `package-lock.json`：`npm version <版本> --no-git-tag-version`
- 根目錄 `Cargo.toml` 的 `[workspace.package].version`，改完跑一次 `cargo check --workspace` 更新 `Cargo.lock`

## 3. 寫版本說明

純文字，一行一條；空行、行首的 `- ` 或 `* ` 會去掉，所以同一份檔案也能當 GitHub Release 的說明。上限 16 KB。放在 `artifacts/`（git 忽略）即可，例如 `artifacts/notes-0.0.2.txt`。

## 4. 測試

```powershell
npm test
cargo test --workspace
node --test "tools/*.test.mjs"
npm run test:update
```

`npm run test:update` 在 127.0.0.1 開一個假的更新伺服器，用 `t1` 簽一份 0.0.2 的清單，跑更新器的 ignored 測試，再用 `tools/update-host-fixture.rs` 實際走一遍改名、交棒、新版崩潰換回、中途被結束後的自癒。測試檔放在倉庫外（`AGENTCD_FIXTURE_DIR`）。

## 5. 建置與簽名

```powershell
npm run release -- --notes-file artifacts/notes-0.0.2.txt
```

依序：核對版本 → 核對第三方許可清單沒過期（`node scripts/build-notices.mjs --check`；依賴改過就先 `npm run notices` 重產並提交）→ `tauri build --locked` → 讀 exe 詳細資料（檔案描述「AI 编程助手额度监控」、產品名稱 `AgentCD`、著作權 `Hikari`、檔案與產品版本），任何一欄不對就停 → 確認 exe 裡沒有開發用的 `t1` 公鑰與 `--update-manifest-url`（UTF-8、UTF-16 與原始位元組都掃）→ 算大小與 SHA-256、用 `f1` 簽清單 → 用 Node 驗一次，再用 App 自己的驗證程式（Rust 測試 `locally_prepared_production_manifest_uses_client_verifier`）驗一次。

產物在 `artifacts/release/<版本>/`：`AgentCD.exe`、`update.json`、`SHA256SUMS.txt`。結束碼 2 表示 Rust 驗證被跳過（測試不存在），不要發布。其他選項：`--kid f2`、`--key-dir <資料夾>`、`--no-build`（用 `target/release/AgentCD.exe` 重新簽，不重新建置）。

## 6. 建 GitHub Release（先存草稿）

```powershell
gh release create v0.0.2 artifacts/release/0.0.2/AgentCD.exe --draft --title "AgentCD 0.0.2" --notes-file artifacts/notes-0.0.2.txt
```

## 7. 推標籤，等 macOS 版

```powershell
git tag v0.0.2
git push origin v0.0.2
```

標籤一推，macOS 工作流程建置 universal `.app`、打包成 `AgentCD-macOS.zip`、在執行摘要印出 SHA-256，並附加到這個標籤的 Release（草稿也可以）。若它回報找不到 Release：`gh run download <執行 id> -n AgentCD-macOS`，再 `gh release upload v0.0.2 AgentCD-macOS.zip`。不推標籤也可以在 Actions 頁手動執行它，只產生工作流程附件。

想讓 `SHA256SUMS.txt` 也列出 macOS 版：把 zip 放進 `artifacts/release/0.0.2/`，再跑一次 `npm run release -- --notes-file artifacts/notes-0.0.2.txt --no-build`（會重新簽 `update.json`，所以要在第 10 步之前做），然後 `gh release upload v0.0.2 artifacts/release/0.0.2/SHA256SUMS.txt`。

## 8. 發布

確認草稿裡 `AgentCD.exe` 與 `AgentCD-macOS.zip` 都在，再發布：

```powershell
gh release edit v0.0.2 --draft=false --latest
```

## 9. 從外面核對下載

```powershell
node tools/verify-update-release.mjs --assets-only
```

照 App 允許的跳轉下載公開的 `AgentCD.exe`，核對大小與 SHA-256 是否和本機的 `update.json` 一致。

## 10. 最後才推 `update.json`

`update.json` 一進 `main`，所有使用者就會收到更新，所以它永遠最後推：

```powershell
Copy-Item artifacts/release/0.0.2/update.json update.json
git add update.json
git commit -m "Release 0.0.2"
git push origin main
```

## 11. 核對清單網址

```powershell
node tools/verify-update-release.mjs
```

再核一次下載，並確認 `https://raw.githubusercontent.com/HikAr131/AgentCD/main/update.json` 與本機的 `update.json` 逐位元組相同。raw.githubusercontent.com 可能快取幾分鐘，對不上就稍後再跑。

發現問題要停止推送更新：把倉庫根目錄的 `update.json` 換回上一版的檔案再推。App 不接受不比目前新的版本，已更新的人不受影響，沒更新的人不會再收到這一版。
