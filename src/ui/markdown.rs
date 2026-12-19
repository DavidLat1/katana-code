//! Markdown für den Chat: eigener, schneller Parser (Ergebnis wird pro Block gecacht).
//! Kann Absätze, Überschriften, Listen (verschachtelt, nummeriert, Checkboxen), Zitate,
//! Tabellen, Codeblöcke mit Syntax-Highlighting, Trennlinien, Links (auch nackte URLs),
//! **fett**, *kursiv*, ***fett-kursiv***, ~~durchgestrichen~~ und `Inline-Code`.
use super::i18n::t as tr;
use super::icons::{self, Icon};
use super::theme::{self, Palette};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, RichText, Sense, Stroke, WidgetText};
use std::ops::Range;
use std::sync::Arc;

/// Text mit klickbaren Bereichen (Byte-Bereich im Job-Text → URL).
pub struct Para {
    pub job: Arc<LayoutJob>,
    pub links: Vec<(Range<usize>, String)>,
}

pub enum Align { Left, Center, Right }

pub enum Node {
    Text(Para),
    /// Überschrift (Ebene 1–6).
    Heading(Para, usize),
    /// Listenpunkt mit hängender Einrückung: Ebene, Marker, Markerfarbe, Schriftgröße, Text.
    Item { level: usize, marker: String, color: Color32, size: f32, para: Para },
    Quote(Para),
    Code { lang: String, text: String, job: Arc<LayoutJob> },
    Table { align: Vec<Align>, rows: Vec<Vec<Para>> },
    Rule,
}

/// Zeilenabstand für Fließtext (etwas luftiger als egui-Standard, wie in der Claude-App).
pub const LINE: f32 = 1.5;

fn fmt(p: &Palette, size: f32) -> TextFormat {
    TextFormat { font_id: FontId::new(size, FontFamily::Proportional), color: p.text, line_height: Some((size * LINE).round()), ..Default::default() }
}

/// Kursiv: echter Kursivschnitt passend zur aktuellen Schrift.
fn italicize(f: &mut TextFormat) {
    let fam = &f.font_id.family;
    if *fam == theme::bold() { f.font_id.family = theme::bold_italic(); }
    else if *fam == FontFamily::Proportional { f.font_id.family = theme::italic(); }
    else { f.italics = true; }
}

/// Farbe für Inline-Code: Text etwas gedämpft, nicht grell.
fn code_color(p: &Palette) -> Color32 {
    let dark = p.bg.r() < 128;
    if dark { Color32::from_rgb(0xE6, 0xB4, 0x9C) } else { Color32::from_rgb(0xA8, 0x45, 0x2C) }
}

fn new_job() -> LayoutJob {
    let mut j = LayoutJob::default();
    j.wrap.max_width = f32::INFINITY;
    j
}

/// Inline-Formatierung an `job` anhängen; Links landen in `links`.
pub fn push_inline(job: &mut LayoutJob, links: &mut Vec<(Range<usize>, String)>, src: &str, base: &TextFormat, p: &Palette, size: f32) {
    let b = src.as_bytes();
    let (mut i, mut start) = (0usize, 0usize);
    let flush = |job: &mut LayoutJob, from: usize, to: usize| {
        if to > from { job.append(&src[from..to], 0.0, base.clone()); }
    };
    let link_fmt = |base: &TextFormat| { let mut f = base.clone(); f.color = p.accent; f.underline = Stroke::new(1.0, p.accent); f };
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() && b"\\`*_[]~#|".contains(&b[i + 1]) => {
                flush(job, start, i);
                start = i + 1;
                i += 2;
                continue;
            }
            b'`' => {
                if let Some(e) = src[i + 1..].find('`') {
                    flush(job, start, i);
                    let mut f = base.clone();
                    f.font_id = FontId::new((base.font_id.size * 0.9).round(), FontFamily::Monospace);
                    f.background = p.code_bg;
                    f.color = code_color(p);
                    // schmale Innenabstände links und rechts, damit der Code nicht am Text klebt
                    let mut pad = f.clone();
                    pad.font_id = FontId::new(base.font_id.size * 0.3, FontFamily::Proportional);
                    job.append(" ", 0.0, pad.clone());
                    job.append(&src[i + 1..i + 1 + e], 0.0, f);
                    job.append(" ", 0.0, pad);
                    i += e + 2;
                    start = i;
                    continue;
                }
            }
            b'~' if src[i..].starts_with("~~") => {
                if let Some(e) = src[i + 2..].find("~~").filter(|e| *e > 0) {
                    flush(job, start, i);
                    let mut f = base.clone();
                    f.strikethrough = Stroke::new(1.0, base.color);
                    push_inline(job, links, &src[i + 2..i + 2 + e], &f, p, size);
                    i += e + 4;
                    start = i;
                    continue;
                }
            }
            b'*' | b'_' if src[i..].starts_with("***") || src[i..].starts_with("___") => {
                let m = &src[i..i + 3];
                if let Some(e) = src[i + 3..].find(m).filter(|e| *e > 0) {
                    flush(job, start, i);
                    let mut f = base.clone();
                    f.font_id = FontId::new(base.font_id.size, theme::bold_italic());
                    push_inline(job, links, &src[i + 3..i + 3 + e], &f, p, size);
                    i += e + 6;
                    start = i;
                    continue;
                }
            }
            b'*' | b'_' if src[i..].starts_with("**") || src[i..].starts_with("__") => {
                let m = &src[i..i + 2];
                let prev_ok = b[i] == b'*' || i == 0 || !(b[i - 1] as char).is_alphanumeric();
                if let Some(e) = src[i + 2..].find(m).filter(|e| *e > 0 && prev_ok) {
                    flush(job, start, i);
                    let mut f = base.clone();
                    f.font_id = FontId::new(base.font_id.size, theme::bold());
                    push_inline(job, links, &src[i + 2..i + 2 + e], &f, p, size);
                    i += e + 4;
                    start = i;
                    continue;
                }
            }
            b'*' | b'_' if i + 1 < b.len() && b[i + 1] != b' ' && b[i + 1] != b[i] => {
                let m = b[i] as char;
                let prev_ok = i == 0 || !(b[i - 1] as char).is_alphanumeric();
                if prev_ok {
                    if let Some(e) = src[i + 1..].find(m) {
                        let inner = &src[i + 1..i + 1 + e];
                        let next_ok = src[i + 1 + e + 1..].chars().next().map_or(true, |c| !c.is_alphanumeric());
                        if e > 0 && !inner.contains('\n') && !inner.ends_with(' ') && (m == '*' || next_ok) {
                            flush(job, start, i);
                            let mut f = base.clone();
                            italicize(&mut f);
                            push_inline(job, links, inner, &f, p, size);
                            i += e + 2;
                            start = i;
                            continue;
                        }
                    }
                }
            }
            b'[' => {
                if let Some(e) = src[i + 1..].find("](") {
                    let label = &src[i + 1..i + 1 + e];
                    if !label.contains('\n') && !label.contains(']') {
                        if let Some(e2) = src[i + 1 + e + 2..].find(')') {
                            let url = src[i + 1 + e + 2..i + 1 + e + 2 + e2].trim().split_whitespace().next().unwrap_or("").to_string();
                            flush(job, start, i);
                            let from = job.text.len();
                            push_inline(job, &mut Vec::new(), label, &link_fmt(base), p, size);
                            links.push((from..job.text.len(), url));
                            i += e + 2 + 1 + e2 + 1;
                            start = i;
                            continue;
                        }
                    }
                }
            }
            b'h' if (src[i..].starts_with("https://") || src[i..].starts_with("http://")) && (i == 0 || !(b[i - 1] as char).is_alphanumeric()) => {
                let mut end = src[i..].find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"').map_or(b.len(), |e| i + e);
                while end > i && src[..end].ends_with(['.', ',', ';', ':', '!', '?', ')', '\'']) {
                    // schließende Klammer nur abschneiden, wenn sie nicht zur URL gehört
                    if src[..end].ends_with(')') && src[i..end].contains('(') { break; }
                    end -= 1;
                }
                let url = &src[i..end];
                flush(job, start, i);
                let from = job.text.len();
                job.append(url, 0.0, link_fmt(base));
                links.push((from..job.text.len(), url.to_string()));
                i = end;
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
        while i < b.len() && !src.is_char_boundary(i) { i += 1; }
    }
    flush(job, start, b.len());
}

fn para(src: &str, base: &TextFormat, p: &Palette, size: f32) -> Para {
    let mut j = new_job();
    let mut links = vec![];
    push_inline(&mut j, &mut links, src, base, p, size);
    Para { job: Arc::new(j), links }
}

/// Tabellenzeile in Zellen zerlegen (führende/abschließende | optional, \| bleibt im Text).
fn split_row(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').filter(|s| !s.ends_with('\\')).unwrap_or(t);
    let mut cells = vec![];
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    let mut in_code = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => { cur.push('|'); chars.next(); }
            '`' => { in_code = !in_code; cur.push(c); }
            '|' if !in_code => { cells.push(cur.trim().to_string()); cur.clear(); }
            _ => cur.push(c),
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

fn is_separator_row(line: &str) -> bool {
    let cells = split_row(line);
    !cells.is_empty() && cells.iter().all(|c| { let c = c.trim(); !c.is_empty() && c.trim_matches(':').chars().all(|x| x == '-') && c.contains('-') })
}

pub fn parse_md(src: &str, p: &Palette, size: f32) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut para_lines: Vec<&str> = Vec::new();
    let base = fmt(p, size);
    let flush_para = |pl: &mut Vec<&str>, nodes: &mut Vec<Node>| {
        if pl.is_empty() { return; }
        // Zeilen eines Absatzes: harter Umbruch bei zwei Leerzeichen, sonst wie im Chat üblich Zeilenumbruch behalten
        let text = pl.iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n");
        nodes.push(Node::Text(para(&text, &base, p, size)));
        pl.clear();
    };
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        let fence = if t.starts_with("```") { Some("```") } else if t.starts_with("~~~") { Some("~~~") } else { None };
        if let Some(f) = fence {
            flush_para(&mut para_lines, &mut nodes);
            let lang = t[3..].trim().split_whitespace().next().unwrap_or("").to_owned();
            let mut code = String::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(f) {
                if !code.is_empty() { code.push('\n'); }
                code.push_str(lines[i]);
                i += 1;
            }
            let job = Arc::new(highlight(&code, &lang, p, size * 0.92));
            nodes.push(Node::Code { lang, text: code, job });
        } else if t.is_empty() {
            flush_para(&mut para_lines, &mut nodes);
        } else if (t.starts_with("---") && t.chars().all(|c| c == '-')) || (t.starts_with("***") && t.chars().all(|c| c == '*')) || (t.starts_with("___") && t.chars().all(|c| c == '_')) {
            flush_para(&mut para_lines, &mut nodes);
            nodes.push(Node::Rule);
        } else if t.starts_with('#') && t.trim_start_matches('#').starts_with([' ', '\t']) || t.chars().all(|c| c == '#') && t.len() <= 6 && !t.is_empty() {
            flush_para(&mut para_lines, &mut nodes);
            let lvl = t.chars().take_while(|c| *c == '#').count().min(6);
            let txt = t[lvl..].trim().trim_end_matches('#').trim_end();
            let sz = size * match lvl { 1 => 1.5, 2 => 1.3, 3 => 1.15, _ => 1.05 };
            let mut f = base.clone();
            f.font_id = FontId::new(sz, theme::bold());
            f.line_height = Some((sz * 1.3).round());
            nodes.push(Node::Heading(para(txt, &f, p, sz), lvl));
        } else if t.contains('|') && i + 1 < lines.len() && is_separator_row(lines[i + 1]) {
            // GFM-Tabelle: Kopf, Trennzeile, Zeilen
            flush_para(&mut para_lines, &mut nodes);
            let align: Vec<Align> = split_row(lines[i + 1]).iter().map(|c| {
                let c = c.trim();
                match (c.starts_with(':'), c.ends_with(':')) { (true, true) => Align::Center, (false, true) => Align::Right, _ => Align::Left }
            }).collect();
            let mut head_fmt = base.clone();
            head_fmt.font_id = FontId::new(size * 0.95, theme::bold());
            let mut cell_fmt = base.clone();
            cell_fmt.font_id = FontId::new(size * 0.95, FontFamily::Proportional);
            let mut rows = vec![split_row(line).iter().map(|c| para(c, &head_fmt, p, size * 0.95)).collect::<Vec<_>>()];
            i += 2;
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                rows.push(split_row(lines[i]).iter().map(|c| para(c, &cell_fmt, p, size * 0.95)).collect());
                i += 1;
            }
            nodes.push(Node::Table { align, rows });
            continue;
        } else if let Some(q) = t.strip_prefix('>') {
            flush_para(&mut para_lines, &mut nodes);
            // aufeinanderfolgende Zitatzeilen zusammenfassen
            let mut text = q.strip_prefix(' ').unwrap_or(q).to_string();
            while i + 1 < lines.len() && lines[i + 1].trim_start().starts_with('>') {
                i += 1;
                let n = lines[i].trim_start()[1..].to_string();
                text.push('\n');
                text.push_str(n.strip_prefix(' ').unwrap_or(&n));
            }
            let mut f = base.clone();
            f.color = p.dim;
            nodes.push(Node::Quote(para(&text, &f, p, size)));
        } else {
            let indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
            let bullet = if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
                Some(("•".to_string(), &t[2..]))
            } else {
                let d = t.chars().take_while(|c| c.is_ascii_digit()).count();
                if d > 0 && d < 4 && (t[d..].starts_with(". ") || t[d..].starts_with(") ")) { Some((format!("{}.", &t[..d]), &t[d + 2..])) } else { None }
            };
            if let Some((mut mark, mut rest)) = bullet {
                flush_para(&mut para_lines, &mut nodes);
                let mut done = None;
                if mark == "•" {
                    if let Some(r) = rest.strip_prefix("[ ] ") { done = Some(false); rest = r; }
                    else if let Some(r) = rest.strip_prefix("[x] ").or_else(|| rest.strip_prefix("[X] ")) { done = Some(true); rest = r; }
                }
                let level = indent / 2;
                if mark == "•" && level % 2 == 1 { mark = "◦".into(); }
                let (marker, color) = match done {
                    Some(true) => ("☑".to_string(), p.green),
                    Some(false) => ("☐".to_string(), p.dim),
                    None => (mark.clone(), p.dim),
                };
                let mut tf = base.clone();
                if done == Some(true) { tf.color = p.dim; tf.strikethrough = Stroke::new(1.0, p.dim); }
                // Folgezeilen eines Listenpunkts (eingerückt, kein neuer Punkt) anhängen
                let mut text = rest.to_string();
                while i + 1 < lines.len() {
                    let n = lines[i + 1];
                    let nt = n.trim_start();
                    let n_indent = n.len() - nt.len();
                    let is_item = nt.starts_with("- ") || nt.starts_with("* ") || nt.starts_with("+ ") || nt.chars().take_while(|c| c.is_ascii_digit()).count() > 0 && nt.trim_start_matches(|c: char| c.is_ascii_digit()).starts_with(['.', ')']);
                    if nt.is_empty() || is_item || n_indent <= indent || nt.starts_with("```") { break; }
                    text.push(' ');
                    text.push_str(nt);
                    i += 1;
                }
                nodes.push(Node::Item { level: level.min(6), marker, color, size, para: para(&text, &tf, p, size) });
            } else {
                para_lines.push(line);
            }
        }
        i += 1;
    }
    flush_para(&mut para_lines, &mut nodes);
    nodes
}

// ---------------------------------------------------------------- Rendern

/// Absatz zeichnen; Links sind klickbar (Hand-Cursor, Tooltip mit URL).
pub fn para_ui(ui: &mut egui::Ui, para: &Para) {
    if para.links.is_empty() {
        ui.add(egui::Label::new(WidgetText::LayoutJob(para.job.clone())).wrap());
        return;
    }
    let (pos, galley, resp) = egui::Label::new(WidgetText::LayoutJob(para.job.clone())).wrap().sense(Sense::click()).layout_in_ui(ui);
    let text = &galley.job.text;
    let hit = resp.hover_pos().and_then(|hp| {
        let c = galley.cursor_from_pos(hp - pos).index.0;
        let byte = text.char_indices().nth(c).map_or(text.len(), |(b, _)| b);
        // Galley-Treffer nur zählen, wenn der Zeiger wirklich auf einer Zeile steht
        if !galley.rect.translate(pos.to_vec2()).contains(hp) { return None; }
        para.links.iter().find(|(r, _)| r.contains(&byte)).map(|(_, u)| u.clone())
    });
    let fallback = ui.visuals().text_color();
    ui.painter().galley(pos, galley, fallback);
    if let Some(url) = hit {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        let resp = resp.on_hover_text(&url);
        if resp.clicked() { open_url(ui.ctx(), &url); }
    }
}

/// Link öffnen: http(s) im Browser, sonst nichts Riskantes ausführen.
fn open_url(ctx: &egui::Context, url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:") {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    } else {
        ctx.copy_text(url.to_string());
    }
}

/// Abstand vor einem Block, abhängig vom vorherigen (Listen eng, Überschriften mit Luft davor).
fn gap(prev: Option<&Node>, cur: &Node, size: f32) -> f32 {
    let Some(prev) = prev else { return 0.0 };
    match (prev, cur) {
        (_, Node::Heading(_, l)) => if *l <= 2 { size * 1.4 } else { size * 1.1 },
        (Node::Heading(..), _) => size * 0.45,
        (Node::Item { .. }, Node::Item { .. }) => size * 0.3,
        _ => size * 0.8,
    }
}

/// Kleiner Knopf in der Kopfzeile eines Codeblocks: Icon und Text, Hintergrund beim Überfahren.
fn head_button(ui: &mut egui::Ui, icon: Icon, label: &str, p: &Palette) -> egui::Response {
    let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(12.0), p.dim);
    let size = egui::vec2(g.size().x + 28.0, 24.0);
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let hov = resp.hovered();
    if hov { ui.painter().rect_filled(r, 6, p.card_hover); }
    let col = if hov { p.text } else { p.dim };
    icons::paint(ui.painter(), icon, egui::pos2(r.min.x + 12.0, r.center().y), 12.0, col);
    ui.painter().text(egui::pos2(r.min.x + 22.0, r.center().y), egui::Align2::LEFT_CENTER, label, FontId::proportional(12.0), col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn render_nodes(ui: &mut egui::Ui, nodes: &[Node], p: &Palette, id_salt: usize) {
    let size = ui.style().text_styles.get(&egui::TextStyle::Body).map_or(15.0, |f| f.size);
    for (n, node) in nodes.iter().enumerate() {
        let g = gap(if n == 0 { None } else { nodes.get(n - 1) }, node, size);
        if g > 0.0 { ui.add_space(g); }
        match node {
            Node::Text(pa) | Node::Heading(pa, _) => para_ui(ui, pa),
            Node::Item { level, marker, color, size, para } => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(*level as f32 * size * 1.35 + 2.0);
                    let row_h = (size * LINE).round();
                    let numbered = marker.ends_with('.');
                    let w = if numbered { size * 1.6 } else { size * 1.25 };
                    let (r, _) = ui.allocate_exact_size(egui::vec2(w, row_h), Sense::hover());
                    let fs = if numbered { size * 0.95 } else if marker == "•" || marker == "◦" { size * 1.05 } else { size * 0.95 };
                    ui.painter().text(egui::pos2(r.min.x, r.center().y), egui::Align2::LEFT_CENTER, marker, FontId::proportional(fs), *color);
                    ui.vertical(|ui| para_ui(ui, para));
                });
            }
            Node::Quote(pa) => {
                egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 0, top: 2, bottom: 2 }).show(ui, |ui| {
                    let top = ui.cursor().min;
                    para_ui(ui, pa);
                    let bottom = ui.min_rect().max.y;
                    ui.painter().line_segment([egui::pos2(top.x - 9.0, top.y), egui::pos2(top.x - 9.0, bottom)], Stroke::new(3.0, p.border));
                });
            }
            Node::Rule => { ui.separator(); }
            Node::Code { lang, text, job } => {
                let wrap_id = egui::Id::unique(("kt_code_wrap", id_salt, n));
                let wrap: bool = ui.data(|d| d.get_temp(wrap_id)).unwrap_or(false);
                egui::Frame::new().fill(p.code_bg).stroke(Stroke::new(1.0, p.border)).corner_radius(10).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 0.0;
                    // Kopfzeile: Sprache links, Umbruch und Kopieren rechts
                    egui::Frame::new().fill(p.code_bg.lerp_to_gamma(p.card, 0.55)).corner_radius(egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 })
                        .inner_margin(egui::Margin { left: 12, right: 6, top: 3, bottom: 3 }).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(if lang.is_empty() { "text" } else { lang.as_str() }).size(12.0).color(p.dim));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let id = egui::Id::unique(("kt_copied", id_salt, n));
                                let copied_at: Option<f64> = ui.data(|d| d.get_temp(id));
                                let now = ui.input(|i| i.time);
                                let recently = copied_at.is_some_and(|t| now - t < 2.0);
                                let (icon, label) = if recently { (Icon::Check, tr("Kopiert", "Copied")) } else { (Icon::Copy, tr("Kopieren", "Copy")) };
                                if head_button(ui, icon, label, p).clicked() {
                                    ui.ctx().copy_text(text.clone());
                                    ui.data_mut(|d| d.insert_temp(id, now));
                                }
                                if recently { ui.ctx().request_repaint_after(std::time::Duration::from_millis(300)); }
                                let wl = if wrap { tr("Kein Umbruch", "No wrap") } else { tr("Umbruch", "Wrap") };
                                if head_button(ui, Icon::Wrap, wl, p).on_hover_text(tr("Lange Zeilen umbrechen", "Wrap long lines")).clicked() {
                                    ui.data_mut(|d| d.insert_temp(wrap_id, !wrap));
                                }
                            });
                        });
                    });
                    ui.painter().hline(ui.min_rect().x_range(), ui.min_rect().max.y, Stroke::new(1.0, p.border));
                    egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 10 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if wrap {
                        ui.add(egui::Label::new(WidgetText::LayoutJob(job.clone())).wrap());
                    } else if text.len() > 60_000 || text.lines().count() > 600 {
                        let cut: String = text.lines().take(600).collect::<Vec<_>>().join("\n");
                        let cut: String = cut.chars().take(60_000).collect();
                        ui.add(egui::Label::new(RichText::new(cut).monospace()).wrap());
                        ui.label(RichText::new(tr("… gekürzt (Kopieren übernimmt alles)", "… truncated (Copy takes everything)")).small().color(p.dim));
                    } else {
                        egui::ScrollArea::horizontal().id_salt(("code", id_salt, n)).auto_shrink([false, true]).show(ui, |ui| {
                            ui.add(egui::Label::new(WidgetText::LayoutJob(job.clone())).extend());
                        });
                    }
                    });
                });
            }
            Node::Table { align, rows } => {
                egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    egui::ScrollArea::horizontal().id_salt(("table", id_salt, n)).auto_shrink([true, true]).show(ui, |ui| {
                        egui::Grid::new(("mdtable", id_salt, n)).striped(true).spacing([18.0, 6.0]).show(ui, |ui| {
                            for row in rows {
                                for (c, cell) in row.iter().enumerate() {
                                    let layout = match align.get(c) {
                                        Some(Align::Right) => egui::Layout::right_to_left(egui::Align::Center),
                                        Some(Align::Center) => egui::Layout::top_down(egui::Align::Center),
                                        _ => egui::Layout::left_to_right(egui::Align::Center),
                                    };
                                    ui.with_layout(layout, |ui| {
                                        ui.set_max_width(420.0);
                                        para_ui(ui, cell);
                                    });
                                }
                                ui.end_row();
                            }
                        });
                    });
                });
            }
        }
    }
}

// ---------------------------------------------------------------- Syntax-Highlighting

const KW_RUST: &[&str] = &["as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while", "Some", "None", "Ok", "Err"];
const KW_JS: &[&str] = &["async", "await", "break", "case", "catch", "class", "const", "continue", "default", "delete", "do", "else", "export", "extends", "false", "finally", "for", "from", "function", "if", "import", "in", "instanceof", "interface", "let", "new", "null", "of", "return", "static", "super", "switch", "this", "throw", "true", "try", "type", "typeof", "undefined", "var", "void", "while", "yield", "enum", "implements", "private", "public", "readonly"];
const KW_PY: &[&str] = &["and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while", "with", "yield", "self"];
const KW_C: &[&str] = &["auto", "bool", "break", "case", "catch", "char", "class", "const", "continue", "default", "delete", "do", "double", "else", "enum", "extern", "false", "float", "for", "if", "include", "define", "inline", "int", "long", "namespace", "new", "nullptr", "private", "protected", "public", "return", "short", "signed", "sizeof", "static", "struct", "switch", "template", "this", "throw", "true", "try", "typedef", "typename", "union", "unsigned", "using", "virtual", "void", "volatile", "while", "func", "package", "import", "var", "type", "interface", "chan", "go", "defer", "select", "range", "map", "string", "fun", "val", "when", "object", "override", "final", "abstract", "extends", "implements", "null", "let", "guard", "protocol"];
const KW_SH: &[&str] = &["if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "function", "in", "return", "export", "local", "echo", "cd", "git", "cargo", "npm", "sudo", "set", "unset", "true", "false"];
const KW_PS: &[&str] = &["function", "param", "if", "else", "elseif", "foreach", "for", "while", "return", "try", "catch", "finally", "switch", "begin", "process", "end", "true", "false", "null"];
const KW_SQL: &[&str] = &["select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table", "drop", "alter", "join", "left", "right", "inner", "outer", "on", "group", "by", "order", "having", "limit", "and", "or", "not", "null", "as", "distinct", "union", "index", "primary", "key", "foreign", "references", "default", "is", "in", "like", "between", "case", "when", "then", "else", "end"];

struct Lang { kw: &'static [&'static str], line: &'static [&'static str], block: Option<(&'static str, &'static str)>, ci: bool }

fn lang_of(l: &str) -> Option<Lang> {
    let l = l.to_lowercase();
    Some(match l.as_str() {
        "rust" | "rs" => Lang { kw: KW_RUST, line: &["//"], block: Some(("/*", "*/")), ci: false },
        "js" | "javascript" | "ts" | "typescript" | "jsx" | "tsx" | "mjs" | "json" | "jsonc" => Lang { kw: KW_JS, line: &["//"], block: Some(("/*", "*/")), ci: false },
        "py" | "python" => Lang { kw: KW_PY, line: &["#"], block: None, ci: false },
        "c" | "h" | "cpp" | "c++" | "hpp" | "cs" | "csharp" | "java" | "go" | "kotlin" | "kt" | "swift" | "dart" | "scala" | "php" => Lang { kw: KW_C, line: &["//"], block: Some(("/*", "*/")), ci: false },
        "sh" | "bash" | "zsh" | "shell" | "console" | "toml" | "yaml" | "yml" | "ini" | "dockerfile" | "makefile" | "r" | "rb" | "ruby" | "pine" | "pinescript" => Lang { kw: KW_SH, line: &["#"], block: None, ci: false },
        "ps" | "ps1" | "powershell" | "pwsh" => Lang { kw: KW_PS, line: &["#"], block: Some(("<#", "#>")), ci: true },
        "sql" => Lang { kw: KW_SQL, line: &["--"], block: Some(("/*", "*/")), ci: true },
        "lua" => Lang { kw: KW_PY, line: &["--"], block: None, ci: false },
        "css" | "scss" | "less" => Lang { kw: &[], line: &[], block: Some(("/*", "*/")), ci: false },
        "html" | "xml" | "svg" | "vue" => Lang { kw: &[], line: &[], block: Some(("<!--", "-->")), ci: false },
        _ => return None,
    })
}

/// Farbpalette fürs Highlighting (hell/dunkel passend zum Theme).
fn hl_colors(p: &Palette) -> (Color32, Color32, Color32, Color32, Color32) {
    let dark = p.bg.r() < 128;
    if dark {
        (Color32::from_rgb(0xC6, 0x92, 0xF0), Color32::from_rgb(0x9C, 0xCC, 0x7A), Color32::from_rgb(0x7F, 0x84, 0x7E), Color32::from_rgb(0xE5, 0xA5, 0x6B), Color32::from_rgb(0x6C, 0xB6, 0xEB))
    } else {
        (Color32::from_rgb(0x8A, 0x3F, 0xC4), Color32::from_rgb(0x3D, 0x7A, 0x1E), Color32::from_rgb(0x8A, 0x8A, 0x84), Color32::from_rgb(0xB0, 0x5A, 0x12), Color32::from_rgb(0x1F, 0x6F, 0xB8))
    }
}

/// Code einfärben: Schlüsselwörter, Strings, Kommentare, Zahlen, Funktionsaufrufe.
pub fn highlight(code: &str, lang: &str, p: &Palette, size: f32) -> LayoutJob {
    let mut job = new_job();
    let f = |c: Color32| TextFormat { font_id: FontId::new(size, FontFamily::Monospace), color: c, ..Default::default() };
    let Some(lg) = lang_of(lang) else {
        // Diff-Blöcke einfärben, sonst schlichter Text
        if lang == "diff" || lang == "patch" {
            for (n, l) in code.lines().enumerate() {
                if n > 0 { job.append("\n", 0.0, f(p.text)); }
                let c = if l.starts_with('+') { p.green } else if l.starts_with('-') { p.red } else if l.starts_with("@@") { p.accent } else { p.text };
                job.append(l, 0.0, f(c));
            }
        } else {
            job.append(code, 0.0, f(p.text));
        }
        return job;
    };
    let (kw_c, str_c, com_c, num_c, fn_c) = hl_colors(p);
    let b = code.as_bytes();
    let mut i = 0;
    let mut plain_start = 0;
    let flush = |job: &mut LayoutJob, a: usize, z: usize| { if z > a { job.append(&code[a..z], 0.0, f(p.text)); } };
    while i < b.len() {
        let rest = &code[i..];
        // Kommentare
        if let Some((open, close)) = lg.block.filter(|(o, _)| rest.starts_with(o)) {
            flush(&mut job, plain_start, i);
            let end = rest[open.len()..].find(close).map_or(b.len(), |e| i + open.len() + e + close.len());
            job.append(&code[i..end], 0.0, f(com_c));
            i = end; plain_start = i; continue;
        }
        if lg.line.iter().any(|l| rest.starts_with(l)) && !(lang.eq_ignore_ascii_case("rust") && false) {
            flush(&mut job, plain_start, i);
            let end = rest.find('\n').map_or(b.len(), |e| i + e);
            job.append(&code[i..end], 0.0, f(com_c));
            i = end; plain_start = i; continue;
        }
        let c = b[i];
        // Strings
        if c == b'"' || c == b'\'' || c == b'`' {
            // Rust-Lifetimes ('a) nicht als String werten
            let is_lifetime = c == b'\'' && lg.kw.as_ptr() == KW_RUST.as_ptr() && rest.len() > 2 && rest.as_bytes()[2] != b'\'' && !(rest.len() > 3 && rest.as_bytes()[1] == b'\\');
            if !is_lifetime {
                flush(&mut job, plain_start, i);
                let mut j = i + 1;
                while j < b.len() && b[j] != c && !(b[j] == b'\n' && c != b'`') {
                    if b[j] == b'\\' { j += 1; }
                    j += 1;
                }
                let end = (j + 1).min(b.len());
                let end = (end..=b.len()).find(|e| code.is_char_boundary(*e)).unwrap_or(b.len());
                job.append(&code[i..end], 0.0, f(str_c));
                i = end; plain_start = i; continue;
            }
        }
        // Zahlen
        if c.is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
            flush(&mut job, plain_start, i);
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'.' || b[j] == b'_') { j += 1; }
            job.append(&code[i..j], 0.0, f(num_c));
            i = j; plain_start = i; continue;
        }
        // Wörter
        if c.is_ascii_alphabetic() || c == b'_' || c == b'$' || c == b'@' {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'-' && lg.ci) { j += 1; }
            let w = &code[i..j];
            let is_kw = if lg.ci { lg.kw.iter().any(|k| k.eq_ignore_ascii_case(w)) } else { lg.kw.contains(&w) };
            let is_fn = !is_kw && b.get(j) == Some(&b'(') || (j < b.len() && b[j] == b'!' && lg.kw.as_ptr() == KW_RUST.as_ptr());
            if is_kw || is_fn || w.starts_with('$') {
                flush(&mut job, plain_start, i);
                job.append(w, 0.0, f(if is_kw { kw_c } else if w.starts_with('$') { num_c } else { fn_c }));
                plain_start = j;
            }
            i = j; continue;
        }
        i += 1;
        while i < b.len() && !code.is_char_boundary(i) { i += 1; }
    }
    flush(&mut job, plain_start, b.len());
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::DARK;

    fn texts(nodes: &[Node]) -> Vec<String> {
        nodes.iter().map(|n| match n { Node::Text(p) | Node::Quote(p) | Node::Heading(p, _) => p.job.text.clone(), Node::Item { marker, para, .. } => format!("{marker}  {}", para.job.text), Node::Code { text, .. } => format!("CODE:{text}"), Node::Table { rows, .. } => format!("TABLE:{}x{}", rows.len(), rows[0].len()), Node::Rule => "RULE".into() }).collect()
    }

    #[test]
    fn table_parsed_as_grid() {
        let n = parse_md("| A | B |\n|:--|--:|\n| 1 | `x|y` |\n| 2 | 3 |\n\nnach", &DARK, 15.0);
        assert_eq!(texts(&n), vec!["TABLE:3x2".to_string(), "nach".into()]);
        if let Node::Table { align, rows } = &n[0] {
            assert!(matches!(align[1], Align::Right));
            assert_eq!(rows[1][1].job.text.trim(), "x|y");
        }
        // ohne Trennzeile kein Tabelle
        assert_eq!(texts(&parse_md("a | b", &DARK, 15.0)), vec!["a | b".to_string()]);
    }

    #[test]
    fn links_are_clickable() {
        let n = parse_md("Siehe [Doku](https://example.com/a) und https://x.org/b.", &DARK, 15.0);
        let Node::Text(p) = &n[0] else { panic!() };
        assert_eq!(p.job.text, "Siehe Doku und https://x.org/b.");
        assert_eq!(p.links.len(), 2);
        assert_eq!(&p.job.text[p.links[0].0.clone()], "Doku");
        assert_eq!(p.links[0].1, "https://example.com/a");
        assert_eq!(p.links[1].1, "https://x.org/b");
    }

    #[test]
    fn lists_checkboxes_and_emphasis() {
        let n = parse_md("- [ ] offen\n- [x] fertig\n  - innen\n1) eins\n***fk*** ~~weg~~ snake_case_name", &DARK, 15.0);
        let t = texts(&n);
        assert!(t[0].contains("☐  offen"));
        assert!(t[1].contains("☑  fertig"));
        assert!(t[2].contains("◦  innen"));
        assert!(t[3].contains("1.  eins"));
        assert_eq!(t[4], "fk weg snake_case_name");
    }

    #[test]
    fn code_fence_and_highlight() {
        let n = parse_md("```rust\nfn main() { let x = \"s\"; } // c\n```", &DARK, 15.0);
        let Node::Code { lang, job, .. } = &n[0] else { panic!() };
        assert_eq!(lang, "rust");
        assert_eq!(job.text, "fn main() { let x = \"s\"; } // c");
        assert!(job.sections.len() > 4);
        // unbekannte Sprache bleibt ein Abschnitt
        assert_eq!(highlight("a b", "", &DARK, 13.0).sections.len(), 1);
    }
}

// change 001 - Markdown ausgelagert: Tabellen als Raster, klickbare Links und URLs, Checkboxen, verschachtelte Listen, fett-kursiv, durchgestrichen, Syntax-Highlighting, Kopieren mit Bestaetigung

#[cfg(test)]
mod sample {
    /// Hilfstest: legt eine Beispiel-Session für Screenshots an (`KATANA_DATA_DIR` setzen, mit --ignored starten).
    #[test]
    #[ignore]
    fn gen_sample_session() {
        use crate::core::*;
        let mut s = crate::store::settings::Settings::load();
        s.code_mode = false;
        s.setup_dismissed = true;
        s.save().unwrap();
        let mut cfg = SessionConfig::new(BackendKind::Cli, "default".into(), std::env::temp_dir(), PermissionMode::Default);
        cfg.chat_only = true;
        let mut rec = crate::store::sessions::new_record(cfg);
        rec.title = "Markdown-Beispiel".into();
        rec.updated_unix = 4_000_000_000;
        rec.blocks.push(Block::User("Zeig mir mal, wie Markdown aussieht".into()));
        rec.blocks.push(Block::Assistant(include_str!("../../docs/md-sample.md").into()));
        crate::store::sessions::Store::open_default().save(&rec).unwrap();
        let mut cfg2 = rec.cfg.clone();
        cfg2.resume_id = None;
        let mut r2 = crate::store::sessions::new_record(cfg2);
        r2.title = "Reise nach Lissabon planen".into();
        r2.updated_unix = 3_999_999_000;
        r2.blocks.push(Block::User("Was sollte ich in Lissabon sehen?".into()));
        r2.blocks.push(Block::Thinking("Ich schaue erst in die Notizen.".into()));
        for (n, (tool, inp)) in [("Read", serde_json::json!({"file_path":"notizen/lissabon.md"})), ("Read", serde_json::json!({"file_path":"notizen/portugal.md"})), ("Grep", serde_json::json!({"pattern":"Tram"})), ("Bash", serde_json::json!({"command":"ls notizen"}))].into_iter().enumerate() {
            r2.blocks.push(Block::Tool { id: format!("t{n}"), name: tool.into(), input: inp, output: Some("ok".into()), is_error: false });
        }
        r2.blocks.push(Block::Assistant("Ein paar Klassiker:\n\n- **Alfama** zu Fuß erkunden\n- Tram `28` nehmen\n- Sonnenuntergang am *Miradouro da Graça* 🌅\n\nGuten Weg: 一路顺风 · よい旅を · 좋은 여행 되세요".into()));
        crate::store::sessions::Store::open_default().save(&r2).unwrap();
    }
}
// change 002 - Feinschliff: haengende Einrueckung fuer Listen, Abstaende je Blocktyp, ruhiger Inline-Code mit Innenabstand, echte Kursivschnitte, Zeilenabstand 1.5
// change 003 - Hilfstest gen_sample_session legt eine Beispiel-Session fuer Screenshots an
// change 004 - Beispiel-Session mit Denkblock und Tool-Aufrufen
// change 005 - Codebloecke mit eigener Kopfzeile, Kopieren mit Haken fuer 2 s und umschaltbarem Zeilenumbruch
// change 006 - Beispiel mit Emoji und CJK-Zeichen
