use eframe::egui::{self, Color32};

pub struct SystemUtils;

impl SystemUtils {
    pub fn apply_dark_theme(ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(13, 13, 17);
        visuals.window_fill = Color32::from_rgb(13, 13, 17);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(24, 25, 32);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(37, 38, 50);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(50, 53, 69);
        visuals.widgets.active.bg_fill = Color32::from_rgb(162, 165, 243);
        visuals.selection.bg_fill = Color32::from_rgb(139, 142, 216);
        ctx.set_visuals(visuals);
    }

    #[cfg(windows)]
    pub fn trim_memory() {
        extern "system" {
            fn GetCurrentProcess() -> isize;
            fn SetProcessWorkingSetSize(
                h_process: isize,
                dw_minimum_working_set_size: usize,
                dw_maximum_working_set_size: usize,
            ) -> i32;
        }
        unsafe {
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    #[cfg(not(windows))]
    pub fn trim_memory() {}
}