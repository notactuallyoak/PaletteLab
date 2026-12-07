#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Vec2,
};
use image::{ImageFormat, Rgb, RgbImage};
use rayon::prelude::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    thread,
    time::Instant,
};

/// Releases unused heap pages back to Windows immediately so Task Manager reflects freed RAM
#[cfg(windows)]
fn trim_memory() {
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
fn trim_memory() {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DitherMethod {
    None,
    FloydSteinberg,
    Atkinson,
    Bayer,
}

impl DitherMethod {
    const ALL: [DitherMethod; 4] = [
        DitherMethod::None,
        DitherMethod::FloydSteinberg,
        DitherMethod::Atkinson,
        DitherMethod::Bayer,
    ];

    fn label(self) -> &'static str {
        match self {
            DitherMethod::None => "None",
            DitherMethod::FloydSteinberg => "Floyd–Steinberg",
            DitherMethod::Atkinson => "Atkinson",
            DitherMethod::Bayer => "Bayer",
        }
    }

    fn hyphen_label(self) -> &'static str {
        match self {
            DitherMethod::None => "None",
            DitherMethod::FloydSteinberg => "Floyd-Steinberg",
            DitherMethod::Atkinson => "Atkinson",
            DitherMethod::Bayer => "Bayer",
        }
    }

    fn file_slug(self) -> &'static str {
        match self {
            DitherMethod::None => "none",
            DitherMethod::FloydSteinberg => "floyd-steinberg",
            DitherMethod::Atkinson => "atkinson",
            DitherMethod::Bayer => "bayer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Png,
    WebP,
    Jpeg,
}

impl OutputFormat {
    const ALL: [OutputFormat; 3] = [OutputFormat::Png, OutputFormat::WebP, OutputFormat::Jpeg];

    fn label(self) -> &'static str {
        match self {
            OutputFormat::Png => "PNG",
            OutputFormat::WebP => "WebP",
            OutputFormat::Jpeg => "JPEG",
        }
    }

    fn ext(self) -> &'static str {
        match self {
            OutputFormat::Png => "png",
            OutputFormat::WebP => "webp",
            OutputFormat::Jpeg => "jpg",
        }
    }
}

const BAYER_4X4: [[f32; 4]; 4] = [
    [0.0 / 16.0 - 0.5, 8.0 / 16.0 - 0.5, 2.0 / 16.0 - 0.5, 10.0 / 16.0 - 0.5],
    [12.0 / 16.0 - 0.5, 4.0 / 16.0 - 0.5, 14.0 / 16.0 - 0.5, 6.0 / 16.0 - 0.5],
    [3.0 / 16.0 - 0.5, 11.0 / 16.0 - 0.5, 1.0 / 16.0 - 0.5, 9.0 / 16.0 - 0.5],
    [15.0 / 16.0 - 0.5, 7.0 / 16.0 - 0.5, 13.0 / 16.0 - 0.5, 5.0 / 16.0 - 0.5],
];

struct PaletteLut {
    palette: Vec<[u8; 3]>,
    lut: Box<[u8; 32 * 32 * 32]>,
}

impl PaletteLut {
    fn new(palette: Vec<[u8; 3]>) -> Self {
        let mut lut = vec![0u8; 32 * 32 * 32];
        lut.par_iter_mut().enumerate().for_each(|(idx, entry)| {
            let r5 = (idx >> 10) & 0x1F;
            let g5 = (idx >> 5) & 0x1F;
            let b5 = idx & 0x1F;
            let r = ((r5 << 3) | (r5 >> 2)) as i32;
            let g = ((g5 << 3) | (g5 >> 2)) as i32;
            let b = ((b5 << 3) | (b5 >> 2)) as i32;

            let mut best_i = 0u8;
            let mut best_dist = i32::MAX;
            for (pi, &[pr, pg, pb]) in palette.iter().enumerate() {
                let dr = r - pr as i32;
                let dg = g - pg as i32;
                let db = b - pb as i32;
                let dist = dr * dr + dg * dg + db * db;
                if dist < best_dist {
                    best_dist = dist;
                    best_i = pi as u8;
                }
            }
            *entry = best_i;
        });
        Self {
            palette,
            lut: lut.into_boxed_slice().try_into().unwrap(),
        }
    }

    #[inline(always)]
    fn nearest(&self, r: u8, g: u8, b: u8) -> [u8; 3] {
        let idx = (((r as usize) >> 3) << 10) | (((g as usize) >> 3) << 5) | ((b as usize) >> 3);
        self.palette[self.lut[idx] as usize]
    }
}

fn build_mediancut_palette(img: &RgbImage, max_colors: usize) -> Vec<[u8; 3]> {
    let raw = img.as_raw();
    let total_pixels = raw.len() / 3;
    if total_pixels == 0 {
        return vec![[0, 0, 0]];
    }

    let step = (total_pixels / 65_536).max(1);
    let pixels: Vec<[u8; 3]> = raw
        .chunks_exact(3)
        .step_by(step)
        .map(|p| [p[0], p[1], p[2]])
        .collect();

    if pixels.is_empty() {
        return vec![[0, 0, 0]];
    }

    let mut buckets: Vec<Vec<[u8; 3]>> = vec![pixels];

    while buckets.len() < max_colors {
        let mut split_idx = None;
        let mut best_score = 0usize;

        for (i, bucket) in buckets.iter().enumerate() {
            if bucket.len() < 2 {
                continue;
            }
            let (mut min_r, mut max_r) = (255u8, 0u8);
            let (mut min_g, mut max_g) = (255u8, 0u8);
            let (mut min_b, mut max_b) = (255u8, 0u8);
            for &[r, g, b] in bucket {
                min_r = min_r.min(r);
                max_r = max_r.max(r);
                min_g = min_g.min(g);
                max_g = max_g.max(g);
                min_b = min_b.min(b);
                max_b = max_b.max(b);
            }
            let range = (max_r - min_r).max(max_g - min_g).max(max_b - min_b) as usize;
            let score = range * (bucket.len() as f32).sqrt() as usize;
            if score > best_score && range > 0 {
                best_score = score;
                split_idx = Some(i);
            }
        }

        let Some(idx) = split_idx else { break };
        let mut bucket = buckets.swap_remove(idx);

        let (mut min_r, mut max_r) = (255u8, 0u8);
        let (mut min_g, mut max_g) = (255u8, 0u8);
        let (mut min_b, mut max_b) = (255u8, 0u8);
        for &[r, g, b] in &bucket {
            min_r = min_r.min(r);
            max_r = max_r.max(r);
            min_g = min_g.min(g);
            max_g = max_g.max(g);
            min_b = min_b.min(b);
            max_b = max_b.max(b);
        }

        let rr = max_r - min_r;
        let rg = max_g - min_g;
        let rb = max_b - min_b;
        let channel = if rg >= rr && rg >= rb {
            1
        } else if rr >= rb {
            0
        } else {
            2
        };

        let mid = bucket.len() / 2;
        bucket.select_nth_unstable_by_key(mid, |p| p[channel]);
        let right = bucket.split_off(mid);
        buckets.push(bucket);
        buckets.push(right);
    }

    buckets
        .into_iter()
        .map(|b| {
            let len = b.len() as u64;
            let (sr, sg, sb) = b.iter().fold((0u64, 0u64, 0u64), |acc, p| {
                (acc.0 + p[0] as u64, acc.1 + p[1] as u64, acc.2 + p[2] as u64)
            });
            [(sr / len) as u8, (sg / len) as u8, (sb / len) as u8]
        })
        .collect()
}

fn apply_none_posterization(src: &RgbImage, num_colors: usize) -> RgbImage {
    let levels = (num_colors as f32).cbrt().round().max(2.0);
    let step = 255.0 / (levels - 1.0);

    let (w, h) = src.dimensions();
    let mut out = RgbImage::new(w, h);

    out.as_mut()
        .par_chunks_exact_mut(3)
        .zip(src.as_raw().par_chunks_exact(3))
        .for_each(|(dst, s)| {
            for c in 0..3 {
                let q = ((s[c] as f32 / step).round() * step).clamp(0.0, 255.0) as u8;
                dst[c] = q;
            }
        });

    out
}

fn apply_bayer_dithering(src: &RgbImage, num_colors: usize) -> RgbImage {
    let levels = (num_colors as f32).cbrt().round().max(2.0);
    let step = 255.0 / (levels - 1.0).max(1.0);

    let (w, h) = src.dimensions();
    let width = w as usize;
    let mut out = RgbImage::new(w, h);

    out.as_mut()
        .par_chunks_exact_mut(width * 3)
        .enumerate()
        .for_each(|(y, dst_row)| {
            let src_row = &src.as_raw()[y * width * 3..(y + 1) * width * 3];
            for x in 0..width {
                let threshold = BAYER_4X4[y & 3][x & 3] * step;
                let base = x * 3;
                for c in 0..3 {
                    let t = src_row[base + c] as f32 + threshold;
                    let q = ((t / step).round() * step).clamp(0.0, 255.0) as u8;
                    dst_row[base + c] = q;
                }
            }
        });

    out
}

/// Uses compact i16 buffer (6 bytes/px instead of 12 bytes/px) + integer diffusion
fn apply_error_diffusion(
    src: &RgbImage,
    num_colors: usize,
    is_atkinson: bool,
    cancel: &Arc<AtomicBool>,
) -> Option<RgbImage> {
    let palette = build_mediancut_palette(src, num_colors.clamp(2, 256));
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    let lut = PaletteLut::new(palette);
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    let (w, h) = src.dimensions();
    let width = w as usize;
    let height = h as usize;
    let mut out = RgbImage::new(w, h);

    let mut buf: Vec<[i16; 3]> = src
        .as_raw()
        .chunks_exact(3)
        .map(|p| [p[0] as i16, p[1] as i16, p[2] as i16])
        .collect();

    for y in 0..height {
        if y & 31 == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        for x in 0..width {
            let idx = y * width + x;
            let old = buf[idx];
            let r = old[0].clamp(0, 255) as u8;
            let g = old[1].clamp(0, 255) as u8;
            let b = old[2].clamp(0, 255) as u8;

            let new_rgb = lut.nearest(r, g, b);
            out.put_pixel(x as u32, y as u32, Rgb(new_rgb));

            let err = [
                old[0] - new_rgb[0] as i16,
                old[1] - new_rgb[1] as i16,
                old[2] - new_rgb[2] as i16,
            ];

            let mut diffuse = |dx: isize, dy: isize, num: i16, shift: u32| {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx >= 0 && nx < width as isize && ny >= 0 && ny < height as isize {
                    let n_idx = ny as usize * width + nx as usize;
                    buf[n_idx][0] = buf[n_idx][0].saturating_add((err[0] * num) >> shift);
                    buf[n_idx][1] = buf[n_idx][1].saturating_add((err[1] * num) >> shift);
                    buf[n_idx][2] = buf[n_idx][2].saturating_add((err[2] * num) >> shift);
                }
            };

            if is_atkinson {
                diffuse(1, 0, 1, 3);
                diffuse(2, 0, 1, 3);
                diffuse(-1, 1, 1, 3);
                diffuse(0, 1, 1, 3);
                diffuse(1, 1, 1, 3);
                diffuse(0, 2, 1, 3);
            } else {
                diffuse(1, 0, 7, 4);
                diffuse(-1, 1, 3, 4);
                diffuse(0, 1, 5, 4);
                diffuse(1, 1, 1, 4);
            }
        }
    }

    drop(buf);
    drop(lut);

    if cancel.load(Ordering::Relaxed) {
        None
    } else {
        Some(out)
    }
}

fn process_image(
    src: &RgbImage,
    num_colors: usize,
    method: DitherMethod,
    cancel: &Arc<AtomicBool>,
) -> Option<RgbImage> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    match method {
        DitherMethod::None => Some(apply_none_posterization(src, num_colors)),
        DitherMethod::Bayer => Some(apply_bayer_dithering(src, num_colors)),
        DitherMethod::FloydSteinberg => apply_error_diffusion(src, num_colors, false, cancel),
        DitherMethod::Atkinson => apply_error_diffusion(src, num_colors, true, cancel),
    }
}

struct RenderResult {
    image: RgbImage,
    elapsed_ms: u128,
}

struct PaletteLabApp {
    original_image: Option<Arc<RgbImage>>,
    processed_image: Option<RgbImage>,
    before_tex: Option<TextureHandle>,
    after_tex: Option<TextureHandle>,
    file_path: Option<PathBuf>,

    num_colors: usize,
    selected_dither: DitherMethod,
    selected_format: OutputFormat,
    split_ratio: f32,

    is_processing: bool,
    processing_message: String,
    last_render_ms: Option<u128>,
    cancel_flag: Option<Arc<AtomicBool>>,
    result_rx: Option<Receiver<RenderResult>>,
    status_notice: Option<(String, Instant)>,
}

impl Default for PaletteLabApp {
    fn default() -> Self {
        Self {
            original_image: None,
            processed_image: None,
            before_tex: None,
            after_tex: None,
            file_path: None,
            num_colors: 16,
            selected_dither: DitherMethod::None,
            selected_format: OutputFormat::Png,
            split_ratio: 0.5,
            is_processing: false,
            processing_message: String::new(),
            last_render_ms: None,
            cancel_flag: None,
            result_rx: None,
            status_notice: None,
        }
    }
}

impl PaletteLabApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::apply_styles(&cc.egui_ctx);
        trim_memory();
        Self::default()
    }

    fn apply_styles(ctx: &egui::Context) {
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

    fn rgb_to_color_image(img: &RgbImage) -> ColorImage {
        let size = [img.width() as usize, img.height() as usize];
        ColorImage::from_rgb(size, img.as_raw())
    }

    fn open_image(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open Image")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"])
            .pick_file()
        {
            if let Ok(dyn_img) = image::open(&path) {
                // Drop previous image buffers before allocating new ones
                self.before_tex = None;
                self.after_tex = None;
                self.processed_image = None;
                self.original_image = None;

                let rgb = dyn_img.to_rgb8();
                drop(dyn_img);

                let color_img = Self::rgb_to_color_image(&rgb);
                self.before_tex =
                    Some(ctx.load_texture("before_tex", color_img, TextureOptions::LINEAR));
                self.original_image = Some(Arc::new(rgb));
                self.file_path = Some(path);
                self.process_image(ctx);
            }
        }
    }

    fn process_image(&mut self, ctx: &egui::Context) {
        let Some(ref src) = self.original_image else {
            return;
        };

        if let Some(ref prev_cancel) = self.cancel_flag {
            prev_cancel.store(true, Ordering::Relaxed);
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(cancel.clone());
        self.is_processing = true;
        self.processing_message = format!("Processing {}...", self.selected_dither.hyphen_label());

        let (tx, rx) = mpsc::channel();
        self.result_rx = Some(rx);

        let src_clone = Arc::clone(src);
        let num_colors = self.num_colors;
        let dither = self.selected_dither;
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let start = Instant::now();
            if let Some(result) = process_image(&src_clone, num_colors, dither, &cancel) {
                let _ = tx.send(RenderResult {
                    image: result,
                    elapsed_ms: start.elapsed().as_millis(),
                });
                ctx_clone.request_repaint();
            }
        });
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        if let Some(ref rx) = self.result_rx {
            if let Ok(res) = rx.try_recv() {
                self.processed_image = None;
                self.after_tex = None;

                let color_img = Self::rgb_to_color_image(&res.image);
                self.after_tex =
                    Some(ctx.load_texture("after_tex", color_img, TextureOptions::NEAREST));
                self.processed_image = Some(res.image);
                self.last_render_ms = Some(res.elapsed_ms);
                self.is_processing = false;

                // Reclaim temporary worker heap allocations immediately
                trim_memory();
            }
        }
    }

    fn save_image(&mut self) {
        let (Some(ref proc_img), Some(ref orig_path)) = (&self.processed_image, &self.file_path)
        else {
            self.status_notice = Some(("Please open an image first!".to_string(), Instant::now()));
            return;
        };

        let base_name = orig_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        let ext = self.selected_format.ext();
        let dither_clean = self.selected_dither.file_slug();
        let default_saved_name = format!("{}_{}c_{}.{}", base_name, self.num_colors, dither_clean, ext);

        let mut dialog = rfd::FileDialog::new()
            .set_title("Save Result")
            .set_file_name(&default_saved_name)
            .add_filter(self.selected_format.label(), &[ext]);

        if let Some(parent) = orig_path.parent() {
            dialog = dialog.set_directory(parent);
        }

        if let Some(save_path) = dialog.save_file() {
            let fmt = match self.selected_format {
                OutputFormat::Png => ImageFormat::Png,
                OutputFormat::WebP => ImageFormat::WebP,
                OutputFormat::Jpeg => ImageFormat::Jpeg,
            };
            if proc_img.save_with_format(&save_path, fmt).is_ok() {
                self.status_notice = Some((
                    format!("Saved to {}", save_path.display()),
                    Instant::now(),
                ));
                trim_memory();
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

        let btn = egui::Button::new(egui::RichText::new(label).size(12.5).color(text_color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(14))
            .min_size(Vec2::new(0.0, 30.0));

        let resp = ui.add(btn);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        resp.clicked()
    }
}

impl eframe::App for PaletteLabApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker(ctx);
        if self.is_processing {
            ctx.request_repaint();
        }

        let accent = Color32::from_rgb(139, 142, 216);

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
                // 1. Header Bar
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

                ui.add_space(10.0);

                // 2. Unified Before/After Split Preview Panel
                let controls_height = 248.0;
                let preview_height = (ui.available_height() - controls_height).max(200.0);
                let (card_rect, response) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), preview_height),
                    Sense::click_and_drag(),
                );

                let painter = ui.painter_at(card_rect);
                painter.rect_filled(
                    card_rect,
                    CornerRadius::same(12),
                    Color32::from_rgb(24, 25, 32),
                );
                painter.rect_stroke(
                    card_rect,
                    CornerRadius::same(12),
                    Stroke::new(1.0_f32, Color32::from_rgb(37, 38, 48)),
                    StrokeKind::Inside,
                );

                let inner_rect = card_rect.shrink(4.0);

                if let Some(ref before_tex) = self.before_tex {
                    painter.rect_filled(
                        inner_rect,
                        CornerRadius::same(8),
                        Color32::from_rgb(18, 19, 24),
                    );

                    let tex_size = before_tex.size_vec2();
                    let scale =
                        (inner_rect.width() / tex_size.x).min(inner_rect.height() / tex_size.y);
                    let fitted_size = tex_size * scale;
                    let img_rect = Rect::from_center_size(inner_rect.center(), fitted_size);

                    if response.dragged() || response.clicked() {
                        if let Some(pointer) = response.interact_pointer_pos() {
                            self.split_ratio =
                                ((pointer.x - inner_rect.left()) / inner_rect.width()).clamp(0.02, 0.98);
                        }
                    } else if let Some(hover_pos) = response.hover_pos() {
                        let split_x = inner_rect.left() + inner_rect.width() * self.split_ratio;
                        if (hover_pos.x - split_x).abs() < 15.0 {
                            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
                        }
                    }

                    let split_x = inner_rect.left() + inner_rect.width() * self.split_ratio;
                    let uv_full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));

                    let after_id = self.after_tex.as_ref().unwrap_or(before_tex).id();
                    painter.image(after_id, img_rect, uv_full, Color32::WHITE);

                    let left_clip =
                        Rect::from_min_max(img_rect.min, Pos2::new(split_x, img_rect.max.y));
                    painter
                        .with_clip_rect(left_clip)
                        .image(before_tex.id(), img_rect, uv_full, Color32::WHITE);

                    painter.text(
                        img_rect.min + Vec2::new(16.0, 14.0),
                        egui::Align2::LEFT_TOP,
                        "BEFORE",
                        FontId::proportional(13.0),
                        Color32::from_white_alpha(220),
                    );
                    painter.text(
                        Pos2::new(img_rect.max.x - 16.0, img_rect.min.y + 14.0),
                        egui::Align2::RIGHT_TOP,
                        "AFTER",
                        FontId::proportional(13.0),
                        Color32::from_white_alpha(220),
                    );

                    let clamped_bar_x = split_x.clamp(img_rect.left(), img_rect.right());
                    painter.line_segment(
                        [
                            Pos2::new(clamped_bar_x, img_rect.min.y),
                            Pos2::new(clamped_bar_x, img_rect.max.y),
                        ],
                        Stroke::new(3.0_f32, Color32::WHITE),
                    );

                    let handle_center = Pos2::new(clamped_bar_x, img_rect.center().y);
                    painter.circle_filled(handle_center, 20.0, Color32::WHITE);
                    painter.circle_stroke(
                        handle_center,
                        20.0,
                        Stroke::new(2.0_f32, Color32::from_rgb(13, 13, 17)),
                    );

                    let arrow_stroke = Stroke::new(2.0_f32, Color32::from_rgb(13, 13, 17));
                    painter.line_segment(
                        [
                            Pos2::new(handle_center.x - 7.0, handle_center.y),
                            Pos2::new(handle_center.x - 2.0, handle_center.y - 5.0),
                        ],
                        arrow_stroke,
                    );
                    painter.line_segment(
                        [
                            Pos2::new(handle_center.x - 7.0, handle_center.y),
                            Pos2::new(handle_center.x - 2.0, handle_center.y + 5.0),
                        ],
                        arrow_stroke,
                    );
                    painter.line_segment(
                        [
                            Pos2::new(handle_center.x + 7.0, handle_center.y),
                            Pos2::new(handle_center.x + 2.0, handle_center.y - 5.0),
                        ],
                        arrow_stroke,
                    );
                    painter.line_segment(
                        [
                            Pos2::new(handle_center.x + 7.0, handle_center.y),
                            Pos2::new(handle_center.x + 2.0, handle_center.y + 5.0),
                        ],
                        arrow_stroke,
                    );
                } else {
                    painter.text(
                        inner_rect.center() - Vec2::new(0.0, 26.0),
                        egui::Align2::CENTER_CENTER,
                        "🖼️",
                        FontId::proportional(36.0),
                        Color32::from_rgb(74, 77, 96),
                    );
                    painter.text(
                        inner_rect.center() + Vec2::new(0.0, 26.0),
                        egui::Align2::CENTER_CENTER,
                        "Open an image to preview",
                        FontId::proportional(22.0),
                        Color32::from_rgb(74, 77, 96),
                    );
                }

                // Custom Animated Loading Overlay
                if self.is_processing {
                    painter.rect_filled(
                        inner_rect,
                        CornerRadius::same(8),
                        Color32::from_rgba_unmultiplied(13, 13, 17, 180),
                    );
                    let center = inner_rect.center();
                    let spinner_center = Pos2::new(center.x, center.y - 12.0);
                    let radius = 22.0;

                    painter.circle_stroke(
                        spinner_center,
                        radius,
                        Stroke::new(4.0_f32, Color32::from_white_alpha(30)),
                    );

                    let t = ctx.input(|i| i.time) as f32 * 6.5;
                    let segments = 24;
                    let arc_span = 100.0_f32.to_radians();
                    let pts: Vec<Pos2> = (0..=segments)
                        .map(|s| {
                            let a = t + (s as f32 / segments as f32) * arc_span;
                            Pos2::new(
                                spinner_center.x + a.cos() * radius,
                                spinner_center.y + a.sin() * radius,
                            )
                        })
                        .collect();
                    painter.add(egui::Shape::line(pts, Stroke::new(4.0_f32, accent)));

                    painter.text(
                        Pos2::new(center.x, center.y + 28.0),
                        egui::Align2::CENTER_CENTER,
                        &self.processing_message,
                        FontId::proportional(15.0),
                        Color32::from_white_alpha(230),
                    );
                }

                ui.add_space(10.0);

                // 3. Number of Colors Slider Controls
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
                    self.process_image(ctx);
                }

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("2")
                            .size(12.0)
                            .color(Color32::from_rgb(108, 108, 125)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("256")
                                .size(12.0)
                                .color(Color32::from_rgb(108, 108, 125)),
                        );
                    });
                });

                ui.add_space(8.0);

                // 4. Dithering Method Pill Selectors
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
                            self.process_image(ctx);
                        }
                    }
                });

                ui.add_space(8.0);

                // 5. Output Format Pill Selectors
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

                // 6. Action Buttons
                let gap = 16.0;
                let btn_w = (ui.available_width() - gap) * 0.5;
                let btn_h = 46.0;

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;

                    let open_btn = egui::Button::new(
                        egui::RichText::new("📁  Open image")
                            .size(14.0)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(41, 43, 56))
                    .corner_radius(CornerRadius::same(12))
                    .min_size(Vec2::new(btn_w, btn_h));

                    let open_resp = ui.add(open_btn);
                    if open_resp.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if open_resp.clicked() {
                        self.open_image(ctx);
                    }

                    let save_btn = egui::Button::new(
                        egui::RichText::new("💾  Save result")
                            .size(14.0)
                            .strong()
                            .color(Color32::from_rgb(18, 18, 26)),
                    )
                    .fill(accent)
                    .corner_radius(CornerRadius::same(12))
                    .min_size(Vec2::new(btn_w, btn_h));

                    let save_resp = ui.add(save_btn);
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
                        ui.label(egui::RichText::new(msg).size(11.5).color(accent));
                    }
                }
            });
    }
}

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