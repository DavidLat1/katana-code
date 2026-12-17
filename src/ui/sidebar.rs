//! Linke Seitenleiste: Neue Session, Suche, Sessions nach Projekt gruppiert, Ansichts-Umschalter.
use super::theme::{self, pal_ui};
use egui::{Align, Layout, RichText, Sense, Stroke, Vec2};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View { #[default] Chat, Git, Settings }

/// Schlanke Darstellung einer Session fuer die Liste.
#[derive(Clone, Debug)]
pub struct SessionItem {
    pub id: String,
    pub title: String,
    /// Projektname (z.B. Ordnername von cwd) - Gruppierung.
    pub project: String,
    pub updated_unix: u64,
    pub running: bool,
    pub cost_usd: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SidebarAction {
    NewSession,
    Select(String),
    Rename(String, String),
    Delete(String),
    SwitchView(View),
}

#[derive(Default)]
pub struct SidebarState {
    pub search: String,
    pub view: View,
    pub collapsed: HashSet<String>,
    renaming: Option<(String, String)>,
    confirm_delete: Option<String>,
}

pub fn time_ago(unix: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(unix);
    let d = now.saturating_sub(unix);
    match d {
        0..=59 => "jetzt".into(),
        60..=3599 => format!("vor {} Min", d / 60),
        3600..=86399 => format!("vor {} Std", d / 3600),
        _ => format!("vor {} T", d / 86400),
    }
}

pub fn show(ui: &mut egui::Ui, st: &mut SidebarState, sessions: &[SessionItem], active: Option<&str>) -> Vec<SidebarAction> {
    let p = pal_ui(ui);
    let mut actions = Vec::new();

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(RichText::new("Katana").font(egui::FontId::new(22.0, theme::serif())).color(p.accent));
        ui.label(RichText::new("Code").font(egui::FontId::new(22.0, theme::serif())));
    });
    ui.add_space(8.0);

    if ui
        .add_sized(
            [ui.available_width(), 34.0],
            egui::Button::new(RichText::new("+  Neue Session").color(p.accent_text).strong())
                .fill(p.accent)
                .stroke(Stroke::NONE)
                .corner_radius(10),
        )
        .clicked()
    {
        actions.push(SidebarAction::NewSession);
    }
    ui.add_space(6.0);
    ui.add(
        egui::TextEdit::singleline(&mut st.search)
            .hint_text("Sessions durchsuchen")
            .desired_width(f32::INFINITY)
            .margin(egui::vec2(10.0, 7.0)),
    );
    ui.add_space(6.0);

    // Liste (nimmt den Platz zwischen Suche und Umschalter).
    let footer_h = 44.0;
    let list_h = (ui.available_height() - footer_h).max(60.0);
    let q = st.search.to_lowercase();
    egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
        let mut groups: BTreeMap<&str, Vec<&SessionItem>> = BTreeMap::new();
        for s in sessions {
            if !q.is_empty() && !s.title.to_lowercase().contains(&q) && !s.project.to_lowercase().contains(&q) { continue; }
            groups.entry(s.project.as_str()).or_default().push(s);
        }
        if groups.is_empty() {
            ui.add_space(12.0);
            ui.label(RichText::new("Keine Sessions").color(p.dim));
        }
        for (proj, mut items) in groups {
            items.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
            let closed = st.collapsed.contains(proj) && q.is_empty();
            let head = ui.horizontal(|ui| {
                let arrow = if closed { "▸" } else { "▾" };
                let r = ui.add(egui::Label::new(RichText::new(format!("{arrow} {}", proj)).small().strong().color(p.dim)).sense(Sense::click()));
                r
            });
            if head.inner.clicked() {
                if closed { st.collapsed.remove(proj); } else { st.collapsed.insert(proj.to_owned()); }
            }
            if closed { continue; }
            for s in items {
                session_row(ui, st, s, active == Some(s.id.as_str()), &mut actions);
            }
            ui.add_space(6.0);
        }
    });

    // Umschalter unten.
    ui.add_space(4.0);
    ui.separator();
    ui.horizontal(|ui| {
        for (v, label) in [(View::Chat, "Chat"), (View::Git, "Git"), (View::Settings, "Einstellungen")] {
            let sel = st.view == v;
            let txt = if sel { RichText::new(label).strong().color(p.accent_text) } else { RichText::new(label).color(p.dim) };
            let b = egui::Button::new(txt)
                .fill(if sel { p.accent } else { egui::Color32::TRANSPARENT })
                .stroke(Stroke::NONE)
                .corner_radius(8);
            if ui.add(b).clicked() && !sel {
                st.view = v;
                actions.push(SidebarAction::SwitchView(v));
            }
        }
    });
    actions
}

fn session_row(ui: &mut egui::Ui, st: &mut SidebarState, s: &SessionItem, selected: bool, actions: &mut Vec<SidebarAction>) {
    let p = pal_ui(ui);
    // Umbenennen-Modus
    if let Some((id, buf)) = st.renaming.as_mut() {
        if *id == s.id {
            let r = ui.add(egui::TextEdit::singleline(buf).desired_width(f32::INFINITY));
            r.request_focus();
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if enter {
                actions.push(SidebarAction::Rename(id.clone(), buf.trim().to_owned()));
                st.renaming = None;
            } else if esc || r.lost_focus() {
                st.renaming = None;
            }
            return;
        }
    }
    let h = 46.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if selected { p.card_hover } else if resp.hovered() { p.card } else { egui::Color32::TRANSPARENT };
        ui.painter().rect_filled(rect, 9, fill);
        if selected {
            ui.painter().rect_filled(egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 10.0), egui::vec2(3.0, h - 20.0)), 2, p.accent);
        }
        let tx = rect.min.x + 12.0;
        let max_w = rect.width() - 24.0 - if s.running { 14.0 } else { 0.0 };
        let title = ui.painter().layout(s.title.clone(), egui::FontId::proportional(13.5), p.text, max_w);
        // einzeilig abschneiden
        let title = if title.rows.len() > 1 {
            let mut t: String = s.title.chars().take(((max_w / 7.0) as usize).max(4)).collect();
            t.push('…');
            ui.painter().layout_no_wrap(t, egui::FontId::proportional(13.5), p.text)
        } else { title };
        ui.painter().galley(egui::pos2(tx, rect.min.y + 7.0), title, p.text);
        let meta = if s.cost_usd > 0.0 { format!("{}  ·  ${:.2}", time_ago(s.updated_unix), s.cost_usd) } else { time_ago(s.updated_unix) };
        ui.painter().text(egui::pos2(tx, rect.min.y + 27.0), egui::Align2::LEFT_TOP, meta, egui::FontId::proportional(11.0), p.dim);
        if s.running {
            let t = ui.input(|i| i.time);
            let a = (0.55 + 0.45 * (t * 4.0).sin()) as f32;
            ui.painter().circle_filled(egui::pos2(rect.max.x - 14.0, rect.min.y + 15.0), 4.0, p.accent.gamma_multiply(a));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    if resp.clicked() { actions.push(SidebarAction::Select(s.id.clone())); }
    let id = s.id.clone();
    let title = s.title.clone();
    resp.context_menu(|ui| {
        if ui.button("Umbenennen").clicked() {
            st.renaming = Some((id.clone(), title.clone()));
            ui.close();
        }
        if st.confirm_delete.as_deref() == Some(id.as_str()) {
            if ui.button(RichText::new("Wirklich löschen?").color(p.red)).clicked() {
                actions.push(SidebarAction::Delete(id.clone()));
                st.confirm_delete = None;
                ui.close();
            }
        } else if ui.button("Löschen").clicked() {
            st.confirm_delete = Some(id.clone());
        }
    });
    let _ = Align::Min;
    let _ = Layout::default();
}

// change 001 - sidebar.rs: Sessionliste, Suche, Gruppierung, Kontextmenue, Ansichtsumschalter
