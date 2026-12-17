mod backend;
mod core;
mod git;
mod store;
mod ui;

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions::default();
    eframe::run_native("Katana Code", opts, Box::new(|_cc| Ok(Box::new(App))))
}

struct App;
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| { ui.heading("Katana Code"); });
    }
}
