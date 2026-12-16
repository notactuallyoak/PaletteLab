use image::{ImageFormat, RgbImage};
use rayon::prelude::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DitherMethod {
    None,
    FloydSteinberg,
    Atkinson,
    Bayer,
}

impl DitherMethod {
    pub const ALL: [DitherMethod; 4] = [
        DitherMethod::None,
        DitherMethod::FloydSteinberg,
        DitherMethod::Atkinson,
        DitherMethod::Bayer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DitherMethod::None => "None",
            DitherMethod::FloydSteinberg => "Floyd–Steinberg",
            DitherMethod::Atkinson => "Atkinson",
            DitherMethod::Bayer => "Bayer",
        }
    }

    pub fn hyphen_label(self) -> &'static str {
        match self {
            DitherMethod::None => "None",
            DitherMethod::FloydSteinberg => "Floyd-Steinberg",
            DitherMethod::Atkinson => "Atkinson",
            DitherMethod::Bayer => "Bayer",
        }
    }

    pub fn file_slug(self) -> &'static str {
        match self {
            DitherMethod::None => "none",
            DitherMethod::FloydSteinberg => "floyd-steinberg",
            DitherMethod::Atkinson => "atkinson",
            DitherMethod::Bayer => "bayer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Png,
    WebP,
    Jpeg,
}

impl OutputFormat {
    pub const ALL: [OutputFormat; 3] = [OutputFormat::Png, OutputFormat::WebP, OutputFormat::Jpeg];

    pub fn label(self) -> &'static str {
        match self {
            OutputFormat::Png => "PNG",
            OutputFormat::WebP => "WebP",
            OutputFormat::Jpeg => "JPEG",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            OutputFormat::Png => "png",
            OutputFormat::WebP => "webp",
            OutputFormat::Jpeg => "jpg",
        }
    }

    pub fn image_format(self) -> ImageFormat {
        match self {
            OutputFormat::Png => ImageFormat::Png,
            OutputFormat::WebP => ImageFormat::WebP,
            OutputFormat::Jpeg => ImageFormat::Jpeg,
        }
    }
}

struct PaletteLut {
    palette: Vec<[u8; 3]>,
    lut: Box<[u8; 32 * 32 * 32]>,
}

impl PaletteLut {
    fn from_image(img: &RgbImage, max_colors: usize, cancel: &AtomicBool) -> Option<Self> {
        let palette = Self::build_mediancut_palette(img, max_colors.clamp(2, 256), cancel)?;
        let mut lut = vec![0u8; 32 * 32 * 32];

        lut.par_iter_mut().enumerate().for_each(|(idx, entry)| {
            if idx & 1023 == 0 && cancel.load(Ordering::Relaxed) {
                return;
            }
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

        if cancel.load(Ordering::Relaxed) {
            return None;
        }

        Some(Self {
            palette,
            lut: lut.into_boxed_slice().try_into().unwrap(),
        })
    }

    #[inline(always)]
    fn nearest(&self, r: u8, g: u8, b: u8) -> [u8; 3] {
        let idx = (((r as usize) >> 3) << 10) | (((g as usize) >> 3) << 5) | ((b as usize) >> 3);
        self.palette[self.lut[idx] as usize]
    }

    fn build_mediancut_palette(
        img: &RgbImage,
        max_colors: usize,
        cancel: &AtomicBool,
    ) -> Option<Vec<[u8; 3]>> {
        let raw = img.as_raw();
        let total_pixels = raw.len() / 3;
        if total_pixels == 0 {
            return Some(vec![[0, 0, 0]]);
        }

        let step = (total_pixels / 65_536).max(1);
        let pixels: Vec<[u8; 3]> = raw
            .chunks_exact(3)
            .step_by(step)
            .map(|p| [p[0], p[1], p[2]])
            .collect();

        if pixels.is_empty() {
            return Some(vec![[0, 0, 0]]);
        }

        let mut buckets: Vec<Vec<[u8; 3]>> = vec![pixels];

        while buckets.len() < max_colors {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }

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

        Some(
            buckets
                .into_iter()
                .map(|b| {
                    let len = b.len() as u64;
                    let (sr, sg, sb) = b.iter().fold((0u64, 0u64, 0u64), |acc, p| {
                        (acc.0 + p[0] as u64, acc.1 + p[1] as u64, acc.2 + p[2] as u64)
                    });
                    [(sr / len) as u8, (sg / len) as u8, (sb / len) as u8]
                })
                .collect(),
        )
    }
}

pub struct ImageQuantizer;

impl ImageQuantizer {
    const BAYER_4X4: [[f32; 4]; 4] = [
        [0.0 / 16.0 - 0.5, 8.0 / 16.0 - 0.5, 2.0 / 16.0 - 0.5, 10.0 / 16.0 - 0.5],
        [12.0 / 16.0 - 0.5, 4.0 / 16.0 - 0.5, 14.0 / 16.0 - 0.5, 6.0 / 16.0 - 0.5],
        [3.0 / 16.0 - 0.5, 11.0 / 16.0 - 0.5, 1.0 / 16.0 - 0.5, 9.0 / 16.0 - 0.5],
        [15.0 / 16.0 - 0.5, 7.0 / 16.0 - 0.5, 13.0 / 16.0 - 0.5, 5.0 / 16.0 - 0.5],
    ];

    pub fn process(
        src: &RgbImage,
        num_colors: usize,
        method: DitherMethod,
        cancel: &Arc<AtomicBool>,
    ) -> Option<RgbImage> {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }

        match method {
            DitherMethod::None => Self::posterize(src, num_colors, cancel),
            DitherMethod::Bayer => Self::bayer(src, num_colors, cancel),
            DitherMethod::FloydSteinberg => Self::error_diffuse(src, num_colors, false, cancel),
            DitherMethod::Atkinson => Self::error_diffuse(src, num_colors, true, cancel),
        }
    }

    fn posterize(src: &RgbImage, num_colors: usize, cancel: &AtomicBool) -> Option<RgbImage> {
        let levels = (num_colors as f32).cbrt().round().max(2.0);
        let step = 255.0 / (levels - 1.0);
        let inv_step = (levels - 1.0) / 255.0;
        let (w, h) = src.dimensions();
        let mut out = RgbImage::new(w, h);

        out.as_mut()
            .par_chunks_exact_mut(3)
            .zip(src.as_raw().par_chunks_exact(3))
            .for_each(|(dst, s)| {
                for c in 0..3 {
                    dst[c] = ((s[c] as f32 * inv_step).round() * step).clamp(0.0, 255.0) as u8;
                }
            });

        if cancel.load(Ordering::Relaxed) {
            None
        } else {
            Some(out)
        }
    }

    fn bayer(src: &RgbImage, num_colors: usize, cancel: &AtomicBool) -> Option<RgbImage> {
        let levels = (num_colors as f32).cbrt().round().max(2.0);
        let step = 255.0 / (levels - 1.0).max(1.0);
        let inv_step = (levels - 1.0).max(1.0) / 255.0;
        let (w, h) = src.dimensions();
        let width = w as usize;
        let mut out = RgbImage::new(w, h);

        out.as_mut()
            .par_chunks_exact_mut(width * 3)
            .enumerate()
            .for_each(|(y, dst_row)| {
                if y & 63 == 0 && cancel.load(Ordering::Relaxed) {
                    return;
                }
                let src_row = &src.as_raw()[y * width * 3..(y + 1) * width * 3];
                for x in 0..width {
                    let threshold = Self::BAYER_4X4[y & 3][x & 3] * step;
                    let base = x * 3;
                    for c in 0..3 {
                        let t = src_row[base + c] as f32 + threshold;
                        dst_row[base + c] = ((t * inv_step).round() * step).clamp(0.0, 255.0) as u8;
                    }
                }
            });

        if cancel.load(Ordering::Relaxed) {
            None
        } else {
            Some(out)
        }
    }

    fn error_diffuse(
        src: &RgbImage,
        num_colors: usize,
        is_atkinson: bool,
        cancel: &Arc<AtomicBool>,
    ) -> Option<RgbImage> {
        let lut = PaletteLut::from_image(src, num_colors, cancel)?;

        let (w, h) = src.dimensions();
        let width = w as usize;
        let height = h as usize;
        let mut out = RgbImage::new(w, h);
        let dst_raw = out.as_mut();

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
                let new_rgb = lut.nearest(
                    old[0].clamp(0, 255) as u8,
                    old[1].clamp(0, 255) as u8,
                    old[2].clamp(0, 255) as u8,
                );
                let out_base = idx * 3;
                dst_raw[out_base..out_base + 3].copy_from_slice(&new_rgb);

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

        if cancel.load(Ordering::Relaxed) {
            None
        } else {
            Some(out)
        }
    }
}