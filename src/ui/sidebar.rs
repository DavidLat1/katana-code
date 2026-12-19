//! Sidebar: window lights, Chat/Code switch, new session, project picker, session search dropdown,
//! session list for the current project, and an always-visible footer (Git, Settings, usage).
use super::i18n::{self, t};
use super::theme::{pal_ui, Palette};
use super::titlebar;
use super::icons::{self, Icon};
use egui::{pos2, vec2, Align2, Color32, FontId, Key, Modifiers, Rect, RichText, Sense, Stroke};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View { #[default] Chat, Git, Settings }

/// Lightweight session row data.
#[derive(Clone, Debug)]
pub struct SessionItem {
    pub id: String,
    pub title: String,
    pub cwd: PathBuf,
    pub updated_unix: u64,
    pub running: bool,
    pub tokens: u64,
    pub chat_only: bool,
    pub pinned: bool,
    pub archived: bool,
}

/// Datumsgruppe einer Session (lokaler Kalendertag).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DateGroup { Today, Yesterday, Week, Month, Older }

impl DateGroup {
    pub fn of(updated_unix: u64, now_unix: u64, offset_secs: i64) -> Self {
        let day = |u: u64| (u as i64 + offset_secs).div_euclid(86_400);
        let d = day(now_unix) - day(updated_unix);
        match d { i64::MIN..=0 => Self::Today, 1 => Self::Yesterday, 2..=6 => Self::Week, 7..=29 => Self::Month, _ => Self::Older }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => t("Heute", "Today"),
            Self::Yesterday => t("Gestern", "Yesterday"),
            Self::Week => t("Letzte 7 Tage", "Previous 7 days"),
            Self::Month => t("Letzte 30 Tage", "Previous 30 days"),
            Self::Older => t("Älter", "Older"),
        }
    }
}

impl SessionItem {
    pub fn project(&self) -> String { project_name(&self.cwd) }
}

pub fn project_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

pub fn display_title(raw: &str) -> &str {
    if raw == crate::store::sessions::DEFAULT_TITLE || raw.trim().is_empty() { t("Neue Session", "New session") } else { raw }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SidebarAction {
    NewSession,
    Select(String),
    Rename(String, String),
    Delete(String),
    SwitchView(View),
    SetCodeMode(bool),
    PickProject,
    OpenProject(PathBuf),
    ToggleSidebar,
    Pin(String, bool),
    Archive(String, bool),
}

#[derive(Default)]
pub struct SidebarState {
    pub search: String,
    pub view: View,
    pub focus_search: bool,
    search_sel: usize,
    popup_hovered: bool,
    renaming: Option<(String, String)>,
    confirm_delete: Option<String>,
    /// Archiv statt der normalen Liste zeigen.
    show_archive: bool,
}

pub struct SidebarInput<'a> {
    pub sessions: &'a [SessionItem],
    pub active: Option<&'a str>,
    pub code_mode: bool,
    pub project: Option<&'a Path>,
    pub recent: &'a [PathBuf],
    pub maximized: bool,
    /// Abo-Limits (Nutzungsring im Footer).
    pub limits: &'a [crate::core::RateLimitInfo],
}

/// Clickable full-width row with an icon painter and a label.
fn nav_row(ui: &mut egui::Ui, icon: Icon, label: &str, selected: bool, accent_icon: bool) -> egui::Response {
    let p = pal_ui(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if selected { p.card_hover } else if resp.hovered() { p.card } else { Color32::TRANSPARENT };
        ui.painter().rect_filled(rect, 8, fill);
        let ic = pos2(rect.min.x + 18.0, rect.center().y);
        if accent_icon {
            ui.painter().circle_filled(ic, 10.0, p.accent);
            icons::paint(ui.painter(), icon, ic, 13.0, p.accent_text);
        } else {
            icons::paint(ui.painter(), icon, ic, 15.0, if selected || resp.hovered() { p.text } else { p.dim });
        }
        ui.painter().text(pos2(rect.min.x + 38.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.5), p.text);
    }
    if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    resp
}

fn segmented(ui: &mut egui::Ui, code_mode: bool) -> Option<bool> {
    let p = pal_ui(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    ui.painter().rect_filled(rect, 9, p.card);
    let half = rect.width() / 2.0;
    let mut out = None;
    for (i, (label, is_code)) in [(t("Chat", "Chat"), false), ("Code", true)].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.min.x + i as f32 * half, rect.min.y), vec2(half, rect.height())).shrink(3.0);
        let resp = ui.interact(r, ui.scope_id().with(("seg", i)), Sense::click());
        let sel = code_mode == is_code;
        if sel {
            ui.painter().rect_filled(r, 7, if ui.visuals().dark_mode { p.bg } else { Color32::WHITE });
            ui.painter().rect_stroke(r, 7, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 7, p.card_hover);
        }
        let col = if sel { p.text } else { p.dim };
        let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), col);
        let total = 16.0 + 7.0 + g.size().x;
        let x0 = r.center().x - total / 2.0;
        icons::paint(ui.painter(), if is_code { Icon::Code } else { Icon::Chat }, pos2(x0 + 8.0, r.center().y), 14.0, col);
        ui.painter().galley(pos2(x0 + 23.0, r.center().y - g.size().y / 2.0), g, col);
        if resp.clicked() && !sel { out = Some(is_code); }
    }
    out
}

pub fn show(ui: &mut egui::Ui, st: &mut SidebarState, inp: &SidebarInput) -> Vec<SidebarAction> {
    let p = pal_ui(ui);
    let mut actions = Vec::new();

    // ---- Footer (always visible) ----
    egui::Panel::bottom("sb_footer").frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 0, top: 6, bottom: 8 })).resizable(false).show_separator_line(false).show(ui, |ui| {
        let top = ui.max_rect().min.y;
        ui.painter().hline(ui.max_rect().x_range(), top - 1.0, Stroke::new(1.0, p.border));
        if inp.code_mode && nav_row(ui, Icon::Branch, "Git", st.view == View::Git, false).clicked() {
            st.view = View::Git;
            actions.push(SidebarAction::SwitchView(View::Git));
        }
        // Nutzungsring + „5 h: 42 % · Woche: 18 %“ (Klick öffnet alle Limits)
        {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            if resp.hovered() { ui.painter().rect_filled(rect, 8, p.card); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            let f = super::usage::worst(inp.limits).map(super::usage::util).unwrap_or(0.0);
            super::usage::paint_ring(ui.painter(), pos2(rect.min.x + 18.0, rect.center().y), 7.0, 2.2, f, p.card_hover, super::usage::color(p, f));
            let txt = super::usage::compact_text(inp.limits).unwrap_or_else(|| t("Nutzung: noch keine Daten", "Usage: no data yet").into());
            ui.painter().text(pos2(rect.min.x + 38.0, rect.center().y), Align2::LEFT_CENTER, txt, FontId::proportional(12.0), p.dim);
            let tip = super::usage::sorted(inp.limits).iter().map(|l| format!("{}: {}", super::usage::kind_label(&l.kind), super::usage::reset_text(l))).collect::<Vec<_>>().join("\n");
            let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
            egui::Popup::menu(&resp).width(300.0).show(|ui| super::usage::popover(ui, inp.limits));
        }
        let r = nav_row(ui, Icon::Gear, t("Einstellungen", "Settings"), st.view == View::Settings, false);
        if r.on_hover_text(t("Einstellungen (Strg+,)", "Settings (Ctrl+,)")).clicked() {
            st.view = View::Settings;
            actions.push(SidebarAction::SwitchView(View::Settings));
        }
    });

    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
        // ---- Window row: lights + collapse ----
        let row = Rect::from_min_size(ui.max_rect().min - vec2(0.0, 2.0), vec2(ui.available_width(), titlebar::HEIGHT - 8.0));
        titlebar::drag_region(ui, row, inp.maximized);
        titlebar::traffic_lights(ui, row.min.x + 6.0, row.center().y, inp.maximized);
        if titlebar::sidebar_button(ui, pos2(row.max.x - 14.0, row.center().y)) { actions.push(SidebarAction::ToggleSidebar); }
        ui.allocate_exact_size(vec2(row.width(), row.height()), Sense::hover());
        ui.add_space(4.0);

        // ---- Chat / Code ----
        if let Some(m) = segmented(ui, inp.code_mode) { actions.push(SidebarAction::SetCodeMode(m)); }
        ui.add_space(8.0);

        // ---- New ----
        let new_label = if inp.code_mode { t("Neue Session", "New session") } else { t("Neuer Chat", "New chat") };
        if nav_row(ui, Icon::Plus, new_label, false, true).on_hover_text(t("Strg+N", "Ctrl+N")).clicked() { actions.push(SidebarAction::NewSession); }

        // ---- Project picker (Code mode) ----
        if inp.code_mode {
            let name = inp.project.map(project_name).unwrap_or_else(|| t("Projekt wählen", "Choose project").into());
            let r = nav_row(ui, Icon::Folder, &name, false, false);
            icons::paint(ui.painter(), Icon::ChevronDown, pos2(r.rect.max.x - 16.0, r.rect.center().y), 12.0, p.dim);
            if let Some(pp) = inp.project { r.clone().on_hover_text(pp.display().to_string()); }
            egui::Popup::menu(&r).width(r.rect.width()).show(|ui| {
                ui.set_min_width(r.rect.width() - 12.0);
                if ui.button(t("Ordner öffnen …   Strg+O", "Open folder …   Ctrl+O")).clicked() { actions.push(SidebarAction::PickProject); ui.close(); }
                if !inp.recent.is_empty() {
                    ui.separator();
                    ui.label(RichText::new(t("Zuletzt verwendet", "Recent")).small().color(p.dim));
                    for d in inp.recent.iter().take(12) {
                        let cur = inp.project == Some(d.as_path());
                        let label = if cur { format!("✓  {}", project_name(d)) } else { format!("     {}", project_name(d)) };
                        if ui.button(label).on_hover_text(d.display().to_string()).clicked() { actions.push(SidebarAction::OpenProject(d.clone())); ui.close(); }
                    }
                }
            });
        }
        ui.add_space(6.0);

        // ---- Search with dropdown ----
        search_box(ui, st, inp, &mut actions);
        ui.add_space(10.0);

        // ---- Session list for current mode / project ----
        let in_scope: Vec<&SessionItem> = inp.sessions.iter().filter(|s| {
            if inp.code_mode { !s.chat_only && inp.project.map_or(true, |pp| same_path(&s.cwd, pp)) } else { s.chat_only }
        }).collect();
        let archived_n = in_scope.iter().filter(|s| s.archived).count();
        if archived_n == 0 { st.show_archive = false; }
        let mut list: Vec<&SessionItem> = in_scope.into_iter().filter(|s| s.archived == st.show_archive).collect();
        list.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated_unix.cmp(&a.updated_unix)));
        if st.show_archive {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Archiv", "Archive")).small().strong().color(p.dim));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t("← Zurück", "← Back")).clicked() { st.show_archive = false; }
                });
            });
        }
        ui.add_space(2.0);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let off = i18n::local_offset_secs();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if list.is_empty() {
                ui.add_space(6.0);
                let hint = if inp.code_mode { t("Noch keine Sessions in diesem Projekt.", "No sessions in this project yet.") } else { t("Noch keine Chats.", "No chats yet.") };
                ui.label(RichText::new(hint).color(p.dim).size(12.5));
            }
            // Gruppen: Angeheftet, dann Heute / Gestern / Letzte 7 Tage / Letzte 30 Tage / Älter
            let mut last: Option<Option<DateGroup>> = None;
            for s in list {
                let g = if s.pinned && !st.show_archive { None } else { Some(DateGroup::of(s.updated_unix, now, off)) };
                if last != Some(g) {
                    if last.is_some() { ui.add_space(8.0); }
                    let label = g.map_or(t("Angeheftet", "Pinned"), |g| g.label());
                    ui.label(RichText::new(label).small().strong().color(p.dim));
                    ui.add_space(2.0);
                    last = Some(g);
                }
                session_row(ui, st, s, inp.active == Some(s.id.as_str()), &mut actions);
            }
            if archived_n > 0 && !st.show_archive {
                ui.add_space(10.0);
                if ui.add(egui::Label::new(RichText::new(format!("🗄  {} ({archived_n})", t("Archiv", "Archive"))).size(12.0).color(p.dim)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    st.show_archive = true;
                }
            }
        });
    });
    actions
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    a == b || a.to_string_lossy().trim_end_matches(['\\', '/']).eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
}

fn search_box(ui: &mut egui::Ui, st: &mut SidebarState, inp: &SidebarInput, actions: &mut Vec<SidebarAction>) {
    let p = pal_ui(ui);
    let edit_id = ui.make_persistent_id("kt_session_search");
    // Keys are taken before the TextEdit sees them (it would drop focus on Enter).
    let (mut down, mut up, mut enter, mut esc) = (false, false, false, false);
    if ui.memory(|m| m.has_focus(edit_id)) {
        (down, up, enter, esc) = ui.input_mut(|i| (
            i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape)));
    }
    let resp = ui.add(
        egui::TextEdit::singleline(&mut st.search)
            .id(edit_id)
            .hint_text(t("Sessions suchen …   Strg+K", "Search sessions …   Ctrl+K"))
            .desired_width(f32::INFINITY)
            .margin(egui::Margin { left: 32, right: 10, top: 7, bottom: 7 }),
    );
    icons::paint(ui.painter(), Icon::Search, pos2(resp.rect.min.x + 17.0, resp.rect.center().y), 14.0, p.dim);
    if st.focus_search { resp.request_focus(); st.focus_search = false; }
    let q = st.search.to_lowercase();
    let mut hits: Vec<&SessionItem> = inp.sessions.iter()
        .filter(|s| q.is_empty() || display_title(&s.title).to_lowercase().contains(&q) || s.project().to_lowercase().contains(&q))
        .collect();
    hits.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
    hits.truncate(12);
    let open = (resp.has_focus() || st.popup_hovered) && !hits.is_empty();
    if !open { st.popup_hovered = false; st.search_sel = 0; return; }
    st.search_sel = st.search_sel.min(hits.len() - 1);
    {
        if down { st.search_sel = (st.search_sel + 1) % hits.len(); }
        if up { st.search_sel = (st.search_sel + hits.len() - 1) % hits.len(); }
        if esc { st.search.clear(); resp.surrender_focus(); return; }
        if enter {
            actions.push(SidebarAction::Select(hits[st.search_sel].id.clone()));
            st.search.clear();
            resp.surrender_focus();
            return;
        }
    }
    let mut chosen = None;
    let popup = egui::Popup::from_response(&resp)
        .open(true)
        .width(resp.rect.width().max(260.0))
        .gap(4.0)
        .show(|ui| {
            ui.set_min_width(resp.rect.width().max(260.0) - 12.0);
            ui.label(RichText::new(if q.is_empty() { t("Zuletzt aktiv", "Recently active") } else { t("Treffer", "Results") }).small().color(p.dim));
            for (i, s) in hits.iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                let sel = i == st.search_sel;
                if sel || r.hovered() { ui.painter().rect_filled(rect, 7, p.card_hover); }
                if r.hovered() { st.search_sel = i; }
                let title = clip(display_title(&s.title), 38);
                ui.painter().text(pos2(rect.min.x + 10.0, rect.min.y + 12.0), Align2::LEFT_CENTER, title, FontId::proportional(13.0), p.text);
                let kind = if s.chat_only { t("Chat", "Chat").to_string() } else { s.project() };
                ui.painter().text(pos2(rect.min.x + 10.0, rect.min.y + 29.0), Align2::LEFT_CENTER, format!("{kind}  ·  {}", i18n::time_ago(s.updated_unix)), FontId::proportional(11.0), p.dim);
                if r.clicked() { chosen = Some(s.id.clone()); }
            }
        });
    st.popup_hovered = popup.map_or(false, |r| r.response.contains_pointer());
    if let Some(id) = chosen {
        actions.push(SidebarAction::Select(id));
        st.search.clear();
        st.popup_hovered = false;
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n { s.chars().take(n - 1).collect::<String>() + "…" } else { s.to_string() }
}

fn session_row(ui: &mut egui::Ui, st: &mut SidebarState, s: &SessionItem, selected: bool, actions: &mut Vec<SidebarAction>) {
    let p: &Palette = pal_ui(ui);
    if let Some((id, buf)) = st.renaming.as_mut() {
        if *id == s.id {
            let r = ui.add(egui::TextEdit::singleline(buf).desired_width(f32::INFINITY));
            r.request_focus();
            let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if enter {
                actions.push(SidebarAction::Rename(id.clone(), buf.trim().to_owned()));
                st.renaming = None;
            } else if esc || r.lost_focus() {
                st.renaming = None;
            }
            return;
        }
    }
    let h = 44.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if selected { p.card_hover } else if resp.hovered() { p.card } else { Color32::TRANSPARENT };
        ui.painter().rect_filled(rect, 8, fill);
        let tx = rect.min.x + 10.0;
        let max_chars = ((rect.width() - 34.0) / 7.0).max(6.0) as usize;
        let title = clip(display_title(&s.title), max_chars);
        ui.painter().text(pos2(tx, rect.min.y + 14.0), Align2::LEFT_CENTER, title, FontId::proportional(13.5), p.text);
        let meta = if s.tokens > 0 { format!("{}  ·  {} {}", i18n::time_ago(s.updated_unix), i18n::tokens(s.tokens), t("Tokens", "tokens")) } else { i18n::time_ago(s.updated_unix) };
        ui.painter().text(pos2(tx, rect.min.y + 31.0), Align2::LEFT_CENTER, meta, FontId::proportional(11.0), p.dim);
        if s.running {
            let tt = ui.input(|i| i.time);
            let a = (0.55 + 0.45 * (tt * 4.0).sin()) as f32;
            ui.painter().circle_filled(pos2(rect.max.x - 14.0, rect.center().y), 4.0, p.accent.gamma_multiply(a));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else if s.pinned && !resp.hovered() {
            ui.painter().text(pos2(rect.max.x - 14.0, rect.min.y + 14.0), Align2::CENTER_CENTER, "📌", FontId::proportional(10.0), p.dim);
        }
    }
    // ⋯-Knopf: klickbar, öffnet dasselbe Menü wie der Rechtsklick
    let dots_rect = egui::Rect::from_center_size(pos2(rect.max.x - 15.0, rect.center().y), vec2(24.0, 24.0));
    let dots = ui.interact(dots_rect, ui.scope_id().with(("dots", &s.id)), Sense::click());
    let menu_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&dots));
    if !s.running && (resp.hovered() || dots.hovered() || menu_open) {
        if dots.hovered() { ui.painter().rect_filled(dots_rect, 6, p.card_hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        ui.painter().text(dots_rect.center(), Align2::CENTER_CENTER, "⋯", FontId::proportional(16.0), if dots.hovered() { p.text } else { p.dim });
    }
    if resp.clicked() && !dots.clicked() { actions.push(SidebarAction::Select(s.id.clone())); }
    egui::Popup::menu(&dots).width(190.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| row_menu(ui, st, s, actions));
    resp.context_menu(|ui| row_menu(ui, st, s, actions));
}

/// Menü einer Session: Anheften, Umbenennen, Archivieren, Löschen (mit Rückfrage).
fn row_menu(ui: &mut egui::Ui, st: &mut SidebarState, s: &SessionItem, actions: &mut Vec<SidebarAction>) {
    let p: &Palette = pal_ui(ui);
    let id = s.id.clone();
    if !s.archived {
        let pin = if s.pinned { t("📌  Lösen", "📌  Unpin") } else { t("📌  Anheften", "📌  Pin") };
        if ui.button(pin).clicked() { actions.push(SidebarAction::Pin(id.clone(), !s.pinned)); ui.close(); }
    }
    if ui.button(t("✎  Umbenennen", "✎  Rename")).clicked() {
        st.renaming = Some((id.clone(), s.title.clone()));
        ui.close();
    }
    let arch = if s.archived { t("↩  Wiederherstellen", "↩  Unarchive") } else { t("🗄  Archivieren", "🗄  Archive") };
    if ui.button(arch).clicked() { actions.push(SidebarAction::Archive(id.clone(), !s.archived)); ui.close(); }
    ui.separator();
    if st.confirm_delete.as_deref() == Some(id.as_str()) {
        if ui.button(RichText::new(t("🗑  Wirklich löschen?", "🗑  Really delete?")).color(p.red)).clicked() {
            actions.push(SidebarAction::Delete(id.clone()));
            st.confirm_delete = None;
            ui.close();
        }
    } else if ui.button(RichText::new(t("🗑  Löschen", "🗑  Delete")).color(p.red)).clicked() {
        st.confirm_delete = Some(id.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::DateGroup;

    #[test]
    fn date_groups_use_local_days() {
        let day = 86_400u64;
        let now = 20_000 * day + 10 * 3600; // 10:00 UTC
        assert_eq!(DateGroup::of(now - 3600, now, 0), DateGroup::Today);
        assert_eq!(DateGroup::of(now - 11 * 3600, now, 0), DateGroup::Yesterday); // 23:00 am Vortag
        assert_eq!(DateGroup::of(now - 11 * 3600, now, 2 * 3600), DateGroup::Today); // UTC+2: 01:00 heute
        assert_eq!(DateGroup::of(now - 3 * day, now, 0), DateGroup::Week);
        assert_eq!(DateGroup::of(now - 20 * day, now, 0), DateGroup::Month);
        assert_eq!(DateGroup::of(now - 90 * day, now, 0), DateGroup::Older);
        assert_eq!(DateGroup::of(now + 60, now, 0), DateGroup::Today);
    }
}

// change 001 - sidebar.rs: Sessionliste, Suche, Gruppierung, Kontextmenue, Ansichtsumschalter
// change 002 - Neu: Ampel-Punkte oben links, Chat/Code-Umschalter, Projektwahl, Such-Dropdown mit Tastatur, Footer immer sichtbar, Tokens statt Dollar
// change 003 - Vektor-Icons fuer Navigation, Umschalter, Suche und Projektwahl
// change 004 - Sessionsuche: Enter und Pfeiltasten werden vor dem Textfeld abgefangen - Enter oeffnet den Treffer
// change 005 - Footer: Nutzungsring mit 5-h- und Wochenlimit statt Token-Summe, Popover mit allen Limits
// change 006 - Datumsgruppen Heute Gestern 7 und 30 Tage Aelter, Anheften, Archiv, klickbares Drei-Punkte-Menue
// change 007 - Footer: nur noch eine Trennlinie - Panel-Separator abgeschaltet
