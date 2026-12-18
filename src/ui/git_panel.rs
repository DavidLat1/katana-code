//! Git-Ansicht: Status, Diff, Commit, Push/Pull, Log, Repo auf GitHub erstellen.
use crate::git::ops::{Branch, FileEntry, GitStatus, LogEntry, StashEntry};
use crate::git::repo::PullRequest;
use crate::ui::i18n::t;
use crate::ui::theme;
use egui::RichText;

#[derive(Default)]
pub struct GitViewState {
    pub status: Option<GitStatus>,
    pub log: Vec<LogEntry>,
    pub diff: String,
    pub diff_title: String,
    pub message: String,
    pub info: String,
    pub busy: bool,
    pub not_repo: bool,
    pub create_open: bool,
    pub repo_name: String,
    pub repo_desc: String,
    pub repo_public: bool,
    pub branches: Vec<Branch>,
    pub stashes: Vec<StashEntry>,
    pub new_branch: String,
    pub prs: Option<Vec<PullRequest>>,
    pub pr_title: String,
    pub pr_body: String,
}

pub enum GitAction {
    Refresh,
    Stage(String),
    Unstage(String),
    StageAll,
    Discard(String),
    ShowDiff { path: String, staged: bool },
    Commit(String),
    GenerateMessage,
    Push,
    Pull,
    Init,
    Checkout(String),
    CreateBranch(String),
    DeleteBranch(String),
    Fetch,
    StashPush,
    StashPop,
    LoadPrs,
    CreatePr { title: String, body: String },
    CreateRepo { name: String, desc: String, public: bool },
}

fn status_char(f: &FileEntry, staged: bool) -> char {
    if f.untracked { '?' } else if staged { f.index_status } else { f.worktree_status }
}

pub fn show(ui: &mut egui::Ui, st: &mut GitViewState) -> Vec<GitAction> {
    let mut a = Vec::new();
    let p = theme::pal_ui(ui);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Git").family(theme::serif()).size(28.0));
        if st.busy { ui.spinner(); }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(t("Repo auf GitHub erstellen", "Create GitHub repo")).clicked() { st.create_open = true; }
            if ui.button("↻").clicked() { a.push(GitAction::Refresh); }
        });
    });
    if !st.info.is_empty() { ui.label(RichText::new(&st.info).color(p.dim)); }

    if st.not_repo {
        ui.add_space(12.0);
        ui.label(t("Dieser Ordner ist noch kein Git-Repository.", "This folder is not a Git repository yet."));
        if theme::primary_button(ui, "git init").clicked() { a.push(GitAction::Init); }
    }

    if let Some(s) = &st.status {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("⎇ {}", s.branch.as_deref().unwrap_or("(detached)"))).strong());
            if s.ahead > 0 || s.behind > 0 { ui.label(format!("↑{} ↓{}", s.ahead, s.behind)); }
            if ui.button("Pull").clicked() { a.push(GitAction::Pull); }
            if ui.button("Push").clicked() { a.push(GitAction::Push); }
            if ui.button("Fetch").clicked() { a.push(GitAction::Fetch); }
            if ui.button("Stash").on_hover_text(t("Änderungen (inkl. neuer Dateien) zwischenspeichern", "Stash changes (incl. new files)")).clicked() { a.push(GitAction::StashPush); }
            if !st.stashes.is_empty() && ui.button(format!("Stash pop ({})", st.stashes.len())).on_hover_text(st.stashes[0].message.clone()).clicked() { a.push(GitAction::StashPop); }
        });
        ui.collapsing(format!("Branches ({})", st.branches.iter().filter(|b| !b.remote).count()), |ui| {
            for b in st.branches.iter().filter(|b| !b.remote) {
                ui.horizontal(|ui| {
                    if b.current { ui.label(RichText::new(format!("● {}", b.name)).strong().color(p.accent)); }
                    else {
                        if ui.link(&b.name).on_hover_text(t("Auschecken", "Checkout")).clicked() { a.push(GitAction::Checkout(b.name.clone())); }
                        if ui.small_button("🗑").on_hover_text(t("Branch löschen (nur wenn gemerged)", "Delete branch (only if merged)")).clicked() { a.push(GitAction::DeleteBranch(b.name.clone())); }
                    }
                    if let Some(u) = &b.upstream { ui.label(RichText::new(u).small().color(p.dim)); }
                });
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut st.new_branch).hint_text(t("Neuer Branch", "New branch")).desired_width(160.0));
                if ui.button(t("Erstellen", "Create")).clicked() && !st.new_branch.trim().is_empty() {
                    a.push(GitAction::CreateBranch(st.new_branch.trim().to_string())); st.new_branch.clear();
                }
            });
        });
        let pr_head = match &st.prs { Some(v) => format!("Pull Requests ({})", v.len()), None => "Pull Requests".to_string() };
        let pr_resp = ui.collapsing(pr_head, |ui| {
            match &st.prs {
                None => { ui.label(RichText::new(t("Wird geladen …", "Loading …")).color(p.dim)); }
                Some(v) if v.is_empty() => { ui.label(RichText::new(t("Keine offenen Pull Requests.", "No open pull requests.")).color(p.dim)); }
                Some(v) => {
                    for pr in v {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("#{}", pr.number)).monospace().color(p.accent));
                            if ui.link(&pr.title).on_hover_text(&pr.url).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(&pr.url)); }
                            ui.label(RichText::new(format!("{} · {} · {}", pr.branch, pr.author, pr.state)).small().color(p.dim));
                        });
                    }
                }
            }
            ui.add_space(4.0);
            ui.label(RichText::new(t("Neuer Pull Request für den aktuellen Branch", "New pull request for the current branch")).strong());
            ui.add(egui::TextEdit::singleline(&mut st.pr_title).hint_text(t("Titel", "Title")).desired_width(f32::INFINITY));
            ui.add(egui::TextEdit::multiline(&mut st.pr_body).hint_text(t("Beschreibung (optional)", "Description (optional)")).desired_rows(2).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if theme::primary_button(ui, t("PR erstellen", "Create PR")).clicked() && !st.pr_title.trim().is_empty() {
                    a.push(GitAction::CreatePr { title: st.pr_title.trim().to_string(), body: st.pr_body.clone() });
                    st.pr_title.clear(); st.pr_body.clear();
                }
                if ui.button(t("Aktualisieren", "Refresh")).clicked() { a.push(GitAction::LoadPrs); }
            });
        });
        if pr_resp.fully_open() && st.prs.is_none() && !st.busy { st.prs = Some(vec![]); a.push(GitAction::LoadPrs); }
        ui.separator();
        egui::ScrollArea::vertical().id_salt("git_files").max_height(240.0).show(ui, |ui| {
            let staged: Vec<&FileEntry> = s.staged().collect();
            let unstaged: Vec<&FileEntry> = s.unstaged().chain(s.untracked()).collect();
            ui.horizontal(|ui| {
                ui.strong(format!("{} ({})", t("Gestaged", "Staged"), staged.len()));
            });
            for f in &staged {
                ui.horizontal(|ui| {
                    if ui.small_button("−").on_hover_text("Unstage").clicked() { a.push(GitAction::Unstage(f.path.clone())); }
                    ui.monospace(status_char(f, true).to_string());
                    if ui.link(&f.path).clicked() { a.push(GitAction::ShowDiff { path: f.path.clone(), staged: true }); }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.strong(format!("{} ({})", t("Änderungen", "Changes"), unstaged.len()));
                if ui.small_button(t("Alle stagen", "Stage all")).clicked() { a.push(GitAction::StageAll); }
            });
            for f in &unstaged {
                ui.horizontal(|ui| {
                    if ui.small_button("+").on_hover_text("Stage").clicked() { a.push(GitAction::Stage(f.path.clone())); }
                    if !f.untracked && ui.small_button("↺").on_hover_text(t("Änderungen verwerfen", "Discard changes")).clicked() { a.push(GitAction::Discard(f.path.clone())); }
                    ui.monospace(status_char(f, false).to_string());
                    if ui.link(&f.path).clicked() { a.push(GitAction::ShowDiff { path: f.path.clone(), staged: false }); }
                });
            }
        });
        ui.separator();
        theme::card_frame(p).show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut st.message).hint_text(t("Commit-Nachricht", "Commit message")).desired_rows(3).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if ui.button(t("✨ Mit Claude generieren", "✨ Generate with Claude")).clicked() { a.push(GitAction::GenerateMessage); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::primary_button(ui, "Commit").clicked() && !st.message.trim().is_empty() {
                        a.push(GitAction::Commit(st.message.trim().to_string()));
                    }
                });
            });
        });
        if !st.diff.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(&st.diff_title).strong());
            egui::ScrollArea::both().id_salt("git_diff").max_height(300.0).show(ui, |ui| {
                for line in st.diff.lines().take(2000) {
                    let (c, bg) = if line.starts_with('+') && !line.starts_with("+++") { (p.green, p.green_bg) }
                        else if line.starts_with('-') && !line.starts_with("---") { (p.red, p.red_bg) }
                        else if line.starts_with("@@") { (p.accent, egui::Color32::TRANSPARENT) }
                        else { (p.text, egui::Color32::TRANSPARENT) };
                    ui.label(RichText::new(line).monospace().color(c).background_color(bg));
                }
            });
        }
        ui.add_space(8.0);
        ui.strong(t("Verlauf", "History"));
        egui::ScrollArea::vertical().id_salt("git_log").show_rows(ui, 18.0, st.log.len(), |ui, range| {
            for e in &st.log[range] {
                ui.horizontal(|ui| {
                    ui.monospace(RichText::new(&e.short_hash).color(p.accent));
                    ui.label(&e.subject);
                    ui.label(RichText::new(format!("{} · {}", e.author, e.date.get(..16).unwrap_or(&e.date).replace('T', " "))).color(p.dim).small());
                });
            }
        });
    }

    if st.create_open {
        let mut open = true;
        egui::Window::new(t("Repo auf GitHub erstellen", "Create GitHub repo")).open(&mut open).collapsible(false).show(ui.ctx(), |ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut st.repo_name);
            ui.label(t("Beschreibung", "Description"));
            ui.text_edit_singleline(&mut st.repo_desc);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut st.repo_public, true, t("Öffentlich", "Public"));
                ui.selectable_value(&mut st.repo_public, false, t("Privat", "Private"));
            });
            if theme::primary_button(ui, t("Erstellen & pushen", "Create & push")).clicked() && !st.repo_name.trim().is_empty() {
                a.push(GitAction::CreateRepo { name: st.repo_name.trim().to_string(), desc: st.repo_desc.clone(), public: st.repo_public });
                st.create_open = false;
            }
        });
        if !open { st.create_open = false; }
    }
    a
}

// change 001 - Git-Ansicht mit Status, Diff, Commit, Verlauf und Repo-Erstellung
// change 004 - Git: Branches wechseln/erstellen/loeschen, Fetch, Stash push/pop
// change 003 - Deutsch und Englisch
// change 004 - Pull Requests anzeigen und erstellen
