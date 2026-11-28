# AgentCD

See how much of your AI coding agents' usage quota is left, and when it comes back — without opening each app.

AgentCD lives in the Windows notification area (macOS menu bar). It shows **Codex**, **Claude** and **Antigravity (agy)**: every limit window each account has (5-hour, weekly, per-model weekly), how much is left, and when it resets. A small floating gauge can stay on the desktop, and a notification tells you when a limit resets or runs low.

## How it reads your quotas

Only what these apps already leave on your computer, or their own official command. AgentCD never reads passwords, tokens or cookies, never calls a vendor's usage API itself and sends nothing anywhere.

| Agent | Source |
| --- | --- |
| Codex (CLI and desktop app) | the `rate_limits` Codex writes into its session logs, `~/.codex/sessions` |
| Claude (desktop app) | the usage response the Claude desktop app caches on disk |
| Claude Code (CLI) | `cachedUsageUtilization` in `~/.claude.json` |
| Antigravity | `agy -p /usage --output-format json` (agy's own report: no model call, no quota spent), or the running app's local server |

These are private formats of other apps. When one changes, AgentCD shows "no data" rather than a wrong number. The reading rules follow the quota specification of [zoefix/agent-speed](https://github.com/zoefix/agent-speed) (MIT).

## Build from source

Toolchain: Rust 1.98.0 (pinned in `rust-toolchain.toml`), Node.js 24, npm 11. Windows also needs the Visual Studio 2022 C++ build tools; macOS needs the Xcode command line tools.

```sh
npm ci
npm run tauri dev       # run with live reload
npm run tauri build     # release build: target/release/AgentCD(.exe)
cargo test --workspace  # Rust tests
npm test                # front-end tests
```

Regenerating assets (outputs are committed; sources stay outside the repository):

- App icons: `python scripts/make_icons.py <logo.png>`, then `npx tauri icon assets/icon/icon-macos-1024.png -o src-tauri/icons` and copy `assets/icon/icon-windows.ico` to `src-tauri/icons/icon.ico`.
- UI font subset: see `docs/font-rebuild.md`.

## License

MIT © 2026 Hikari. Third-party components and their licenses are listed in the app (About → Disclaimer) and in `LICENSES/`.
