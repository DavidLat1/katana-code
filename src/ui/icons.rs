//! Crisp vector icons drawn with the painter (font glyphs render inconsistently on Windows).
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Icon { Plus, Folder, Branch, Gear, Search, ChevronDown, Chat, Code, ArrowUp, ArrowDown, Stop, Copy, Check, Clock, Sparkle, Terminal, Pencil, Paperclip, Retry, File, Globe, Bot, ChevronRight, Wrap }

pub fn paint(p: &Painter, icon: Icon, c: Pos2, size: f32, col: Color32) {
    let s = size / 16.0; // design grid: 16x16
    let st = Stroke::new(1.4 * s.max(0.9), col);
    let at = |x: f32, y: f32| pos2(c.x + (x - 8.0) * s, c.y + (y - 8.0) * s);
    match icon {
        Icon::Plus => {
            p.line_segment([at(8.0, 3.0), at(8.0, 13.0)], st);
            p.line_segment([at(3.0, 8.0), at(13.0, 8.0)], st);
        }
        Icon::Folder => {
            p.add(Shape::line(vec![at(2.0, 4.5), at(6.0, 4.5), at(7.5, 6.0), at(14.0, 6.0), at(14.0, 12.5), at(2.0, 12.5), at(2.0, 4.5)], st));
        }
        Icon::Branch => {
            p.circle_stroke(at(5.0, 3.5), 1.6 * s, st);
            p.circle_stroke(at(5.0, 12.5), 1.6 * s, st);
            p.circle_stroke(at(11.5, 5.5), 1.6 * s, st);
            p.line_segment([at(5.0, 5.1), at(5.0, 10.9)], st);
            p.add(Shape::line(vec![at(11.5, 7.1), at(11.5, 8.0), at(5.0, 10.5)], st));
        }
        Icon::Gear => {
            p.circle_stroke(c, 2.2 * s, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 4.2 * s, c + d * 6.2 * s], Stroke::new(st.width * 1.3, col));
            }
            p.circle_stroke(c, 4.4 * s, st);
        }
        Icon::Search => {
            p.circle_stroke(at(7.0, 7.0), 4.2 * s, st);
            p.line_segment([at(10.2, 10.2), at(13.5, 13.5)], st);
        }
        Icon::ChevronDown => {
            p.add(Shape::line(vec![at(4.0, 6.0), at(8.0, 10.0), at(12.0, 6.0)], st));
        }
        Icon::Chat => {
            p.add(Shape::line(vec![at(2.5, 3.5), at(13.5, 3.5), at(13.5, 10.5), at(7.0, 10.5), at(4.0, 13.0), at(4.0, 10.5), at(2.5, 10.5), at(2.5, 3.5)], st));
        }
        Icon::Code => {
            p.add(Shape::line(vec![at(5.5, 4.0), at(2.0, 8.0), at(5.5, 12.0)], st));
            p.add(Shape::line(vec![at(10.5, 4.0), at(14.0, 8.0), at(10.5, 12.0)], st));
            p.line_segment([at(9.0, 3.0), at(7.0, 13.0)], st);
        }
        Icon::ArrowUp => {
            let w = Stroke::new(st.width * 1.25, col);
            p.line_segment([at(8.0, 13.0), at(8.0, 3.5)], w);
            p.add(Shape::line(vec![at(3.5, 8.0), at(8.0, 3.5), at(12.5, 8.0)], w));
        }
        Icon::ArrowDown => {
            let w = Stroke::new(st.width * 1.25, col);
            p.line_segment([at(8.0, 3.0), at(8.0, 12.5)], w);
            p.add(Shape::line(vec![at(3.5, 8.0), at(8.0, 12.5), at(12.5, 8.0)], w));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(7.0 * s, 7.0 * s)), 1.5 * s, col);
        }
        Icon::Copy => {
            p.rect_stroke(Rect::from_min_max(at(5.5, 5.5), at(13.0, 13.0)), 1.5 * s, st, egui::StrokeKind::Middle);
            p.add(Shape::line(vec![at(3.0, 10.5), at(3.0, 3.0), at(10.5, 3.0)], st));
        }
        Icon::Check => {
            p.add(Shape::line(vec![at(3.0, 8.5), at(6.5, 12.0), at(13.0, 4.5)], st));
        }
        Icon::Clock => {
            p.circle_stroke(c, 6.0 * s, st);
            p.add(Shape::line(vec![at(8.0, 4.5), at(8.0, 8.0), at(10.5, 9.5)], st));
        }
        Icon::Sparkle => {
            for i in 0..4 {
                let a = i as f32 * std::f32::consts::TAU / 4.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 1.2 * s, c + d * 6.5 * s], st);
            }
            for i in 0..4 {
                let a = (i as f32 + 0.5) * std::f32::consts::TAU / 4.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 1.2 * s, c + d * 3.8 * s], st);
            }
        }
        Icon::File => {
            p.add(Shape::line(vec![at(4.0, 2.0), at(9.5, 2.0), at(12.5, 5.0), at(12.5, 14.0), at(4.0, 14.0), at(4.0, 2.0)], st));
            p.add(Shape::line(vec![at(9.5, 2.0), at(9.5, 5.0), at(12.5, 5.0)], st));
        }
        Icon::Globe => {
            p.circle_stroke(at(8.0, 8.0), 6.0 * s, st);
            p.line_segment([at(2.0, 8.0), at(14.0, 8.0)], st);
            let pts: Vec<Pos2> = (0..=16).map(|i| { let a = std::f32::consts::PI * (i as f32 / 16.0 - 0.5); at(8.0 + 2.6 * a.cos(), 8.0 + 6.0 * a.sin()) }).collect();
            p.add(Shape::line(pts.clone(), st));
            p.add(Shape::line(pts.iter().map(|q| pos2(2.0 * c.x - q.x, q.y)).collect(), st));
        }
        Icon::Bot => {
            p.rect_stroke(egui::Rect::from_min_max(at(3.0, 5.0), at(13.0, 13.0)), 2.5 * s, st, egui::StrokeKind::Middle);
            p.line_segment([at(8.0, 5.0), at(8.0, 2.5)], st);
            p.circle_filled(at(8.0, 2.2), 1.0 * s, col);
            p.circle_filled(at(6.0, 9.0), 1.1 * s, col);
            p.circle_filled(at(10.0, 9.0), 1.1 * s, col);
        }
        Icon::Wrap => {
            p.line_segment([at(2.5, 4.0), at(13.5, 4.0)], st);
            p.add(Shape::line(vec![at(2.5, 8.0), at(11.5, 8.0), at(13.5, 9.5), at(11.5, 12.0), at(8.0, 12.0)], st));
            p.add(Shape::line(vec![at(9.5, 10.5), at(8.0, 12.0), at(9.5, 13.5)], st));
            p.line_segment([at(2.5, 12.0), at(5.5, 12.0)], st);
        }
        Icon::ChevronRight => {
            p.add(Shape::line(vec![at(6.0, 4.0), at(10.0, 8.0), at(6.0, 12.0)], st));
        }
        Icon::Terminal => {
            p.add(Shape::line(vec![at(3.0, 4.5), at(7.0, 8.0), at(3.0, 11.5)], st));
            p.line_segment([at(8.5, 12.0), at(13.0, 12.0)], st);
        }
        Icon::Pencil => {
            p.add(Shape::line(vec![at(3.0, 13.0), at(3.5, 10.5), at(10.5, 3.5), at(12.5, 5.5), at(5.5, 12.5), at(3.0, 13.0)], st));
            p.line_segment([at(9.0, 5.0), at(11.0, 7.0)], st);
        }
        Icon::Paperclip => {
            p.add(Shape::line(vec![at(10.5, 5.0), at(5.5, 10.0), at(5.5, 11.5), at(7.0, 12.0), at(12.5, 6.5), at(12.5, 4.0), at(10.5, 2.8), at(9.0, 3.2), at(3.5, 8.8), at(3.2, 11.5), at(4.5, 13.2), at(7.5, 13.5), at(12.0, 9.0)], st));
        }
        Icon::Retry => {
            let pts: Vec<Pos2> = (0..=14).map(|i| { let a = -0.6 + i as f32 * (4.6 / 14.0); at(8.0 + 4.8 * a.cos(), 8.0 + 4.8 * a.sin()) }).collect();
            let last = *pts.last().unwrap();
            p.add(Shape::line(pts, st));
            let _ = last;
            p.add(Shape::line(vec![at(9.6, 1.6), at(12.2, 3.6), at(9.6, 5.6)], st));
        }
    }
}

/// Allocates a square icon button; returns the response.
pub fn button(ui: &mut egui::Ui, icon: Icon, size: f32, tip: &str) -> egui::Response {
    let pal = super::theme::pal_ui(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), egui::Sense::click());
    if r.hovered() { ui.painter().rect_filled(rect, 6, pal.card_hover); }
    paint(ui.painter(), icon, rect.center(), size * 0.55, if r.hovered() { pal.text } else { pal.dim });
    if tip.is_empty() { r } else { r.on_hover_text(tip) }
}

// change 001 - icons.rs: eigene Vektor-Icons statt unzuverlaessiger Font-Glyphen
// change 002 - ArrowDown
// change 003 - Icons Stift, Bueroklammer, Erneut
// change 004 - Icons Datei, Globus, Bot und Pfeil rechts fuer Tool-Karten
// change 005 - Icon Zeilenumbruch fuer Codebloecke
