# AgentCD

See how much of your AI coding agents' usage quota is left, and when it comes back — without opening each app.

AgentCD lives in the Windows notification area (macOS menu bar). It shows **Codex**, **Claude** and **Antigravity (agy)**: every limit window each account has (5-hour, weekly, per-model weekly), how much is left, and when it resets. A small floating gauge can stay on the desktop, and a notification tells you when a limit resets or runs low.

[简体中文说明](#下载与使用)

## Download

Get the files from [Releases](https://github.com/HikAr131/AgentCD/releases/latest).

**Windows 10 / 11 (x64):** `AgentCD.exe`, a single file with nothing to install. Keep it in a folder you can write to (Documents or the desktop, not Program Files) so it can update itself; settings and logs go to `%APPDATA%\AgentCD`.

- It is not code-signed, so SmartScreen may say "Windows protected your PC". Click **More info → Run anyway**.
- It needs the Microsoft Edge WebView2 Runtime, which Windows 11 and up-to-date Windows 10 already have. If it is missing, AgentCD installs it with Microsoft's own installer (Windows asks for administrator permission once).

**macOS 11 or later:** `AgentCD-macOS.zip`, one app for Apple silicon and Intel. Unzip it and move `AgentCD.app` to Applications.

- It is not notarized by Apple. The first time, Control-click the app and choose **Open** (on macOS 15 and later: try to open it, then **System Settings → Privacy & Security → Open Anyway**), or run `xattr -dr com.apple.quarantine /Applications/AgentCD.app`.
- The macOS build is compiled by GitHub Actions and has not been tested on a real Mac yet. Please report problems in [Issues](https://github.com/HikAr131/AgentCD/issues).

## How it reads your quotas

Only what these apps already leave on your computer, or their own official command. AgentCD never reads account credentials (passwords, login or refresh tokens, API keys, cookies), never calls a vendor's usage API itself and sends none of what it reads anywhere. One local exception: while the Antigravity app runs, AgentCD asks its local server on `127.0.0.1` for the quota summary and the plan name, using the per-session CSRF token that server writes for local clients; the token is not an account credential, is kept in memory for that request only, and never leaves your computer. Its only network traffic is the update check against GitHub (below), plus Microsoft's WebView2 installer if the runtime is missing.

| Agent | Source |
| --- | --- |
| Codex (CLI and desktop app) | the `rate_limits` Codex writes into its session logs, `~/.codex/sessions` |
| Claude (desktop app) | the usage response the Claude desktop app caches on disk |
| Claude Code (CLI) | `cachedUsageUtilization` in `~/.claude.json` |
| Antigravity | `agy -p /usage --output-format json` (agy's own report: no model call, no quota spent), or the running app's local server |

These are private formats of other apps. When one changes, AgentCD shows "no data" rather than a wrong number. The reading rules follow the quota specification of [zoefix/agent-speed](https://github.com/zoefix/agent-speed) (MIT).

## Updates

About eight seconds after it starts, and when you click **Check for Updates** in About, AgentCD reads [`update.json`](update.json) from this repository. The file is signed (Ed25519), and the app ignores it unless it is signed by a key built into the app, well-formed and newer than the running version.

- **Windows** downloads `AgentCD.exe` from this repository's Releases, checks the signature, size and SHA-256, swaps the file and starts the new version. If the new version does not report that it started within 30 seconds, the old one is put back and started again.
- **macOS** opens the release page; you download and replace the app yourself.

Update checks only contact GitHub (`raw.githubusercontent.com`, and `github.com` Releases for the download). On Windows they follow the system proxy settings.

## Build from source

Toolchain: Rust 1.98.0 (pinned in `rust-toolchain.toml`), Node.js 24, npm 11. Windows also needs the Visual Studio 2022 C++ build tools; macOS needs the Xcode command line tools.

```sh
npm ci
npm run tauri dev       # run with live reload
npm run tauri build     # release build: target/release/AgentCD(.exe)
cargo test --workspace  # Rust tests
npm test                # front-end tests
node --test "tools/*.test.mjs"   # release tooling tests
npm run test:update     # Windows: end-to-end updater check against a local test server
```

Regenerating assets (outputs are committed; sources stay outside the repository):

- App icons: `python scripts/make_icons.py <logo.png>`, then `npx tauri icon assets/icon/icon-macos-1024.png -o src-tauri/icons` and copy `assets/icon/icon-windows.ico` to `src-tauri/icons/icon.ico`.
- UI font subset: see `docs/font-rebuild.md`.

Releases are made with the steps in [`docs/releasing.md`](docs/releasing.md).

## 下载与使用

到 [Releases](https://github.com/HikAr131/AgentCD/releases/latest) 下载。

**Windows 10 / 11（64 位）**：`AgentCD.exe`，单个文件，免安装。请放在自己有写入权限的文件夹（例如“文档”或桌面，不要放进 Program Files），这样它才能自动更新；设置与日志保存在 `%APPDATA%\AgentCD`。

- 没有代码签名，首次打开时 SmartScreen 可能提示“Windows 已保护你的电脑”，点“更多信息”→“仍要运行”。
- 需要 Microsoft Edge WebView2 运行时（Windows 11 与已更新的 Windows 10 自带）。缺少时 AgentCD 会用微软官方安装程序自动装好（Windows 会请求一次管理员权限）。

**macOS 11 及以上**：`AgentCD-macOS.zip`，同时支持 Apple 芯片与 Intel。解压后把 `AgentCD.app` 移到“应用程序”。

- 未经 Apple 公证。第一次打开时按住 Control 点按应用并选“打开”（macOS 15 及以上：先尝试打开一次，再到“系统设置”→“隐私与安全性”点“仍要打开”），或运行 `xattr -dr com.apple.quarantine /Applications/AgentCD.app`。
- macOS 版由 GitHub Actions 编译，尚未在真机上测试过，遇到问题请到 [Issues](https://github.com/HikAr131/AgentCD/issues) 反馈。

**隐私**：AgentCD 只读取 Codex、Claude、Antigravity 留在本机的记录，或运行它们自己的官方命令；不读取账号凭证（密码、登录或刷新令牌、API Key、Cookie），不调用厂商的用量接口，读到的内容不会发送到任何地方。唯一的本机例外：Antigravity 开着时，AgentCD 会用它写给本机程序的会话 CSRF 令牌，向它在 `127.0.0.1` 的本机服务询问额度和套餐名称；这个令牌不是账号凭证，只在那一次请求里放在内存中，不会离开你的电脑。联网只有两种：向 GitHub 检查更新（更新清单带签名，Windows 版在核对签名、大小与 SHA-256 后替换自身，新版没能启动会自动换回旧版；macOS 版只打开下载页），以及缺少 WebView2 时微软安装程序的下载。

## License

MIT © 2026 Hikari. Third-party components and their licenses are listed in the app (About → Disclaimer) and in `LICENSES/`.
