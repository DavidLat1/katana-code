<div align="center">

[English](README.md) | **Deutsch**

# ⚔️ Katana Code

**Eine native, blitzschnelle Desktop-App für KI-gestütztes Programmieren mit Claude.**
Geschrieben in Rust. Kein Electron, kein Browser, kein Ballast.

![Rust](https://img.shields.io/badge/Rust-2024-D97757?logo=rust&logoColor=white)
![egui](https://img.shields.io/badge/UI-egui%200.38-262624)
![Plattform](https://img.shields.io/badge/Plattform-Windows-0078D4?logo=windows&logoColor=white)
![Renderer](https://img.shields.io/badge/Renderer-DX12%20%2F%20wgpu-5E5CE6)
![Tests](https://img.shields.io/badge/Tests-55%20bestanden-7FC88A)

</div>

---

## Was ist Katana Code?

Katana Code ist ein Coding-Agent als **eigenständige Desktop-Anwendung**: Du wählst einen Projektordner, chattest mit Claude, und Claude liest, ändert und testet Code direkt in deinem Projekt. Dazu kommt ein vollwertiger Git-Client, sodass du nie zwischen Terminal, Editor und Browser wechseln musst.

Die Oberfläche ist an die warme, ruhige Optik von Claude angelehnt, läuft aber komplett nativ. Das Ergebnis ist eine App, die sich wie ein Mac-Programm anfühlt, sofort startet und kaum Arbeitsspeicher braucht.

## ✨ Highlights

| | |
|---|---|
| 💬 **Chat und Code** | Umschalter oben in der Seitenleiste: *Code* arbeitet in einem Projektordner mit eigener Session-Liste, *Chat* ist ein reines Gespräch ohne Dateizugriff. |
| ⌨️ **Alle Claude-Code-Befehle** | 27 Slash-Befehle mit eigenen Dialogen (`/usage`, `/context`, `/model`, `/permissions`, `/doctor`, `/memory`, `/resume`, `/review`, …). `/` tippen, weiterschreiben, mit `Tab` vervollständigen. |
| 📎 **@-Dateien** | `@` öffnet eine Dateisuche, oder Dateien einfach aufs Fenster ziehen. |
| 📊 **Abo-Limits wie in der Claude-App** | 5-Stunden- und Wochenlimit als Ring in Seitenleiste und Eingabefeld, Warnung ab 80 %, Reset-Zeiten, `/usage` mit Balken. |
| 🧠 **Modell und Modus direkt im Eingabefeld** | Modell-Menü mit Suche und Denkaufwand (`Strg+Shift+I`), Modus-Menü Manuell / Edits automatisch / Plan / Auto / Ohne Rückfrage (`Strg+Shift+M`, `Shift+Tab` wechselt). Ohne Neustart der CLI. |
| ✅ **Interaktive Karten** | Plan-Bestätigung mit gerendertem Markdown, Multiple-Choice-Fragen, Berechtigungskarten mit Diff-Vorschau und Tasten `1`/`2`/`3`. |
| 📝 **Reicher Chat** | Tabellen, klickbare Links, Syntax-Highlighting, angeheftete Aufgabenliste, Subagent-Fortschritt, Warteschlange, Bearbeiten und Retry mit echtem Zurückspulen der CLI, Bild-Anhänge (`Strg+V`). |
| 🗂️ **Änderungen und Dateien** | Rechte Seitenleiste (`Strg+Shift+D`) mit allen geänderten Dateien, Diff und Verwerfen, dazu ein Dateibaum. Branch und Änderungsanzahl unter dem Eingabefeld. |
| 🔔 **Windows-Integration** | Tray-Status, Windows-Benachrichtigungen, wenn Claude fertig ist oder fragt, Befehlspalette (`Strg+Shift+P`), Design folgt Windows. |
| 🌍 **Deutsch und Englisch** | Die ganze Oberfläche ist in den Einstellungen umschaltbar. |
| 🪟 **macOS-Titelleiste** | Eigene Fensterleiste mit rot/gelb/grünen Ampel-Punkten statt der Windows-Standardleiste. Ziehen zum Verschieben, Doppelklick zum Maximieren. |
| 💬 **Zwei Backends** | **CLI-Modus** nutzt dein Claude-Abo über die `claude`-CLI. **API-Modus** spricht direkt mit der Anthropic-API und bringt eigene Tools mit. |
| 🛠️ **Agent mit Werkzeugen** | `Bash`, `Read`, `Write`, `Edit`, `Glob`, `Grep`, `WebFetch` und `TodoWrite`, mit Pfadbegrenzung auf das Projekt. |
| 🔐 **Berechtigungen** | Jeder riskante Tool-Aufruf kann bestätigt oder abgelehnt werden. Der Berechtigungsmodus ist pro Session wählbar. |
| 🌿 **Integrierter Git-Client** | Status, Diff mit Farbmarkierung, Stage/Unstage/Verwerfen, Commit, Push, Pull, Fetch, Branches, Stash, Verlauf und Pull Requests. |
| 🤖 **Commit-Nachrichten per KI** | Ein Klick, und Claude schreibt die Commit-Nachricht aus deinem Diff. |
| 🚀 **Repo auf GitHub erstellen** | Mit `/create_repo` wird aus dem Projektordner ein GitHub-Repo, inklusive Push (über `gh`). |
| 💾 **Alles bleibt gespeichert** | Sessions, Fenstergröße und -position, Maximiert-Status, Seitenleisten-Breite, Theme, Schriftgröße, Modell und Backend. |
| 🌗 **Dunkel, Hell oder wie Windows** | Zwei sorgfältig abgestimmte Paletten, Schriftgröße stufenlos einstellbar. |
| 🔑 **Sicherer API-Key** | Der Key liegt in der Windows-Anmeldeinformationsverwaltung, nicht in einer Klartextdatei. |

## 🖥️ Bedienung

### Tastenkürzel

| Kürzel | Aktion |
|---|---|
| `Strg` + `N` | Neue Session |
| `Strg` + `O` | Projektordner öffnen |
| `Strg` + `B` | Seitenleiste ein-/ausblenden |
| `Strg` + `,` | Einstellungen |
| `Strg` + `Shift` + `G` | Git-Ansicht |
| `Strg` + `K` | Sessions durchsuchen |
| `Strg` + `Shift` + `P` | Befehlspalette |
| `Strg` + `Shift` + `I` / `E` / `M` | Modell, Denkaufwand, Modus |
| `Shift` + `Tab` | Modus wechseln (Manuell → Edits → Plan → Auto) |
| `Strg` + `Shift` + `D` | Änderungen und Dateien |
| `Strg` + `V` | Bild aus der Zwischenablage anhängen |
| `↑` / `↓` | Frühere Eingaben (leeres Eingabefeld) |
| `1` / `2` / `3`, `Enter`, `Esc` | Rückfrage beantworten |
| `Strg` + `+` / `-` / `0` | Schriftgröße |
| `Esc` | Claude stoppen |
| `Tab` | `/`-Befehl oder `@`-Datei vervollständigen |
| `Enter` / `Shift` + `Enter` | Senden / neue Zeile |

### Slash-Befehle

Tippe `/` im Eingabefeld, um die Befehlspalette zu öffnen (mit unscharfer Suche).

| Befehl | Wirkung |
|---|---|
| `/help` | Alle Befehle im Überblick |
| `/usage`, `/cost` | Token-Verbrauch der Session und insgesamt |
| `/context` | Auslastung des Kontextfensters |
| `/model`, `/permissions`, `/plan` | Modell und Berechtigungsmodus wählen |
| `/status`, `/doctor` | Verbindungsstatus und Check von claude, git und gh |
| `/init`, `/memory` | `CLAUDE.md` erstellen und bearbeiten |
| `/review`, `/security-review` | Code-Review und Sicherheits-Review der Änderungen |
| `/resume`, `/rename`, `/export`, `/new`, `/clear`, `/compact` | Sessions verwalten (Export als Markdown) |
| `/mcp`, `/agents` | Eingerichtete MCP-Server und Subagents |
| `/git`, `/create_repo` | Git-Ansicht, GitHub-Repo erstellen (standardmäßig privat) |
| `/config`, `/theme`, `/language`, `/exit` | Einstellungen |

Im CLI-Modus stehen zusätzlich alle Befehle der installierten `claude`-CLI zur Verfügung.

## 📦 Download

Die fertige `katana-code-v0.2.0-windows-x64.exe` gibt es unter [**Releases**](https://github.com/DavidLat1/katana-code/releases/latest). Die Datei ist nicht signiert, daher zeigt Windows SmartScreen eventuell eine Warnung („Weitere Informationen“ → „Trotzdem ausführen“).

## 🚀 Loslegen

### Voraussetzungen

- Windows 10 oder 11
- [Rust](https://rustup.rs) (aktuelle stabile Version)
- Für den CLI-Modus: die [Claude CLI](https://docs.anthropic.com/en/docs/claude-code), eingeloggt über `/login`
- Für den API-Modus: ein Anthropic-API-Key (wird in den Einstellungen hinterlegt)
- Optional: [`git`](https://git-scm.com) und die [GitHub CLI `gh`](https://cli.github.com) für die Git-Funktionen

### Bauen und starten

```powershell
git clone https://github.com/DavidLat1/katana-code.git
cd katana-code
cargo run --release
```

Der erste Release-Build dauert einige Minuten, danach geht es schnell.

### Tests

```powershell
cargo test
```

Die 55 Tests decken u. a. den SSE-Parser, den CLI-Stream-Parser und das Control-Protokoll (Limits, Nutzung, initialize, Zurückspulen), die Tool-Berechtigungen und Pfadgrenzen, Markdown, das Verkleinern von Bildern, die Git-Operationen (inklusive Push/Pull gegen ein lokales Remote) sowie Speichern und Laden von Sessions ab.

## 🏗️ Architektur

```
src/
├── main.rs            App-Schleife, Fenster, Shortcuts, Verdrahtung
├── core.rs            Gemeinsamer Vertrag: UiEvent, BackendCmd, Block, SessionConfig
├── backend/
│   ├── cli.rs         claude-Subprozess, Stream-JSON-Parser, Permission-Brücke
│   ├── api.rs         Anthropic-API mit SSE-Streaming, Agent-Loop, Prompt-Caching
│   └── tools.rs       Lokale Tools mit Berechtigungs- und Pfadprüfung
├── git/
│   ├── ops.rs         Status, Diff, Commit, Branches, Stash, Push/Pull
│   └── repo.rs        GitHub-Repo erstellen, Pull Requests (über gh)
├── store/
│   ├── sessions.rs    Sessions speichern, laden, umbenennen, löschen, CLI-Import
│   └── settings.rs    Einstellungen und API-Key-Ablage
└── ui/
    ├── titlebar.rs    macOS-Titelleiste
    ├── sidebar.rs     Sessions nach Projekt gruppiert, Suche, Kontextmenü
    ├── chat.rs        Chatliste, Tool-Karten, Plan-/Frage-/Berechtigungskarten
    ├── markdown.rs    Markdown-Parser, Tabellen, Links, Syntax-Highlighting
    ├── input.rs       Eingabefeld, Slash-Palette, Modell- und Modus-Menü
    ├── usage.rs       Abo-Limits: Ring, Balken, Banner
    ├── side_panel.rs  Änderungen und Dateibaum
    ├── attach.rs      Bild-Anhänge
    ├── palette.rs     Befehlspalette
    ├── tray.rs        Tray-Symbol und Windows-Benachrichtigungen
    ├── onboarding.rs  Einrichtung beim ersten Start
    ├── git_panel.rs   Git-Ansicht
    ├── settings_view.rs
    └── theme.rs       Paletten, Fonts, Widgets
```

**Technik:** Rust (Edition 2024), [egui/eframe](https://github.com/emilk/egui) für die Oberfläche, `wgpu` mit DX12 als Renderer, `tokio` und `reqwest` für Streaming und Prozesse, ein eigener kleiner Markdown-Parser, `image` für Anhänge, `keyring` für den Schlüsselbund.

**Design-Prinzipien**

- **Ein Vertrag, zwei Backends:** UI und Backends sprechen nur über `UiEvent` und `BackendCmd`. Ein neues Backend lässt sich ohne UI-Änderung ergänzen.
- **UI-Thread bleibt frei:** Backends, Git und Dateizugriffe laufen in Threads bzw. auf der Tokio-Runtime und melden sich über Kanäle zurück. Neu gezeichnet wird nur, wenn etwas passiert.
- **Atomares Speichern:** Sessions und Einstellungen werden über eine temporäre Datei und Umbenennen geschrieben, damit nach einem Absturz nichts halb geschrieben ist.

## 💾 Wo liegen meine Daten?

Alles liegt unter `%APPDATA%\KatanaCode` (überschreibbar mit der Umgebungsvariable `KATANA_DATA_DIR`): `settings.json` und die gespeicherten Sessions. Der API-Key liegt separat in der Windows-Anmeldeinformationsverwaltung.

## 🔒 Sicherheit

- Katana Code **liest oder sendet nie deinen Claude-Login**. Im CLI-Modus prüft die App nur, ob `~/.claude/.credentials.json` existiert; die Anmeldung übernimmt die `claude`-CLI selbst.
- Der API-Key liegt ausschließlich im Windows-Schlüsselbund (kein Klartext-Fallback).
- Die Agent-Tools (`Read`, `Glob`, `Grep`, `Edit`, `Write`) verweigern den Zugriff auf Zugangsdaten (Claude-Login, `.ssh`, `.aws`, `gh`-Token, App-Daten), unabhängig vom Berechtigungsmodus.
- Neue GitHub-Repos werden standardmäßig als **privat** angelegt.
- Hinweis: Im Modus „Bypass“ und bei jedem Bash-Befehl, den du freigibst, kann der Agent alles tun, was dein Windows-Benutzer darf. Nutze Bypass nur in Projekten, denen du vertraust.

Sicherheitslücke gefunden? Bitte als [Issue](https://github.com/DavidLat1/katana-code/issues) melden.

## 🩺 Fehlerbehebung

**Die App stürzt beim Start ab (`0xc0000005`)?** Auf manchen Systemen crasht der Vulkan-Treiber. Katana Code nutzt deshalb standardmäßig DX12 mit GL als Fallback. Mit `WGPU_BACKEND=dx12`, `vulkan` oder `gl` lässt sich das Backend bei Bedarf selbst festlegen.

## 🗺️ Roadmap

- [x] Pull Requests in der Git-Ansicht
- [x] Slash-Befehle mit eigenen Dialogen, @-Dateien, Oberfläche auf Deutsch/Englisch
- [x] Datei-Baum und Diff-Ansicht direkt im Chat
- [x] Abo-Limits, Modell- und Modus-Menü, interaktive Plan- und Berechtigungskarten
- [ ] Parallele Agents, Review-Ansicht, andere Anbieter (siehe `docs/AUDIT-UND-ROADMAP.md`)
- [ ] Konfigurierbare Tastenkürzel
- [ ] Unterstützung für macOS und Linux

## 🤝 Mitmachen

Issues und Pull Requests sind willkommen. Bitte vor einem PR `cargo test` ausführen.

---

<div align="center">
Gebaut mit Rust 🦀 und Claude.
</div>
