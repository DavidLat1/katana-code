//! Einstellungen: API-Key, CLI-Login-Status, Standardmodell, Theme, Schriftgröße.
use crate::store::settings::{Settings, Theme};
use crate::ui::theme;

#[derive(Default)]
pub struct SettingsState {
    pub api_key_input: String,
    pub has_key: Option<bool>,
    pub cli_logged_in: Option<bool>,
    pub gh_info: Option<String>,
    pub status: String,
}

pub enum SettingsAction {
    SaveApiKey(String),
    DeleteApiKey,
    Changed,
    CheckGh,
}

pub fn show(ui: &mut egui::Ui, st: &mut SettingsState, s: &mut Settings) -> Vec<SettingsAction> {
    let mut a = Vec::new();
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Einstellungen").family(theme::serif()).size(24.0));
    ui.add_space(12.0);

    ui.strong("Claude Abo (CLI)");
    match st.cli_logged_in {
        Some(true) => { ui.label("✔ Claude CLI ist eingeloggt – Abo wird genutzt."); }
        Some(false) => { ui.label("✘ Nicht eingeloggt. Im Terminal `claude` starten und /login ausführen."); }
        None => {}
    }
    ui.add_space(10.0);

    ui.strong("Anthropic API-Key");
    ui.label(match st.has_key { Some(true) => "Ein Key ist sicher gespeichert (Windows-Anmeldeinformationsverwaltung).", _ => "Noch kein Key gespeichert." });
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.api_key_input).password(true).hint_text("sk-ant-…").desired_width(320.0));
        if ui.button("Speichern").clicked() && !st.api_key_input.trim().is_empty() {
            a.push(SettingsAction::SaveApiKey(st.api_key_input.trim().to_string()));
            st.api_key_input.clear();
        }
        if ui.button("Löschen").clicked() { a.push(SettingsAction::DeleteApiKey); }
    });
    ui.add_space(10.0);

    ui.strong("Darstellung");
    ui.horizontal(|ui| {
        let mut ch = false;
        ch |= ui.selectable_value(&mut s.theme, Theme::Dark, "Dunkel").changed();
        ch |= ui.selectable_value(&mut s.theme, Theme::Light, "Hell").changed();
        ch |= ui.add(egui::Slider::new(&mut s.font_size, 11.0..=20.0).text("Schriftgröße")).changed();
        if ch { a.push(SettingsAction::Changed); }
    });
    ui.add_space(10.0);

    ui.strong("Standardmodell");
    if ui.text_edit_singleline(&mut s.default_model).lost_focus() { a.push(SettingsAction::Changed); }
    ui.add_space(10.0);

    ui.strong("GitHub (gh)");
    if ui.button("Status prüfen").clicked() { a.push(SettingsAction::CheckGh); }
    if let Some(i) = &st.gh_info { ui.label(i); }
    if !st.status.is_empty() { ui.add_space(6.0); ui.label(&st.status); }
    a
}

// change 001 - Einstellungsansicht
