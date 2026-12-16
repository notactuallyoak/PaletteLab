use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Vec2,
};
use image::{imageops::FilterType, RgbImage};

pub struct SplitViewfinder {
    before_tex: Option<TextureHandle>,
    after_tex: Option<TextureHandle>,
    split_ratio: f32,
}

impl Default for SplitViewfinder {
    fn default() -> Self {
        Self {
            before_tex: None,
            after_tex: None,
            split_ratio: 0.5,
        }
    }
}

impl SplitViewfinder {
    const MAX_PREVIEW_DIM: u32 = 1280;

    fn to_color_image(img: &RgbImage) -> ColorImage {
        let (w, h) = img.dimensions();
        if w > Self::MAX_PREVIEW_DIM || h > Self::MAX_PREVIEW_DIM {
            let scale = Self::MAX_PREVIEW_DIM as f32 / w.max(h) as f32;
            let nw = ((w as f32 * scale).round() as u32).max(1);
            let nh = ((h as f32 * scale).round() as u32).max(1);
            let resized = image::imageops::resize(img, nw, nh, FilterType::Nearest);
            ColorImage::from_rgb([nw as usize, nh as usize], resized.as_raw())
        } else {
            ColorImage::from_rgb([w as usize, h as usize], img.as_raw())
        }
    }

    pub fn clear(&mut self) {
        self.before_tex = None;
        self.after_tex = None;
    }

    pub fn set_before(&mut self, ctx: &egui::Context, img: &RgbImage) {
        self.after_tex = None;
        self.before_tex = Some(ctx.load_texture(
            "before_tex",
            Self::to_color_image(img),
            TextureOptions::LINEAR,
        ));
    }

    pub fn set_after(&mut self, ctx: &egui::Context, img: &RgbImage) {
        self.after_tex = None;
        self.after_tex = Some(ctx.load_texture(
            "after_tex",
            Self::to_color_image(img),
            TextureOptions::NEAREST,
        ));
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        height: f32,
        is_processing: bool,
        processing_msg: &str,
        accent: Color32,
    ) {
        let (card_rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            Sense::click_and_drag(),
        );

        let painter = ui.painter_at(card_rect);
        painter.rect_filled(card_rect, CornerRadius::same(12), Color32::from_rgb(24, 25, 32));
        painter.rect_stroke(
            card_rect,
            CornerRadius::same(12),
            Stroke::new(1.0_f32, Color32::from_rgb(37, 38, 48)),
            StrokeKind::Inside,
        );

        let inner_rect = card_rect.shrink(4.0);

        if let Some(before_tex) = self.before_tex.clone() {
            self.paint_comparison(ctx, &painter, inner_rect, &response, &before_tex);
        } else {
            self.paint_placeholder(&painter, inner_rect);
        }

        if is_processing {
            self.paint_loading_overlay(ctx, &painter, inner_rect, processing_msg, accent);
        }
    }

    fn paint_comparison(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        inner_rect: Rect,
        response: &egui::Response,
        before_tex: &TextureHandle,
    ) {
        painter.rect_filled(inner_rect, CornerRadius::same(8), Color32::from_rgb(18, 19, 24));

        let tex_size = before_tex.size_vec2();
        let scale = (inner_rect.width() / tex_size.x).min(inner_rect.height() / tex_size.y);
        let img_rect = Rect::from_center_size(inner_rect.center(), tex_size * scale);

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

        let left_clip = Rect::from_min_max(img_rect.min, Pos2::new(split_x, img_rect.max.y));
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

        let bar_x = split_x.clamp(img_rect.left(), img_rect.right());
        painter.line_segment(
            [Pos2::new(bar_x, img_rect.min.y), Pos2::new(bar_x, img_rect.max.y)],
            Stroke::new(3.0_f32, Color32::WHITE),
        );

        let handle_center = Pos2::new(bar_x, img_rect.center().y);
        let dark_stroke = Stroke::new(2.0_f32, Color32::from_rgb(13, 13, 17));
        painter.circle_filled(handle_center, 20.0, Color32::WHITE);
        painter.circle_stroke(handle_center, 20.0, dark_stroke);

        let arrows = [
            (Pos2::new(-7.0, 0.0), Pos2::new(-2.0, -5.0)),
            (Pos2::new(-7.0, 0.0), Pos2::new(-2.0, 5.0)),
            (Pos2::new(7.0, 0.0), Pos2::new(2.0, -5.0)),
            (Pos2::new(7.0, 0.0), Pos2::new(2.0, 5.0)),
        ];
        for (a, b) in arrows {
            painter.line_segment([handle_center + a.to_vec2(), handle_center + b.to_vec2()], dark_stroke);
        }
    }

    fn paint_placeholder(&self, painter: &egui::Painter, inner_rect: Rect) {
        let muted = Color32::from_rgb(74, 77, 96);
        painter.text(
            inner_rect.center() - Vec2::new(0.0, 26.0),
            egui::Align2::CENTER_CENTER,
            "🖼️",
            FontId::proportional(36.0),
            muted,
        );
        painter.text(
            inner_rect.center() + Vec2::new(0.0, 26.0),
            egui::Align2::CENTER_CENTER,
            "Open an image to preview",
            FontId::proportional(22.0),
            muted,
        );
    }

    fn paint_loading_overlay(
        &self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        inner_rect: Rect,
        message: &str,
        accent: Color32,
    ) {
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
                Pos2::new(spinner_center.x + a.cos() * radius, spinner_center.y + a.sin() * radius)
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(4.0_f32, accent)));

        painter.text(
            Pos2::new(center.x, center.y + 28.0),
            egui::Align2::CENTER_CENTER,
            message,
            FontId::proportional(15.0),
            Color32::from_white_alpha(230),
        );
    }
}