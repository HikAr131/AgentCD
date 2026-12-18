<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="AgentCD icon">

# AgentCD

**Your AI coding agents' quota, one glance away.**

How much of your Codex, Claude and Antigravity usage is left, and when it comes back —<br>
right from the Windows notification area or the macOS menu bar, without opening each app.

[![Latest release](https://img.shields.io/github/v/release/HikAr131/AgentCD?style=flat-square&label=release&color=5b5bd6)](https://github.com/HikAr131/AgentCD/releases/latest)
[![Platforms](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20%C2%B7%20macOS%2011%2B-555?style=flat-square)](#download)
[![License: MIT](https://img.shields.io/github/license/HikAr131/AgentCD?style=flat-square&color=555)](LICENSE)
[![Built with Tauri](https://img.shields.io/badge/built%20with-Tauri%202-555?style=flat-square)](https://tauri.app)

**English** · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-en-dark.png">
  <img src="docs/images/hero-en-light.png" width="880" alt="AgentCD: the quota panel, the settings window and the floating gauge">
</picture>

<br>
<br>

[**Download for Windows**](https://github.com/HikAr131/AgentCD/releases/latest) &nbsp;·&nbsp; [**Download for macOS**](https://github.com/HikAr131/AgentCD/releases/latest)

</div>

<br>

## Features

- **Every limit in one panel.** Click the tray icon to see each account's 5-hour, weekly and per-model weekly windows: how much is left and when it resets.
- **Floating gauge.** A small ring per agent that can stay on the desktop, so the tightest quota is always in sight.
- **In the taskbar or menu bar.** On Windows, the remaining quota can sit right in the taskbar; on macOS, the menu bar item shows the tightest one.
- **Notifications.** Get told when a limit that was more than half used resets, or when one drops below the threshold you choose.
- **Private by design.** Reads only what these apps already keep on your computer. No account credentials, no vendor usage API, nothing sent anywhere.
- **Fits your Mac or PC.** Follows the system light or dark appearance; the interface is in English and Simplified Chinese.
- **Keeps itself current.** Signed updates; on Windows a failed update rolls back to the previous version on its own.

## Supported agents

| Agent | Where the numbers come from |
| --- | --- |
| **Codex** (CLI and desktop app) | the `rate_limits` Codex writes into its session logs, `~/.codex/sessions` |
| **Claude** (desktop app) | Cached usage response or the latest local sample in `plan-usage-history.json`. Samples can omit the 5-hour window and do not include reset times or per-model limits. |
| **Claude Code** (CLI) | `cachedUsageUtilization` in `~/.claude.json` |
| **Antigravity** | `agy -p /usage --output-format json` (agy's own report: no model call, no quota spent), or the running app's local server |

These are private formats of other apps. When one changes, AgentCD shows "no data" rather than a wrong number. The reading rules follow the quota specification of [zoefix/agent-speed](https://github.com/zoefix/agent-speed) (MIT).

## Download

Get the files from [Releases](https://github.com/HikAr131/AgentCD/releases/latest).

**Windows 10 / 11 (x64):** `AgentCD.exe`, a single file with nothing to install. Keep it in a folder you can write to (Documents or the desktop, not Program Files) so it can update itself; settings and logs go to `%APPDATA%\AgentCD`.

- It is not code-signed, so SmartScreen may say "Windows protected your PC". Click **More info → Run anyway**.
- It needs the Microsoft Edge WebView2 Runtime, which Windows 11 and up-to-date Windows 10 already have. If it is missing, AgentCD installs it with Microsoft's own installer (Windows asks for administrator permission once).

**macOS 11 or later:** `AgentCD-macOS.zip`, one app for Apple silicon and Intel. Unzip it and move `AgentCD.app` to Applications.

- It is not notarized by Apple. The first time, Control-click the app and choose **Open** (on macOS 15 and later: try to open it, then **System Settings → Privacy & Security → Open Anyway**), or run `xattr -dr com.apple.quarantine /Applications/AgentCD.app`.
- The macOS build is compiled by GitHub Actions and has not been tested on a real Mac yet. Please report problems in [Issues](https://github.com/HikAr131/AgentCD/issues).

## Privacy

AgentCD only reads what these apps already leave on your computer, or runs their own official command. It never reads account credentials (passwords, login or refresh tokens, API keys, cookies), never calls a vendor's usage API itself and sends none of what it reads anywhere.

One local exception: while the Antigravity app runs, AgentCD asks its local server on `127.0.0.1` for the quota summary and the plan name, using the per-session CSRF token that server writes for local clients. The token is not an account credential, is kept in memory for that request only, and never leaves your computer.

Its only network traffic is the update check against GitHub (below), plus Microsoft's WebView2 installer if the runtime is missing.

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

`npm run dev` opens the interface in a plain browser with sample data (`?view=panel`, `orb` or `settings`; `&lang=en`, `&appearance=dark`), which is how the screenshots above are made.

Regenerating assets (outputs are committed; sources stay outside the repository):

- App icons: `python scripts/make_icons.py <logo.png>`, then `npx tauri icon assets/icon/icon-macos-1024.png -o src-tauri/icons` and copy `assets/icon/icon-windows.ico` to `src-tauri/icons/icon.ico`.
- UI font subset: see `docs/font-rebuild.md`.

Releases are made with the steps in [`docs/releasing.md`](docs/releasing.md).

## License

MIT © 2026 Hikari. Third-party components and their licenses are listed in the app (About → Disclaimer) and in `LICENSES/`.
