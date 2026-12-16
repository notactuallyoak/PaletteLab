use crate::{
    quantizer::{DitherMethod, OutputFormat},
    split_view::SplitViewfinder,
    system::SystemUtils,
    worker::RenderWorker,
};
use eframe::egui::{self, Color32, CornerRadius, CursorIcon, Stroke, Vec2};
use image::RgbImage;
use std::{
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

pub struct PaletteLabApp {
    original_image: Option<Arc<RgbImage>>,
    processed_image: Option<RgbImage>,
    file_path: Option<PathBuf>,

    num_colors: usize,
    selected_dither: DitherMethod,
    selected_format: OutputFormat,

    viewfinder: SplitViewfinder,
    worker: RenderWorker,

    last_render_ms: Option<u128>,
    status_notice: Option<(String, Instant)>,
    startup_trimmed: bool,
}

impl Default for PaletteLabApp {
    fn default() -> Self {
        Self {
            original_image: None,
            processed_image: None,
            file_path: None,
            num_colors: 16,
            selected_dither: DitherMethod::None,
            selected_format: OutputFormat::Png,
            viewfinder: SplitViewfinder::default(),
            worker: RenderWorker::default(),
            last_render_ms: None,
            status_notice: None,
            startup_trimmed: false,
        }
    }
}

impl PaletteLabApp {
    const ACCENT: Color32 = Color32::from_rgb(139, 142, 216);

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        SystemUtils::apply_dark_theme(&cc.egui_ctx);
        Self::default()
    }

    fn open_image(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Open Image")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"])
            .pick_file()
        else {
            return;
        };

        if let Ok(dyn_img) = image::open(&path) {
            self.viewfinder.clear();
            self.processed_image = None;
            self.original_image = None;

            let rgb = dyn_img.to_rgb8();
            drop(dyn_img);

            self.viewfinder.set_before(ctx, &rgb);
            self.original_image = Some(Arc::new(rgb));
            self.file_path = Some(path);
            self.trigger_render(ctx);
        }
    }

    fn trigger_render(&mut self, ctx: &egui::Context) {
        if let Some(ref src) = self.original_image {
            self.worker.start(ctx, Arc::clone(src), self.num_colors, self.selected_dither);
        }
    }

    fn save_image(&mut self) {
        let (Some(ref proc_img), Some(ref orig_path)) = (&self.processed_image, &self.file_path)
        else {
            self.status_notice = Some(("Please open an image first!".to_string(), Instant::now()));
            return;
        };

        let base_name = orig_path.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
        let default_name = format!(
            "{}_{}c_{}.{}",
            base_name,
            self.num_colors,
            self.selected_dither.file_slug(),
            self.selected_format.ext()
        );

        let mut dialog = rfd::FileDialog::new()
            .set_title("Save Result")
            .set_file_name(&default_name)
            .add_filter(self.selected_format.label(), &[self.selected_format.ext()]);

        if let Some(parent) = orig_path.parent() {
            dialog = dialog.set_directory(parent);
        }

        if let Some(save_path) = dialog.save_file() {
            if proc_img
                .save_with_format(&save_path, self.selected_format.image_format())
                .is_ok()
            {
                self.status_notice =
                    Some((format!("Saved to {}", save_path.display()), Instant::now()));
                SystemUtils::trim_memory();
            }
        }
    }

    fn render_header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new("🎨 PaletteLab")
                        .size(20.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.label(
                    egui::RichText::new("Image color reduction app")
                        .size(12.0)
                        .color(Color32::from_rgb(143, 143, 158)),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(ms) = self.last_render_ms {
                    ui.label(
                        egui::RichText::new(format!("{} ms", ms))
                            .size(11.5)
                            .color(Color32::from_rgb(108, 108, 125)),
                    );
                }
            });
        });
    }

    fn render_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Color count slider
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Number of colors")
                    .size(15.0)
                    .strong()
                    .color(Color32::WHITE),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(self.num_colors.to_string())
                        .size(18.0)
                        .strong()
                        .color(Color32::WHITE),
                );
            });
        });

        ui.style_mut().spacing.slider_width = ui.available_width();
        let slider_resp = ui.add(
            egui::Slider::new(&mut self.num_colors, 2..=256)
                .show_value(false)
                .trailing_fill(true),
        );
        if slider_resp.hovered() || slider_resp.dragged() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if slider_resp.drag_stopped() || (slider_resp.clicked() && !slider_resp.dragged()) {
            self.trigger_render(ctx);
        }

        ui.horizontal(|ui| {
            let range_color = Color32::from_rgb(108, 108, 125);
            ui.label(egui::RichText::new("2").size(12.0).color(range_color));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new("256").size(12.0).color(range_color));
            });
        });

        ui.add_space(8.0);

        // Dithering method pills
        ui.label(
            egui::RichText::new("Dithering method")
                .size(15.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for method in DitherMethod::ALL {
                if Self::pill_button(ui, method.label(), self.selected_dither == method) {
                    self.selected_dither = method;
                    self.trigger_render(ctx);
                }
            }
        });

        ui.add_space(8.0);

        // Output format pills
        ui.label(
            egui::RichText::new("Output format")
                .size(15.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for fmt in OutputFormat::ALL {
                if Self::pill_button(ui, fmt.label(), self.selected_format == fmt) {
                    self.selected_format = fmt;
                }
            }
        });

        ui.add_space(14.0);

        // Open / Save action buttons
        let gap = 16.0;
        let btn_w = (ui.available_width() - gap) * 0.5;
        let btn_h = 46.0;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            let open_resp = ui.add(
                egui::Button::new(
                    egui::RichText::new("📁  Open image")
                        .size(14.0)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(Color32::from_rgb(41, 43, 56))
                .corner_radius(CornerRadius::same(12))
                .min_size(Vec2::new(btn_w, btn_h)),
            );
            if open_resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if open_resp.clicked() {
                self.open_image(ctx);
            }

            let save_resp = ui.add(
                egui::Button::new(
                    egui::RichText::new("💾  Save result")
                        .size(14.0)
                        .strong()
                        .color(Color32::from_rgb(18, 18, 26)),
                )
                .fill(Self::ACCENT)
                .corner_radius(CornerRadius::same(12))
                .min_size(Vec2::new(btn_w, btn_h)),
            );
            if save_resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if save_resp.clicked() {
                self.save_image();
            }
        });

        if let Some((ref msg, when)) = self.status_notice {
            if when.elapsed().as_secs() < 4 {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(msg).size(11.5).color(Self::ACCENT));
            }
        }
    }

    fn pill_button(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
        let fill = if selected {
            Color32::from_rgb(43, 44, 58)
        } else {
            Color32::from_rgb(26, 27, 34)
        };
        let stroke = if selected {
            Stroke::new(1.0_f32, Color32::from_rgb(90, 93, 122))
        } else {
            Stroke::new(1.0_f32, Color32::from_rgb(40, 41, 54))
        };
        let text_color = if selected {
            Color32::WHITE
        } else {
            Color32::from_rgb(160, 160, 176)
        };

        let resp = ui.add(
            egui::Button::new(egui::RichText::new(label).size(12.5).color(text_color))
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(14))
                .min_size(Vec2::new(0.0, 30.0)),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        resp.clicked()
    }
}

impl eframe::App for PaletteLabApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(output) = self.worker.poll() {
            self.processed_image = None;
            self.viewfinder.set_after(ctx, &output.image);
            self.processed_image = Some(output.image);
            self.last_render_ms = Some(output.elapsed_ms);
            SystemUtils::trim_memory();
        }

        if self.worker.is_busy() {
            ctx.request_repaint();
        }

        if self.worker.is_busy() {
            ctx.request_repaint();
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(13, 13, 17))
                    .inner_margin(egui::Margin {
                        left: 24,
                        right: 24,
                        top: 24,
                        bottom: 32,
                    }),
            )
            .show(ctx, |ui| {
                self.render_header(ui);
                ui.add_space(10.0);

                let preview_height = (ui.available_height() - 248.0).max(200.0);
                self.viewfinder.show(
                    ui,
                    ctx,
                    preview_height,
                    self.worker.show_loading(),
                    self.worker.status_message(),
                    Self::ACCENT,
                );

                ui.add_space(10.0);
                self.render_controls(ui, ctx);
            });

        if !self.startup_trimmed {
            self.startup_trimmed = true;
            SystemUtils::trim_memory();
        }
    }
}