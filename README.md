<div align="center">

# Katana Code

**A native desktop app for AI-assisted coding.**
Built in Rust. No Electron, no browser engine, no background services.

[Download](https://github.com/DavidLat1/katana-code/releases/latest) · [Changelog](CHANGELOG.md) · [Deutsch](README.de.md)

![Rust](https://img.shields.io/badge/Rust-2024-D97757?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows&logoColor=white)
![Tests](https://img.shields.io/badge/tests-75%20passing-5A9E6F)
![Telemetry](https://img.shields.io/badge/telemetry-none-262624)

</div>

---

Katana Code is a coding agent as a standalone application. Open a project folder, describe what you want, and the agent reads, edits and tests code directly in your project. A Git client, a diff view and a file tree are built in, so terminal, editor and browser stay closed.

The interface follows the calm, typographic style of the Claude apps, but it is fully native: it starts instantly, renders through DX12 and uses a fraction of the memory of a web-based client.

## Features

### Conversation

- **Chat and Code modes.** *Code* works inside a project folder with full tool access. *Chat* is a plain conversation without file access.
- **Tabs.** Keep several sessions open side by side and switch with `Ctrl+Tab`. New sessions get a short title automatically.
- **Readable output.** Markdown with headings, lists, tables and links; code blocks with syntax highlighting, a header bar, copy and line wrapping.
- **Quiet tool activity.** Consecutive tool calls collapse into a single line such as *3 files read · 2 edited · 1 command*. The status line shows what is happening right now, and the thinking block reports how long the model thought.
- **Editing and retry.** Edit an earlier message or regenerate an answer; the session is rewound accordingly. Long answers that hit the length limit can be continued with one click.
- **Attachments.** Images via dialog, drag and drop or `Ctrl+V`; `@` opens a fuzzy file picker.

### Models and providers

| Backend | How it signs in | What you get |
|---|---|---|
| Claude CLI | Your Claude subscription, through the official `claude` CLI | Full Claude Code feature set, slash commands, plan limits |
| Anthropic API | API key | Direct streaming with built-in tools and prompt caching |
| OpenAI-compatible | API key | OpenRouter, OpenAI, Google Gemini, Groq, Mistral, DeepSeek, xAI, Together, Fireworks, Cerebras, or any custom endpoint |
| Local models | None | Ollama and LM Studio on your own machine |
| Codex CLI | Your ChatGPT subscription, through the official `codex` CLI | OpenAI's agent in a read-only or workspace sandbox |
| Google Antigravity | Your Google account, through the official `agy` CLI | Gemini models in plan, edit or auto mode |

Switch models from the composer at any time. When you move a conversation to a different provider, the transcript is handed over so the new model can continue.

### Working in a project

- **Permission modes.** Manual, Accept edits, Plan, Auto and Bypass, selectable per session and cycled with `Shift+Tab`. Risky actions appear as cards with a diff preview and keyboard answers.
- **Tools.** `Bash`, `Read`, `Write`, `Edit`, `Glob`, `Grep`, `WebFetch` and `TodoWrite`, confined to the project folder.
- **Changes panel.** Every modified file with its diff and a discard button, plus a project file tree (`Ctrl+Shift+D`).
- **Git client.** Status, staging, commit with generated messages, push, pull, branches, stash, history and pull requests. `/create_repo` publishes a folder as a private GitHub repository.
- **Slash commands.** `/usage`, `/context`, `/model`, `/permissions`, `/doctor`, `/memory`, `/resume`, `/review` and more, each with its own dialog.

### The app

- Plan limits as a ring in the sidebar, with a warning from 80 % and reset times.
- Settings with their own navigation: general, Claude, AI providers, usage, keyboard shortcuts, GitHub, privacy.
- Every keyboard shortcut can be reassigned; conflicts are highlighted.
- Tray status and Windows notifications when a task finishes or needs an answer.
- Dark, light or system theme, adjustable font size, German and English interface.
- Sessions, drafts, window position and layout are remembered.

## Installation

Download `katana-code-<version>-windows-x64.exe` from the [latest release](https://github.com/DavidLat1/katana-code/releases/latest) and run it. No installer is needed.

The executable is not code-signed yet, so Windows SmartScreen may ask for confirmation (*More info* → *Run anyway*).

**Requirements**

- Windows 10 or 11
- At least one backend: the [Claude CLI](https://docs.anthropic.com/en/docs/claude-code), an API key, a local model server, the Codex CLI or Antigravity
- Optional: [`git`](https://git-scm.com) and the [GitHub CLI](https://cli.github.com) for the Git features

## Building from source

```powershell
git clone https://github.com/DavidLat1/katana-code.git
cd katana-code
cargo run --release
```

Requires a current stable [Rust toolchain](https://rustup.rs). Run the test suite with `cargo test`; it covers the stream parsers of every backend, the control protocol, tool permissions and path boundaries, Markdown, Git operations against a local remote, provider handling and session storage.

## Keyboard shortcuts

All shortcuts can be changed under *Settings → Keyboard shortcuts*. The defaults:

| Shortcut | Action |
|---|---|
| `Ctrl+N` | New session |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+W` | Close tab |
| `Ctrl+O` | Open project folder |
| `Ctrl+K` | Search sessions |
| `Ctrl+Shift+P` | Command palette |
| `Ctrl+Shift+I` / `E` / `M` | Model, effort, mode |
| `Shift+Tab` | Cycle permission mode |
| `Ctrl+Shift+D` | Changes and files |
| `Ctrl+Shift+G` | Git view |
| `Ctrl+B` | Toggle sidebar |
| `Ctrl+,` | Settings |
| `Esc` | Stop the current answer |

## Privacy and security

Katana Code has no telemetry, no analytics and no update check. It only connects to the provider you select.

- **Your logins stay with the official tools.** The app never reads the login files of Claude, Codex or Antigravity. It only checks whether you are signed in by asking the CLI itself.
- **API keys** are stored in the Windows Credential Manager, never in a settings file or log. A key is only ever sent over HTTPS, or to a server on your own machine.
- **Agent tools** refuse to touch credential locations (Claude login, `.ssh`, `.aws`, the GitHub CLI token, the app's own data) in every permission mode.
- **Chat mode** cannot write files: Codex runs read-only there and Antigravity in plan mode.
- **New GitHub repositories** are created as private.
- **Your data** lives under `%APPDATA%\KatanaCode` (sessions and settings) and is never uploaded by the app. Set `KATANA_DATA_DIR` to move it.

Bypass mode, and any shell command you approve, can do whatever your Windows user can. Use it only in projects you trust.

Please report security issues through [GitHub issues](https://github.com/DavidLat1/katana-code/issues).

## Architecture

```
src/
├── main.rs          App loop, tabs, shortcuts, wiring
├── core.rs          Contract between UI and backends: UiEvent, BackendCmd, Block
├── providers.rs     Provider registry, key storage, model lists
├── backend/
│   ├── cli.rs       Claude CLI: stream JSON, control protocol, permissions
│   ├── api.rs       Anthropic and OpenAI-compatible streaming, agent loop
│   ├── openai.rs    OpenAI wire format and stream assembly
│   ├── agent_cli.rs Codex CLI and Antigravity
│   └── tools.rs     Local tools with permission and path checks
├── git/             Git operations, repositories and pull requests via gh
├── store/           Sessions and settings, written atomically
└── ui/              Chat, Markdown, composer, sidebar, settings, theme
```

The UI and every backend communicate only through `UiEvent` and `BackendCmd`, so a new provider does not touch the interface. Network, processes, Git and file access run off the UI thread and report back over channels; the window only repaints when something changes.

**Stack:** Rust 2024, [egui/eframe](https://github.com/emilk/egui) with `wgpu` on DX12, `tokio`, `reqwest` with rustls, `keyring`.

## Troubleshooting

**The app closes on startup with `0xc0000005`.** Some Vulkan drivers crash during initialisation. Katana Code uses DX12 by default and falls back to GL; you can force a renderer with `WGPU_BACKEND=dx12`, `vulkan` or `gl`.

**A provider reports *not installed*.** Install the CLI (`npm i -g @openai/codex` for Codex, the Antigravity installer for `agy`) and press *Check status* under *Settings → AI providers*.

## Contributing

Issues and pull requests are welcome. Please run `cargo test` before opening a pull request.
