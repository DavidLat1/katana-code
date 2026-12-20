//! macOS-style window chrome: traffic lights with real vector glyphs, draggable regions, slim top bar.
use super::i18n::t;
use super::theme::pal_ui;
use egui::{Color32, Pos2, Rect, Sense, Stroke, ViewportCommand, pos2, vec2};

pub const HEIGHT: f32 = 44.0;
const R: f32 = 6.0;
const GAP: f32 = 20.0;

pub enum TitleAction {
    ToggleSidebar,
    /// Tab gewählt (Index in der übergebenen Tab-Liste).
    SelectTab(usize),
    CloseTab(usize),
    /// Tab von Position a nach b verschoben.
    MoveTab(usize, usize),
    NewTab,
}

/// Ein offener Tab in der Titelleiste.
pub struct TabInfo {
    pub title: String,
    pub running: bool,
    /// Claude wartet auf eine Antwort (Rückfrage, Plan, Frage).
    pub waiting: bool,
    pub chat: bool,
}

const TAB_H: f32 = 30.0;

/// Tab-Leiste zwischen `x0` und `x1`. Gibt die gewählte Aktion zurück.
/// Tabs lassen sich per Ziehen verschieben; das Kreuz gehört zu jedem Tab unter der Maus.
fn tab_strip(ui: &mut egui::Ui, x0: f32, x1: f32, cy: f32, tabs: &[TabInfo], active: Option<usize>, actions: &mut Vec<TitleAction>) {
    let p = pal_ui(ui);
    let plus_w = 30.0;
    let avail = (x1 - x0 - plus_w - 6.0).max(80.0);
    let w = (avail / tabs.len() as f32).clamp(64.0, 210.0);
    let font = egui::FontId::proportional(12.5);
    let now = ui.ctx().input(|i| i.time);
    let drag_id = ui.make_persistent_id("tab_drag");
    // gezogener Tab: (Index, Versatz des Zeigers zur linken Tabkante)
    let dragging: Option<(usize, f32)> = ui.data(|d| d.get_temp(drag_id));
    let pointer = ui.ctx().pointer_latest_pos();
    // Zielposition des gezogenen Tabs aus der Zeigerposition
    let target = dragging.zip(pointer).map(|((_, off), pp)| (((pp.x - off - x0) / w).round().clamp(0.0, (tabs.len() - 1) as f32)) as usize);
    let slot_of = |n: usize| -> usize {
        match (dragging, target) {
            (Some((from, _)), Some(to)) if n != from => {
                if from < to && n > from && n <= to { n - 1 } else if to < from && n >= to && n < from { n + 1 } else { n }
            }
            (Some((from, _)), Some(to)) if n == from => to,
            _ => n,
        }
    };
    let mut drawn_drag: Option<(usize, Rect)> = None;
    let mut resps: Vec<egui::Response> = Vec::with_capacity(tabs.len());
    for (n, tab) in tabs.iter().enumerate() {
        let home = Rect::from_min_size(pos2(x0 + n as f32 * w, cy - TAB_H / 2.0), vec2(w - 4.0, TAB_H));
        let r = ui.interact(home, ui.scope_id().with(("tab", n)), Sense::click_and_drag());
        resps.push(r.clone());
        // Darstellung: Nachbarn rutschen weich in ihre neue Lücke, der gezogene Tab folgt dem Zeiger
        let slot_x = x0 + slot_of(n) as f32 * w;
        let ax = ui.ctx().animate_value_with_time(ui.scope_id().with(("tab_x", n)), slot_x, 0.12);
        let is_dragged = dragging.is_some_and(|(f, _)| f == n);
        let rect = if is_dragged {
            let (_, off) = dragging.unwrap_or((n, 0.0));
            let x = pointer.map_or(home.min.x, |pp| (pp.x - off).clamp(x0, x0 + (tabs.len() - 1) as f32 * w));
            Rect::from_min_size(pos2(x, home.min.y), home.size())
        } else { Rect::from_min_size(pos2(ax, home.min.y), home.size()) };
        if is_dragged { drawn_drag = Some((n, rect)); continue; }
        paint_tab(ui, rect, tab, n, active == Some(n), now, &font, actions, &r);
    }
    // gezogener Tab zuletzt (liegt oben)
    if let Some((n, rect)) = drawn_drag {
        let r = ui.interact(rect, ui.scope_id().with(("tab_dragged", n)), Sense::hover());
        ui.painter().rect_filled(rect.translate(vec2(0.0, 1.5)), 8, Color32::from_black_alpha(50));
        paint_tab(ui, rect, &tabs[n], n, true, now, &font, &mut Vec::new(), &r);
    }
    // Ziehen starten und beenden
    for (n, r) in resps.iter().enumerate() {
        let home = Rect::from_min_size(pos2(x0 + n as f32 * w, cy - TAB_H / 2.0), vec2(w - 4.0, TAB_H));
        if r.drag_started() {
            if let Some(pp) = r.interact_pointer_pos() { ui.data_mut(|d| d.insert_temp(drag_id, (n, pp.x - home.min.x))); }
        }
        if r.drag_stopped() {
            if let (Some((from, _)), Some(to)) = (dragging, target) { if from != to { actions.push(TitleAction::MoveTab(from, to)); } }
            ui.data_mut(|d| d.remove::<(usize, f32)>(drag_id));
        }
    }
    if dragging.is_some() { ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing); ui.ctx().request_repaint(); }
    let x = x0 + tabs.len() as f32 * w;
    // Neuer Tab
    let pr = Rect::from_center_size(pos2(x + plus_w / 2.0, cy), vec2(26.0, 26.0));
    let resp = ui.interact(pr, ui.scope_id().with("tab_new"), Sense::click());
    if resp.hovered() { ui.painter().rect_filled(pr, 7, p.card_hover); }
    let s = Stroke::new(1.4, if resp.hovered() { p.text } else { p.dim });
    let c = pr.center();
    ui.painter().line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
    ui.painter().line_segment([c + vec2(0.0, -5.0), c + vec2(0.0, 5.0)], s);
    if resp.on_hover_text(t("Neue Session", "New session")).clicked() { actions.push(TitleAction::NewTab); }
}

/// Einen Tab zeichnen und Klicks auswerten (Kreuz, Mittelklick, Auswahl).
#[allow(clippy::too_many_arguments)]
fn paint_tab(ui: &mut egui::Ui, rect: Rect, tab: &TabInfo, n: usize, is_active: bool, now: f64, font: &egui::FontId, actions: &mut Vec<TitleAction>, r: &egui::Response) {
    let p = pal_ui(ui);
    // Zeiger über dem Tab (auch wenn er gerade auf dem Kreuz liegt, das den Tab sonst „verdeckt“)
    let hover = ui.rect_contains_pointer(rect);
    if is_active { ui.painter().rect_filled(rect, 8, p.card); }
    else if hover { ui.painter().rect_filled(rect, 8, p.card_hover.gamma_multiply(0.6)); }
    // Status links: arbeitet (pulsierender Punkt), wartet (gelb)
    let mut tx = rect.min.x + 12.0;
    let dot_c = pos2(rect.min.x + 13.0, rect.center().y);
    if tab.waiting {
        ui.painter().circle_filled(dot_c, 3.5, p.yellow);
        tx += 10.0;
    } else if tab.running {
        let a = 0.45 + 0.55 * ((now * 3.0).sin() as f32 * 0.5 + 0.5);
        ui.painter().circle_filled(dot_c, 3.5, p.accent.gamma_multiply(a));
        tx += 10.0;
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
    let close_w = if hover || is_active { 22.0 } else { 6.0 };
    let max_text = (rect.max.x - close_w - tx - 4.0).max(10.0);
    let col = if is_active { p.text } else { p.dim };
    let mut title = tab.title.clone();
    let mut g = ui.painter().layout_no_wrap(title.clone(), font.clone(), col);
    while g.size().x > max_text && title.chars().count() > 2 {
        title = title.chars().take(title.chars().count().saturating_sub(2)).collect::<String>().trim_end().to_string() + "…";
        title = title.trim_end_matches("……").to_string();
        g = ui.painter().layout_no_wrap(title.clone(), font.clone(), col);
    }
    ui.painter().galley(pos2(tx, rect.center().y - g.size().y / 2.0), g, col);
    // Schließen-Knopf: bei jedem Tab unter der Maus und beim aktiven Tab
    let mut close_hit = false;
    if hover || is_active {
        let c = pos2(rect.max.x - 13.0, rect.center().y);
        let cr = Rect::from_center_size(c, vec2(18.0, 18.0));
        let cresp = ui.interact(cr, ui.scope_id().with(("tab_close", n)), Sense::click());
        if cresp.hovered() { ui.painter().rect_filled(cr, 5, p.card_hover); }
        glyph_close(ui.painter(), c, if cresp.hovered() { p.text } else { p.dim });
        if cresp.clicked() { close_hit = true; actions.push(TitleAction::CloseTab(n)); }
        cresp.on_hover_text(t_close());
    }
    if !close_hit {
        if r.clicked() { actions.push(TitleAction::SelectTab(n)); }
        if r.middle_clicked() { actions.push(TitleAction::CloseTab(n)); }
    }
    r.clone().on_hover_text(format!("{}{}", tab.title, if tab.chat { " · Chat" } else { "" }));
}

fn t_close() -> &'static str { t("Tab schließen (Mittelklick)", "Close tab (middle click)") }

/// Width taken by the three lights incl. padding.
pub const LIGHTS_W: f32 = 14.0 + GAP * 2.0 + R * 2.0 + 14.0;

/// Makes `rect` a window drag handle (double-click toggles maximize).
pub fn drag_region(ui: &mut egui::Ui, rect: Rect, maximized: bool) {
    let r = ui.interact(rect, ui.scope_id().with("win_drag"), Sense::click_and_drag());
    if r.drag_started_by(egui::PointerButton::Primary) { ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag); }
    if r.double_clicked() { ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized)); }
}

fn glyph_close(p: &egui::Painter, c: Pos2, col: Color32) {
    let d = 2.6;
    let s = Stroke::new(1.3, col);
    p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], s);
    p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], s);
}

fn glyph_min(p: &egui::Painter, c: Pos2, col: Color32) {
    p.line_segment([c + vec2(-3.2, 0.0), c + vec2(3.2, 0.0)], Stroke::new(1.4, col));
}

/// macOS "zoom" glyph: two opposing filled triangles on the diagonal.
fn glyph_zoom(p: &egui::Painter, c: Pos2, col: Color32) {
    let a = 3.4;
    let g = 0.7;
    p.add(egui::Shape::convex_polygon(vec![c + vec2(-a, -a), c + vec2(a - 2.0 * g - 1.2, -a), c + vec2(-a, a - 2.0 * g - 1.2)], col, Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![c + vec2(a, a), c + vec2(-a + 2.0 * g + 1.2, a), c + vec2(a, -a + 2.0 * g + 1.2)], col, Stroke::NONE));
}

/// Draws the three lights with their left edge at `x`, vertically centered on `cy`.
pub fn traffic_lights(ui: &mut egui::Ui, x: f32, cy: f32, maximized: bool) {
    let focused = ui.ctx().input(|i| i.viewport().focused.unwrap_or(true));
    let c0 = pos2(x + R, cy);
    let group = Rect::from_min_max(pos2(x - 4.0, cy - R - 4.0), pos2(x + 2.0 * GAP + 2.0 * R + 4.0, cy + R + 4.0));
    let hover = ui.rect_contains_pointer(group);
    let colors = [
        (Color32::from_rgb(0xFF, 0x5F, 0x57), Color32::from_rgb(0xE2, 0x46, 0x3F), Color32::from_rgb(0x4D, 0x00, 0x00)),
        (Color32::from_rgb(0xFE, 0xBC, 0x2E), Color32::from_rgb(0xE1, 0xA1, 0x16), Color32::from_rgb(0x99, 0x57, 0x00)),
        (Color32::from_rgb(0x28, 0xC8, 0x40), Color32::from_rgb(0x14, 0xAE, 0x2E), Color32::from_rgb(0x00, 0x65, 0x00)),
    ];
    let grey = if ui.visuals().dark_mode { Color32::from_gray(0x4A) } else { Color32::from_gray(0xD0) };
    for (i, (fill, rim, glyph)) in colors.iter().enumerate() {
        let c = c0 + vec2(i as f32 * GAP, 0.0);
        let r = ui.interact(Rect::from_center_size(c, vec2(2.0 * R + 4.0, 2.0 * R + 4.0)), ui.scope_id().with(("light", i)), Sense::click());
        let active = focused || hover;
        let painter = ui.painter();
        let f = if !active { grey } else if r.is_pointer_button_down_on() { fill.linear_multiply(0.8) } else { *fill };
        painter.circle_filled(c, R, f);
        painter.circle_stroke(c, R - 0.25, Stroke::new(0.5, if active { *rim } else { grey }));
        if hover {
            match i { 0 => glyph_close(painter, c, *glyph), 1 => glyph_min(painter, c, *glyph), _ => glyph_zoom(painter, c, *glyph) }
        }
        if r.clicked() {
            let cmd = match i { 0 => ViewportCommand::Close, 1 => ViewportCommand::Minimized(true), _ => ViewportCommand::Maximized(!maximized) };
            ui.ctx().send_viewport_cmd(cmd);
        }
    }
}

/// Sidebar toggle icon (two-pane glyph), returns true on click.
pub fn sidebar_button(ui: &mut egui::Ui, center: Pos2) -> bool {
    let p = pal_ui(ui);
    let rect = Rect::from_center_size(center, vec2(28.0, 26.0));
    let r = ui.interact(rect, ui.scope_id().with(("sb_toggle", center.x as i32)), Sense::click());
    if r.hovered() { ui.painter().rect_filled(rect, 7, p.card_hover); }
    let col = if r.hovered() { p.text } else { p.dim };
    let b = Rect::from_center_size(center, vec2(15.0, 12.0));
    ui.painter().rect_stroke(b, 3, Stroke::new(1.3, col), egui::StrokeKind::Inside);
    ui.painter().line_segment([pos2(b.min.x + 5.0, b.min.y + 1.0), pos2(b.min.x + 5.0, b.max.y - 1.0)], Stroke::new(1.3, col));
    r.on_hover_text(t("Seitenleiste (Strg+B)", "Sidebar (Ctrl+B)")).clicked()
}

/// Slim top bar over the main area. Shows lights only when the sidebar is hidden.
pub fn top_bar(ui: &mut egui::Ui, title: &str, subtitle: &str, sidebar_open: bool, maximized: bool, tabs: &[TabInfo], active_tab: Option<usize>) -> Vec<TitleAction> {
    let p = pal_ui(ui);
    let mut actions = Vec::new();
    let rect = ui.max_rect();
    drag_region(ui, rect, maximized);
    let cy = rect.center().y;
    let mut x = rect.min.x + 12.0;
    if !sidebar_open {
        traffic_lights(ui, rect.min.x + 14.0, cy, maximized);
        x = rect.min.x + LIGHTS_W;
        if sidebar_button(ui, pos2(x + 14.0, cy)) { actions.push(TitleAction::ToggleSidebar); }
        x += 36.0;
    }
    // Ab zwei offenen Sessions: Tabs statt zentriertem Titel
    if tabs.len() >= 2 {
        tab_strip(ui, x + 4.0, rect.max.x - 16.0, cy, tabs, active_tab, &mut actions);
        return actions;
    }
    let mut tt = title.to_string();
    if tt.chars().count() > 70 { tt = tt.chars().take(69).collect::<String>() + "…"; }
    let galley = ui.painter().layout_no_wrap(tt, egui::FontId::proportional(13.5), p.text);
    let w = galley.size().x;
    let sub = ui.painter().layout_no_wrap(subtitle.to_string(), egui::FontId::proportional(12.0), p.dim);
    let total = w + if subtitle.is_empty() { 0.0 } else { sub.size().x + 10.0 };
    let start = pos2(rect.center().x - total / 2.0, cy - galley.size().y / 2.0);
    ui.painter().galley(start, galley, p.text);
    if !subtitle.is_empty() {
        ui.painter().galley(pos2(start.x + w + 10.0, cy - sub.size().y / 2.0), sub, p.dim);
    }
    actions
}

// change 001 - titlebar.rs: macOS-Titelleiste mit Ampel-Punkten, Drag, Projektwahl
// change 002 - Ampel-Punkte mit echten macOS-Vektor-Icons, grau bei inaktivem Fenster, Seitenleisten-Icon, Projektwahl in die Seitenleiste verschoben
// change 003 - Tabs in der Titelleiste ab zwei offenen Sessions: Status-Punkt, Schliessen per Klick oder Mittelklick, Plus fuer neue Session
// change 004 - Tabs: Kreuz bei jedem Tab unter der Maus klickbar - flackerte vorher, Tabs per Ziehen verschieben
