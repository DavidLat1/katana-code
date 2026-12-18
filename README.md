<div align="center">

**English** | [Deutsch](README.de.md)

# ⚔️ Katana Code

**A native, lightning-fast desktop app for AI-assisted coding with Claude.**
Written in Rust. No Electron, no browser, no bloat.

![Rust](https://img.shields.io/badge/Rust-2024-D97757?logo=rust&logoColor=white)
![egui](https://img.shields.io/badge/UI-egui%200.38-262624)
![Platform](https://img.shields.io/badge/Platform-Windows-0078D4?logo=windows&logoColor=white)
![Renderer](https://img.shields.io/badge/Renderer-DX12%20%2F%20wgpu-5E5CE6)
![Tests](https://img.shields.io/badge/Tests-36%20passing-7FC88A)

</div>

---

## What is Katana Code?

Katana Code is a coding agent as a **standalone desktop application**: pick a project folder, chat with Claude, and Claude reads, edits and tests code right in your project. A full Git client is built in, so you never have to juggle terminal, editor and browser.

The interface follows the warm, calm look of Claude, yet runs completely natively. The result feels like a Mac app, starts instantly and uses very little memory.

## ✨ Highlights

| | |
|---|---|
| 💬 **Chat and Code** | Switch at the top of the sidebar: *Code* works in a project folder with its own session list, *Chat* is a plain conversation without file access. |
| ⌨️ **Every Claude Code command** | 27 slash commands with their own dialogs (`/usage`, `/context`, `/model`, `/permissions`, `/doctor`, `/memory`, `/resume`, `/review`, …). Type `/`, keep typing, complete with `Tab`. |
| 📎 **@ file mentions** | Type `@` for a fuzzy file picker, or drop files onto the window. |
| 🔢 **Tokens instead of dollars** | Every session shows its token usage; `/usage` and `/context` break it down with a context gauge. |
| 🌍 **German and English** | The whole UI switches language in Settings. |
| 🪟 **macOS-style title bar** | Custom window bar with red/yellow/green traffic lights instead of the Windows default. Drag to move, double-click to maximize. |
| 💬 **Two backends** | **CLI mode** uses your Claude subscription through the `claude` CLI. **API mode** talks to the Anthropic API directly and ships its own tools. |
| 🛠️ **Agent with tools** | `Bash`, `Read`, `Write`, `Edit`, `Glob`, `Grep`, `WebFetch` and `TodoWrite`, confined to your project folder. |
| 🔐 **Permissions** | Every risky tool call can be approved or denied. The permission mode is selectable per session. |
| 🌿 **Built-in Git client** | Status, colored diffs, stage/unstage/discard, commit, push, pull, fetch, branches, stash, history and pull requests. |
| 🤖 **AI commit messages** | One click and Claude writes the commit message from your diff. |
| 🚀 **Create a GitHub repo** | `/create_repo` turns the project folder into a GitHub repo and pushes it (via `gh`). Private by default. |
| 💾 **Everything is remembered** | Sessions, window size and position, maximized state, sidebar width, theme, font size, model and backend. |
| 🌗 **Dark and light** | Two carefully tuned palettes, continuously adjustable font size. |
| 🔑 **Secure API key** | The key lives in the Windows Credential Manager, never in a plaintext file. |

## 🖥️ Usage

### Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl` + `N` | New session |
| `Ctrl` + `O` | Open project folder |
| `Ctrl` + `B` | Toggle sidebar |
| `Ctrl` + `,` | Settings |
| `Ctrl` + `Shift` + `G` | Git view |
| `Ctrl` + `K` | Search sessions |
| `Ctrl` + `+` / `-` / `0` | Font size |
| `Esc` | Stop Claude |
| `Tab` | Complete a `/` command or `@` file |
| `Enter` / `Shift` + `Enter` | Send / new line |

### Slash commands

Type `/` in the input box to open the command palette (with fuzzy search).

| Command | Effect |
|---|---|
| `/help` | All commands at a glance |
| `/usage`, `/cost` | Token usage of the session and in total |
| `/context` | Context window gauge |
| `/model`, `/permissions`, `/plan` | Pick model and permission mode |
| `/status`, `/doctor` | Connection status and a health check of claude, git and gh |
| `/init`, `/memory` | Create and edit `CLAUDE.md` |
| `/review`, `/security-review` | Code review and security review of the working tree |
| `/resume`, `/rename`, `/export`, `/new`, `/clear`, `/compact` | Session management (export as Markdown) |
| `/mcp`, `/agents` | Configured MCP servers and subagents |
| `/git`, `/create_repo` | Git view, create a GitHub repo |
| `/config`, `/theme`, `/language`, `/exit` | Settings |

In CLI mode, all commands of your installed `claude` CLI are available as well.

## 📦 Download

Grab the ready-made `katana-code-v0.1.0-windows-x64.exe` from [**Releases**](https://github.com/DavidLat1/katana-code/releases/latest). The file is unsigned, so Windows SmartScreen may show a warning ("More info" → "Run anyway").

## 🚀 Getting started

### Requirements

- Windows 10 or 11
- [Rust](https://rustup.rs) (current stable) if you build from source
- For CLI mode: the [Claude CLI](https://docs.anthropic.com/en/docs/claude-code), logged in via `/login`
- For API mode: an Anthropic API key (entered in Settings)
- Optional: [`git`](https://git-scm.com) and the [GitHub CLI `gh`](https://cli.github.com) for the Git features

### Build and run

```powershell
git clone https://github.com/DavidLat1/katana-code.git
cd katana-code
cargo run --release
```

The first release build takes a few minutes; after that it is fast.

### Tests

```powershell
cargo test
```

The 36 tests cover the SSE parser, the CLI stream parser, tool permissions and path boundaries, Git operations (including push/pull against a local remote), and saving/loading sessions.

## 🏗️ Architecture

```
src/
├── main.rs            App loop, window, shortcuts, wiring
├── core.rs            Shared contract: UiEvent, BackendCmd, Block, SessionConfig
├── backend/
│   ├── cli.rs         claude subprocess, stream-JSON parser, permission bridge
│   ├── api.rs         Anthropic API with SSE streaming, agent loop, prompt caching
│   └── tools.rs       Local tools with permission and path checks
├── git/
│   ├── ops.rs         Status, diff, commit, branches, stash, push/pull
│   └── repo.rs        Create GitHub repos, pull requests (via gh)
├── store/
│   ├── sessions.rs    Save, load, rename, delete sessions, CLI import
│   └── settings.rs    Settings and API key storage
└── ui/
    ├── titlebar.rs    macOS-style title bar
    ├── sidebar.rs     Sessions grouped by project, search, context menu
    ├── chat.rs        Markdown, code blocks, tool cards, permission dialog
    ├── input.rs       Input, slash palette, model/backend picker
    ├── git_panel.rs   Git view
    ├── settings_view.rs
    └── theme.rs       Palettes, fonts, widgets
```

**Stack:** Rust (edition 2024), [egui/eframe](https://github.com/emilk/egui) for the UI, `wgpu` with DX12 as renderer, `tokio` and `reqwest` for streaming and processes, `egui_commonmark` for Markdown, `keyring` for the credential store.

**Design principles**

- **One contract, two backends:** UI and backends only talk through `UiEvent` and `BackendCmd`. A new backend can be added without touching the UI.
- **The UI thread stays free:** Backends, Git and file access run in threads or on the Tokio runtime and report back over channels. The UI only repaints when something happens.
- **Atomic saves:** Sessions and settings are written to a temp file and renamed, so a crash never leaves half-written data.

## 💾 Where is my data?

Everything lives under `%APPDATA%\KatanaCode` (override with the `KATANA_DATA_DIR` environment variable): `settings.json` and the saved sessions. The API key is stored separately in the Windows Credential Manager.

## 🔒 Security

- Katana Code **never reads or transmits your Claude login**. In CLI mode the app only checks that `~/.claude/.credentials.json` exists; sign-in is handled by the `claude` CLI itself.
- The API key is stored only in the Windows Credential Manager (no plaintext fallback).
- The agent tools (`Read`, `Glob`, `Grep`, `Edit`, `Write`) refuse access to credential locations (Claude login, `.ssh`, `.aws`, `gh` token, app data), regardless of permission mode.
- New GitHub repos are created as **private** by default.
- Note: in "Bypass" mode, and for any Bash command you approve, the agent can do anything your Windows user can. Only use Bypass in projects you trust.

Found a vulnerability? Please report it as an [issue](https://github.com/DavidLat1/katana-code/issues).

## 🩺 Troubleshooting

**The app crashes on startup (`0xc0000005`)?** On some systems the Vulkan driver crashes. Katana Code therefore uses DX12 by default, with GL as a fallback. You can force a backend with `WGPU_BACKEND=dx12`, `vulkan` or `gl`.

## 🗺️ Roadmap

- [x] Pull requests in the Git view
- [x] Slash commands with their own dialogs, @ file mentions, German/English UI
- [ ] File tree and diff view directly in the chat
- [ ] Configurable keyboard shortcuts
- [ ] macOS and Linux support

## 🤝 Contributing

Issues and pull requests are welcome. Please run `cargo test` before opening a PR.

---

<div align="center">
Built with Rust 🦀 and Claude.
</div>
