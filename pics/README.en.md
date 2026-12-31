<picture><source media="(prefers-color-scheme: dark)" srcset="../site/assets/brand/pics-logo-fond-sombre.svg"><img src="../site/assets/brand/pics-logo.svg" alt="OpenPics" height="56"></picture>

[Version française](README.md)

A free, open source image editor (GPL-3.0-only) that runs entirely on your computer: no account, no telemetry. Windows 10/11 x64.

**[Download](https://open.glsc.fr/en/pics/)**

![Pics, the image editor from Open](../site/en/pics/captures/editeur.webp)

## What it does
Drop a photo, and five workspaces are all you need: **Retouch** (light, colors, looks, effects, cropping), **Cut out** (remove the background in one click, fix it with a brush, add a new background), **Paint**, **Text and shapes**, and **Export** (for the web, for print, transparent background, with the file size shown up front).

The **Expert** switch reveals the rest, and Pics remembers your choice:
- **Layers**: groups, adjustments, text, shapes, masks, 27 blend modes, shadow and glow, unlimited history, tabs, guides, rulers, grid, snapping.
- **Selections and brushes**: rectangle, ellipse, lasso, magic wand, gradient, paint bucket, clone stamp, healing brushes, patch, smudge, sponge, liquify.
- Non-destructive **adjustments**: 15 types, including curves, levels, 3D `.cube` LUTs and color matching. **22 filters** with live preview.
- **Text and vector**: paragraphs, text on a path, pen tool, points and handles, boolean operations, SVG (imported as an image, exported as vector).
- **Productivity**: Ctrl+K palette, scripts (Rhai), action recorder, batch processing, multi-size export, artboards, comparison with the original, crash recovery.

Interface in English and French, light or dark. **Formats**: PNG, JPEG, WebP, TIFF, BMP, GIF, HEIC (iPhone photos, read only), and `.ocv`, the Pics format (editable layers, masks, text and shapes).

Background removal runs on your computer, using a small neural network that ships with Pics (U²-Net p, Apache-2.0 license, `crates/ai/models/`). You can add a larger ONNX model: see `docs/MODELS.md` (in French).

## Known limitations
- The binaries are not signed: Windows shows a warning, and Smart App Control blocks them.
- Artboards are export areas of a single document (shared layers).
- No generative models (fill, upscaling, colorization).
- Fine hair and fur: background removal often needs a brush touch-up.
- No RAW or PSD support. HEIC files can be opened but not saved: export to JPEG, PNG or WebP instead.
- Editing happens in sRGB: colors from Display P3 or Adobe RGB photos are converted on opening, and the most vivid ones are brought back to what sRGB can show. An Adobe RGB JPEG without an embedded profile is not recognized, and a CMYK JPEG is converted without using its profile.

## Building
```bash
# Core, operations, I/O, rendering, AI (Linux/macOS/Windows)
cargo test --workspace --exclude openpics-app
# Application logic, without the Tauri shell
cargo test -p openpics-app --no-default-features
# Application (Windows, WebView2): see docs/RELEASE.md
cd ui && npm ci && npm run build && cd ../crates/app && ../../ui/node_modules/.bin/tauri build
# Full user journeys (real interface, real engine): see tools/README.md
node tools/parcours/parcours.mjs
```
The detailed documentation is in French: `docs/ARCHITECTURE.md`, `docs/MODELS.md` (ONNX models), `docs/RELEASE.md` (releases), `tools/README.md` (tests, screenshots and video).
