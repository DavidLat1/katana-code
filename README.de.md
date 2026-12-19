<div align="center">

# Katana Code

**Eine native Desktop-App für KI-gestütztes Programmieren.**
Geschrieben in Rust. Kein Electron, keine Browser-Engine, keine Hintergrunddienste.

[Download](https://github.com/DavidLat1/katana-code/releases/latest) · [Changelog](CHANGELOG.md) · [English](README.md)

![Rust](https://img.shields.io/badge/Rust-2024-D97757?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows&logoColor=white)
![Tests](https://img.shields.io/badge/Tests-75%20bestanden-5A9E6F)
![Telemetry](https://img.shields.io/badge/Telemetrie-keine-262624)

</div>

---

Katana Code ist ein Coding-Agent als eigenständige Anwendung. Du öffnest einen Projektordner, beschreibst, was du brauchst, und der Agent liest, ändert und testet den Code direkt im Projekt. Git-Client, Diff-Ansicht und Dateibaum sind eingebaut, Terminal, Editor und Browser bleiben zu.

Die Oberfläche folgt dem ruhigen, typografischen Stil der Claude-Apps, ist aber vollständig nativ: Sie startet sofort, rendert über DX12 und braucht nur einen Bruchteil des Speichers eines Web-Clients.

## Funktionen

### Gespräch

- **Chat- und Code-Modus.** *Code* arbeitet in einem Projektordner mit vollem Werkzeugzugriff. *Chat* ist ein reines Gespräch ohne Dateizugriff.
- **Tabs.** Mehrere Sessions nebeneinander, Wechsel mit `Strg+Tab`. Neue Sessions bekommen automatisch einen kurzen Titel.
- **Gut lesbare Antworten.** Markdown mit Überschriften, Listen, Tabellen und Links; Codeblöcke mit Syntaxfarben, Kopfzeile, Kopieren und Zeilenumbruch.
- **Ruhige Werkzeuganzeige.** Aufeinanderfolgende Werkzeugaufrufe werden zu einer Zeile wie *3 Dateien gelesen · 2 bearbeitet · 1 Befehl* zusammengefasst. Die Statuszeile zeigt, was gerade passiert, und der Denkblock, wie lange das Modell nachgedacht hat.
- **Bearbeiten und neu erzeugen.** Frühere Nachrichten bearbeiten oder eine Antwort neu erzeugen; die Session wird passend zurückgesetzt. Abgeschnittene Antworten lassen sich mit einem Klick fortsetzen.
- **Anhänge.** Bilder per Dialog, Drag and Drop oder `Strg+V`; `@` öffnet die Dateisuche.

### Modelle und Anbieter

| Backend | Anmeldung | Was du bekommst |
|---|---|---|
| Claude CLI | Dein Claude-Abo über die offizielle `claude`-CLI | Alle Funktionen von Claude Code, Slash-Befehle, Nutzungslimits |
| Anthropic API | API-Key | Direktes Streaming mit eingebauten Werkzeugen und Prompt-Caching |
| OpenAI-kompatibel | API-Key | OpenRouter, OpenAI, Google Gemini, Groq, Mistral, DeepSeek, xAI, Together, Fireworks, Cerebras oder ein eigener Endpunkt |
| Lokale Modelle | Keine | Ollama und LM Studio auf dem eigenen Rechner |
| Codex CLI | Dein ChatGPT-Abo über die offizielle `codex`-CLI | Der Agent von OpenAI in einer Lese- oder Arbeitsordner-Sandbox |
| Google Antigravity | Dein Google-Konto über die offizielle `agy`-CLI | Gemini-Modelle im Plan-, Bearbeiten- oder Auto-Modus |

Das Modell lässt sich jederzeit im Eingabefeld wechseln. Wechselst du mitten im Gespräch den Anbieter, wird der bisherige Verlauf übergeben, damit das neue Modell weitermachen kann.

### Arbeiten im Projekt

- **Berechtigungsmodi.** Manuell, Änderungen annehmen, Plan, Auto und Bypass, pro Session wählbar und mit `Shift+Tab` durchschaltbar. Riskante Aktionen erscheinen als Karte mit Diff-Vorschau und Tastenantworten.
- **Werkzeuge.** `Bash`, `Read`, `Write`, `Edit`, `Glob`, `Grep`, `WebFetch` und `TodoWrite`, beschränkt auf den Projektordner.
- **Änderungen.** Jede geänderte Datei mit Diff und Verwerfen-Knopf, dazu der Dateibaum des Projekts (`Strg+Shift+D`).
- **Git-Client.** Status, Stagen, Commit mit erzeugter Nachricht, Push, Pull, Branches, Stash, Verlauf und Pull Requests. `/create_repo` veröffentlicht einen Ordner als privates GitHub-Repository.
- **Slash-Befehle.** `/usage`, `/context`, `/model`, `/permissions`, `/doctor`, `/memory`, `/resume`, `/review` und weitere, jeweils mit eigenem Dialog.

### Die App

- Nutzungslimits als Ring in der Seitenleiste, mit Warnung ab 80 % und Reset-Zeiten.
- Einstellungen mit eigener Navigation: Allgemein, Claude, KI-Anbieter, Nutzung, Tastenkürzel, GitHub, Datenschutz.
- Alle Tastenkürzel frei belegbar, Konflikte werden markiert.
- Tray-Status und Windows-Benachrichtigungen, wenn eine Aufgabe fertig ist oder eine Antwort braucht.
- Dunkles, helles oder System-Design, einstellbare Schriftgröße, Oberfläche auf Deutsch und Englisch.
- Sessions, Entwürfe, Fensterposition und Layout bleiben erhalten.

## Installation

`katana-code-<version>-windows-x64.exe` aus dem [neuesten Release](https://github.com/DavidLat1/katana-code/releases/latest) herunterladen und starten. Ein Installer ist nicht nötig.

Die Datei ist noch nicht signiert, deshalb fragt Windows SmartScreen eventuell nach (*Weitere Informationen* → *Trotzdem ausführen*).

**Voraussetzungen**

- Windows 10 oder 11
- Mindestens ein Backend: die [Claude CLI](https://docs.anthropic.com/en/docs/claude-code), ein API-Key, ein lokaler Modellserver, die Codex CLI oder Antigravity
- Optional: [`git`](https://git-scm.com) und die [GitHub CLI](https://cli.github.com) für die Git-Funktionen

## Selbst bauen

```powershell
git clone https://github.com/DavidLat1/katana-code.git
cd katana-code
cargo run --release
```

Benötigt eine aktuelle stabile [Rust-Toolchain](https://rustup.rs). Die Tests laufen mit `cargo test`; sie decken die Stream-Parser aller Backends, das Steuerprotokoll, Werkzeugrechte und Pfadgrenzen, Markdown, Git-Operationen gegen ein lokales Remote, die Anbieter-Verwaltung und das Speichern von Sessions ab.

## Tastenkürzel

Alle Kürzel lassen sich unter *Einstellungen → Tastenkürzel* ändern. Die Standardbelegung:

| Kürzel | Aktion |
|---|---|
| `Strg+N` | Neue Session |
| `Strg+Tab` / `Strg+Shift+Tab` | Nächster / vorheriger Tab |
| `Strg+W` | Tab schließen |
| `Strg+O` | Projektordner öffnen |
| `Strg+K` | Sessions durchsuchen |
| `Strg+Shift+P` | Befehlspalette |
| `Strg+Shift+I` / `E` / `M` | Modell, Aufwand, Modus |
| `Shift+Tab` | Berechtigungsmodus wechseln |
| `Strg+Shift+D` | Änderungen und Dateien |
| `Strg+Shift+G` | Git-Ansicht |
| `Strg+B` | Seitenleiste ein/aus |
| `Strg+,` | Einstellungen |
| `Esc` | Aktuelle Antwort stoppen |

## Datenschutz und Sicherheit

Katana Code hat keine Telemetrie, keine Analyse und keine Update-Abfrage. Die App verbindet sich nur mit dem Anbieter, den du auswählst.

- **Deine Anmeldungen bleiben bei den offiziellen Werkzeugen.** Die App liest nie die Login-Dateien von Claude, Codex oder Antigravity. Ob du angemeldet bist, fragt sie bei der jeweiligen CLI selbst nach.
- **API-Keys** liegen in der Windows-Anmeldeinformationsverwaltung, nie in einer Einstellungsdatei oder einem Log. Ein Key wird nur über HTTPS oder an einen Server auf deinem eigenen Rechner gesendet.
- **Die Agent-Werkzeuge** verweigern in jedem Modus den Zugriff auf Zugangsdaten (Claude-Login, `.ssh`, `.aws`, Token der GitHub CLI, die Daten der App selbst).
- **Im Chat-Modus** kann nichts geschrieben werden: Codex läuft dort schreibgeschützt, Antigravity im Plan-Modus.
- **Neue GitHub-Repositories** werden privat angelegt.
- **Deine Daten** liegen unter `%APPDATA%\KatanaCode` (Sessions und Einstellungen) und werden von der App nie hochgeladen. Mit `KATANA_DATA_DIR` lässt sich der Ort ändern.

Der Bypass-Modus und jeder freigegebene Shell-Befehl können alles, was dein Windows-Benutzer kann. Nutze ihn nur in Projekten, denen du vertraust.

Sicherheitsprobleme bitte über [GitHub Issues](https://github.com/DavidLat1/katana-code/issues) melden.

## Architektur

```
src/
├── main.rs          App-Schleife, Tabs, Tastenkürzel, Verdrahtung
├── core.rs          Vertrag zwischen UI und Backends: UiEvent, BackendCmd, Block
├── providers.rs     Anbieter, Key-Speicher, Modelllisten
├── backend/
│   ├── cli.rs       Claude CLI: Stream-JSON, Steuerprotokoll, Rechte
│   ├── api.rs       Anthropic- und OpenAI-kompatibles Streaming, Agent-Schleife
│   ├── openai.rs    OpenAI-Format und Zusammensetzen des Streams
│   ├── agent_cli.rs Codex CLI und Antigravity
│   └── tools.rs     Lokale Werkzeuge mit Rechte- und Pfadprüfung
├── git/             Git-Operationen, Repositories und Pull Requests über gh
├── store/           Sessions und Einstellungen, atomar geschrieben
└── ui/              Chat, Markdown, Eingabefeld, Seitenleiste, Einstellungen, Design
```

UI und Backends sprechen nur über `UiEvent` und `BackendCmd` miteinander, ein neuer Anbieter berührt die Oberfläche also nicht. Netzwerk, Prozesse, Git und Dateizugriffe laufen außerhalb des UI-Threads und melden sich über Kanäle zurück; das Fenster zeichnet nur neu, wenn sich etwas ändert.

**Stack:** Rust 2024, [egui/eframe](https://github.com/emilk/egui) mit `wgpu` auf DX12, `tokio`, `reqwest` mit rustls, `keyring`.

## Fehlerbehebung

**Die App schließt sich beim Start mit `0xc0000005`.** Manche Vulkan-Treiber stürzen bei der Initialisierung ab. Katana Code nutzt standardmäßig DX12 und fällt auf GL zurück; mit `WGPU_BACKEND=dx12`, `vulkan` oder `gl` lässt sich der Renderer erzwingen.

**Ein Anbieter meldet *nicht installiert*.** Die CLI installieren (`npm i -g @openai/codex` für Codex, den Antigravity-Installer für `agy`) und unter *Einstellungen → KI-Anbieter* auf *Status prüfen* klicken.

## Mitmachen

Issues und Pull Requests sind willkommen. Bitte vor einem Pull Request `cargo test` ausführen.
