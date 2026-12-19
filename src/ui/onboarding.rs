//! Einrichtung beim ersten Start: Ist die Claude CLI da, ist sie angemeldet, ist ein Projekt gewählt?
//! Die Anmeldung wird nur über die Existenz der Credentials-Datei geprüft, der Inhalt nie gelesen.
use super::i18n::t;
use super::theme::{self, pal_ui};
use egui::{RichText, Stroke};
use std::path::Path;

pub struct SetupInfo<'a> {
    /// Ergebnis von `claude --version` (None = Prüfung läuft).
    pub cli: Option<&'a Result<String, String>>,
    pub logged_in: bool,
    pub has_key: bool,
    pub code_mode: bool,
    pub project: Option<&'a Path>,
}

pub enum SetupAction { PickCli, Recheck, OpenFolder, Settings, Dismiss }

pub const INSTALL_CMD: &str = "npm install -g @anthropic-ai/claude-code";

/// Muss die Karte gezeigt werden? (CLI fehlt oder weder CLI-Login noch API-Key)
pub fn needed(i: &SetupInfo) -> bool {
    matches!(i.cli, Some(Err(_))) || (!i.logged_in && !i.has_key)
}

fn step(ui: &mut egui::Ui, ok: Option<bool>, title: &str, detail: &str) {
    let p = pal_ui(ui);
    ui.horizontal(|ui| {
        let (sym, col) = match ok { Some(true) => ("✓", p.green), Some(false) => ("✗", p.red), None => ("…", p.dim) };
        ui.label(RichText::new(sym).size(15.0).strong().color(col));
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(13.5).strong());
            if !detail.is_empty() { ui.label(RichText::new(detail).size(12.0).color(p.dim)); }
        });
    });
    ui.add_space(4.0);
}

pub fn show(ui: &mut egui::Ui, i: &SetupInfo) -> Vec<SetupAction> {
    let p = pal_ui(ui);
    let mut a = vec![];
    egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.accent)).corner_radius(14).inner_margin(18).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(t("Willkommen bei Katana Code", "Welcome to Katana Code")).size(19.0).family(theme::serif()));
        ui.label(RichText::new(t("Noch kurz einrichten – danach kannst du direkt loslegen.", "A quick setup – then you're ready to go.")).size(12.5).color(p.dim));
        ui.add_space(10.0);
        match i.cli {
            None => step(ui, None, t("Claude CLI wird gesucht …", "Looking for the Claude CLI …"), ""),
            Some(Ok(v)) => step(ui, Some(true), t("Claude CLI gefunden", "Claude CLI found"), v),
            Some(Err(e)) => {
                step(ui, Some(false), t("Claude CLI nicht gefunden", "Claude CLI not found"), e);
                ui.horizontal(|ui| {
                    ui.add_space(22.0);
                    ui.label(RichText::new(INSTALL_CMD).monospace().size(12.0).background_color(p.code_bg));
                    if ui.small_button(t("Kopieren", "Copy")).clicked() { ui.ctx().copy_text(INSTALL_CMD.into()); }
                    if ui.small_button(t("Pfad wählen …", "Choose path …")).clicked() { a.push(SetupAction::PickCli); }
                });
                ui.add_space(4.0);
            }
        }
        let login_detail = if i.logged_in { t("Dein Claude-Abo wird genutzt.", "Your Claude plan is used.") }
            else if i.has_key { t("Nicht angemeldet – der gespeicherte API-Key wird genutzt.", "Not logged in – the saved API key is used.") }
            else { t("Im Terminal `claude` starten und /login eingeben – oder in den Einstellungen einen API-Key hinterlegen.", "Run `claude` in a terminal and type /login – or add an API key in settings.") };
        step(ui, Some(i.logged_in || i.has_key), t("Angemeldet", "Signed in"), login_detail);
        if i.code_mode {
            let d = i.project.map(|p| p.display().to_string()).unwrap_or_else(|| t("Wähle den Ordner, in dem Claude arbeiten soll.", "Choose the folder Claude should work in.").into());
            step(ui, Some(i.project.is_some()), t("Projektordner", "Project folder"), &d);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if theme::primary_button(ui, t("Erneut prüfen", "Check again")).clicked() { a.push(SetupAction::Recheck); }
            if i.code_mode && ui.button(t("Ordner öffnen …", "Open folder …")).clicked() { a.push(SetupAction::OpenFolder); }
            if ui.button(t("Einstellungen", "Settings")).clicked() { a.push(SetupAction::Settings); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(t("Ausblenden", "Dismiss")).clicked() { a.push(SetupAction::Dismiss); }
            });
        });
    });
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needed_when_cli_missing_or_no_login() {
        let ok: Result<String, String> = Ok("2.1".into());
        let err: Result<String, String> = Err("nope".into());
        let base = |cli, logged_in, has_key| SetupInfo { cli, logged_in, has_key, code_mode: true, project: None };
        assert!(!needed(&base(Some(&ok), true, false)));
        assert!(!needed(&base(Some(&ok), false, true)));
        assert!(needed(&base(Some(&ok), false, false)));
        assert!(needed(&base(Some(&err), true, true)));
        assert!(!needed(&base(None, true, false)));
    }
}

// change 001 - Einrichtungskarte beim ersten Start: CLI gefunden, angemeldet, Projektordner
