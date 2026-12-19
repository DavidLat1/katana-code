//! Rechte Seitenleiste im Chat: „Änderungen“ (was Claude und Git als geändert melden, mit Diff
//! und Verwerfen) und „Dateien“ (Projektbaum, Klick fügt @datei in den Composer ein).
use super::i18n::t;
use super::theme::{pal_ui, Palette};
use egui::{pos2, vec2, Align2, Color32, FontId, RichText, Sense, Stroke};
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Tab { #[default] Changes, Files }

#[derive(Default)]
pub struct PanelState {
    pub open: bool,
    pub tab: Tab,
    /// Datei, deren Diff gezeigt wird, und der Diff-Text.
    pub diff: Option<(String, String)>,
    expanded: HashSet<String>,
    filter: String,
    confirm_discard: Option<String>,
    /// Dateibaum-Cache (Anzahl Dateien, Baum).
    tree: Option<(usize, Dir)>,
}

/// Schneller Git-Stand für Composer-Chip und Panel.
#[derive(Clone, Default)]
pub struct QuickGit {
    pub cwd: std::path::PathBuf,
    pub branch: Option<String>,
    /// (Status-Buchstabe, Pfad relativ zum Projekt)
    pub files: Vec<(char, String)>,
    pub ahead: u32,
    pub behind: u32,
}

pub struct PanelInput<'a> {
    pub git: Option<&'a QuickGit>,
    /// Von Claude in dieser Session bearbeitete Dateien (relativ).
    pub touched: &'a [String],
    pub files: &'a [String],
    pub is_repo: bool,
}

pub enum PanelAction {
    ShowDiff(String),
    Discard(String),
    Mention(String),
    OpenGit,
    Refresh,
}

fn status_color(p: &Palette, c: char) -> Color32 {
    match c { 'A' | '?' => p.green, 'D' => p.red, 'M' | 'R' => p.yellow, _ => p.dim }
}

pub fn show(ui: &mut egui::Ui, st: &mut PanelState, inp: &PanelInput) -> Vec<PanelAction> {
    let p = pal_ui(ui);
    let mut actions = vec![];
    ui.horizontal(|ui| {
        for (tab, label) in [(Tab::Changes, t("Änderungen", "Changes")), (Tab::Files, t("Dateien", "Files"))] {
            let n = if tab == Tab::Changes { inp.git.map_or(0, |g| g.files.len()) } else { 0 };
            let text = if n > 0 { format!("{label} {n}") } else { label.to_string() };
            if ui.selectable_label(st.tab == tab, RichText::new(text).size(13.0)).clicked() { st.tab = tab; }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("✕").on_hover_text(t("Schließen (Strg+Shift+D)", "Close (Ctrl+Shift+D)")).clicked() { st.open = false; }
            if ui.small_button("⟳").on_hover_text(t("Aktualisieren", "Refresh")).clicked() { actions.push(PanelAction::Refresh); }
        });
    });
    ui.separator();
    match st.tab {
        Tab::Changes => changes(ui, st, inp, p, &mut actions),
        Tab::Files => files(ui, st, inp, p, &mut actions),
    }
    actions
}

fn changes(ui: &mut egui::Ui, st: &mut PanelState, inp: &PanelInput, p: &Palette, actions: &mut Vec<PanelAction>) {
    if !inp.is_repo {
        ui.label(RichText::new(t("Kein Git-Repository – Änderungen lassen sich nur mit Git anzeigen und verwerfen.", "Not a Git repository – changes can only be shown and discarded with Git.")).size(12.0).color(p.dim));
        if !inp.touched.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(t("Von Claude bearbeitet:", "Edited by Claude:")).size(12.0).strong());
            for f in inp.touched { ui.label(RichText::new(f).monospace().size(12.0)); }
        }
        return;
    }
    let Some(g) = inp.git else { ui.spinner(); return; };
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("⎇ {}", g.branch.as_deref().unwrap_or("HEAD"))).size(12.5).strong());
        if g.ahead > 0 { ui.label(RichText::new(format!("↑{}", g.ahead)).size(12.0).color(p.dim)); }
        if g.behind > 0 { ui.label(RichText::new(format!("↓{}", g.behind)).size(12.0).color(p.dim)); }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(t("Git-Ansicht …", "Git view …")).clicked() { actions.push(PanelAction::OpenGit); }
        });
    });
    ui.add_space(4.0);
    if g.files.is_empty() {
        ui.label(RichText::new(t("Keine Änderungen.", "No changes.")).size(12.5).color(p.dim));
    }
    // von Claude bearbeitete Dateien zuerst
    let mut list: Vec<&(char, String)> = g.files.iter().collect();
    list.sort_by_key(|(_, f)| (!inp.touched.iter().any(|x| x == f), f.clone()));
    let list_h = if st.diff.is_some() { 180.0 } else { f32::INFINITY };
    egui::ScrollArea::vertical().id_salt("changes_list").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        for (c, f) in list {
            let by_claude = inp.touched.iter().any(|x| x == f);
            let selected = st.diff.as_ref().is_some_and(|(d, _)| d == f);
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
            if selected || r.hovered() { ui.painter().rect_filled(rect, 6, p.card_hover); }
            ui.painter().text(pos2(rect.min.x + 8.0, rect.center().y), Align2::LEFT_CENTER, c.to_string(), FontId::monospace(12.0), status_color(p, *c));
            let name = f.rsplit('/').next().unwrap_or(f);
            let dir = f.strip_suffix(name).unwrap_or("").trim_end_matches('/');
            let g1 = ui.painter().text(pos2(rect.min.x + 24.0, rect.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.5), p.text);
            if !dir.is_empty() {
                let max = ((rect.max.x - g1.max.x - 40.0) / 6.0).max(0.0) as usize;
                let d: String = if dir.chars().count() > max { format!("…{}", dir.chars().rev().take(max.saturating_sub(1)).collect::<Vec<_>>().into_iter().rev().collect::<String>()) } else { dir.to_string() };
                ui.painter().text(pos2(g1.max.x + 6.0, rect.center().y), Align2::LEFT_CENTER, d, FontId::proportional(11.0), p.dim);
            }
            if by_claude { ui.painter().text(pos2(rect.max.x - 10.0, rect.center().y), Align2::RIGHT_CENTER, "✦", FontId::proportional(11.0), p.accent); }
            let r = r.on_hover_text(if by_claude { format!("{f}\n{}", t("von Claude bearbeitet", "edited by Claude")) } else { f.clone() });
            if r.clicked() { actions.push(PanelAction::ShowDiff(f.clone())); }
            r.context_menu(|ui| {
                if ui.button(t("@ im Composer erwähnen", "@ mention in composer")).clicked() { actions.push(PanelAction::Mention(f.clone())); ui.close(); }
                if ui.button(RichText::new(t("Änderungen verwerfen …", "Discard changes …")).color(p.red)).clicked() { st.confirm_discard = Some(f.clone()); ui.close(); }
            });
        }
    });
    if let Some(f) = st.confirm_discard.clone() {
        ui.add_space(6.0);
        egui::Frame::new().fill(p.red_bg).stroke(Stroke::new(1.0, p.red)).corner_radius(8).inner_margin(8).show(ui, |ui| {
            ui.label(RichText::new(format!("{} {f}?", t("Änderungen verwerfen an", "Discard changes to"))).size(12.5).color(p.red));
            ui.label(RichText::new(t("Das lässt sich nicht rückgängig machen. Neue Dateien werden gelöscht.", "This cannot be undone. New files are deleted.")).size(11.5).color(p.dim));
            ui.horizontal(|ui| {
                if ui.button(RichText::new(t("Verwerfen", "Discard")).color(p.red)).clicked() { actions.push(PanelAction::Discard(f.clone())); st.confirm_discard = None; }
                if ui.button(t("Abbrechen", "Cancel")).clicked() { st.confirm_discard = None; }
            });
        });
    }
    if let Some((f, d)) = &st.diff {
        ui.add_space(6.0);
        ui.separator();
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(f).monospace().size(12.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("✕").clicked() { close = true; }
                if ui.small_button(t("Verwerfen …", "Discard …")).clicked() { st.confirm_discard = Some(f.clone()); }
                if ui.small_button("@").on_hover_text(t("Im Composer erwähnen", "Mention in composer")).clicked() { actions.push(PanelAction::Mention(f.clone())); }
            });
        });
        let (add, del) = d.lines().fold((0, 0), |(a, r), l| if l.starts_with('+') && !l.starts_with("+++") { (a + 1, r) } else if l.starts_with('-') && !l.starts_with("---") { (a, r + 1) } else { (a, r) });
        ui.label(RichText::new(format!("+{add}  −{del}")).size(11.5).color(p.dim));
        let body: String = d.lines().skip_while(|l| !l.starts_with("@@")).take(3000).collect::<Vec<_>>().join("\n");
        let job = super::markdown::highlight(if body.is_empty() { d } else { &body }, "diff", p, 12.0);
        egui::ScrollArea::both().id_salt("changes_diff").auto_shrink([false, false]).show(ui, |ui| {
            ui.add(egui::Label::new(egui::WidgetText::LayoutJob(job.into())).extend());
        });
        if close { st.diff = None; }
    }
}

/// Ein Knoten im Dateibaum: Unterordner und Dateien.
#[derive(Default)]
struct Dir { dirs: BTreeMap<String, Dir>, files: Vec<String> }

fn build_tree(files: &[String]) -> Dir {
    let mut root = Dir::default();
    for f in files.iter().take(20_000) {
        let mut cur = &mut root;
        let parts: Vec<&str> = f.split('/').collect();
        for d in &parts[..parts.len().saturating_sub(1)] { cur = cur.dirs.entry(d.to_string()).or_default(); }
        if let Some(n) = parts.last() { cur.files.push(n.to_string()); }
    }
    root
}

fn files(ui: &mut egui::Ui, st: &mut PanelState, inp: &PanelInput, p: &Palette, actions: &mut Vec<PanelAction>) {
    ui.add(egui::TextEdit::singleline(&mut st.filter).hint_text(t("Dateien filtern …", "Filter files …")).desired_width(f32::INFINITY));
    ui.add_space(4.0);
    if inp.files.is_empty() {
        ui.label(RichText::new(t("Dateiliste wird geladen …", "Loading files …")).size(12.0).color(p.dim));
        return;
    }
    let changed: HashSet<&str> = inp.git.map(|g| g.files.iter().map(|(_, f)| f.as_str()).collect()).unwrap_or_default();
    egui::ScrollArea::vertical().id_salt("file_tree").auto_shrink([false, false]).show(ui, |ui| {
        let q = st.filter.to_lowercase();
        if !q.is_empty() {
            for f in inp.files.iter().filter(|f| f.to_lowercase().contains(&q)).take(300) {
                if file_row(ui, p, f, f, 0, changed.contains(f.as_str())) { actions.push(PanelAction::Mention(f.clone())); }
            }
            return;
        }
        let len = inp.files.len();
        let (n, tree) = st.tree.take().filter(|(n, _)| *n == len).unwrap_or_else(|| (len, build_tree(inp.files)));
        tree_ui(ui, st, p, &tree, "", 0, &changed, actions);
        st.tree = Some((n, tree));
    });
}

fn tree_ui(ui: &mut egui::Ui, st: &mut PanelState, p: &Palette, d: &Dir, prefix: &str, depth: usize, changed: &HashSet<&str>, actions: &mut Vec<PanelAction>) {
    for (name, sub) in &d.dirs {
        let path = format!("{prefix}{name}/");
        let open = st.expanded.contains(&path);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
        if r.hovered() { ui.painter().rect_filled(rect, 5, p.card_hover); }
        let x = rect.min.x + 6.0 + depth as f32 * 14.0;
        ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, if open { "▾" } else { "▸" }, FontId::proportional(11.0), p.dim);
        let has_changes = changed.iter().any(|c| c.starts_with(&path));
        ui.painter().text(pos2(x + 14.0, rect.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.5), if has_changes { p.yellow } else { p.text });
        if r.clicked() { if open { st.expanded.remove(&path); } else { st.expanded.insert(path.clone()); } }
        r.context_menu(|ui| { if ui.button(t("@ Ordner erwähnen", "@ mention folder")).clicked() { actions.push(PanelAction::Mention(path.trim_end_matches('/').to_string())); ui.close(); } });
        if open { tree_ui(ui, st, p, sub, &path, depth + 1, changed, actions); }
    }
    for name in &d.files {
        let path = format!("{prefix}{name}");
        if file_row(ui, p, name, &path, depth, changed.contains(path.as_str())) { actions.push(PanelAction::Mention(path)); }
    }
}

/// Dateizeile; true bei Klick (= @erwähnen).
fn file_row(ui: &mut egui::Ui, p: &Palette, label: &str, path: &str, depth: usize, changed: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
    if r.hovered() { ui.painter().rect_filled(rect, 5, p.card_hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    let x = rect.min.x + 20.0 + depth as f32 * 14.0;
    ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(12.5), if changed { p.yellow } else { p.text });
    r.on_hover_text(format!("{path}\n{}", t("Klick: @ im Composer einfügen", "Click: insert @ in composer"))).clicked()
}

/// Von Claude in dieser Session bearbeitete Dateien (relativ zum Projekt, mit /).
pub fn touched_files(blocks: &[crate::core::Block], cwd: &std::path::Path) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for b in blocks {
        if let crate::core::Block::Tool { name, input, .. } = b {
            if !matches!(name.as_str(), "Edit" | "Write" | "MultiEdit" | "NotebookEdit") { continue; }
            let Some(f) = input.get("file_path").or_else(|| input.get("notebook_path")).and_then(|v| v.as_str()) else { continue };
            let pth = std::path::Path::new(f);
            let rel = pth.strip_prefix(cwd).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| f.replace('\\', "/"));
            if !out.contains(&rel) { out.push(rel); }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_and_touched() {
        let t = build_tree(&["src/a.rs".into(), "src/ui/b.rs".into(), "README.md".into()]);
        assert_eq!(t.files, vec!["README.md".to_string()]);
        assert!(t.dirs["src"].dirs.contains_key("ui"));
        let blocks = vec![
            crate::core::Block::Tool { id: "1".into(), name: "Edit".into(), input: serde_json::json!({"file_path": "C:\\p\\src\\a.rs"}), output: None, is_error: false },
            crate::core::Block::Tool { id: "2".into(), name: "Read".into(), input: serde_json::json!({"file_path": "C:\\p\\x.rs"}), output: None, is_error: false },
            crate::core::Block::Tool { id: "3".into(), name: "Write".into(), input: serde_json::json!({"file_path": "C:\\p\\src\\a.rs"}), output: None, is_error: false },
        ];
        assert_eq!(touched_files(&blocks, std::path::Path::new("C:\\p")), vec!["src/a.rs".to_string()]);
    }
}

// change 001 - rechte Seitenleiste: Aenderungen mit Diff und Verwerfen, Dateibaum mit Filter und @-Erwaehnen
