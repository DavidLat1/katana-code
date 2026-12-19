# Changelog

All notable changes to Katana Code are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Each version heading must be written as `## [X.Y.Z] - YYYY-MM-DD`. The release workflow uses the section for the tag as the GitHub release notes.

## [Unreleased]

### Added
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
- Model, mode and stop use the CLI control protocol: no restart, prompt cache kept.
- Chat mode runs in default mode with write tools blocked instead of plan mode.

### Fixed
- Parallel permission requests are queued instead of lost; stopping clears them.
- Renaming and deleting Claude CLI sessions works.
- Sessions are saved during long answers.
- Greeting uses the real local time.
- The context gauge uses the last request and the model's real context window.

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
