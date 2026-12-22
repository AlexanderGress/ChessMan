// Unter Windows im Release-Build kein Konsolenfenster öffnen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod app;
mod board;
mod branch;
mod engines;
mod explorer;
mod gamelist;
mod library;
mod notation;
mod organizer;
mod settings;
mod updates;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("ChessMan")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([640.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "ChessMan",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
