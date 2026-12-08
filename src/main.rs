#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod quantizer;
mod split_view;
mod system;
mod worker;

use app::PaletteLabApp;
use eframe::egui;

fn load_icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes)
        .expect("Failed to load icon.png")
        .into_rgba8();
    let (width, height) = img.dimensions();
    egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_title("PaletteLab - Image color reduction app")
            .with_inner_size([640.0, 720.0])
            .with_min_inner_size([560.0, 720.0])
            .with_icon(load_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "PaletteLab",
        options,
        Box::new(|cc| Ok(Box::new(PaletteLabApp::new(cc)))),
    )
}