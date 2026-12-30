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
    /// Ordner in der Seitenleiste (normal = cwd, nach dem Verschieben ein anderer, None = ohne Ordner).
    pub folder: Option<PathBuf>,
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
    fn in_folder(&self, d: &Path) -> bool { self.folder.as_deref().is_some_and(|f| same_path(f, d)) }
    /// Liegt die Session nicht (mehr) in ihrem eigenen Projektordner?
    fn moved(&self) -> bool {
        match home_folder(&self.cwd) { Some(h) => !self.in_folder(&h), None => self.folder.is_some() }
    }
    pub fn project(&self) -> String { project_name(&self.cwd) }
}

/// Eigener Ordner einer Session in der Seitenleiste (None = ohne Projekt gestartet).
pub fn home_folder(cwd: &Path) -> Option<PathBuf> {
    (!crate::store::settings::is_workspace(cwd)).then(|| cwd.to_path_buf())
}

pub fn project_name(p: &Path) -> String {
    if crate::store::settings::is_workspace(p) { return t("Ohne Ordner", "No folder").into(); }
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
    /// Neue Session in diesem Projekt starten.
    NewSessionIn(PathBuf),
    /// Session in der Seitenleiste einordnen (None = ohne Ordner).
    MoveToFolder(String, Option<PathBuf>),
    /// Session zurück in ihren eigenen Projektordner.
    ResetFolder(String),
}

/// Ziel beim Ziehen einer Session.
#[derive(Clone, Debug, PartialEq)]
enum DropTarget { Pinned, Folder(PathBuf), NoFolder }

/// Was das Ablegen einer Session auf einem Ziel auslöst (leer = sie liegt schon dort).
fn drop_actions(s: &SessionItem, target: &DropTarget) -> Vec<SidebarAction> {
    let mut a = Vec::new();
    if *target == DropTarget::Pinned {
        if !s.pinned { a.push(SidebarAction::Pin(s.id.clone(), true)); }
        return a;
    }
    if s.pinned { a.push(SidebarAction::Pin(s.id.clone(), false)); }
    match target {
        DropTarget::Folder(d) if !s.in_folder(d) => a.push(if same_path(d, &s.cwd) { SidebarAction::ResetFolder(s.id.clone()) } else { SidebarAction::MoveToFolder(s.id.clone(), Some(d.clone())) }),
        DropTarget::NoFolder if s.folder.is_some() => a.push(if home_folder(&s.cwd).is_none() { SidebarAction::ResetFolder(s.id.clone()) } else { SidebarAction::MoveToFolder(s.id.clone(), None) }),
        _ => {}
    }
    a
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
    /// Auf- und zugeklappte Projekte (Standard: nur das aktuelle offen).
    open_projects: std::collections::HashMap<PathBuf, bool>,
    /// Projekte, bei denen alle Sessions statt der neuesten gezeigt werden.
    show_all: std::collections::HashSet<PathBuf>,
    /// ID der gerade gezogenen Session und die Ablageflächen dieses Frames.
    dragging: Option<String>,
    drop_zones: Vec<(Rect, DropTarget)>,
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
        ui.add_space(6.0);

        // ---- Search with dropdown ----
        search_box(ui, st, inp, &mut actions);
        ui.add_space(10.0);

        // ---- Session list ----
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let off = i18n::local_offset_secs();
        let in_scope: Vec<&SessionItem> = inp.sessions.iter().filter(|s| s.chat_only != inp.code_mode).collect();
        let archived_n = in_scope.iter().filter(|s| s.archived).count();
        if archived_n == 0 { st.show_archive = false; }
        if st.show_archive {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Archiv", "Archive")).small().strong().color(p.dim));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t("← Zurück", "← Back")).clicked() { st.show_archive = false; }
                });
            });
        }
        ui.add_space(2.0);
        st.drop_zones.clear();
        let list_area = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if st.dragging.is_some() { drag_scroll(ui); }
            if st.show_archive {
                let mut list: Vec<&SessionItem> = in_scope.iter().copied().filter(|s| s.archived).collect();
                list.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
                for s in list { session_row(ui, st, s, inp.active == Some(s.id.as_str()), inp.code_mode, 0.0, &mut actions); }
                return;
            }
            // Angeheftet: in beiden Modi oben, im Code-Modus aus allen Projekten
            let mut pinned: Vec<&SessionItem> = in_scope.iter().copied().filter(|s| s.pinned && !s.archived).collect();
            pinned.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
            if !pinned.is_empty() {
                let top = ui.cursor().min;
                section_label(ui, t("Angeheftet", "Pinned"));
                for s in &pinned { session_row(ui, st, s, inp.active == Some(s.id.as_str()), inp.code_mode, 0.0, &mut actions); }
                st.drop_zones.push((Rect::from_min_max(top, pos2(ui.max_rect().max.x, ui.cursor().min.y)), DropTarget::Pinned));
                ui.add_space(8.0);
            }
            if inp.code_mode {
                projects_list(ui, st, inp, &in_scope, &mut actions);
            } else {
                let mut list: Vec<&SessionItem> = in_scope.iter().copied().filter(|s| !s.archived && !s.pinned).collect();
                list.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
                if list.is_empty() && pinned.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("Noch keine Chats.", "No chats yet.")).color(p.dim).size(12.5));
                }
                // Heute / Gestern / Letzte 7 Tage / Letzte 30 Tage / Älter
                let mut last: Option<DateGroup> = None;
                for s in list {
                    let g = DateGroup::of(s.updated_unix, now, off);
                    if last != Some(g) {
                        if last.is_some() { ui.add_space(8.0); }
                        section_label(ui, g.label());
                        last = Some(g);
                    }
                    session_row(ui, st, s, inp.active == Some(s.id.as_str()), false, 0.0, &mut actions);
                }
            }
            if archived_n > 0 {
                ui.add_space(10.0);
                if ui.add(egui::Label::new(RichText::new(format!("🗄  {} ({archived_n})", t("Archiv", "Archive"))).size(12.0).color(p.dim)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    st.show_archive = true;
                }
            }
        }).inner_rect;
        finish_drag(ui, st, inp, list_area, &mut actions);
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

/// Kleine Abschnittsüberschrift in der Liste.
fn section_label(ui: &mut egui::Ui, label: &str) {
    let p = pal_ui(ui);
    ui.label(RichText::new(label).small().strong().color(p.dim));
    ui.add_space(2.0);
}

/// Abschnittsüberschrift mit „+“ rechts; true = „+“ geklickt.
fn section_header(ui: &mut egui::Ui, label: &str, id: &str, tip: &str, current: bool) -> bool {
    let p = pal_ui(ui);
    let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(pos2(hr.min.x, hr.center().y), Align2::LEFT_CENTER, label, FontId::proportional(11.0), if current { p.text } else { p.dim });
    let plus_rect = egui::Rect::from_center_size(pos2(hr.max.x - 12.0, hr.center().y), vec2(22.0, 20.0));
    let plus = ui.interact(plus_rect, ui.scope_id().with(id), Sense::click());
    if plus.hovered() { ui.painter().rect_filled(plus_rect, 5, p.card_hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    icons::paint(ui.painter(), Icon::Plus, plus_rect.center(), 12.0, if plus.hovered() { p.text } else { p.dim });
    let clicked = plus.on_hover_text(tip).clicked();
    ui.add_space(2.0);
    clicked
}

/// „Alle anzeigen (n)“ / „Weniger anzeigen“ unter einer gekürzten Liste.
fn show_more(ui: &mut egui::Ui, st: &mut SidebarState, key: &Path, n: usize, indent: f32) {
    let p = pal_ui(ui);
    let all = st.show_all.contains(key);
    let label = if all { t("Weniger anzeigen", "Show less").to_string() } else { format!("{} ({n})", t("Alle anzeigen", "Show all")) };
    let r = ui.horizontal(|ui| { ui.add_space(indent); ui.add(egui::Label::new(RichText::new(label).size(12.0).color(p.dim)).sense(Sense::click())) }).inner;
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        if all { st.show_all.remove(key); } else { st.show_all.insert(key.to_path_buf()); }
    }
}

/// Beim Ziehen am oberen oder unteren Rand der Liste weiterscrollen.
fn drag_scroll(ui: &mut egui::Ui) {
    let clip = ui.clip_rect();
    let Some(pp) = ui.ctx().pointer_latest_pos() else { return };
    if !clip.contains(pp) { return; }
    let dy = if pp.y < clip.min.y + 28.0 { 7.0 } else if pp.y > clip.max.y - 28.0 { -7.0 } else { return };
    ui.scroll_with_delta(vec2(0.0, dy));
    ui.ctx().request_repaint();
}

/// Ziel unter dem Zeiger: Ordner oder „Angeheftet“, sonst (in der Liste) „ohne Ordner“. Außerhalb der Liste: kein Ziel.
fn drop_target(zones: &[(Rect, DropTarget)], area: Rect, pp: egui::Pos2) -> Option<(Rect, DropTarget)> {
    if !area.contains(pp) { return None; }
    let hit = zones.iter().find(|(r, _)| r.contains(pp)).or_else(|| zones.iter().find(|(_, t)| *t == DropTarget::NoFolder));
    Some(hit.cloned().unwrap_or((area, DropTarget::NoFolder)))
}

/// Gezogene Session: Ziel hervorheben, Titel am Zeiger zeigen, beim Loslassen verschieben.
fn finish_drag(ui: &mut egui::Ui, st: &mut SidebarState, inp: &SidebarInput, area: Rect, actions: &mut Vec<SidebarAction>) {
    let Some(id) = st.dragging.clone() else { return };
    let down = ui.input(|i| i.pointer.primary_down());
    let hit = ui.ctx().pointer_latest_pos().map(|pp| (pp, drop_target(&st.drop_zones, area, pp)));
    let (Some(s), Some((pp, target))) = (inp.sessions.iter().find(|s| s.id == id), hit) else { st.dragging = None; return };
    let planned = target.as_ref().map(|(_, tg)| drop_actions(s, tg)).unwrap_or_default();
    if !down {
        actions.extend(planned);
        st.dragging = None;
        return;
    }
    let p = pal_ui(ui);
    let label = match &target {
        Some((_, tg)) if !planned.is_empty() => match tg {
            DropTarget::Pinned => format!("→ {}", t("Anheften", "Pin")),
            DropTarget::Folder(d) => format!("→ {}", project_name(d)),
            DropTarget::NoFolder => format!("→ {}", t("Ohne Ordner", "No folder")),
        },
        _ => String::new(),
    };
    if let (Some((r, _)), false) = (&target, planned.is_empty()) {
        let r = r.intersect(area).shrink(1.0);
        if r.is_positive() {
            ui.painter().rect_filled(r, 8, p.accent.gamma_multiply(0.10));
            ui.painter().rect_stroke(r, 8, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
        }
    }
    // Kärtchen am Zeiger, über allem anderen
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("session_drag")));
    let title = painter.layout_no_wrap(clip(display_title(&s.title), 28), FontId::proportional(13.0), p.text);
    let sub = painter.layout_no_wrap(label.clone(), FontId::proportional(11.5), p.accent);
    let h = if label.is_empty() { 28.0 } else { 44.0 };
    let card = Rect::from_min_size(pp + vec2(12.0, 8.0), vec2(title.size().x.max(sub.size().x) + 20.0, h));
    painter.rect_filled(card, 8, p.card_hover);
    painter.rect_stroke(card, 8, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    painter.galley(card.min + vec2(10.0, 6.0), title, p.text);
    if !label.is_empty() { painter.galley(card.min + vec2(10.0, 24.0), sub, p.accent); }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
}

/// Projekte wie in der Claude Code App: aufklappbare Ordner mit ihren Sessions.
/// Reihenfolge: aktuelles Projekt, dann nach letzter Aktivität; zuletzt geöffnete Ordner ohne Sessions am Ende.
fn projects_list(ui: &mut egui::Ui, st: &mut SidebarState, inp: &SidebarInput, in_scope: &[&SessionItem], actions: &mut Vec<SidebarAction>) {
    let p = pal_ui(ui);
    // Ohne Ordner: immer sichtbar, „+“ startet dort eine Session; dazu aus Ordnern herausgezogene Sessions
    let workspace = crate::store::settings::workspace_dir();
    let top = ui.cursor().min;
    if section_header(ui, t("Ohne Ordner", "No folder"), "loose_new", t("Neue Session ohne Ordner", "New session without a folder"), inp.project.is_some_and(|d| same_path(d, &workspace))) {
        actions.push(SidebarAction::NewSessionIn(workspace.clone()));
    }
    let mut loose: Vec<&SessionItem> = in_scope.iter().copied().filter(|s| !s.archived && !s.pinned && s.folder.is_none()).collect();
    loose.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
    let limit = if st.show_all.contains(&workspace) { usize::MAX } else { 5 };
    for s in loose.iter().take(limit) { session_row(ui, st, s, inp.active == Some(s.id.as_str()), s.moved(), 0.0, actions); }
    if loose.len() > 5 { show_more(ui, st, &workspace, loose.len(), 10.0); }
    st.drop_zones.push((Rect::from_min_max(top, pos2(ui.max_rect().max.x, ui.cursor().min.y)), DropTarget::NoFolder));
    ui.add_space(8.0);
    // Kopfzeile mit „+“ zum Öffnen eines Ordners
    if section_header(ui, t("Projekte", "Projects"), "proj_add", t("Ordner öffnen … (Strg+O)", "Open folder … (Ctrl+O)"), false) { actions.push(SidebarAction::PickProject); }

    // Projekte sammeln: Sitzungsordner + zuletzt geöffnete Ordner
    let mut projects: Vec<(PathBuf, u64)> = Vec::new();
    for s in in_scope.iter().filter(|s| !s.archived) {
        let Some(dir) = &s.folder else { continue };
        match projects.iter_mut().find(|(d, _)| same_path(d, dir)) {
            Some(e) => e.1 = e.1.max(s.updated_unix),
            None => projects.push((dir.clone(), s.updated_unix)),
        }
    }
    // Eigener Projektordner verschobener Sessions bleibt sichtbar, damit man sie zurückziehen kann
    for s in in_scope.iter().filter(|s| !s.archived && s.moved()) {
        let Some(home) = home_folder(&s.cwd) else { continue };
        if !projects.iter().any(|(d, _)| same_path(d, &home)) { projects.push((home, 0)); }
    }
    for d in inp.recent { if !projects.iter().any(|(x, _)| same_path(x, d)) { projects.push((d.clone(), 0)); } }
    let is_cur = |d: &Path| inp.project.is_some_and(|c| same_path(c, d));
    projects.sort_by(|a, b| is_cur(&b.0).cmp(&is_cur(&a.0)).then(b.1.cmp(&a.1)));
    if projects.is_empty() {
        ui.label(RichText::new(t("Noch kein Projekt – öffne einen Ordner mit +.", "No project yet – open a folder with +.")).color(p.dim).size(12.5));
        return;
    }
    for (dir, _) in projects {
        let top = ui.cursor().min;
        let zone = |ui: &egui::Ui, st: &mut SidebarState| st.drop_zones.push((Rect::from_min_max(top, pos2(ui.max_rect().max.x, ui.cursor().min.y)), DropTarget::Folder(dir.clone())));
        let cur = is_cur(&dir);
        let open = *st.open_projects.get(&dir).unwrap_or(&cur);
        let mut sessions: Vec<&SessionItem> = in_scope.iter().copied().filter(|s| !s.archived && !s.pinned && s.in_folder(&dir)).collect();
        sessions.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));
        let running = sessions.iter().any(|s| s.running);
        // Projektzeile: Pfeil, Ordner, Name; beim Darüberfahren „+“ für eine neue Session darin
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        let add_rect = egui::Rect::from_center_size(pos2(rect.max.x - 15.0, rect.center().y), vec2(24.0, 24.0));
        let add = ui.interact(add_rect, ui.scope_id().with(("proj_new", &dir)), Sense::click());
        let hot = r.hovered() || add.hovered();
        if ui.is_rect_visible(rect) {
            let fill = if hot { p.card } else { Color32::TRANSPARENT };
            ui.painter().rect_filled(rect, 8, fill);
            icons::paint(ui.painter(), if open { Icon::ChevronDown } else { Icon::ChevronRight }, pos2(rect.min.x + 10.0, rect.center().y), 9.0, p.dim);
            icons::paint(ui.painter(), Icon::Folder, pos2(rect.min.x + 26.0, rect.center().y), 14.0, if cur { p.accent } else { p.dim });
            let max_chars = ((rect.width() - 80.0) / 7.0).max(6.0) as usize;
            let name = clip(&project_name(&dir), max_chars);
            let font = FontId::proportional(13.5);
            ui.painter().text(pos2(rect.min.x + 40.0, rect.center().y), Align2::LEFT_CENTER, name, font, if cur { p.text } else { p.text.gamma_multiply(0.85) });
            if hot {
                if add.hovered() { ui.painter().rect_filled(add_rect, 6, p.card_hover); }
                icons::paint(ui.painter(), Icon::Plus, add_rect.center(), 12.0, if add.hovered() { p.text } else { p.dim });
            } else if running {
                ui.painter().circle_filled(pos2(rect.max.x - 15.0, rect.center().y), 3.5, p.accent);
            } else if !sessions.is_empty() {
                ui.painter().text(pos2(rect.max.x - 15.0, rect.center().y), Align2::CENTER_CENTER, sessions.len().to_string(), FontId::proportional(11.0), p.dim);
            }
        }
        if hot { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if add.on_hover_text(t("Neue Session in diesem Projekt", "New session in this project")).clicked() {
            actions.push(SidebarAction::NewSessionIn(dir.clone()));
        } else if r.clone().on_hover_text(dir.display().to_string()).clicked() {
            st.open_projects.insert(dir.clone(), !open);
        }
        r.context_menu(|ui| {
            if ui.button(t("＋  Neue Session", "＋  New session")).clicked() { actions.push(SidebarAction::NewSessionIn(dir.clone())); ui.close(); }
            if ui.button(t("📂  Als aktuelles Projekt wählen", "📂  Make current project")).clicked() { actions.push(SidebarAction::OpenProject(dir.clone())); ui.close(); }
        });
        if !open { zone(ui, st); continue; }
        if sessions.is_empty() {
            ui.label(RichText::new(format!("      {}", t("Noch keine Sessions", "No sessions yet"))).color(p.dim).size(12.0));
            zone(ui, st);
            continue;
        }
        let limit = if st.show_all.contains(&dir) { usize::MAX } else { 5 };
        for s in sessions.iter().take(limit) {
            session_row(ui, st, s, inp.active == Some(s.id.as_str()), s.moved(), 16.0, actions);
        }
        if sessions.len() > 5 { show_more(ui, st, &dir, sessions.len(), 26.0); }
        zone(ui, st);
        ui.add_space(4.0);
    }
}

fn session_row(ui: &mut egui::Ui, st: &mut SidebarState, s: &SessionItem, selected: bool, show_project: bool, indent: f32, actions: &mut Vec<SidebarAction>) {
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
    let h = if indent > 0.0 { 38.0 } else { 44.0 };
    // Sessions im Code-Modus lassen sich in andere Ordner ziehen
    let can_drag = !s.chat_only && !s.archived;
    let (full, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), if can_drag { Sense::click_and_drag() } else { Sense::click() });
    if can_drag && resp.drag_started_by(egui::PointerButton::Primary) { st.dragging = Some(s.id.clone()); }
    let rect = egui::Rect::from_min_max(pos2(full.min.x + indent, full.min.y), full.max);
    // Knöpfe beim Darüberfahren: Anheften und ⋯ (Menü wie beim Rechtsklick)
    let dots_rect = egui::Rect::from_center_size(pos2(rect.max.x - 15.0, rect.center().y), vec2(24.0, 24.0));
    let pin_rect = egui::Rect::from_center_size(pos2(rect.max.x - 40.0, rect.center().y), vec2(24.0, 24.0));
    let dots = ui.interact(dots_rect, ui.scope_id().with(("dots", &s.id)), Sense::click());
    let pin = ui.interact(pin_rect, ui.scope_id().with(("pin", &s.id)), Sense::click());
    let menu_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&dots));
    let hot = resp.hovered() || dots.hovered() || pin.hovered() || menu_open;
    if ui.is_rect_visible(rect) {
        let fill = if selected { p.card_hover } else if hot { p.card } else { Color32::TRANSPARENT };
        ui.painter().rect_filled(rect, 8, fill);
        let tx = rect.min.x + 10.0;
        let reserve = if hot && !s.running { 62.0 } else { 34.0 };
        let max_chars = ((rect.width() - reserve) / 7.0).max(6.0) as usize;
        let title = clip(display_title(&s.title), max_chars);
        let compact = indent > 0.0;
        let ty = if compact { rect.min.y + 12.0 } else { rect.min.y + 14.0 };
        ui.painter().text(pos2(tx, ty), Align2::LEFT_CENTER, title, FontId::proportional(if compact { 13.0 } else { 13.5 }), p.text);
        let mut meta = i18n::time_ago(s.updated_unix);
        if show_project { meta = format!("{}  ·  {meta}", project_name(&s.cwd)); }
        if s.tokens > 0 && !compact { meta = format!("{meta}  ·  {} {}", i18n::tokens(s.tokens), t("Tokens", "tokens")); }
        ui.painter().text(pos2(tx, if compact { rect.min.y + 27.0 } else { rect.min.y + 31.0 }), Align2::LEFT_CENTER, clip(&meta, max_chars + 6), FontId::proportional(11.0), p.dim);
        if s.running {
            let tt = ui.input(|i| i.time);
            let a = (0.55 + 0.45 * (tt * 4.0).sin()) as f32;
            ui.painter().circle_filled(pos2(rect.max.x - 14.0, rect.center().y), 4.0, p.accent.gamma_multiply(a));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else if s.pinned && !hot {
            ui.painter().text(pos2(rect.max.x - 14.0, ty), Align2::CENTER_CENTER, "📌", FontId::proportional(10.0), p.dim);
        }
    }
    if !s.running && hot {
        for (r, glyph, size) in [(&dots, "⋯", 16.0), (&pin, "📌", 11.0)] {
            let rr = r.rect;
            if r.hovered() { ui.painter().rect_filled(rr, 6, p.card_hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            let col = if r.hovered() || (glyph == "📌" && s.pinned) { p.text } else { p.dim };
            ui.painter().text(rr.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(size), col);
        }
    }
    if !s.archived && !s.running && pin.clone().on_hover_text(if s.pinned { t("Lösen", "Unpin") } else { t("Anheften", "Pin") }).clicked() {
        actions.push(SidebarAction::Pin(s.id.clone(), !s.pinned));
    } else if resp.clicked() && !dots.clicked() { actions.push(SidebarAction::Select(s.id.clone())); }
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
    if !s.chat_only && !s.archived {
        if s.folder.is_some() && home_folder(&s.cwd).is_some() && ui.button(t("📤  Aus Ordner entfernen", "📤  Remove from folder")).clicked() {
            actions.push(SidebarAction::MoveToFolder(id.clone(), None)); ui.close();
        }
        if s.moved() && ui.button(format!("↩  {} {}", t("Zurück nach", "Back to"), clip(&project_name(&s.cwd), 18))).clicked() {
            actions.push(SidebarAction::ResetFolder(id.clone())); ui.close();
        }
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
    use super::*;

    #[test]
    fn dropping_moves_between_folders() {
        let home = PathBuf::from("C:\\proj\\a");
        let other = PathBuf::from("C:\\proj\\b");
        let mut s = SessionItem { id: "x".into(), title: String::new(), cwd: home.clone(), folder: Some(home.clone()), updated_unix: 0, running: false, tokens: 0, chat_only: false, pinned: false, archived: false };
        assert!(drop_actions(&s, &DropTarget::Folder(home.clone())).is_empty());
        assert_eq!(drop_actions(&s, &DropTarget::NoFolder), [SidebarAction::MoveToFolder("x".into(), None)]);
        assert_eq!(drop_actions(&s, &DropTarget::Folder(other.clone())), [SidebarAction::MoveToFolder("x".into(), Some(other))]);
        assert_eq!(drop_actions(&s, &DropTarget::Pinned), [SidebarAction::Pin("x".into(), true)]);
        s.folder = None;
        assert!(s.moved());
        assert_eq!(drop_actions(&s, &DropTarget::Folder(home.clone())), [SidebarAction::ResetFolder("x".into())]);
        s.pinned = true;
        assert_eq!(drop_actions(&s, &DropTarget::NoFolder), [SidebarAction::Pin("x".into(), false)]);
        // ohne Ordner gestartet: „Ohne Ordner“ ist der eigene Platz
        let mut w = SessionItem { cwd: crate::store::settings::workspace_dir(), folder: None, pinned: false, ..s };
        assert_eq!(home_folder(&w.cwd), None);
        assert!(!w.moved());
        assert!(drop_actions(&w, &DropTarget::NoFolder).is_empty());
        w.folder = Some(home);
        assert!(w.moved());
        assert_eq!(drop_actions(&w, &DropTarget::NoFolder), [SidebarAction::ResetFolder("x".into())]);
    }

    /// „Ohne Ordner“ steht auch ohne Sessions da, das „+“ startet dort eine Session.
    #[test]
    fn plus_without_folder_starts_a_session() {
        let ctx = egui::Context::default();
        let mut st = SidebarState::default();
        let mut time = 0.0;
        let mut frame = |events: Vec<egui::Event>| {
            time += 0.05;
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(260.0, 800.0))), time: Some(time), events, ..Default::default() };
            let mut out = vec![];
            let mut full = ctx.run_ui(raw, |ui| {
                out.extend(show(ui, &mut st, &SidebarInput { sessions: &[], active: None, code_mode: true, project: None, recent: &[], maximized: false, limits: &[] }));
            });
            full.textures_delta.clear();
            let zone = st.drop_zones.iter().find(|z| z.1 == DropTarget::NoFolder).expect("section visible").0;
            (out, zone)
        };
        frame(vec![]);
        let zone = frame(vec![]).1;
        let pos = pos2(zone.max.x - 12.0, zone.min.y + 10.0);
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(vec![egui::Event::PointerMoved(pos)]);
        let mut a = frame(vec![button(true)]).0;
        a.extend(frame(vec![button(false)]).0);
        assert_eq!(a, [SidebarAction::NewSessionIn(crate::store::settings::workspace_dir())]);
    }

    /// Zeichnet die echte Seitenleiste ohne Fenster und zieht mit der Maus von a nach b.
    fn drag(sessions: &[SessionItem], find: &str, to: impl Fn(&SidebarState) -> egui::Pos2) -> Vec<SidebarAction> {
        let ctx = egui::Context::default();
        let mut st = SidebarState::default();
        let project = PathBuf::from("C:\\proj\\a");
        let mut time = 0.0;
        let mut frame = |st: &mut SidebarState, events: Vec<egui::Event>| {
            time += 0.05;
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(260.0, 800.0))), time: Some(time), events, ..Default::default() };
            let mut out = vec![];
            let mut full = ctx.run_ui(raw, |ui| {
                let inp = SidebarInput { sessions, active: None, code_mode: true, project: Some(&project), recent: &[], maximized: false, limits: &[] };
                out.extend(show(ui, st, &inp));
            });
            full.textures_delta.clear(); // ohne Fenster gibt es niemanden, der die Texturen hochlädt
            // Position der gesuchten Zeile aus dem gezeichneten Text
            let at = full.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == find => Some(t.pos + vec2(5.0, 5.0)),
                _ => None,
            });
            (out, at)
        };
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&mut st, vec![]);
        let from = frame(&mut st, vec![]).1.expect("row visible");
        let to = to(&st);
        frame(&mut st, vec![egui::Event::PointerMoved(from)]);
        frame(&mut st, vec![button(from, true)]);
        for i in 1..=5 { frame(&mut st, vec![egui::Event::PointerMoved(from + (to - from) * (i as f32 / 5.0))]); }
        assert!(st.dragging.is_some(), "drag did not start");
        let mut a = frame(&mut st, vec![button(to, false)]).0;
        a.extend(frame(&mut st, vec![]).0);
        assert!(st.dragging.is_none());
        a
    }

    #[test]
    fn drag_session_with_the_mouse() {
        let (a, b) = (PathBuf::from("C:\\proj\\a"), PathBuf::from("C:\\proj\\b"));
        let item = |id: &str, dir: &PathBuf| SessionItem { id: id.into(), title: format!("chat {id}"), cwd: dir.clone(), folder: Some(dir.clone()), updated_unix: 1, running: false, tokens: 0, chat_only: false, pinned: false, archived: false };
        let list = [item("one", &a), item("two", &b)];
        let zone = |d: PathBuf| move |st: &SidebarState| st.drop_zones.iter().find(|z| z.1 == DropTarget::Folder(d.clone())).expect("folder").0;
        // in einen anderen Ordner
        let z = zone(b.clone());
        assert_eq!(drag(&list, "chat one", |st| z(st).center()), [SidebarAction::MoveToFolder("one".into(), Some(b.clone()))]);
        // aus dem Ordner heraus: auf die Überschrift „Projekte“ oberhalb der Ordner
        let z = zone(a.clone());
        assert_eq!(drag(&list, "chat one", |st| z(st).center_top() - vec2(0.0, 10.0)), [SidebarAction::MoveToFolder("one".into(), None)]);
        // außerhalb der Liste losgelassen: nichts passiert
        assert!(drag(&list, "chat one", |_| pos2(100.0, 20.0)).is_empty());
    }

    #[test]
    fn drop_target_by_position() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 200.0));
        let f = DropTarget::Folder(PathBuf::from("a"));
        let zones = [(Rect::from_min_max(pos2(0.0, 50.0), pos2(100.0, 80.0)), f.clone())];
        assert_eq!(drop_target(&zones, area, pos2(10.0, 60.0)).map(|x| x.1), Some(f));
        assert_eq!(drop_target(&zones, area, pos2(10.0, 20.0)).map(|x| x.1), Some(DropTarget::NoFolder));
        assert_eq!(drop_target(&zones, area, pos2(300.0, 60.0)), None);
    }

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
// change 008 - Projekte wie in der Claude Code App: aufklappbare Projektordner mit Sessions, Plus fuer neue Session, Anheften-Knopf an jeder Zeile
// change 009 - Sessions per Drag and Drop in andere Ordner, ohne Ordner oder zu den Angehefteten ziehen, dazu Eintraege im Drei-Punkte-Menue
// change 010 - Test: Texturdaten nach jedem Bild leeren, sonst bricht der Debug-Build von egui ab
// change 011 - Ohne Ordner ist immer sichtbar und hat ein Plus fuer neue Code-Sessions ohne Projekt
