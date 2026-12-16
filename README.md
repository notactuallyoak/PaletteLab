# 🎨 PaletteLab

A lightweight, standalone desktop utility for image color quantization and retro dithering, built in Rust with `egui`.

<img width="854" height="480" alt="palettelab" src="https://github.com/user-attachments/assets/d3cecf54-5c39-4e88-8e7f-a0a5108d2d5c" />

### Features
- Quantize images down to **2–256 colors** using Median-Cut palettes or uniform posterization
- **4 dithering modes:** None, Floyd–Steinberg, Atkinson, and 4×4 Bayer
- Draggable **Before / After** split preview with background rendering
- Export at full resolution to **PNG**, **WebP**, or **JPEG** (`{name}_{colors}c_{method}.{ext}`)
- Single ~5 MB `.exe` with no external dependencies (~18 MB idle RAM)

### Build
```bash
cargo run --release
```
