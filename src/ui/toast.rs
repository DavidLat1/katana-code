//! Small non-blocking notifications in the bottom-right corner.
use super::theme;
use egui::{Align2, RichText, Stroke};

const LIFE: f64 = 4.0;

#[derive(Default)]
pub struct Toasts { items: Vec<(String, f64, bool)> }

impl Toasts {
    pub fn info(&mut self, ctx: &egui::Context, msg: impl Into<String>) { self.push(ctx, msg.into(), false); }
    pub fn error(&mut self, ctx: &egui::Context, msg: impl Into<String>) { self.push(ctx, msg.into(), true); }

    fn push(&mut self, ctx: &egui::Context, msg: String, err: bool) {
        if msg.trim().is_empty() { return; }
        let now = ctx.input(|i| i.time);
        self.items.retain(|(m, _, _)| *m != msg);
        self.items.push((msg, now, err));
        if self.items.len() > 4 { self.items.remove(0); }
        ctx.request_repaint();
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.items.retain(|(_, t, _)| now - *t < LIFE);
        if self.items.is_empty() { return; }
        let p = theme::pal(ctx.global_style().visuals.dark_mode);
        egui::Area::new(egui::Id::unique("kt_toasts")).anchor(Align2::RIGHT_BOTTOM, [-22.0, -110.0]).order(egui::Order::Foreground).interactable(false).show(ctx, |ui| {
            for (msg, t, err) in self.items.iter() {
                let age = now - *t;
                let alpha = if age > LIFE - 0.6 { ((LIFE - age) / 0.6) as f32 } else { (age / 0.15).min(1.0) as f32 };
                egui::Frame::new()
                    .fill(p.card.gamma_multiply(alpha))
                    .stroke(Stroke::new(1.0, (if *err { p.red } else { p.border }).gamma_multiply(alpha)))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: egui::Color32::from_black_alpha((50.0 * alpha) as u8) })
                    .show(ui, |ui| {
                        ui.set_max_width(360.0);
                        ui.label(RichText::new(msg).color((if *err { p.red } else { p.text }).gamma_multiply(alpha)));
                    });
                ui.add_space(6.0);
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

// change 001 - toast.rs: kleine Benachrichtigungen unten rechts mit Ein- und Ausblenden
