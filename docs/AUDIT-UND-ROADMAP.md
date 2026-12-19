# Katana Code – Komplett-Audit & Roadmap zur 1:1-Parität mit der Claude-App

Stand: 19.12.2026 · Version 0.2.0 · Geprüft: der gesamte Quellcode unter `src/` (~7000 Zeilen), README, Release-Workflow, Claude CLI 2.1.353

Ziel: Katana Code soll sich anfühlen wie die Claude Desktop-App / Claude Code. Das heißt: Nutzungslimits sichtbar, Modell und Modus direkt
im Eingabefeld umschaltbar, Berechtigungen und Pläne bequem bestätigen und eine vollständige Chat-Oberfläche.

Legende: **[BUG]** = Fehler im aktuellen Code · **[FEHLT]** = Funktion fehlt im Vergleich zur Claude-App · **[UX]** = funktioniert, ist aber umständlich
Priorität: **P0** = sofort (stört täglich) · **P1** = wichtig für Parität · **P2** = nice to have

---

## 0. Die drei Hauptbaustellen (aus deinem Feedback)

| # | Problem heute | Wie es in der Claude-App ist | Priorität |
|---|---|---|---|
| 1 | **Nutzungslimits unsichtbar.** Es gibt nur einen Token-Zähler (Sidebar unten, `/usage`). Man sieht nicht, wie viel vom Abo verbraucht ist. | Anzeige „x % vom 5-Stunden-Limit verbraucht, setzt um 18:00 zurück“ und Wochenlimit, Warnung ab ~80 %, klare Meldung bei erreichtem Limit. | P0 |
| 2 | **Modell-Auswahl ist ein Dialog** statt eines Dropdowns direkt unten am Eingabefeld. Liste ist fest im Code, zeigt Duplikate (opus + claude-opus-5-5), kein Fable, kein „Standard“. Wechsel tötet den laufenden Claude-Prozess. | Dropdown direkt im Composer: Modellname + kurze Beschreibung, aktuelles Modell mit Häkchen, Wechsel sofort, auch in einem ganz neuen Fenster vor der ersten Nachricht. | P0 |
| 3 | **Modus (Auto / Accept edits / Plan / Bypass) nicht richtig umschaltbar.** Den „Auto“-Modus gibt es gar nicht, Shift+Tab fehlt, im Chat-Modus ist der Chip ausgeblendet, Wechsel startet den Prozess neu. | Modus-Chip unten links, Shift+Tab rotiert durch die Modi, farbige Anzeige (z. B. „⏵⏵ accept edits on“, „⏸ plan mode on“), Wechsel ohne Neustart. | P0 |

| 4 | **Nur Claude nutzbar.** Andere Anbieter (OpenRouter, Google, Groq, OpenAI, lokal) und Abo-Logins wie ChatGPT fehlen. | – (eigenes Ziel, über das Original hinaus) | P1 |

Details und konkrete Umsetzung: Abschnitte 2.1–2.3, Ziel 4 in Abschnitt 9.

---

## 1. Gefundene Fehler im aktuellen Code

### 1.1 Backend / Claude CLI

- [ ] **[BUG][P0] Mehrere gleichzeitige Berechtigungsanfragen gehen verloren.** `main.rs:464` setzt `l.perm = Some(...)` und überschreibt damit eine noch offene Anfrage. Fragt Claude zwei Tools parallel an, wird die erste nie beantwortet und die CLI wartet endlos (die App hängt in „Arbeitet…“).
  → `perm: Option<PermissionView>` durch eine Warteschlange `VecDeque<PermissionView>` ersetzen und Karten nacheinander anzeigen.
- [ ] **[BUG][P0] Stoppen lässt die Berechtigungskarte stehen.** `main.rs:745` (Stop-Button) und `main.rs:694` (Esc) leeren `l.perm` nicht. Nach dem Stoppen bleibt eine tote Karte sichtbar; ein Klick darauf geht ins Leere.
- [ ] **[BUG][P1] Stoppen tötet den ganzen Prozess** (`cli.rs:426-437`). Danach startet die nächste Nachricht neu mit `--resume`. Das kostet Zeit, und der Prompt-Cache ist weg. Die CLI kennt einen eigenen Abbruch-Befehl (`control_request` mit `subtype: "interrupt"`), mit dem der Prozess weiterläuft.
- [ ] **[BUG][P1] Modell- oder Moduswechsel startet die CLI neu** (`main.rs:299-314` → `restart()`), auch mitten in einer laufenden Antwort. Die Antwort bricht dann ohne Hinweis ab. Die CLI unterstützt `control_request` mit `set_model` / `set_permission_mode` ohne Neustart (siehe 2.2/2.3).
- [ ] **[BUG][P1] `rate_limit_event` wird verworfen** (`cli.rs:210`, der Test `garbage_ignored` in `cli.rs:614` erzwingt das sogar). Genau dieses Event liefert die Daten für die Nutzungslimits → siehe 2.1.
- [ ] **[BUG][P1] Kontextanzeige ist vermutlich zu hoch.** `last_context` = `input_tokens + cache_*` aus der `result`-Zeile (`cli.rs:180`, `main.rs:467`). `result.usage` summiert alle API-Aufrufe eines Turns. Bei 10 Tool-Aufrufen erscheint also der zehnfache Kontext. Richtig: die `usage` der **letzten** `assistant`-Nachricht bzw. von `message_start` nehmen. *(Beim Umsetzen mit einem Roh-Log prüfen.)*
- [ ] **[BUG][P1] Kontextfenster fest auf 200k** (`input.rs:287`, `commands.rs:108`). Modelle mit 1M-Kontext zeigen dann falsche Prozentwerte. → Fenstergröße pro Modell (Tabelle bzw. aus dem `initialize`-Response der CLI).
- [ ] **[BUG][P2] `SessionInit.model` wird ignoriert** (`main.rs:455`). Der Chip zeigt den Alias „Sonnet“ statt des echten Modells („Sonnet 5.5“).
- [ ] **[BUG][P2] Subagent-Ausgaben werden komplett verschluckt** (`cli.rs:81`, `is_sub`). Bei einem `Task`/`Agent`-Tool sieht man minutenlang nur „läuft“ und keinerlei Fortschritt.
- [ ] **[BUG][P2] Chat-Modus läuft im Plan-Modus** (`main.rs:204`). Claude kann darin `ExitPlanMode` aufrufen oder einen Plan statt einer Antwort liefern. Besser: Modus `default`, Schreib-Tools per `--disallowedTools` sperren.
- [ ] **[BUG][P2] Fehlermeldungen des Backends nur auf Deutsch** (`cli.rs`, `api.rs`, Git-Meldungen in `main.rs:519-538`). Bei englischer Oberfläche erscheinen sie trotzdem deutsch. Die Toast-Farbe hängt am Präfix „Fehler“ (`main.rs:587`).

### 1.2 Sessions / Speichern

- [ ] **[BUG][P0] Umbenennen und Löschen von CLI-Sessions schlägt still fehl.** Die IDs heißen `cli:<uuid>`. `valid_id()` (`sessions.rs:40`) lehnt den Doppelpunkt ab, `rename` → `save` und `delete` liefern einen Fehler, und `main.rs:669/671` ignoriert ihn (`let _ =`). Die Session bleibt unverändert in der Liste.
  → Beim Umbenennen eine lokale Kopie mit neuer UUID anlegen (`cli_session_id` behalten); „Löschen“ bei CLI-Sessions als „Ausblenden“ umsetzen (Liste ausgeblendeter IDs in den Settings).
- [ ] **[BUG][P1] Fehler beim Öffnen einer Session landen im Git-Infofeld** (`main.rs:254` → `self.git.info`). Der Nutzer sieht ihn nie. → Toast.
- [ ] **[BUG][P1] Während eine Antwort läuft, wird nicht gespeichert** (`main.rs:482`, `!l.running`). Bei einem Absturz in einer 10-Minuten-Antwort ist der ganze Turn weg. → Auch während des Laufs alle ~10 s speichern.
- [ ] **[BUG][P2] Begrüßung mit festem UTC+1** (`chat.rs:371`). Im Sommer (MESZ) und außerhalb Europas stimmt „Guten Morgen/Abend“ nicht. → Lokale Zeit über die Windows-API (`GetLocalTime`) oder `chrono`.
- [ ] **[BUG][P2] „Erneut senden“ hängt die Antwort an**, statt die alte zu ersetzen (`main.rs:736-739`). In der Claude-App ersetzt „Retry“ die letzte Antwort.

### 1.3 UI

- [ ] **[BUG][P2] Links im Markdown sind nicht klickbar** (`chat.rs:98-110`): Sie werden nur unterstrichen dargestellt.
- [ ] **[BUG][P2] Tabellen werden als Rohtext im Codeblock gezeigt** (`chat.rs:168-174`).
- [ ] **[UX][P1] Token-Zahl in der Sidebar ist irreführend.** Sie summiert alle Sessions inklusive Cache-Lesezugriffen (`main.rs:627`, `sessions.rs:105`), dadurch entstehen riesige Zahlen ohne Aussage. → Ersetzen durch die Limit-Anzeige (2.1).
- [ ] **[UX][P1] Während Claude arbeitet, kann man nichts senden** (`input.rs:307`). Claude Code erlaubt es, Nachrichten in eine Warteschlange zu stellen, die nach dem Turn gesendet werden.

### 1.4 Toter Code / Aufräumen

- [ ] `egui_commonmark` steht in `Cargo.toml`, wird aber nirgends benutzt → entfernen oder für das neue Markdown nutzen.
- [ ] `Settings.claude_cli_path` wird nie verwendet (`cli.rs:305` startet fest `"claude"`) → in den Einstellungen anbieten oder entfernen.
- [ ] `Settings.hotkeys` ist ein reiner Platzhalter.
- [ ] `total_cost_usd` und `duration_ms` werden berechnet, aber nirgends angezeigt.
- [ ] `p_unused()` in `cli.rs:504`, `group_by_project`/`list_all` in `sessions.rs` werden nur in Tests benutzt.
- [ ] README: Download-Link nennt noch `v0.1.0`, Version ist 0.2.0.

---

## 2. Die Hauptfunktionen – konkrete Umsetzung

### 2.1 Nutzungslimits wie in der Claude-App (P0)

**Datenquelle (CLI-Modus / Abo):** Die CLI schickt im stream-json-Ausgang Zeilen vom Typ `rate_limit_event`. Sie werden heute ignoriert (`cli.rs:210`).
Inhalt laut CLI (Feldnamen beim Umsetzen per Roh-Log bestätigen): ein Objekt `rate_limit_info` mit
`status` (`allowed` / `allowed_warning` / `rejected`), Limit-Typ (`five_hour`, `seven_day`, `seven_day_opus`/`_sonnet`, `overage`),
Auslastung `utilization` (0–1), Reset-Zeitpunkt `resetsAt`/`resets_at` (Unix-Sekunden) und Overage-Infos.
Laut CLI-Binärdatei altert Claude Code den Wert nicht, also muss `resets_at` selbst mit der Uhr verglichen werden.
In CLI 2.1.353 kommen diese Bezeichner vor: `SDKRateLimitInfo` mit `rateLimitType` (Werte `five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`; laut CLI können neue hinzukommen), `resetsAt`, `isUsingOverage`, `overageInUse`.
Auch API-Retries, die auf das Limit warten, tragen `rate_limit_type` und `resets_at` (Unix-Sekunden). Damit lässt sich „wartet auf Limit-Reset bis 18:00“ anzeigen.

**Sicherheit:** Die Daten **nicht** über die OAuth-Usage-API holen, denn dafür müsste die App `.credentials.json` lesen, und das verbietet die Sicherheitsregel im README. Das Event aus dem CLI-Stream reicht.

**Aufgaben**
- [ ] Schritt 0: Debug-Schalter `KATANA_LOG_RAW=1`, der alle CLI-Zeilen nach `%APPDATA%\KatanaCode\logs\cli-raw.jsonl` schreibt. Damit die echten Feldnamen von `rate_limit_event`, `result.usage` und `control_response` bestätigen.
- [ ] `core.rs`: neues Event `UiEvent::RateLimit(RateLimitInfo)` mit `kind`, `status`, `utilization: Option<f32>`, `resets_at: Option<u64>`, `using_overage: bool` (nur additiv, so wie es `core.rs` vorschreibt).
- [ ] `cli.rs::parse_line`: `rate_limit_event` parsen und den Test `garbage_ignored` anpassen. Neuer Test mit einer Beispielzeile.
- [ ] `App`: global (nicht pro Session) `limits: HashMap<Kind, RateLimitInfo>` halten und in `settings.json` cachen, damit beim Start der letzte Stand sichtbar ist (mit Zeitstempel, „Stand vor 5 Min“).
- [ ] **Plan-Nutzungsring** wie in der Desktop-App: ein kleiner Ring unten in der Sidebar (neben Name/Einstellungen) und unter dem Composer. Ein Klick öffnet ein Popover mit allen Limits. Die Warnschwellen sollen dieselben Prozentwerte nutzen wie claude.ai (so macht es seit Dezember 2026 auch die VS-Code-Erweiterung).
- [ ] **Kontext-Meter mit Kategorien:** Ein Klick auf den Kontext-Ring zeigt die Aufteilung (System-Prompt, Tools, MCP, Memory/CLAUDE.md, Nachrichten, frei), so wie `/context` in der CLI. Dazu der Hinweis, ab wann automatisch zusammengefasst wird (bei 1M-Modellen ca. 400k, einstellbar über `/autocompact`).
- [ ] **Sidebar-Footer:** Token-Badge ersetzen durch einen kleinen Balken „5 h: 42 % · Woche: 18 %“. Beim Hover erscheint „Setzt zurück um 18:00 (in 2 Std 14 Min)“.
- [ ] **Composer:** Ab 80 % ein dezenter Hinweis über dem Eingabefeld („Du hast 85 % deines 5-Stunden-Limits verbraucht – Reset 18:00“). Bei `rejected` ein roter Banner „Limit erreicht – wieder verfügbar um 18:00“, Senden deaktiviert, mit Countdown.
- [ ] **`/usage`-Dialog neu:** oben Abo-Limits mit Balken (5 h, Woche, ggf. Opus-Woche) und Reset-Zeiten, darunter „Diese Session“: Turns, Dauer, Tokens (Eingabe, Ausgabe, Cache getrennt). Im **API-Modus** zusätzlich Kosten in $ (Session, heute, gesamt), denn dort zahlt man pro Token.
- [ ] **Einstellungen → „Nutzung“:** eigene Karte mit denselben Balken und einem Link auf die Abo-Seite im Browser.
- [ ] **API-Modus:** Header `anthropic-ratelimit-*` der Antworten auswerten (Requests/Tokens remaining, reset) und gleich darstellen. Kosten aus `cost_usd()` (`api.rs:172`) anzeigen.
- [ ] Fehlertext der CLI bei Limit („usage limit reached …“) erkennen und als Limit-Banner statt als rote Fehlerbox darstellen.

### 2.2 Modell-Auswahl direkt im Eingabefeld (P0)

**Aufgaben**
- [ ] Tastenkürzel wie in der Desktop-App: **Strg+Shift+I** öffnet das Modell-Menü, **Strg+Shift+E** das Effort-Menü. Im Menü ein **Suchfeld** (gibt es seit CLI 2.1.334 auch in `/model`).
- [ ] Modell-Chip (`input.rs:264`) öffnet ein **Popup-Menü direkt über dem Chip** (`egui::Popup::menu`, wie schon beim Backend-Chip in `input.rs:267`) statt des großen Dialogs. `/model` ohne Argument öffnet dasselbe Popup.
- [ ] Einträge: **Standard (empfohlen)**, **Opus 5.5**, **Sonnet 5.5**, **Haiku 5.5**, **Fable 5.2**. Je Eintrag Name, eine Zeile Beschreibung und ein Häkchen beim aktiven Modell. Keine Duplikate aus Alias und fester Version, die IDs bleiben intern.
- [ ] Modellliste dynamisch: Die CLI liefert per `control_request` `initialize` die verfügbaren Befehle und Modelle (wie `supportedModels()` im Agent SDK). Nur wenn das nicht klappt, auf eine feste Liste zurückfallen. *(Antwortformat per Roh-Log prüfen.)*
- [ ] Wechsel **ohne Neustart**: per stdin `{"type":"control_request","request_id":"…","request":{"subtype":"set_model","model":"…"}}`. Neustart nur als Fallback und nie mitten in einem Turn: Wenn `running`, den Wechsel bis `TurnDone` vormerken und mit einem Toast melden.
- [ ] In einer **neuen, leeren Session** muss die Auswahl sofort wirken. Heute startet `set_model` einen nicht vorhandenen Prozess neu, das ist harmlos, aber den Code klarer machen. Die Auswahl wird Standard für neue Sessions (heute schon über `default_model`), mit Option in den Einstellungen „Pro Session merken / Global“.
- [ ] Chip zeigt das **tatsächliche** Modell aus `SessionInit.model` (heute ignoriert).
- [ ] **Denkaufwand / Extended Thinking** wie in der App: kleiner Schalter „Nachdenken“ bzw. Effort-Stufe (niedrig / mittel / hoch) im selben Popup. CLI: `--effort` bzw. `set_max_thinking_tokens`-Control-Request; API: `thinking`/`effort`-Parameter in `api.rs:177`.
- [ ] Einstellungen → Modell-ComboBox (`settings_view.rs:104`): dieselben Anzeigenamen statt roher IDs.

### 2.3 Modus-Umschaltung: Auto / Accept edits / Plan / Bypass (P0)

**Heute:** `PermissionMode` kennt nur `Default, AcceptEdits, Plan, BypassPermissions` (`core.rs:19`). Der Chip öffnet einen Dialog, jeder Wechsel startet den Prozess neu, im Chat-Modus fehlt der Chip.

**Offizielle Modi in der Claude Code Desktop-App** (Anzeigename → CLI-Wert):
**Manual** → `default` (fragt vorher, zeigt Diff) · **Accept edits** → `acceptEdits` (Edits und einfache Dateibefehle wie `mkdir`/`mv` automatisch) ·
**Plan** → `plan` · **Auto** → `auto` (ein Klassifikator im Hintergrund prüft Aktionen statt Routine-Rückfragen; ausgegraut, wenn nicht verfügbar) ·
**Bypass permissions** → `bypassPermissions` · **dontAsk** → `dontAsk` (erscheint nur, wenn er als `permissions.defaultMode` in den Settings steht).
In der Desktop-App öffnet **Strg+Shift+M** das Modus-Menü; Shift+Tab gibt es dort nicht. In der CLI rotiert Shift+Tab. Katana Code soll beides können.

**Aufgaben**
- [ ] `PermissionMode` um **`Auto`** und **`DontAsk`** erweitern. In `cli.rs::mode_str` auf `auto`/`dontAsk` abbilden. Beim Start prüfen, ob die installierte CLI den Modus kennt (über `initialize` oder eine Fehlermeldung), und nicht verfügbare Modi im Menü ausgrauen, so wie es die Desktop-App macht.
- [ ] Anzeigenamen wie im Original übernehmen: Manual / Accept edits / Plan / Auto / Bypass permissions (DE: Manuell / Edits automatisch / Plan / Auto / Ohne Rückfrage).
- [ ] **Strg+Shift+M** öffnet das Modus-Menü (1–9 wählt einen Eintrag), **Shift+Tab** rotiert wie in der CLI: Manual → Accept edits → Plan → Auto → Manual. Bypass nur bewusst über das Menü, mit Warnhinweis.
- [ ] Modus auch im **„+“-Menü** des Composers erreichbar machen (wie in der Desktop-App).
- [ ] Modus-Chip als **Popup-Menü** (wie beim Modell) mit Icon und Farbe:
  - Fragen (neutral)
  - ⏵⏵ Edits automatisch (grün/akzent)
  - ⏸ Plan (blau)
  - ⚡ Auto (violett)
  - ⚠ Autonom/Bypass (rot)
  Chip-Text farbig, damit man den aktiven Modus sofort sieht. Ein Hinweis unter dem Composer wie in Claude Code: „⏵⏵ Edits automatisch an (Shift+Tab zum Wechseln)“.
- [ ] Wechsel **ohne Neustart** per `control_request` `set_permission_mode`. Wechselt die CLI selbst den Modus (z. B. nach Bestätigen eines Plans), den Chip nachziehen; das kommt über `system`-Zeilen bzw. die `control_response`.
- [ ] API-Backend: `Auto` sinnvoll abbilden (z. B. Lesen + Edits im Projekt erlauben, Bash weiter fragen) in `tools.rs::decision`.
- [ ] Im Chat-Modus den Chip ausgeblendet lassen, die Sperre der Schreib-Tools aber über `--disallowedTools` lösen (siehe Bug 1.1).

---

## 3. Fehlende Funktionen für 1:1-Parität

### 3.1 Berechtigungen & Rückfragen (P0/P1)

- [ ] **[FEHLT][P0] Plan bestätigen (ExitPlanMode).** Heute erscheint der Plan als rohe JSON-Berechtigungskarte. Gewünscht: Plan als gerendertes Markdown in einer Karte, darunter die Buttons **„Ja, Edits automatisch“**, **„Ja, jede Änderung bestätigen“**, **„Nein, weiter planen“** (mit Textfeld für Feedback). Danach den Modus entsprechend setzen.
- [ ] **[FEHLT][P0] AskUserQuestion-Tool.** Claude stellt Multiple-Choice-Fragen; heute sieht man nur JSON. Gewünscht: Frage plus Options-Buttons plus „Andere…“-Freitext. Antwort per `updatedInput` (mit `answers`) zurückgeben.
- [ ] **[FEHLT][P1] Mehr Antwortmöglichkeiten auf der Berechtigungskarte:**
  1. „Ja“
  2. „Ja, und für diese Session nicht mehr fragen“ (nutzt die `permission_suggestions` aus dem `can_use_tool`-Request und gibt sie als `updatedPermissions` zurück)
  3. „Nein, und Claude sagen, was anders gemacht werden soll“ (Freitext wird als `message` beim Deny mitgegeben)
  Tastatur: `1`/`2`/`3`, `Enter` = Ja, `Esc` = Nein.
- [ ] **[FEHLT][P1] Diff-Vorschau in der Berechtigungskarte** bei Edit/Write (heute nur der Dateipfad). Den vorhandenen `diff_view` aus `chat.rs:652` wiederverwenden.
- [ ] **[FEHLT][P2] Berechtigungsregeln verwalten:** `/permissions` zeigt die Allow-/Deny-Regeln aus `.claude/settings.json` und `settings.local.json` und erlaubt es, sie hinzuzufügen oder zu löschen.

### 3.2 Chat-Darstellung (P1)

- [ ] **[FEHLT] Richtiges Markdown:** Tabellen als Raster, klickbare Links, verschachtelte Listen, Checkboxen, fett+kursiv kombiniert, Inline-Code in Überschriften. Entweder `egui_commonmark` wirklich nutzen oder den eigenen Parser mit `pulldown-cmark` ausbauen. Den Cache-Mechanismus (`MdEntry`) behalten.
- [ ] **[FEHLT] Syntax-Highlighting** in Codeblöcken (z. B. `syntect` oder `egui_extras::syntax_highlighting`).
- [ ] **[FEHLT] Todo-Liste sichtbar:** `TodoWrite` als Checkliste anzeigen (☐ offen, ◐ in Arbeit, ☑ erledigt), angeheftet über dem Composer wie in Claude Code. Heute nur eine JSON-Toolkarte.
- [ ] **[FEHLT] Subagent-Fortschritt:** Unter einer `Task`/`Agent`-Karte die Tool-Aufrufe des Subagents eingerückt live zeigen (die Zeilen mit `parent_tool_use_id` aufheben statt verwerfen).
- [ ] **[FEHLT] Nachricht bearbeiten:** Stift-Icon an der eigenen Nachricht, ab dort neu senden (Verlauf ab dieser Stelle verwerfen, in der CLI über Rewind/Fork).
- [ ] **[FEHLT] Checkpoints / Zurückspulen** wie `/rewind` bzw. Esc Esc in Claude Code: Code und Gespräch auf einen früheren Stand zurücksetzen.
- [ ] **[FEHLT] Aktionen unter jeder Antwort:** Kopieren (vorhanden), Retry, der die Antwort ersetzt, Daumen hoch/runter (lokal), Dauer und Tokens des Turns als dezente Zeile („12 s · 3,4k Tokens“).
- [ ] **[FEHLT] Bash-Ausgabe** in der Toolkarte immer sichtbar (die letzten 5 Zeilen), nicht erst nach dem Aufklappen. Bei langen Befehlen Live-Ausgabe.
- [ ] **[UX] Gedankengang** während des Streamens automatisch aufgeklappt, danach zugeklappt mit „Hat 14 s nachgedacht“.
- [ ] **[FEHLT] Bilder in der Antwort / in Toolergebnissen** anzeigen (heute „[Bild]“).

### 3.3 Composer / Eingabe (P1)

- [ ] **[FEHLT] Bilder und Dateien anhängen:** Büroklammer-Button, Bild aus der Zwischenablage einfügen (Strg+V), Drag & Drop von Bildern als echte Anhänge (Vorschau-Kacheln über dem Textfeld). CLI: Bild als `image`-Content-Block in der stream-json-User-Nachricht senden; API: genauso.
- [ ] **[FEHLT] Nachrichten-Warteschlange:** Während Claude arbeitet, kann man weiterschreiben und senden; die Nachricht erscheint als „wartet…“ und geht nach `TurnDone` raus.
- [ ] **[FEHLT] Prompt-Verlauf** mit ↑/↓ bei leerem Composer (frühere Eingaben).
- [ ] **[FEHLT] `!`-Bash-Modus** (Befehl direkt ausführen, Ausgabe landet im Kontext) und **`#`-Memory** (Zeile an CLAUDE.md anhängen) wie in Claude Code.
- [ ] **[UX] Composer-Layout wie in der App:** links „+“ (Anhänge), Modell-Chip, Modus-Chip; rechts Kontext-Ring und Senden. Der Backend-Chip (Abo/API) gehört eher in die Einstellungen bzw. ins Modell-Popup, weil er selten gewechselt wird.
- [ ] **[UX] Slash-Palette:** Skills/Plugins der CLI mit ihrer echten Beschreibung (aus `initialize`) statt „Claude CLI Befehl“.

### 3.4 Sidebar & Sessions (P1/P2)

- [ ] **[FEHLT] Gruppierung nach Datum:** Heute · Gestern · Letzte 7 Tage · Letzte 30 Tage · Älter.
- [ ] **[FEHLT] Anheften (Pin)** und **Archivieren** von Sessions; angeheftete oben.
- [ ] **[FEHLT] Automatische Titel** von Claude generieren lassen (kurzer Haiku-Aufruf nach der ersten Antwort) statt der ersten 60 Zeichen.
- [ ] **[FEHLT] Projekte-Ansicht:** Liste aller Projekte mit Anzahl Sessions und letzter Aktivität; Projekt aus der Liste entfernen.
- [ ] **[UX] Drei-Punkte-Menü (⋯)** an jeder Session wirklich klickbar machen (heute nur Hover-Symbol, das Menü öffnet sich nur per Rechtsklick).
- [ ] **[FEHLT] Volltextsuche** in Session-Inhalten (heute nur Titel und Projektname).

### 3.5 Code-Funktionen (P1/P2)

- [ ] **[FEHLT] Änderungs-Panel („Changes“)** rechts: alle Dateien, die Claude in dieser Session geändert hat, mit Diff, „Annehmen/Verwerfen“ pro Datei (über Git oder Checkpoints).
- [ ] **[FEHLT] Dateibaum** des Projekts (rechte Seitenleiste, ein-/ausblendbar), Klick fügt `@datei` ein.
- [ ] **[FEHLT] Integriertes Terminal** oder zumindest die Anzeige von Hintergrund-Shells (Claude Code startet Befehle im Hintergrund).
- [ ] **[FEHLT] Git-Branch und Änderungsanzahl** in der Top-Bar bzw. unter dem Composer („main · 3 geändert“), Klick öffnet die Git-Ansicht.
- [ ] **[UX] Git-Commit-Nachricht:** Prompt fest auf Deutsch und Modell fest auf `haiku` (`main.rs:554-556`). Sprache aus den Einstellungen nehmen und das Modell wählbar machen.
- [ ] **[FEHLT] `/compact`-Ergebnis** sichtbar machen („Verlauf zusammengefasst – Kontext jetzt 12 %“), über die `compact_boundary`-Systemzeile.
- [ ] **[FEHLT] MCP-Verwaltung** in der UI (Liste mit Status ●/○, verbinden, aktivieren/deaktivieren) statt nur `claude mcp list` als Text.
- [ ] **[FEHLT] Hooks / Skills / Plugins** anzeigen (`/hooks`, `/skills`, `/plugin`).

### 3.6 Fenster, System, Benachrichtigungen (P2)

- [ ] **[FEHLT] Windows-Benachrichtigung** (Toast im Action Center), wenn Claude fertig ist oder eine Berechtigung braucht und das Fenster im Hintergrund ist. Heute nur Taskleisten-Blinken.
- [ ] **[FEHLT] Tray-Icon** mit Status („arbeitet / wartet auf dich“).
- [ ] **[FEHLT] Mehrere Sessions parallel sichtbar:** Tabs oder Split-View (Backends laufen schon parallel, `poll_backend` pollt alle).
- [ ] **[FEHLT] Konfigurierbare Tastenkürzel** (`Settings.hotkeys` existiert als Platzhalter).
- [ ] **[FEHLT] Befehlspalette Strg+Shift+P** mit allen Aktionen (neue Session, Modus, Modell, Theme …).
- [ ] **[FEHLT] Theme „System“** (folgt Windows Hell/Dunkel).
- [ ] **[FEHLT] Auto-Update-Hinweis** (GitHub-Release prüfen) und Anzeige der Claude-CLI-Version mit Update-Hinweis.
- [ ] **[FEHLT] Onboarding beim ersten Start:** CLI gefunden? eingeloggt? Projekt wählen. Heute landet man direkt im leeren Chat.

### 3.7 Einstellungen (P1/P2)

- [ ] Neue Karte **„Nutzung“** (siehe 2.1).
- [ ] Pfad zur Claude CLI wählbar (das Feld existiert schon, ist aber unbenutzt) mit „Testen“-Button.
- [ ] Standard-Modus inklusive **Auto**, Standard-Denkaufwand.
- [ ] Benachrichtigungen ein/aus, Ton ein/aus.
- [ ] „CLAUDE.md global bearbeiten“ (`~/.claude/CLAUDE.md`).
- [ ] Datenschutz: „Alle Sessions löschen“, „Ausgeblendete CLI-Sessions zurückholen“.

---

## 4. Technische Grundlage: Control-Protokoll der CLI nutzen

Viele Punkte oben (Modell, Modus, Abbrechen, Modellliste, Befehlsliste) hängen an einer Sache: Katana Code schickt heute nur
User-Nachrichten und Berechtigungs-Antworten an die CLI. Die CLI versteht über stdin aber weitere `control_request`s
(so arbeitet auch das offizielle Agent SDK):

| subtype | Zweck | ersetzt heute |
|---|---|---|
| `initialize` | Handshake, liefert Befehle, Modelle, Account-Infos | feste Listen in `input.rs:13`, `commands.rs:172` |
| `interrupt` | aktuellen Turn abbrechen, Prozess läuft weiter | Prozess killen (`cli.rs:427`) |
| `set_model` | Modell wechseln | `restart()` |
| `set_permission_mode` | Modus wechseln | `restart()` |
| `set_max_thinking_tokens` | Denk-Budget | – |

**Aufgaben**
- [ ] `BackendCmd` erweitern (additiv): `SetModel(String)`, `SetPermissionMode(PermissionMode)`, `SetThinking(Option<u32>)`.
- [ ] `cli.rs`: generische Funktion `send_control(subtype, payload) -> request_id`, eine Map offener Requests und Auswertung der `control_response`-Zeilen (heute wird jede `control_response` ignoriert).
- [ ] `UiEvent` erweitern: `Capabilities { models, commands }`, `ModeChanged(PermissionMode)`, `ModelChanged(String)`, `RateLimit(..)`.
- [ ] Fallback: Kennt die installierte CLI einen subtype nicht (Fehler-Response), auf das alte Verhalten (Neustart) zurückfallen, aber nur zwischen Turns.
- [ ] Alle Formate zuerst mit dem Roh-Log (2.1, Schritt 0) gegen die installierte CLI 2.1.353 prüfen und als Tests in `cli.rs` festhalten.

---

## 5. Umsetzungsreihenfolge (Vorschlag)

**Phase 1 – Fundament & kritische Bugs (1–2 Sessions)**
1. Roh-Log-Schalter (2.1 Schritt 0) und echte CLI-Zeilen sammeln.
2. Control-Protokoll (Abschnitt 4): interrupt, set_model, set_permission_mode, initialize.
3. Bugs 1.1: Permission-Warteschlange, Stop leert Karte, kein Neustart mitten im Turn.
4. Bugs 1.2: CLI-Sessions umbenennen/ausblenden, Fehler-Toast, Speichern während des Laufs.

**Phase 2 – Die drei Hauptwünsche (1–2 Sessions)**
5. Nutzungslimits (2.1) inklusive Sidebar-Balken, Banner und neuem `/usage`.
6. Modell-Popup im Composer (2.2) inklusive Denkaufwand.
7. Modus-Popup plus Shift+Tab plus Auto-Modus (2.3).

**Phase 3 – Interaktion wie Claude Code (2 Sessions)**
8. Plan-Bestätigung (ExitPlanMode) und AskUserQuestion.
9. Berechtigungskarte mit 3 Optionen und Diff-Vorschau.
10. Todo-Liste, Subagent-Fortschritt, Nachrichten-Warteschlange, Prompt-Verlauf.

**Phase 4 – Chat-Qualität (1–2 Sessions)**
11. Markdown mit Tabellen, Links, Syntax-Highlighting.
12. Bilder anhängen/einfügen, Retry ersetzt, Nachricht bearbeiten.
13. Sidebar: Datumsgruppen, Pin, Archiv, ⋯-Menü.

**Phase 5 – Komfort (fortlaufend)**
14. Changes-Panel, Dateibaum, Branch in der Top-Bar.
15. Windows-Benachrichtigungen, Tray, Tabs, Befehlspalette, Theme „System“, Onboarding.
16. Aufräumen (1.4), README/Tests aktualisieren.

**Phase 6 – Parallele Agents & Review (aus Abschnitt 7)**
17. Rechte Session-Leiste (#12), Transkript-Ansichten (#13), Tastatur-Navigation (#6).
18. Worktree pro Session (#7), Split-View (#4), Tasks-Pane (#8), Korrektur während der Arbeit (#9).
19. Diff-Pane mit Zeilenkommentaren (#18, #19), Code-Review-Karte (#20), PR- und CI-Status (#21).

**Phase 7 – Werkzeuge & Erweiterungen**
20. Klickbare Pfade (#25), Datei-Pane (#26), Terminal (#27), Pane-System (#28).
21. „+“-Menü (#39), Side-Chat (#41), erweiterte @-Mentions (#43), Plugin-, MCP- und Skills-Verwaltung (#34–36).

**Phase 8 – Wow-Funktionen**
22. Auto-Verify (#49), Vergleichsmodus (#10), Routines (#48), Budget-Wächter (#51).
23. Quick-Prompt-Hotkey (#54), Mini-Statusfenster (#56), Spracheingabe (#47), Statistik-Seite (#17).

**Phase 9 – Andere Anbieter (Abschnitt 9)**
24. Fundament: neutrales Verlaufsformat, Agent-Loop auslagern, Registry (9.1).
25. OpenAI-kompatibler Adapter plus Keys plus Einstellungsseite „Anbieter“ (9.2, 9.3, 9.9.1). Damit laufen sofort OpenRouter, Groq, OpenAI, Gemini, Ollama.
26. Modell-Popup über alle Anbieter und Nutzung/Kosten je Anbieter (9.6, 9.7).
27. ChatGPT-Anmeldung über die Codex CLI und Google-Anmeldung über die Gemini CLI (9.4, 9.5).
28. Limit-Fallback, Hilfsmodell, Zweitmeinung (9.8).

**Phase 10 – Claude-Gefühl (Abschnitt 10)**
29. Schnelle Gewinne mit großer Wirkung: Tool-Gruppierung (#86), Live-Statuszeile (#87), Hover-Aktionen (#90), Codeblöcke (#92), echte Icons und Emoji-Schrift (#93, #94), Entwurf pro Session (#100), Scroll-Verhalten (#122).
30. Bearbeiten mit Verzweigungen (#69), Retry mit Modellwahl (#70), „Weiter“ (#71), Zitieren (#82), Anhänge mit Vorschau (#80).
31. Sidebar-Icon-Leiste, Profil-Button und ⋯-Menüs (#103–#107), Einstellungen mit Navigation (#113).
32. Stile, Präferenzen, Memory, Inkognito, Websuche, Artefakt-Panel (#72–#77, #81).
33. Animationen, Mica, Undo-Toasts, Skeletons, einheitliche Dialoge (#117–#121).

**Definition of Done je Punkt:** `cargo test` grün, neuer Parser-Code mit Test, beide Sprachen (DE/EN) gepflegt, Change-Kommentar am Dateiende, `graphify update .` ausgeführt.

---

## 6. Was schon gut ist (beibehalten)

- Saubere Trennung UI ↔ Backend über `UiEvent`/`BackendCmd`; neue Funktionen lassen sich additiv einbauen.
- UI-Thread bleibt frei (Threads/Tokio plus Kanäle), virtualisierte Chatliste, Markdown-Cache.
- Sicherheit: Credentials werden nie gelesen, Pfadgrenzen, API-Key im Windows-Schlüsselbund.
- Atomares Speichern, CLI-Session-Import, Drag & Drop, Slash-Palette mit Tab-Vervollständigung, DE/EN.

---

## 7. Neue Funktionen – Teil 2 (Recherche: Claude Code Desktop, Claude-App, Cursor, Zed)

Jeder Punkt hat dasselbe Format wie die Hauptpunkte 1–3: **was**, **wie es im Original aussieht** und **wie wir es in Katana Code bauen**.
⭐ = Funktion, die die Claude Code Desktop-App offiziell hat (Pflicht für 1:1) · 🚀 = eigene Idee, die über das Original hinausgeht.

### 7.1 Parallel arbeiten – mehrere Agents gleichzeitig (P1)

| # | Funktion | So geht es im Original / Idee | Umsetzung in Katana Code |
|---|---|---|---|
| 4 ⭐ | **Split-View** | Alt+Klick auf eine Session öffnet sie neben der aktuellen; Strg+Alt+W nimmt sie wieder heraus. | Zentralbereich in 2 Spalten teilen; jede Spalte hat eigenen `ChatState` und Composer. `Live`-Sessions laufen schon parallel. |
| 5 ⭐ | **Session in eigenem Fenster** | Strg+Klick bzw. Rechtsklick → „In neuem Fenster öffnen“. | egui Multi-Viewport (`show_viewport_deferred`); das Fenster teilt sich `App`-State und Kanäle. |
| 6 ⭐ | **Session wechseln per Tastatur** | Strg+Tab / Strg+Shift+Tab, Strg+W schließt, Strg+Shift+[ / ] vor/zurück. | Shortcuts in `main.rs` ergänzen; Reihenfolge = Sidebar-Liste. |
| 7 ⭐ | **Git-Worktree pro Session** | Schalter „Worktree“ unter dem Composer. Jede Session arbeitet in `<projekt>/.claude/worktrees/<name>` auf eigenem Branch. Einstellbar sind Branch-Präfix und eine `.worktreeinclude`-Datei für `.env` & Co. | `git worktree add` in `git/ops.rs`, `cwd` der Session auf den Worktree setzen. Beim Archivieren nachfragen: „Änderungen verwerfen / mergen / PR erstellen“. Damit können zwei Agents gleichzeitig am selben Projekt arbeiten, ohne sich zu stören. |
| 8 ⭐ | **Tasks-Pane (Hintergrundaufgaben)** | Liste aller Subagents, Hintergrund-Shells und Workflows; Klick zeigt Ausgabe, Stop-Button. | Aus den `Task`/`Agent`-Toolaufrufen und den `task_started`/`task_notification`-Systemzeilen der CLI eine Liste bauen. |
| 9 ⭐ | **Während der Arbeit korrigieren** | Text eintippen + Enter, während Claude arbeitet: Die Korrektur wird nach der aktuellen Aktion eingespielt. | Nachricht sofort per stdin an die CLI schicken (stream-json erlaubt das während eines Turns) statt sie zu blockieren. Im Chat erscheint sie als „eingereiht“. |
| 10 🚀 | **Vergleichsmodus / Modell-Duell** | – | Dieselbe Aufgabe an 2 Modelle in 2 Worktrees schicken und die Ergebnisse nebeneinander zeigen, mit Diff und Testergebnis. Danach per Klick eins übernehmen. |
| 11 ⭐ | **Vorgeschlagene Aufgaben starten** | Claude schlägt Folgeaufgaben vor, mit Buttons „Session starten“, „Alle starten“, „Hier machen“. | Folgeaufgaben aus der Antwort (Liste/Todo) als Karte mit diesen Buttons; „Alle starten“ öffnet je Aufgabe eine Session (optional im Worktree). |

### 7.2 Session-Details-Leiste & Überblick (P1)

| # | Funktion | So geht es im Original / Idee | Umsetzung |
|---|---|---|---|
| 12 ⭐ | **Rechte Leiste mit Karten** | Karten **Environment** (Ordner, Branch, Modell, Modus), **Changes** (`+12 −1` pro Datei, Klick → Diff), **Context** (Auslastung nach Kategorie). Ein-/ausblendbar („Session rail“). | Neues `egui::Panel::right`, Daten aus `git status`, den Edit/Write-Toolaufrufen der Session und dem Kontext-Meter. |
| 13 ⭐ | **Transkript-Ansicht umschalten** | Strg+O wechselt Normal → Thinking → Verbose. | Normal: Toolkarten zugeklappt, Thinking versteckt. Thinking: Gedanken sichtbar. Verbose: alles offen, inklusive Roh-Input/Output. |
| 14 ⭐ | **Titel per Klick umbenennen** | Klick auf den Titel in der Titelleiste. | `titlebar::top_bar` macht den Titel klickbar → Inline-TextEdit. |
| 15 ⭐ | **Archiv & Auto-Archiv** | Sessions archivieren („Alle ansehen → Archiviert“); optional automatisch, sobald der PR gemerged oder geschlossen ist. | Feld `archived: bool` im `IndexEntry`; PR-Status über `gh pr view --json state`. |
| 16 🚀 | **Projekt-Dashboard** | – | Startseite pro Projekt: README-Auszug, CLAUDE.md, Git-Status, offene PRs, letzte Sessions, Nutzung der letzten 7 Tage. |
| 17 🚀 | **Statistik-Seite** | – | Heatmap „Aktivität pro Tag“, Nutzung pro Projekt und Modell, häufigste Tools, Verlauf des 5-h-/Wochenlimits als Diagramm (`egui_plot`). |

### 7.3 Code-Review wie in der Desktop-App (P1)

| # | Funktion | So geht es im Original | Umsetzung |
|---|---|---|---|
| 18 ⭐ | **Diff-Pane** | Strg+Shift+D, Side-by-side oder Unified, pro Datei. | Diff-Rendering aus `git_panel.rs` in ein eigenes Pane auslagern, mit Syntax-Highlighting, Wortdiff und Dateiliste links. |
| 19 ⭐ | **Zeilenkommentare an Claude** | Maus über eine Zeile, „+“ neben der Zeilennummer, Kommentar tippen; Strg+Enter schickt alle Kommentare gesammelt an Claude. | Kommentare pro (Datei, Zeile) sammeln und als eine strukturierte Nachricht senden: „In `src/x.rs:42`: …“. |
| 20 ⭐ | **Code-Review-Karte** | `/code-review` liefert eine Karte mit Findings, „Durch die Änderungen gehen“ und „Fixes anwenden“. | Review-Prompt mit JSON-Ausgabe (Datei, Zeile, Schwere, Text), als Karte rendern; „Durchgehen“ springt im Diff-Pane von Finding zu Finding. |
| 21 ⭐ | **PR-Status mit CI** | Nach „PR erstellen“ zeigt die Changes-Karte den PR mit CI-Status ✓/✗. | `gh pr view --json statusCheckRollup` alle 60 s, solange die Session offen ist. |
| 22 ⭐ | **Auto-Fix für Review-Kommentare** | Claude bearbeitet neue Review-Kommentare automatisch. | `gh api` für PR-Kommentare abfragen; neue Kommentare als Nachricht in die Session geben (mit Schalter). |
| 23 ⭐ | **Merge when ready** | Aktiviert GitHub-Auto-Merge (standardmäßig Squash). | `gh pr merge --auto --squash`. Vorher bestätigen lassen, weil das nach außen wirkt. |
| 24 🚀 | **Secret-Scanner vor dem Commit** | – | Vor Commit/Push den Diff auf API-Keys, Tokens und `.env` prüfen und warnen. Passt zur Sicherheitslinie der App. |

### 7.4 Dateien, Editor, Terminal (P1/P2)

| # | Funktion | So geht es im Original | Umsetzung |
|---|---|---|---|
| 25 ⭐ | **Dateipfade im Chat klickbar** | Klick öffnet die Datei im Datei-Pane. Rechtsklick: „Als Kontext anhängen“, „Öffnen in VS Code/Cursor/Zed“, „Im Explorer zeigen“, Pfad kopieren (absolut/relativ/Dateiname). | Pfade in Markdown und Toolkarten erkennen (Regex auf `datei.ext:zeile`) und klickbar machen; „Öffnen in“ über `code -g datei:zeile`. |
| 26 ⭐ | **Datei-Pane mit Editor** | Editierbar, Autosave (abschaltbar), Warnung „Datei wurde extern geändert – behalten/verwerfen“. | `TextEdit::code_editor` plus Syntax-Highlighting; Dateiänderungen über `notify` beobachten. |
| 27 ⭐ | **Integriertes Terminal** | Strg+` öffnet es im Session-Ordner, mit mehreren Tabs. | ConPTY über `portable-pty`, Terminal-Emulation mit `vt100` oder `alacritty_terminal`, Rendering in egui. |
| 28 ⭐ | **Pane-System** | Panes per Drag verschieben, Größe ändern, minimieren, in eigenes Fenster herauslösen und wieder andocken. Strg+\ schließt. | `egui_tiles` oder `egui_dock` für Terminal, Diff, Dateien, Vorschau; das Layout pro Projekt speichern. |
| 29 🚀 | **Codeblock-Aktionen** | – | An jedem Codeblock: „In Datei speichern“, „Im Terminal ausführen“, „An Datei X anwenden“, nicht nur „Kopieren“. |

### 7.5 Vorschau & Browser (P2)

| # | Funktion | So geht es im Original | Umsetzung |
|---|---|---|---|
| 30 ⭐ | **Dev-Server-Menü** | `.claude/launch.json` beschreibt Server (Name, Befehl, Port, cwd, env); Menü zum Starten/Stoppen. | Datei lesen, Prozesse über die vorhandene `ops::command`-Hilfe starten, Port-Status anzeigen, „Im Browser öffnen“. |
| 31 ⭐ | **Browser-Pane mit Auto-Verify** | Eingebauter Browser (Strg+Shift+B). Nach Änderungen macht Claude Screenshots und prüft auf Fehler. | Variante A: WebView2 über `wry` als Kindfenster. Variante B (einfacher): externer Browser plus Screenshot über Headless-Edge (`msedge --headless --screenshot`), das Bild geht an Claude. |
| 32 ⭐ | **Lokale Vorschau** | Klick auf HTML-, PDF-, Bild- oder Video-Links öffnet eine Vorschau. | Bilder direkt in egui (`egui_extras` image loader), HTML/PDF im Standardprogramm. |
| 33 🚀 | **Mermaid- und LaTeX-Rendering** | – | Mermaid-Diagramme und Formeln in Antworten rendern (z. B. über eine lokale Umwandlung zu SVG). |

### 7.6 Plugins, MCP, Skills, Agents (P1/P2)

| # | Funktion | So geht es im Original | Umsetzung |
|---|---|---|---|
| 34 ⭐ | **Plugin-Browser** | „+ → Plugins hinzufügen“ bzw. Plugins → Durchsuchen; aktivieren, deaktivieren, deinstallieren; Scopes user/project/local. | UI um `claude plugin …` (Marketplace-Liste, install, enable/disable). |
| 35 ⭐ | **MCP-/Connector-Verwaltung** | Liste aller Server mit Status, an/aus; „Connectors durchsuchen“. | Formular „Server hinzufügen“ (stdio/HTTP, Befehl, env) → `claude mcp add`; Status-Punkte ●/○; Login-Flow für OAuth-Server. |
| 36 ⭐ | **Skills-Liste** | Skills aus `~/.claude/skills/` und dem Projekt, Aufruf per `/` oder „+ → Slash-Befehle“. | Ordner scannen, Beschreibung aus dem Front-Matter in der Slash-Palette anzeigen. |
| 37 🚀 | **Eigene Befehle & Subagents per Formular** | – | „Neuer Slash-Befehl“ legt `.claude/commands/<name>.md` an, „Neuer Subagent“ legt `.claude/agents/<name>.md` an (Name, Beschreibung, Tools, Modell), mit Vorschau. |
| 38 🚀 | **Hooks-Editor** | – | Hooks aus `settings.json` als Liste (Event → Befehl) mit Hinzufügen, Testen und Löschen, statt JSON von Hand zu bearbeiten. |

### 7.7 Eingabe-Superkräfte (P1)

| # | Funktion | So geht es im Original / Idee | Umsetzung |
|---|---|---|---|
| 39 ⭐ | **„+“-Menü im Composer** | Bündelt Anhänge, Slash-Befehle, Modus, Connectors, Plugins und „Ordner hinzufügen“. | Ein `Popup::menu` am „+“-Button links im Composer. |
| 40 ⭐ | **Prompt-Vorschläge (Ghost-Text)** | Graue Vorschlagszeile im leeren Composer; Tab oder → übernimmt. Abschaltbar. | Nach jedem Turn einen kurzen Haiku-Aufruf „nächster sinnvoller Schritt“; Text grau als Hint, Tab übernimmt. Hinweis: Das verbraucht Nutzung, deshalb abschaltbar machen. |
| 41 ⭐ | **Side-Chat (`/btw`)** | Strg+; öffnet einen Nebenchat. Er kennt den Kontext, seine Antworten landen aber nicht im Hauptgespräch. | Zweiten CLI-Prozess mit `--resume <id> --fork-session` starten und in einem kleinen Overlay zeigen. |
| 42 ⭐ | **Ordner zur Session hinzufügen** | „+ → Ordner hinzufügen“ während einer Session. | CLI-Argument `--add-dir`; erfordert einen Neustart zwischen zwei Turns. |
| 43 🚀 | **Erweiterte @-Mentions** | – | `@ordner/`, `@git-diff`, `@terminal` (letzte Ausgabe), `@url`, `@session:<titel>` (Zusammenfassung einer anderen Session), `@clipboard`. Jeweils als Chip über dem Textfeld. |
| 44 🚀 | **Prompt verbessern** | – | Button ✨ am Composer: Haiku formuliert den Prompt präziser, mit Vorher/Nachher-Ansicht. |
| 45 🚀 | **Prompt-Bibliothek mit Variablen** | – | Gespeicherte Prompts („Release vorbereiten für {version}“), Platzhalter werden beim Einfügen abgefragt. |
| 46 🚀 | **Token-Schätzung der Eingabe** | – | Kleine Anzeige „~1,2k Tokens“ inklusive Anhängen, bevor man sendet. |
| 47 ⭐ | **Spracheingabe / Voice** | Die Desktop-App hat „Talk to Claude“ (Beta). | Mikrofon-Button: lokal mit `whisper.cpp` (`whisper-rs`) oder über die Windows-Spracherkennung transkribieren und in den Composer schreiben. |

### 7.8 Automatisierung (P2)

| # | Funktion | Idee | Umsetzung |
|---|---|---|---|
| 48 ⭐ | **Geplante Aufgaben (Routines)** | Wiederkehrende Agent-Läufe, z. B. „jeden Morgen um 8 Uhr: Abhängigkeiten prüfen und Bericht schreiben“. | Zeitplan in den Settings; ein Timer in der App bzw. ein Eintrag in der Windows-Aufgabenplanung startet die CLI headless (`claude -p`); das Ergebnis landet als neue Session mit Benachrichtigung. |
| 49 🚀 | **Auto-Verify nach jeder Änderung** | – | Pro Projekt einen Testbefehl hinterlegen (z. B. `cargo test`). Nach Turns mit Edits läuft er automatisch, das Ergebnis erscheint als Karte. Bei Fehlern gibt es einen Button „Claude soll fixen“. |
| 50 🚀 | **Workflows / Ketten** | – | Mehrere Prompts nacheinander (Plan → Umsetzen → Testen → Review → Commit), jeder Schritt mit eigenem Modell und Modus. |
| 51 🚀 | **Budget-Wächter** | – | Grenze pro Session („max. 20 % vom 5-h-Limit“ bzw. im API-Modus „max. $2“). Beim Erreichen wird pausiert und nachgefragt. |

### 7.9 Übergabe & Integration ins System (P2)

| # | Funktion | So geht es im Original | Umsetzung |
|---|---|---|---|
| 52 ⭐ | **CLI → App übergeben** | `/desktop` in der CLI bzw. `claude --desktop` öffnet die Session in der App; `--resume <id>`. | Katana Code akzeptiert die Argumente `katana-code <ordner>` und `katana-code --resume <id>`. Läuft die App schon, öffnet sie die Session in der laufenden Instanz (Single-Instance über eine Named Pipe). |
| 53 🚀 | **Explorer-Kontextmenü** | – | „Mit Katana Code öffnen“ per Rechtsklick auf einen Ordner (Registry-Eintrag, optional im Installer). |
| 54 🚀 | **Globaler Quick-Prompt** | – | Globaler Hotkey (z. B. Strg+Alt+Leertaste) öffnet ein kleines Fenster immer im Vordergrund: Frage tippen → Antwort ohne die Haupt-App. |
| 55 ⭐ | **OS-Benachrichtigungen** | Benachrichtigung, wenn eine Session fertig ist, während man eine andere ansieht. | Windows-Toast (`winrt-notification` / `tauri-winrt-notification`); Klick öffnet die Session. Auch bei „wartet auf Berechtigung“. |
| 56 🚀 | **Mini-Statusfenster** | – | Kompaktes Overlay immer im Vordergrund mit allen laufenden Agents (Name, Status, Sekunden) und Klick zum Hinspringen. |
| 57 ⭐ | **Logs exportieren** | Hilfe → Fehlerbehebung → Logs als ZIP. | Button in den Einstellungen: Roh-Logs, Settings (ohne Keys) und Version als ZIP. |
| 58 ⭐ | **Update-Prüfung** | Hilfe → Nach Updates suchen; Release-Kanal wählbar. | GitHub-Releases-API abfragen und „Neue Version verfügbar“ zeigen; optional Selbst-Update (`self_update`-Crate). Zusätzlich die CLI-Version prüfen und `/changelog`-Inhalte anzeigen. |

### 7.10 Darstellung & Komfort (P2)

| # | Funktion | Umsetzung |
|---|---|---|
| 59 ⭐ | **Tastenkürzel-Übersicht** (Strg+/) | Overlay mit allen Shortcuts, gruppiert; „1–9 wählt im offenen Menü“ überall einbauen. |
| 60 🚀 | **Suche im Chat** (Strg+F) | Treffer in der virtualisierten Liste markieren, mit ↑/↓ springen. |
| 61 🚀 | **Inhaltsverzeichnis für lange Antworten** | Überschriften der Antwort als kleine Sprungliste am Rand. |
| 62 🚀 | **Session verzweigen (Fork)** | „Ab hier abzweigen“ an jeder Nachricht → neue Session mit Verlauf bis dahin (CLI `--fork-session`). |
| 63 🚀 | **Export als HTML/PDF** | Gestylter Export (Farben, Codeblöcke, Toolkarten) zusätzlich zu Markdown. |
| 64 🚀 | **Papierkorb** | Gelöschte Sessions 30 Tage wiederherstellbar statt sofort weg. |
| 65 🚀 | **Mehr Themes** | Theme „System“, wählbare Akzentfarbe, kompakte Dichte, wählbare Code-Schrift, hoher Kontrast. |
| 66 🚀 | **Barrierefreiheit** | AccessKit von egui aktivieren (Screenreader), alle Aktionen per Tastatur erreichbar. |
| 67 🚀 | **Fokus-Modus** | Sidebar und Panels ausblenden, nur Chat und Composer, breitere Spalte. |
| 68 🚀 | **macOS/Linux-Builds** | Der Code ist großteils plattformneutral; `win_fix`/DWM hinter `cfg(windows)`, Release-Workflow um macOS und Linux erweitern. |

---

## 9. Ziel: Andere Anbieter anbinden (API-Keys + Anmeldung mit ChatGPT/Google)

**Ziel:** Neben Claude soll man in Katana Code auch andere KI-Anbieter nutzen können:
(a) **per API-Key**: OpenRouter, Google Gemini, Groq, OpenAI, Mistral, DeepSeek, xAI, lokale Modelle (Ollama, LM Studio).
(b) **per Abo-Anmeldung**: „Mit ChatGPT anmelden“ bzw. „Mit Google anmelden“, damit die Nutzungslimits des jeweiligen Abos genutzt werden, so wie Katana Code es heute schon mit dem Claude-Abo über die Claude CLI macht.

**Wichtiger Grundsatz für die Abo-Anmeldung (b):** genau wie bei Claude **nur über die offizielle CLI des Anbieters**. Für ChatGPT ist das die **OpenAI Codex CLI** (`codex`, Anmeldung „Sign in with ChatGPT“), für Google die **Gemini CLI** (`gemini`, „Login with Google“).
Katana Code startet diese CLIs als Unterprozess und liest deren JSON-Ausgabe. Die App liest **nie** selbst Tokens oder Login-Dateien aus und baut keinen eigenen OAuth-Login nach. Das passt zur bestehenden Sicherheitsregel (Credentials werden nie gelesen) und zu den Nutzungsbedingungen der Anbieter.

### 9.1 Fundament: Anbieter-unabhängige Architektur

- [ ] **9.1.1** `core.rs`: `BackendKind` additiv erweitern: `OpenAiCompat { provider: String }`, `CodexCli`, `GeminiCli` (vorhanden bleiben `Cli` = Claude CLI und `Api` = Anthropic API).
- [ ] **9.1.2** Neues Modul `src/providers/registry.rs`: eine Tabelle aller Anbieter mit ID, Anzeigename, Basis-URL, Auth-Art (Key / CLI-Login / keine), Endpunkt für die Modellliste, Fähigkeiten (Tools, Bilder, Reasoning, Kontextgröße) und Link „Key besorgen“.
- [ ] **9.1.3** Den Agent-Loop aus `api.rs` (`run_turn`, `run_tool`, Permission-Flow, Interrupt) in ein **anbieterneutrales `agent_loop.rs`** auslagern. Ein Trait `ProviderAdapter` kapselt nur noch „Request bauen“, „Stream parsen“ und „Tool-Ergebnis formatieren“. Der Anthropic-Adapter ist die erste Implementierung; bestehende Tests müssen grün bleiben.
- [ ] **9.1.4** **Neutrales Verlaufsformat:** Die vorhandene `Block`-Liste der Session ist die Wahrheit. Konverter `Blocks → Anthropic-Messages` und `Blocks → OpenAI-Messages` (inklusive `tool_calls`/`tool`-Rollen) bauen. Damit kann man **mitten in einer Session den Anbieter wechseln**.
- [ ] **9.1.5** Tool-Definitionen aus `tools.rs` automatisch ins OpenAI-Format übersetzen (`input_schema` → `function.parameters`), mit Test.
- [ ] **9.1.6** Die Berechtigungslogik (`tools::decision`) gilt für alle API-Anbieter gleich: Manual / Accept edits / Plan / Bypass funktionieren also auch mit GPT, Gemini & Co., weil die Tools lokal in Katana Code laufen.

### 9.2 OpenAI-kompatibler Adapter (deckt die meisten Anbieter ab)

- [ ] **9.2.1** `providers/openai_compat.rs`: `POST {base}/chat/completions` mit `stream: true`, SSE-Parser für `choices[].delta` (Text, `reasoning`/`reasoning_content`, `tool_calls` mit stückweisen Argumenten). Den vorhandenen `SseParser` wiederverwenden.
- [ ] **9.2.2** Tool-Call-Deltas pro `index` zusammensetzen und beim Ende in `UiEvent::ToolUse` umwandeln, mit Tests (Stückelung, mehrere parallele Calls, kaputtes JSON).
- [ ] **9.2.3** `usage` aus dem letzten Chunk lesen (`stream_options: {include_usage: true}`), auf `TurnDone` abbilden.
- [ ] **9.2.4** Fehlerbehandlung: 401 („Key prüfen“), 402 (kein Guthaben), 429 (Rate-Limit mit `retry-after`), Modell unterstützt keine Tools (dann ohne Tools als reiner Chat weiter, mit Hinweis).
- [ ] **9.2.5** Voreinstellungen in der Registry (Basis-URLs beim Umsetzen gegen die Doku der Anbieter prüfen):
  - [ ] OpenRouter (`openrouter.ai/api/v1`, zusätzliche Header `HTTP-Referer`/`X-Title` = Katana Code)
  - [ ] OpenAI (`api.openai.com/v1`)
  - [ ] Groq (`api.groq.com/openai/v1`)
  - [ ] Google Gemini über deren OpenAI-kompatiblen Endpunkt (`generativelanguage.googleapis.com/v1beta/openai`)
  - [ ] Mistral, DeepSeek, xAI, Together, Fireworks, Cerebras
  - [ ] **Lokal:** Ollama (`localhost:11434/v1`) und LM Studio (`localhost:1234/v1`), ohne Key; beim Start automatisch erkennen, ob sie laufen.
  - [ ] **Eigener Anbieter:** Basis-URL + Key + Modellname frei eintragbar (für alles, was OpenAI-kompatibel ist).
- [ ] **9.2.6** Optional später: nativer Gemini-Adapter (`generateContent`), falls der kompatible Endpunkt Funktionen wie Bilder oder Thinking nicht ausreichend abdeckt.

### 9.3 API-Keys sicher verwalten

- [ ] **9.3.1** Keys pro Anbieter im Windows-Schlüsselbund (`keyring`-Eintrag `KatanaCode` / `provider:<id>`), genau wie der bestehende Anthropic-Key. Niemals in `settings.json` oder Logs (der Roh-Log aus 2.1 muss `Authorization`-Header schwärzen).
- [ ] **9.3.2** `settings.rs`: `get_provider_key(id)`, `set_provider_key(id, key)`, `delete_provider_key(id)` plus Test mit Datei-Fallback unter `cfg(test)`.
- [ ] **9.3.3** „Verbindung testen“-Button: Modellliste abrufen; Ergebnis ✓ (Anzahl Modelle) oder ✗ mit verständlichem Fehler.
- [ ] **9.3.4** Keys auch über Umgebungsvariablen erkennen (`OPENROUTER_API_KEY`, `OPENAI_API_KEY`, `GROQ_API_KEY`, `GEMINI_API_KEY` …) und als „aus Umgebung“ kennzeichnen.

### 9.4 Anmeldung mit ChatGPT (über die Codex CLI)

- [ ] **9.4.1** Erkennen, ob `codex` installiert ist (`codex --version`), sonst einen Installationshinweis mit Link zeigen. In `/doctor` aufnehmen.
- [ ] **9.4.2** Login-Status nur über die CLI selbst prüfen (z. B. `codex login status`, das Kommando beim Umsetzen verifizieren). Die Login-Datei wird **nicht** gelesen.
- [ ] **9.4.3** Button „Mit ChatGPT anmelden“: startet `codex login` in einem sichtbaren Konsolenfenster bzw. öffnet den Browser-Login der CLI; danach Status neu prüfen.
- [ ] **9.4.4** `backend/codex.rs`: Codex nicht-interaktiv mit JSON-Ausgabe starten (`codex exec --json …` bzw. das Protokoll der Codex-App-Schnittstelle; beim Umsetzen per Roh-Log festlegen) und die Events auf `UiEvent` abbilden: Text, Reasoning, Befehlsausführung → Toolkarten, Datei-Patches → Diff-Karten.
- [ ] **9.4.5** Sessions fortsetzen (`codex exec resume …` o. Ä.) analog zu `--resume` bei Claude.
- [ ] **9.4.6** Modi abbilden: Katana-Modus → Codex-Sandbox/Approval (Plan ≈ `read-only`, Accept edits ≈ `workspace-write`, Bypass ≈ volle Rechte). Rückfragen der CLI als Berechtigungskarte anzeigen.
- [ ] **9.4.7** **Nutzungslimits des ChatGPT-Abos:** Die Codex CLI meldet Limit-Infos (Auslastung in %, Zeitfenster, Reset). Diese auf dasselbe `UiEvent::RateLimit` abbilden wie bei Claude (2.1). Der Nutzungsring zeigt dann je Anbieter eigene Balken.

### 9.5 Anmeldung mit Google (über die Gemini CLI)

- [ ] **9.5.1** `gemini` erkennen, Installationshinweis, Eintrag in `/doctor`.
- [ ] **9.5.2** „Mit Google anmelden“ startet den Login-Flow der Gemini CLI. Auch hier liest Katana Code keine Tokens.
- [ ] **9.5.3** `backend/gemini_cli.rs`: nicht-interaktiv mit JSON-/Stream-JSON-Ausgabe starten (Flags beim Umsetzen prüfen) und auf `UiEvent` abbilden.
- [ ] **9.5.4** Kontingent bzw. Limits der Gemini CLI anzeigen, soweit die CLI sie ausgibt.

### 9.6 Modell-Auswahl über alle Anbieter

- [ ] **9.6.1** Das Modell-Popup aus 2.2 nach Anbieter gruppieren: **Claude (Abo)**, **ChatGPT (Abo)**, **Google (Abo)**, **OpenRouter**, **Groq**, **Lokal** … Nur eingerichtete Anbieter erscheinen, darunter ein Link „Anbieter hinzufügen …“.
- [ ] **9.6.2** Modelllisten live laden (`GET /models`), zwischenspeichern (24 h) und mit dem Suchfeld durchsuchbar machen. Favoriten anpinnen (⭐ oben).
- [ ] **9.6.3** Badges pro Modell: 🛠 Tools, 🖼 Bilder, 🧠 Reasoning, Kontextgröße, „kostenlos“. OpenRouter liefert Preise und Kontextgröße in der Modellliste mit; Preis pro 1M Tokens anzeigen.
- [ ] **9.6.4** Der Chip im Composer zeigt Anbieter-Logo bzw. Kürzel plus Modell („OR · Llama 4“, „GPT · o5“).
- [ ] **9.6.5** Pro Projekt ein Standardmodell inklusive Anbieter merken.

### 9.7 Nutzung & Kosten je Anbieter

- [ ] **9.7.1** Einheitliches Modell `ProviderUsage { provider, kind: Abo|Guthaben|RateLimit, used_pct, remaining, resets_at, credits }`. Der Nutzungsring und `/usage` zeigen alle aktiven Anbieter untereinander.
- [ ] **9.7.2** OpenRouter: Guthaben und Verbrauch des Keys abfragen (Key-/Credits-Endpunkt laut Doku) → „Guthaben: 4,20 $“.
- [ ] **9.7.3** OpenAI, Groq & Co.: Rate-Limit-Header (`x-ratelimit-remaining-*`, `x-ratelimit-reset-*`) auswerten → „Anfragen/Tokens übrig bis …“.
- [ ] **9.7.4** Kosten pro Turn aus den Preisen der Registry bzw. von OpenRouter berechnen und unter der Antwort anzeigen („0,003 $“). Summen pro Tag und Anbieter auf der Statistik-Seite (#17).
- [ ] **9.7.5** Budget-Wächter (#51) auch pro Anbieter („max. 5 $/Tag auf OpenRouter“).

### 9.8 Coole Kombinationen

- [ ] **9.8.1** 🚀 **Limit-Fallback:** Ist das Claude-Limit erreicht, bietet der rote Banner (2.1) an: „Mit GPT/Gemini/lokalem Modell weitermachen?“ Der Verlauf wird über 9.1.4 übergeben, nach dem Reset kann es mit Claude weitergehen.
- [ ] **9.8.2** 🚀 **Modell-Duell anbieterübergreifend** (#10): Claude gegen GPT gegen Gemini auf derselben Aufgabe, jeweils im eigenen Worktree.
- [ ] **9.8.3** 🚀 **Günstige Hilfsaufgaben:** Commit-Nachrichten, Session-Titel und Prompt-Vorschläge wahlweise mit einem günstigen oder lokalen Modell (Groq/Ollama), um das Claude-Limit zu schonen. Einstellbar unter „Hilfsmodell“.
- [ ] **9.8.4** 🚀 **Zweitmeinung:** Button unter einer Antwort, der dieselbe Frage an ein anderes Modell schickt und die Antwort daneben zeigt.

### 9.9 Oberfläche & Einstellungen

- [ ] **9.9.1** Neue Einstellungsseite **„Anbieter“**: eine Karte pro Anbieter mit Logo, Status (●/○), Key-Feld bzw. „Anmelden“-Button, „Verbindung testen“, aktivieren/deaktivieren, Link „Key besorgen“.
- [ ] **9.9.2** Onboarding (3.6): Beim ersten Start „Womit möchtest du arbeiten?“ → Claude-Abo / ChatGPT-Abo / Google / API-Key / lokal.
- [ ] **9.9.3** Datenschutz-Hinweis: Im Composer ist erkennbar, an welchen Anbieter Code und Dateien gehen. Optional eine Liste pro Projekt, welche Anbieter erlaubt sind (z. B. Firmenprojekt nur lokal).
- [ ] **9.9.4** Funktionen, die nur mit Claude gehen (z. B. `/compact` der CLI, Claude-Skills, Plugins), bei anderen Anbietern ausgrauen, mit Tooltip „nur mit Claude verfügbar“.
- [ ] **9.9.5** Alle neuen Texte auf Deutsch und Englisch.

### 9.10 Tests & Qualität

- [ ] **9.10.1** Parser-Tests für OpenAI-SSE (Text, Reasoning, Tool-Calls gestückelt, Usage, Fehler-Chunks).
- [ ] **9.10.2** Konverter-Tests `Blocks ↔ OpenAI/Anthropic` (Hin und zurück ohne Verlust von Tool-Aufrufen).
- [ ] **9.10.3** Fixture-Tests für Codex- und Gemini-CLI-Zeilen (aus echten Roh-Logs).
- [ ] **9.10.4** Ein Mock-Server-Test (lokaler HTTP-Server) für den kompletten Agent-Loop mit Tool-Aufruf.
- [ ] **9.10.5** README/README.de um „Anbieter“ ergänzen (Einrichtung, Sicherheit, was wohin gesendet wird).

---

## 10. Noch näher am echten Claude: Funktionen & UI-Feinschliff

Ziel: Wer die Claude-App (claude.ai / Claude Desktop) kennt, soll sich sofort zu Hause fühlen. Gleiche Abläufe, gleiche Ruhe, gleiche kleinen Details.
**Hinweis Marke:** Look & Feel nachempfinden ist okay. Das **Claude-Logo und die Anthropic-Schriftdateien** übernehmen wir aber nicht; wir nutzen ein eigenes Katana-Logo und freie Schriften mit ähnlicher Wirkung (z. B. Serif für Überschriften, wie heute schon).

### 10.1 Chat-Funktionen aus claude.ai (P1)

| # | Funktion | Wie in Claude | Umsetzung in Katana Code |
|---|---|---|---|
| 69 | **Nachricht bearbeiten mit Verzweigungen** | Stift an der eigenen Nachricht → neue Version; unter der Nachricht erscheint „‹ 2 / 3 ›“ zum Blättern zwischen den Varianten. | `Block::User` bekommt `variants: Vec<Branch>`. Jeder Zweig hat seinen eigenen Rest-Verlauf. CLI: neuer Zweig per `--fork-session`; API: Verlauf neu senden. |
| 70 | **Retry mit Modellwahl** | Pfeil am Retry-Button: „Nochmal mit … (anderes Modell)“. | Dropdown am Retry-Icon; die neue Antwort wird als Variante gespeichert (siehe #69). |
| 71 | **„Weiter“-Button bei abgeschnittener Antwort** | Ist die Antwort an der Längengrenze, erscheint „Weiter“. | Bei `max_tokens` bzw. dem CLI-Fehler die Fehlerbox durch einen „Weiter“-Button ersetzen, der „Bitte fahre genau dort fort“ sendet. |
| 72 | **Stile** | Normal · Kurz · Erklärend · Formell · eigene Stile (aus Beispieltext erstellt). | Stil-Auswahl im „+“-Menü; jeder Stil hängt einen kurzen Text an den System-Prompt an (`--append-system-prompt` bzw. `system`). Eigene Stile in den Settings anlegen. |
| 73 | **Persönliche Präferenzen** | Einstellungen → „Was soll Claude bei Antworten beachten?“ plus Name, mit dem Claude dich ansprechen soll. | Textfeld in den Einstellungen, wird jeder Session als Zusatz-Prompt mitgegeben. Der Name erscheint in der Begrüßung („Guten Abend, &lt;Name&gt;“), ist rein lokal und optional. |
| 74 | **Gedächtnis (Memory)** | Claude erinnert sich an frühere Gespräche; einsehbar und löschbar; abschaltbar. | Lokale Memory-Datei (`%APPDATA%\KatanaCode\memory.md`). Nach Sessions schlägt Claude Einträge vor, die man bestätigt. In den Settings ansehen, bearbeiten, löschen, an/aus. Im Code-Modus ist das `CLAUDE.md`/`#`. |
| 75 | **Inkognito-Chat** | Chat, der nicht gespeichert wird und nicht ins Gedächtnis eingeht. | Geist-Icon neben „Neuer Chat“; solche Sessions werden nie in `sessions/` geschrieben und beim Schließen verworfen. Klar markiert durch einen dunklen Rahmen. |
| 76 | **Projekte mit Wissen** | Ein Projekt hat Anweisungen und Wissensdateien, die in jedem Chat verfügbar sind. | Für den Chat-Modus: „Chat-Projekte“ mit Anweisungen und angehängten Dateien (als Kontext mitgesendet). Im Code-Modus übernehmen das Projektordner und `CLAUDE.md`. |
| 77 | **Websuche ein/aus** | Schalter „Websuche“ im Composer-Menü; Antworten mit Quellen. | CLI: Tool `WebSearch` erlauben/sperren (`--allowedTools`/`--disallowedTools`). API: Server-Tool `web_search`. Quellen als nummerierte Chips unter der Antwort. |
| 78 | **Research-Modus** | Längere, gründliche Recherche mit vielen Quellen und Bericht. | Vorlage, die Claude mehrere Suchen und WebFetch machen lässt und einen strukturierten Bericht mit Quellenliste erzeugt; Fortschritt als „Liest 12 Quellen …“. |
| 79 | **Zitate/Quellen-Chips** | Hochgestellte Nummern im Text, Klick zeigt die Quelle. | `citations` aus der API bzw. URLs aus WebSearch-Ergebnissen als `[1]`-Chips rendern, mit Hover-Vorschau (Titel, Domain). |
| 80 | **Dateien hochladen mit Vorschau** | PDFs, Bilder, Text, Tabellen als Kacheln über dem Eingabefeld, Klick öffnet die Vorschau. | Anhänge als Kacheln (Thumbnail, Name, Größe, ✕). PDFs gehen als `document`-Block an die API, im CLI-Modus als Datei-Mention. |
| 81 | **Artefakte / Seitenpanel** | Längere Codes, Dokumente, HTML oder Diagramme öffnen sich rechts in einem Panel mit Versionen, Kopieren und Herunterladen. | Rechtes Panel „Artefakt“: Codeblöcke über ~40 Zeilen bzw. komplette Dokumente öffnen sich dort, mit Versionsleiste (v1, v2 …), Kopieren, Speichern und „Im Browser öffnen“ für HTML. |
| 82 | **Markieren → „Antworten“** | Text in einer Antwort markieren → Button „Zitieren/Antworten“ fügt ihn als Zitat in den Composer ein. | Text in Antworten auswählbar machen (`Label::selectable`); bei Auswahl ein kleiner Schwebe-Button „Zitieren“, der `> …` in den Composer schreibt. |
| 83 | **Chats markieren (Stern)** | Favoriten-Bereich oben in der Sidebar. | Stern im ⋯-Menü und Abschnitt „Markiert“ in der Sidebar (siehe auch Pin in 3.4). |
| 84 | **Rückmeldung 👍/👎** | Daumen unter jeder Antwort, optional mit Kommentar. | Lokal speichern (für eigene Statistik, „welches Modell gefällt mir mehr“); nichts wird hochgeladen. |
| 85 | **Hinweis unter dem Eingabefeld** | „Claude kann Fehler machen. Bitte überprüfe die Antworten.“ | Dezenter Hinweis unter dem Composer (heute steht dort die Tastenhilfe; die kommt in die Shortcut-Übersicht #59). |

### 10.2 Nachrichten-Darstellung (P1)

- [ ] **86 Tool-Aufrufe gruppieren:** Mehrere Tool-Aufrufe hintereinander werden wie in Claude zu **einer** Zeile zusammengefasst („5 Dateien gelesen, 2 bearbeitet, 1 Befehl“ ▸). Aufgeklappt zeigt sie die einzelnen Karten. Heute stapeln sich 20 Karten untereinander.
- [ ] **87 Live-Statuszeile** während der Arbeit: statt nur „Arbeitet…“ zeigen, was gerade passiert: „Liest `src/main.rs` …“, „Führt `cargo test` aus …“, „Sucht nach `fn send` …“ (aus dem letzten offenen ToolUse).
- [ ] **88 „Hat 14 s nachgedacht“:** Thinking-Block nach dem Turn zugeklappt mit Dauer, während des Streamens sichtbar.
- [ ] **89 Weiches Streaming:** neuer Text blendet kurz ein statt hart zu springen; die Liste springt nicht, wenn Markdown-Blöcke neu umbrechen (Höhen-Cache glätten).
- [ ] **90 Hover-Aktionen an Nachrichten:** an eigener Nachricht Bearbeiten, Kopieren und Uhrzeit; an Antworten Kopieren, Retry ▾, 👍/👎 und „Als Markdown kopieren“. Sichtbar beim Hover, an der letzten Antwort immer.
- [ ] **91 Zeitstempel:** Uhrzeit beim Hover, Tagestrenner („Heute“, „Gestern“, „12. Dezember“) bei längeren Sessions.
- [ ] **92 Codeblöcke wie in Claude:** Kopfzeile mit Sprache, Kopier-Button mit Rückmeldung („✓ Kopiert“ für 2 s), Zeilenumbruch umschaltbar, optional Zeilennummern, Syntaxfarben, abgerundeter Rahmen.
- [ ] **93 Echte Icons statt Emojis** in Toolkarten (`chat.rs:571` nutzt 📄 🔍 🌐 🤖, die egui teils nicht oder als Kästchen darstellt) → eigene Vektor-Icons wie in `icons.rs`.
- [ ] **94 Emoji- und Sonderzeichen-Schriften:** eine Noto-Emoji- und eine CJK-Fallback-Schrift einbinden, damit Emojis und asiatische Zeichen in Antworten nicht als ☐ erscheinen.
- [ ] **95 Text überall auswählbar:** Antworten, Toolausgaben und Fehler mit der Maus markieren und kopieren; Rechtsklick-Menü „Kopieren / Zitieren / Alles auswählen“.
- [ ] **96 Lange Nutzer-Nachrichten** (z. B. eingefügter Code oder Logs) eingeklappt mit „Mehr anzeigen“; große Einfügungen automatisch als Anhang-Kachel „Eingefügter Text · 230 Zeilen“, wie in Claude.

### 10.3 Composer-Feinschliff (P1)

- [ ] **97 Wächst mit dem Text** bis ca. 40 % der Fensterhöhe, dann scrollt er; Rundungen, Schatten und Fokus-Rahmen wie in Claude.
- [ ] **98 Untere Leiste wie im Original:** links „+“, Stil, Werkzeuge (Websuche, Nachdenken); rechts Modell-Chip und Senden. Die Chips im Code-Modus (Modus, Worktree, Branch) liegen in einer zweiten, dezenten Zeile darunter.
- [ ] **99 Senden-Button-Zustände:** ausgegraut bei leerem Text, Akzentfarbe bei Text, Stopp-Quadrat während der Arbeit, kurzer Druck-Effekt.
- [ ] **100 Entwurf pro Session merken:** angefangener Text bleibt erhalten, wenn man die Session wechselt (heute ist `input.text` global für alle Sessions).
- [ ] **101 Einfügen erkennen:** eingefügte URLs als Link-Chip, eingefügte Bilder als Anhang, sehr langer Text als Anhang-Kachel (#96).
- [ ] **102 Rückgängig/Wiederholen** im Composer (Strg+Z/Strg+Y) zuverlässig, auch nach dem Einfügen von Vorschlägen.

### 10.4 Sidebar & Navigation (P1)

- [ ] **103 Einklappbare Icon-Leiste:** Eingeklappt bleibt eine schmale Leiste mit Icons (Neuer Chat, Suche, Sessions, Projekte, Einstellungen) statt dass die Sidebar ganz verschwindet; ein-/ausklappen mit sanfter Animation.
- [ ] **104 Profil-Button unten links:** Avatar mit Initialen, Name, Abo („Max-Abo“ bzw. „API“), darunter der Nutzungsring (2.1). Klick öffnet ein Menü: Einstellungen, Nutzung, Tastenkürzel, Hilfe, Über.
- [ ] **105 Bereiche in der Sidebar:** Markiert · Zuletzt (nach Datum gruppiert, 3.4) · „Alle Chats ansehen“ als eigene Seite mit Suche, Mehrfachauswahl und Massenlöschen/-archivieren.
- [ ] **106 Hover-⋯-Menü** an jeder Session (klickbar, nicht nur Rechtsklick): Umbenennen, Markieren, In Projekt verschieben, Exportieren, Archivieren, Löschen.
- [ ] **107 Titelleisten-Menü:** Klick auf den Titel oben öffnet ein Dropdown (Umbenennen, Markieren, Exportieren, Löschen), wie bei Claude.
- [ ] **108 Automatisch einklappen** bei schmalem Fenster (< 900 px), als Overlay einblendbar.

### 10.5 Startseite / Leerer Chat (P2)

- [ ] **109 Begrüßung mit Name** und korrekter Tageszeit (Bug 1.2), dazu ein kleiner animierter Katana-Funken statt des statischen Sparkle-Icons.
- [ ] **110 Vorschlags-Kategorien** wie in Claude („Schreiben“, „Lernen“, „Code“, „Analysieren“): Klick klappt 3–4 konkrete Vorschläge darunter auf, statt fester Sätze.
- [ ] **111 „Zuletzt“-Karten** unter dem Composer: die letzten 3 Sessions zum Weitermachen.
- [ ] **112 Composer mittig** im leeren Chat (wie Claude), nach der ersten Nachricht wandert er mit einer Animation nach unten.

### 10.6 Einstellungen wie in Claude (P2)

- [ ] **113 Einstellungen mit linker Navigation:** Allgemein · Profil · Darstellung · Nutzung · Anbieter · Funktionen (Memory, Websuche, Vorschläge) · Code (Worktrees, Auto-Verify, Terminal) · Tastenkürzel · Datenschutz & Daten · Über. Heute ist alles eine lange Seite.
- [ ] **114 Darstellung:** Theme Hell/Dunkel/System, Chat-Schrift (Standard/Serif/System), Chat-Breite (schmal/normal/breit), Dichte, Akzentfarbe, Animationen reduzieren.
- [ ] **115 Datenschutz & Daten:** alle Daten exportieren (ZIP mit Sessions als JSON/Markdown), alle Sessions löschen, Memory löschen, Speicherort öffnen.
- [ ] **116 Sofort-Vorschau:** Änderungen an Theme und Schrift wirken live (heute schon teilweise), mit einer kleinen Vorschau-Nachricht.

### 10.7 Bewegung, Fenster, Gefühl (P2)

- [ ] **117 Sanfte Animationen** überall, wo heute hart umgeschaltet wird: Sidebar, Popups, Dialoge (Fade+Scale), Toolkarten auf/zu (`ctx.animate_bool`), Toasts (vorhanden). Einstellung „Bewegung reduzieren“ respektieren.
- [ ] **118 Windows-11-Mica/Acryl-Hintergrund** für die Sidebar (DWM `DWMWA_SYSTEMBACKDROP_TYPE`, `win_fix.rs` nutzt DWM bereits), optional abschaltbar.
- [ ] **119 Toasts mit „Rückgängig“:** „Session gelöscht – Rückgängig“ (5 s, Papierkorb #64), „Modell gewechselt – Rückgängig“.
- [ ] **120 Skeletons statt leerer Flächen** beim Laden (Sessionliste, Git, PRs, Modelllisten).
- [ ] **121 Einheitliche Dialoge:** alle Modals mit gleichem Stil, Esc schließt, Fokus bleibt im Dialog, Enter bestätigt. Das Git-„Repo erstellen“-Fenster (`git_panel.rs:201`, Standard-`egui::Window`) auf den neuen Stil umbauen.
- [ ] **122 Scroll-Verhalten wie Claude:** kein Auto-Scroll, wenn man hochgescrollt hat (heute `stick_to_bottom`). Stattdessen eine Pille „↓ Neue Antwort“ (Ausbau des vorhandenen Buttons).
- [ ] **123 Fenster-Zustand pro Session:** Scrollposition und aufgeklappte Karten bleiben beim Wechseln erhalten (heute leert `ChatState::set_session` alles).
- [ ] **124 Hoher-DPI-Feinschliff:** Icons und Linien auf ganze Pixel bei 125 %/150 % Skalierung prüfen (Fortsetzung der Fixes aus `win_fix.rs`), dazu ein Testlauf auf zwei Monitoren mit verschiedener Skalierung.

---

## 11. Quellen der Recherche

- [Claude Code Desktop – Dokumentation](https://code.claude.com/docs/en/desktop.md): Modi, Shortcuts, Panes, Worktrees, Side-Chat, Usage-Ring, Plugins und Handoff.
- [Redesigning Claude Code on desktop for parallel agents](https://claude.com/blog/claude-code-desktop-redesign) / [MacRumors-Bericht](https://www.macrumors.com/2026/04/15/anthropic-rebuilds-claude-code-desktop-app/): parallele Sessions und Panes.
- [Preview, review and merge with Claude Code](https://claude.com/blog/preview-review-and-merge-with-claude-code): Vorschau, PR- und CI-Status.
- [Claude Code Changelog](https://code.claude.com/docs/en/changelog): Usage-Balken mit claude.ai-Schwellen, `/changelog`, Modellsuche, Autocompact bei 1M.
- [The New Stack](https://thenewstack.io/claude-code-desktop-redesign/): Terminal, Side-Chat, Diff-Viewer.
- [Cursor vs Windsurf vs Zed 2026](https://dev.to/jangwook_kim_e31e7291ad98/cursor-vs-windsurf-vs-zed-the-honest-ai-ide-comparison-for-2026-4049): Checkpoints, Hintergrund-Agents, parallele Agents.
- Claude CLI 2.1.353 (lokale Binärdatei): `SDKRateLimitInfo`, `rateLimitType`-Werte, `resetsAt`, `isUsingOverage`.
