# 🎨 PaletteLab

A lightweight, standalone desktop utility for image color quantization and retro dithering, built in Rust with `egui`.

<img width="854" height="480" alt="palettelab" src="https://github.com/user-attachments/assets/d3cecf54-5c39-4e88-8e7f-a0a5108d2d5c" />

### Features
* **Color Reduction:** Quantize images down to **2–256 colors** using Median-Cut palettes and uniform posterization.
* **Dithering Algorithms:** None (Posterize), Floyd–Steinberg, Atkinson, and 4×4 Bayer ordered dithering.
* **Interactive Split Preview:** Real-time draggable **Before / After** comparison
* **Export Formats:** Save directly to **PNG**, **WebP**, or **JPEG** (`{name}_{colors}c_{method}.{ext}`).
* **Low Footprint:** Compiles to a single dependency-free executable (~18 MB idle RAM).

### Build
```bash
cargo run --release
