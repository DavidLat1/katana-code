//! Eigene Titelleiste im macOS-Stil: drei farbige Punkte links, Titel mittig, Projektwahl rechts.
use super::theme::pal_ui;
use egui::{Color32, Sense, ViewportCommand};
use std::path::PathBuf;

pub enum TitleAction {
    PickProject,
    OpenRecent(PathBuf),
    ToggleSidebar,
}

pub const HEIGHT: f32 = 40.0;

fn light(ui: &mut egui::Ui, x: f32, cy: f32, col: Color32, glyph: &str, show_glyph: bool) -> egui::Response {
    let c = egui::pos2(x, cy);
    let r = egui::Rect::from_center_size(c, egui::vec2(16.0, 16.0));
    let resp = ui.interact(r, ui.id().with(glyph), Sense::click());
    let fill = if resp.hovered() { col } else { col.gamma_multiply(0.92) };
    ui.painter().circle_filled(c, 6.5, fill);
    ui.painter().circle_stroke(c, 6.5, egui::Stroke::new(0.8, Color32::from_black_alpha(60)));
    if show_glyph {
        ui.painter().text(c, egui::Align2::CENTER_CENTER, glyph, egui::FontId::proportional(10.0), Color32::from_black_alpha(190));
    }
    resp
}

/// `title`: Sessiontitel, `project`: Ordnername, `recent`: zuletzt genutzte Projekte.
pub fn show(ui: &mut egui::Ui, title: &str, project: &str, recent: &[PathBuf], maximized: bool) -> Vec<TitleAction> {
    let p = pal_ui(ui);
    let mut actions = Vec::new();
    let rect = ui.max_rect();

    // Ziehen / Doppelklick auf der ganzen Leiste (Buttons liegen darüber und haben Vorrang).
    let bar = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
    if bar.drag_started_by(egui::PointerButton::Primary) { ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag); }
    if bar.double_clicked() { ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized)); }

    // Ampel-Punkte
    let cy = rect.center().y;
    let x0 = rect.min.x + 20.0;
    let group = egui::Rect::from_min_max(egui::pos2(x0 - 10.0, cy - 10.0), egui::pos2(x0 + 58.0, cy + 10.0));
    let hover = ui.rect_contains_pointer(group);
    if light(ui, x0, cy, Color32::from_rgb(0xFF, 0x5F, 0x57), "×", hover).clicked() { ui.ctx().send_viewport_cmd(ViewportCommand::Close); }
    if light(ui, x0 + 22.0, cy, Color32::from_rgb(0xFE, 0xBC, 0x2E), "−", hover).clicked() { ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)); }
    if light(ui, x0 + 44.0, cy, Color32::from_rgb(0x28, 0xC8, 0x40), if maximized { "↙" } else { "↗" }, hover).clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    // Seitenleiste ein-/ausblenden
    let tb = egui::Rect::from_center_size(egui::pos2(x0 + 86.0, cy), egui::vec2(28.0, 26.0));
    let r = ui.interact(tb, ui.id().with("sb"), Sense::click());
    if r.hovered() { ui.painter().rect_filled(tb, 7, p.card_hover); }
    ui.painter().text(tb.center(), egui::Align2::CENTER_CENTER, "☰", egui::FontId::proportional(15.0), p.dim);
    if r.on_hover_text("Seitenleiste (Strg+B)").clicked() { actions.push(TitleAction::ToggleSidebar); }

    // Titel mittig
    let mut t = title.to_string();
    if t.chars().count() > 60 { t = t.chars().take(59).collect::<String>() + "…"; }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(13.0), p.dim);

    // Projektwahl rechts
    let w = 190.0;
    let br = egui::Rect::from_min_size(egui::pos2(rect.max.x - w - 16.0, cy - 14.0), egui::vec2(w, 28.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(br).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        let label = format!("📁  {}  ▾", if project.is_empty() { "Projekt wählen" } else { project });
        let resp = ui.menu_button(egui::RichText::new(label).size(13.0), |ui| {
            if ui.button("Ordner öffnen …   Strg+O").clicked() { actions.push(TitleAction::PickProject); ui.close(); }
            if !recent.is_empty() {
                ui.separator();
                ui.label(egui::RichText::new("Zuletzt verwendet").small().color(p.dim));
                for d in recent.iter().take(10) {
                    let name = d.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| d.display().to_string());
                    if ui.button(name).on_hover_text(d.display().to_string()).clicked() { actions.push(TitleAction::OpenRecent(d.clone())); ui.close(); }
                }
            }
        });
        let _ = resp;
    });

    // Trennlinie unten
    ui.painter().hline(rect.x_range(), rect.max.y - 0.5, egui::Stroke::new(1.0, p.border));
    actions
}

// change 001 - titlebar.rs: macOS-Titelleiste mit Ampel-Punkten, Drag, Projektwahl
