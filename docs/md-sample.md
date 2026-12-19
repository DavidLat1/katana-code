## Neu seit dem letzten Stand

- **Phase 4:**
  - Markdown mit Tabellen, klickbaren Links und Syntax-Highlighting.
  - Eigene Nachricht bearbeiten, und „Erneut senden“ ersetzt jetzt wirklich die letzte Antwort. Beides lässt die CLI an der richtigen Stelle neu ansetzen (`--resume-session-at` plus `--fork-session`). Das habe ich mit der echten CLI geprüft.
  - Seitenleiste mit Datumsgruppen, Anheften und klickbarem ⋯-Menü.
- **Was noch offen ist:** Tabs, Checkpoints, `!`-Bash-Modus und `#`-Memory, *kursiv* und ***fett-kursiv***.

1. Erster Schritt mit [Link](https://example.com)
2. Zweiter Schritt

> Ein Zitat über zwei Zeilen, das hoffentlich sauber umbricht und eingerückt bleibt, auch wenn es länger wird.

| Befehl | Wirkung |
|---|--:|
| `cargo test` | 55 Tests |
| `cargo run --release` | startet die App |

```rust
fn main() {
    let x = "hallo"; // Kommentar
    println!("{x} {}", 42);
}
```

Mein Vorschlag: Starte die App jetzt einmal mit `cargo run --release` und klick dich durch.
