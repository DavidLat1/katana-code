# Changelog

All notable changes to Katana Code are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Each version heading must be written as `## [X.Y.Z] - YYYY-MM-DD`. The release workflow uses the section for the tag as the GitHub release notes.

## [Unreleased]

## [0.3.5] - 2026-12-30

### Added
- The No folder section in the sidebar (Code mode) is always visible and has its own + button: start a code session without picking a project first. These sessions run in a neutral folder of the app (`workspace` in the data folder) that never shows up as a project.

### Changed
- While dragging a session out of its folder, the No folder section is highlighted instead of the whole list.

### Fixed
- The + button on a project starts a new session right away and no longer opens an older session of that project in an extra tab.

## [0.3.4] - 2026-12-30

### Added
- Drag sessions in the sidebar (Code mode): drop one on another project folder to move it there, next to the folders to take it out of its folder, or on Pinned to pin it. The target is highlighted while dragging and the list scrolls at its edges. The same is available in the row menu (Remove from folder, Back to the original folder). Only the place in the sidebar changes; the session keeps working in its original project directory.

### Fixed
- Pinned or archived Claude CLI sessions keep that state when they are opened or renamed for the first time.

## [0.3.3] - 2026-12-20

### Added
- Updates inside the app: Katana checks GitHub once at startup and shows a notice when a new version is out. Settings → About lists all releases with their changelog, and Update now downloads the new version, swaps it in place and restarts – no manual download needed anymore. Open tabs are kept. This works from this version on; 0.3.2 has to be updated by hand once.
- Open tabs come back after a restart, including the active one.
- Drag tabs to reorder them.
- `Ctrl+1` … `Ctrl+8` jump to the tab at that position, `Ctrl+9` to the last tab.
- The EXE carries the Katana logo, so a pinned taskbar shortcut and Explorer show it, plus product name and version in the file details.

### Changed
- The composer grows with longer messages up to half the window height before it scrolls.
- Closing the app ends every Claude session it started, including everything those started (MCP servers, language servers, shell commands), also after a crash. The same applies to Codex and Antigravity.

### Fixed
- Closing another tab with its × while a different tab is active works reliably. The × used to flicker away under the pointer, so the click selected the tab instead.

## [0.3.2] - 2026-12-20

### Added
- Projects in the sidebar like in the Claude Code app: in Code mode every project folder is a collapsible group with its sessions (newest five, Show all for the rest), a `+` on hover starts a new session in that project, and `+` next to Projects opens a folder.
- Pin button on every session row (on hover). Pinned sessions stay at the top, in Code mode from all projects.
- Skills in the `/` menu: skills from the Claude CLI (your own, project and plugin skills) and from the Claude desktop app, each with its source and description. Type `/name` followed by the task. The Claude CLI runs its own skills itself; desktop skills and all other models (API, OpenAI-compatible providers, Codex, Antigravity) get the skill instructions with the request, and models that can read files also get the skill folder.
- Effort slider in the model menu: drag or click from Default to Max, the colour, level name and short description change as you move it. Arrow keys work while the pointer is over it.

### Changed
- Much lighter start and idle: about 125 MB of memory instead of about 390 MB, and roughly a third of the CPU time at startup.
  - OpenGL renderer instead of DX12, with an automatic fallback to DX12 if OpenGL is not available.
  - Fonts for Chinese, Japanese and Korean (about 33 MB) load only when such text appears, and the system font scan at startup is gone.
  - Codex and Antigravity are only looked up on the PATH at startup; version, sign-in and quota are checked when you open the settings page.
  - The usage-limit and title queries start the Claude CLI in a minimal mode without plugins, hooks and language servers.
  - The Claude CLI history is cached per file and the sidebar is only rebuilt when something changed. Git status and history scans run less often while the window is in the background.
- Claude CLI sessions from the app's internal chat folder now show up under Chat instead of as a project.
- Model menu is easier to scan: each provider is a collapsible group that shows the active model or the number of models. Only Claude and the provider in use start expanded, and searching opens every group with matches.
- The model menu never extends past the window edge: the model list scrolls while search, effort and connection stay in place.
- The mode picker was removed from the plus menu, since the mode chip next to the model picker already offers it.

### Fixed
- `Shift+Enter` inserts a new line instead of sending the message.

## [0.3.1] - 2026-12-19

### Changed
- Usage limits now update live: right after the app starts, every 5 minutes while the window is in front (every 15 minutes in the background) and when you return to the window. No open chat session is needed: Katana asks a short-lived Claude CLI for the limits without sending a prompt, so no tokens are used.

## [0.3.0] - 2026-12-19

### Added
- Tabs: several sessions side by side, `Ctrl+Tab`, `Ctrl+Shift+Tab` and `Ctrl+W`.
- Automatic short titles for new sessions.
- Freely assignable keyboard shortcuts with conflict detection.
- OpenAI-compatible providers with API keys: OpenRouter, OpenAI, Google Gemini, Groq, Mistral, DeepSeek, xAI, Together, Fireworks, Cerebras, custom endpoints, plus local Ollama and LM Studio.
- Codex CLI and Google Antigravity as backends, signed in through their official CLIs.
- Conversation handover when switching to a different provider.
- Settings with side navigation and separate pages.
- Grouped tool calls, a live status line, thinking duration and vector icons in tool cards.
- Code blocks with header bar, copy confirmation and line wrap toggle.
- Draft per session, Continue button for cut-off answers, New reply pill when scrolled up, collapsed long messages.
- Font fallback for Chinese, Japanese and Korean text.
- Plan usage limits like the Claude app: ring in sidebar and composer, warning from 80 %, blocked send at the limit, `/usage` with bars and reset times.
- Model menu in the composer with search and effort, mode menu with Auto mode, `Shift+Tab` cycles the mode.
- Plan approval card, AskUserQuestion with option buttons, permission cards with three answers, keys and diff preview.
- Pinned task list, subagent progress, message queue while Claude works, prompt history.
- Markdown tables, clickable links and syntax highlighting.
- Image attachments (dialog, drag and drop, `Ctrl+V`), edit an earlier message, retry that replaces the answer.
- Sidebar date groups, pin, archive and a clickable menu per session.
- Right panel with changes (diff, discard) and file tree, branch below the composer.
- Tray status, Windows notifications, command palette (`Ctrl+Shift+P`), theme that follows Windows, app icon.
- First-run setup card, CLI path with test button, global CLAUDE.md editor, privacy actions.
- Duration, tokens and cost under each answer.

### Changed
- Refined chat typography: semibold and real italic faces, headings, lists and inline code.
- README rewritten.
- Model, mode and stop use the CLI control protocol: no restart, prompt cache kept.
- Chat mode runs in default mode with write tools blocked instead of plan mode.

### Fixed
- Parallel permission requests are queued instead of lost; stopping clears them.
- Renaming and deleting Claude CLI sessions works.
- Sessions are saved during long answers.
- Greeting uses the real local time.
- The context gauge uses the last request and the model's real context window.

### Security
- API keys are only sent over HTTPS or to a server on the local machine.
- Codex runs read-only and Antigravity in plan mode in Chat mode.

## [0.2.0] - 2026-12-19

### Added
- Slash command system with a new composer and toast notifications.
- Pull requests panel, drag and drop for files, and a finish notification.
- Language setting.
- Claude CLI sessions are shown in Recents.
- Jump-to-latest button.
- GitHub Actions workflow that builds the Windows exe and attaches it to a release.

### Changed
- Redesigned sidebar and window chrome.
- Narrower composer.
- Centered columns snap to whole pixels.
- README updated for slash commands, Chat/Code mode, language and pull requests.

### Fixed
- The app no longer quits when typing `@` on German keyboards.
- Enter in the search field works correctly.
- Blurry rendering in windowed mode.
- Rounded window corners on Windows 11 are restored.

### Security
- The real `~/.claude` credentials file is always blocked.

## [0.1.0] - 2026-12-18

- First release.
