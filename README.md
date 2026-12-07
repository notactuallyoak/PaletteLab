# 🎨 PaletteLab

A lightweight, standalone desktop utility for image color quantization and retro dithering, built in Rust with `egui`.

### Features
* **Color Reduction:** Quantize images down to **2–256 colors** using Median-Cut palettes and uniform posterization.
* **Dithering Algorithms:** None (Posterize), Floyd–Steinberg, Atkinson, and 4×4 Bayer ordered dithering.
* **Interactive Split Preview:** Real-time draggable **Before / After** comparison slider with non-blocking background processing.
* **Export Formats:** Save directly to **PNG**, **WebP**, or **JPEG** (`{name}_{colors}c_{method}.{ext}`).
* **Low Footprint:** Compiles to a single dependency-free executable (~18 MB idle RAM).

### Build
```bash
cargo run --release
