# Changelog

All notable changes to Katana Code are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Each version heading must be written as `## [X.Y.Z] - YYYY-MM-DD`. The release workflow uses the section for the tag as the GitHub release notes.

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
