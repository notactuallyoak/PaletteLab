#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod quantizer;
mod split_view;
mod system;
mod worker;

use app::PaletteLabApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_title("PaletteLab - Image color reduction app")
            .with_inner_size([640.0, 720.0])
            .with_min_inner_size([560.0, 720.0]),
        ..Default::default()
    };

    eframe::run_native(
        "PaletteLab",
        options,
        Box::new(|cc| Ok(Box::new(PaletteLabApp::new(cc)))),
    )
}