//! Zero-dependency pure-Rust coordinate ruler & post-click crosshair renderer for live model frames.
//!
//! Draws faint `1 px` hairlines + clamped border pill labels in true full-screen `[0..1000]` coordinates
//! (even on `zoom_region` crops) with NO interior intersection labels so small UI controls remain clear.
//! Supports both `PixelFormat::Rgb8` and `PixelFormat::Rgba8`.

use vayu_core::PixelFormat;

/// Visual overlay specification drawn AFTER `tile_hashes()` on outgoing live JPEG buffers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridOverlaySpec {
    /// Full-screen normalized bounds `(ymin, xmin, ymax, xmax)` covered by this image.
    /// For full-screen frames this is `(0.0, 0.0, 1000.0, 1000.0)`.
    pub bounds_norm: (f32, f32, f32, f32),
    /// Optional last clicked full-screen normalized point `(nx, ny)` rendered as a crosshair.
    pub click_marker: Option<(f32, f32)>,
}

impl GridOverlaySpec {
    pub const FULL_SCREEN: Self = Self {
        bounds_norm: (0.0, 0.0, 1000.0, 1000.0),
        click_marker: None,
    };

    pub fn full_with_click(nx: f32, ny: f32) -> Self {
        Self { bounds_norm: (0.0, 0.0, 1000.0, 1000.0), click_marker: Some((nx, ny)) }
    }

    pub fn crop(ymin: f32, xmin: f32, ymax: f32, xmax: f32) -> Self {
        Self { bounds_norm: (ymin, xmin, ymax, xmax), click_marker: None }
    }
}

/// Choose a clean normalized step so every full or zoomed axis shows roughly 4–10 lines.
pub fn pick_grid_step(span: f32) -> u32 {
    let s = span.abs();
    if s <= 80.0 {
        10
    } else if s <= 180.0 {
        20
    } else if s <= 260.0 {
        25
    } else if s <= 520.0 {
        50
    } else {
        100
    }
}

/// 5x7 crisp bitmap glyphs (MSB = leftmost column).
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00100, 0b01000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        _ => [0; 7],
    }
}

struct Canvas<'a> {
    pixels: &'a mut [u8],
    w: i32,
    h: i32,
    bpp: usize,
}

impl<'a> Canvas<'a> {
    #[inline]
    fn blend(&mut self, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let idx = (y as usize * self.w as usize + x as usize) * self.bpp;
        let inv = 1.0 - alpha;
        self.pixels[idx] = (self.pixels[idx] as f32 * inv + rgb[0] as f32 * alpha).round() as u8;
        self.pixels[idx + 1] =
            (self.pixels[idx + 1] as f32 * inv + rgb[1] as f32 * alpha).round() as u8;
        self.pixels[idx + 2] =
            (self.pixels[idx + 2] as f32 * inv + rgb[2] as f32 * alpha).round() as u8;
    }

    fn vline(&mut self, x: i32, y0: i32, y1: i32, rgb: [u8; 3], alpha: f32) {
        let lo = y0.max(0);
        let hi = y1.min(self.h - 1);
        for y in lo..=hi {
            self.blend(x, y, rgb, alpha);
        }
    }

    fn hline(&mut self, y: i32, x0: i32, x1: i32, rgb: [u8; 3], alpha: f32) {
        let lo = x0.max(0);
        let hi = x1.min(self.w - 1);
        for x in lo..=hi {
            self.blend(x, y, rgb, alpha);
        }
    }

    fn fill_rect(&mut self, x: i32, y: i32, rw: i32, rh: i32, rgb: [u8; 3], alpha: f32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + rw - 1).min(self.w - 1);
        let y1 = (y + rh - 1).min(self.h - 1);
        for py in y0..=y1 {
            for px in x0..=x1 {
                self.blend(px, py, rgb, alpha);
            }
        }
    }

    /// Draw a dark rounded-feel pill badge with crisp white bitmap digits, clamped strictly inside `[1..w-1, 1..h-1]`.
    fn draw_pill(&mut self, desired_x: i32, desired_y: i32, text: &str, fg: [u8; 3], bg_alpha: f32) -> (i32, i32, i32, i32) {
        let scale = 1i32;
        let pad_x = 3i32;
        let pad_y = 2i32;
        let char_w = 5 * scale + 1;
        let tw = (text.chars().count() as i32 * char_w - 1).max(0);
        let th = 7 * scale;
        let pw = tw + pad_x * 2;
        let ph = th + pad_y * 2;
        let max_x = (self.w - pw - 1).max(0);
        let max_y = (self.h - ph - 1).max(0);
        let px = desired_x.clamp(1.min(max_x), max_x);
        let py = desired_y.clamp(1.min(max_y), max_y);

        self.fill_rect(px, py, pw, ph, [10, 14, 20], bg_alpha);
        let mut cx = px + pad_x;
        let cy = py + pad_y;
        for ch in text.chars() {
            let rows = glyph_5x7(ch);
            for (ry, bits) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if (bits >> (4 - rx)) & 1 == 1 {
                        self.blend(cx + rx, cy + ry as i32, fg, 0.96);
                    }
                }
            }
            cx += char_w;
        }
        (px, py, pw, ph)
    }
}

/// Overlay faint `[0..1000]` grid hairlines, clamped border pill labels, and an optional post-click
/// crosshair onto `pixels` in place. Interior intersections carry no text labels.
pub fn draw_coordinate_grid(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    format: PixelFormat,
    spec: &GridOverlaySpec,
) {
    if width < 24 || height < 24 {
        return;
    }
    let bpp = format.bytes_per_pixel();
    let expected = width as usize * height as usize * bpp;
    if pixels.len() != expected {
        return;
    }

    let (ymin, xmin, ymax, xmax) = spec.bounds_norm;
    let y0 = ymin.min(ymax).clamp(0.0, 999.0);
    let y1 = ymin.max(ymax).clamp(y0 + 1.0, 1000.0);
    let x0 = xmin.min(xmax).clamp(0.0, 999.0);
    let x1 = xmin.max(xmax).clamp(x0 + 1.0, 1000.0);
    let span_x = x1 - x0;
    let span_y = y1 - y0;
    let step_x = pick_grid_step(span_x) as i32;
    let step_y = pick_grid_step(span_y) as i32;

    let line_rgb = [0, 220, 255];
    let line_alpha = 0.28f32;
    let tick_alpha = 0.55f32;
    let label_fg = [245, 252, 255];
    let bg_alpha = 0.86f32;

    let mut cv = Canvas { pixels, w: width as i32, h: height as i32, bpp };

    let to_px = |nx: f32| -> i32 { (((nx - x0) / span_x) * (width - 1) as f32).round() as i32 };
    let to_py = |ny: f32| -> i32 { (((ny - y0) / span_y) * (height - 1) as f32).round() as i32 };

    // 1. Draw vertical/horizontal hairlines first (under edge pills).
    let first_x = ((x0 / step_x as f32).ceil() as i32) * step_x;
    let mut gx = first_x;
    while (gx as f32) < x1 {
        let px = to_px(gx as f32);
        if px > 0 && px < cv.w - 1 {
            cv.vline(px, 0, cv.h - 1, line_rgb, line_alpha);
        }
        gx += step_x;
    }
    let first_y = ((y0 / step_y as f32).ceil() as i32) * step_y;
    let mut gy = first_y;
    while (gy as f32) < y1 {
        let py = to_py(gy as f32);
        if py > 0 && py < cv.h - 1 {
            cv.hline(py, 0, cv.w - 1, line_rgb, line_alpha);
        }
        gy += step_y;
    }

    // Subtle border-only half-step ticks (never enter the screen interior).
    if step_x >= 20 {
        let half_x = step_x / 2;
        let mut tx = ((x0 / half_x as f32).ceil() as i32) * half_x;
        while (tx as f32) < x1 {
            if tx % step_x != 0 {
                cv.vline(to_px(tx as f32), 0, 4, line_rgb, tick_alpha);
            }
            tx += half_x;
        }
    }
    if step_y >= 20 {
        let half_y = step_y / 2;
        let mut ty = ((y0 / half_y as f32).ceil() as i32) * half_y;
        while (ty as f32) < y1 {
            if ty % step_y != 0 {
                cv.hline(to_py(ty as f32), 0, 4, line_rgb, tick_alpha);
            }
            ty += half_y;
        }
    }

    // 2. Corner axis legend pill ("Y/X") so vertical vs horizontal axes are unmistakable.
    let (cx0, cy0, cw0, ch0) = cv.draw_pill(1, 1, "Y/X", [0, 230, 255], 0.80);

    // 3. Top border X-coordinate pills (strictly clamped inside canvas, never colliding with corner pill).
    let mut last_x_right = cx0 + cw0 + 2;
    let mut lx = first_x;
    while (lx as f32) < x1 {
        let px = to_px(lx as f32);
        let label = lx.to_string();
        let est_w = label.len() as i32 * 6 + 5;
        let desired_x = px - est_w / 2;
        let clamped_x = desired_x.clamp(1, (cv.w - est_w - 1).max(1));
        if clamped_x >= last_x_right {
            let (bx, _, bw, _) = cv.draw_pill(clamped_x, 1, &label, label_fg, bg_alpha);
            last_x_right = bx + bw + 3;
        }
        lx += step_x;
    }

    // 3b. Bottom border X-coordinate pills so lower-screen targets read directly without tracing.
    if cv.h >= 120 {
        let mut last_bx_right = 1;
        let mut bx_val = first_x;
        while (bx_val as f32) < x1 {
            if bx_val > 0 {
                let px = to_px(bx_val as f32);
                let label = bx_val.to_string();
                let est_w = label.len() as i32 * 6 + 5;
                let desired_x = px - est_w / 2;
                let clamped_x = desired_x.clamp(1, (cv.w - est_w - 1).max(1));
                if clamped_x >= last_bx_right && clamped_x + est_w < cv.w - 30 {
                    let (bx, _, bw, _) = cv.draw_pill(clamped_x, cv.h - 12, &label, label_fg, bg_alpha);
                    last_bx_right = bx + bw + 3;
                }
            }
            bx_val += step_x;
        }
    }

    // 4. Left border Y-coordinate pills (strictly clamped inside canvas, never colliding with corner pill).
    let mut last_y_bottom = cy0 + ch0 + 2;
    let mut ly = first_y;
    while (ly as f32) < y1 {
        let py = to_py(ly as f32);
        let label = ly.to_string();
        let est_h = 11;
        let desired_y = py - est_h / 2;
        let clamped_y = desired_y.clamp(1, (cv.h - est_h - 1).max(1));
        if clamped_y >= last_y_bottom {
            let (_, by, _, bh) = cv.draw_pill(1, clamped_y, &label, label_fg, bg_alpha);
            last_y_bottom = by + bh + 3;
        }
        ly += step_y;
    }

    // 4b. Right border Y-coordinate pills so right-side targets read directly without tracing.
    if cv.w >= 200 {
        let mut last_ry_bottom = 16;
        let mut ry_val = first_y;
        while (ry_val as f32) < y1 {
            let py = to_py(ry_val as f32);
            let label = ry_val.to_string();
            let est_w = label.len() as i32 * 6 + 5;
            let est_h = 11;
            let clamped_y = (py - est_h / 2).clamp(1, (cv.h - est_h - 1).max(1));
            if clamped_y >= last_ry_bottom && clamped_y + est_h < cv.h - 14 {
                let (_, by, _, bh) = cv.draw_pill(cv.w - est_w - 1, clamped_y, &label, label_fg, bg_alpha);
                last_ry_bottom = by + bh + 3;
            }
            ry_val += step_y;
        }
    }

    // 5. Optional post-click crosshair marker showing exact previous click landing point.
    if let Some((nx, ny)) = spec.click_marker
        && nx >= x0
        && nx <= x1
        && ny >= y0
        && ny <= y1
    {
        let mx = to_px(nx);
        let my = to_py(ny);
        let outer = [0, 0, 0];
        let inner = [255, 64, 160];
        // Black halo lines for contrast on both light and dark UIs.
        for d in -14i32..=14 {
            if d.abs() >= 3 {
                cv.blend(mx + d, my - 1, outer, 0.80);
                cv.blend(mx + d, my + 1, outer, 0.80);
                cv.blend(mx - 1, my + d, outer, 0.80);
                cv.blend(mx + 1, my + d, outer, 0.80);
            }
        }
        for d in -13i32..=13 {
            if d.abs() >= 3 {
                cv.blend(mx + d, my, inner, 0.98);
                cv.blend(mx, my + d, inner, 0.98);
            }
        }
        // Hollow 5x5 ring leaving the exact clicked pixel unobscured.
        for o in -3..=3 {
            cv.blend(mx + o, my - 3, inner, 0.95);
            cv.blend(mx + o, my + 3, inner, 0.95);
            cv.blend(mx - 3, my + o, inner, 0.95);
            cv.blend(mx + 3, my + o, inner, 0.95);
        }
        let tag = format!("{},{}", ny.round() as i32, nx.round() as i32);
        let tag_x = if mx + 12 + 46 < cv.w { mx + 10 } else { mx - 54 };
        let tag_y = if my + 10 + 12 < cv.h { my + 8 } else { my - 18 };
        cv.draw_pill(tag_x, tag_y, &tag, [255, 196, 224], 0.84);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_clean_grid_step_across_zoom_spans() {
        assert_eq!(pick_grid_step(1000.0), 100);
        assert_eq!(pick_grid_step(600.0), 100);
        assert_eq!(pick_grid_step(400.0), 50);
        assert_eq!(pick_grid_step(220.0), 25);
        assert_eq!(pick_grid_step(120.0), 20);
        assert_eq!(pick_grid_step(60.0), 10);
    }

    #[test]
    fn renders_full_screen_and_clamped_zoom_edges_on_rgb8_and_rgba8() {
        for fmt in [PixelFormat::Rgb8, PixelFormat::Rgba8] {
            let bpp = fmt.bytes_per_pixel();
            let (w, h) = (320u32, 180u32);
            let mut buf = vec![240u8; (w * h) as usize * bpp];
            draw_coordinate_grid(&mut buf, w, h, fmt, &GridOverlaySpec::FULL_SCREEN);
            // Corner pill "Y/X" must darken top-left pixel block while keeping interior mostly untouched.
            assert!(buf[(2 * w as usize + 2) * bpp] < 100);
            // Empty interior pixel stays untouched; y=500 hairline at row 90 is faintly blended.
            assert_eq!(buf[(45 * w as usize + 80) * bpp], 240);
            let hairline_r = buf[(90 * w as usize + 80) * bpp];
            assert!((160..=190).contains(&hairline_r), "expected faint hairline blend, got {hairline_r}");
        }

        // Edge-hugging zoom crop (ymin=0, xmin=0) must not panic or clip off-canvas.
        let (w, h) = (200u32, 120u32);
        let mut crop = vec![30u8; (w * h) as usize * 3];
        let spec = GridOverlaySpec {
            bounds_norm: (0.0, 0.0, 120.0, 160.0),
            click_marker: Some((155.0, 115.0)), // near bottom-right corner to exercise clamping
        };
        draw_coordinate_grid(&mut crop, w, h, PixelFormat::Rgb8, &spec);
        // Bright magenta crosshair ring appears near bottom-right corner without panicking.
        let has_magenta = crop
            .chunks_exact(3)
            .any(|p| p[0] > 200 && p[1] < 110 && p[2] > 120);
        assert!(has_magenta, "expected post-click crosshair marker pixels");
    }

    #[test]
    #[ignore = "captures live screen via grim and writes /tmp/vayu-live-*.png for visual review"]
    fn render_live_grid_samples() {
        use std::process::Command;
        let out = Command::new("grim").args(["-l", "0", "-"]).output().expect("run grim");
        assert!(out.status.success(), "grim failed: {}", String::from_utf8_lossy(&out.stderr));
        let full = crate::diff::decode_png(&out.stdout).expect("decode grim png");
        let full_frame = vayu_core::CapturedFrame::rgba_identity(full.width(), full.height(), full.pixels);

        // 1. Full-screen 1024px downscaled frame with border ruler + sample post-click crosshair.
        let mut enc = crate::live_frame::LiveFrameEncoder::new(1024, 75, 16, 0);
        let full_jpg = enc
            .encode_with_overlay(&full_frame, true, Some(&GridOverlaySpec::full_with_click(520.0, 440.0)))
            .unwrap()
            .unwrap();
        // Also save crisp PNG directly from resized RGBA for pixel-exact inspection.
        let mut resized = full_frame.clone();
        let (rw, rh, rfmt) = (resized.width(), resized.height(), resized.format);
        draw_coordinate_grid(
            &mut resized.pixels,
            rw,
            rh,
            rfmt,
            &GridOverlaySpec::full_with_click(520.0, 440.0),
        );
        std::fs::write("/tmp/vayu-actual-sent.jpg", &full_jpg.jpeg).expect("write /tmp/vayu-actual-sent.jpg");
        let full_png = crate::diff::encode_png(&resized).expect("encode full png");
        std::fs::write("/tmp/vayu-live-grid.png", full_png).expect("write /tmp/vayu-live-grid.png");

        // 2. Edge-hugging zoom crop (top-left + small toggle scale) with full-screen coord ruler.
        let zoom_bounds = (0.0f32, 0.0f32, 260.0f32, 320.0f32);
        let mut cropped = crate::live_frame::crop_norm_rect(
            &full_frame,
            zoom_bounds.0,
            zoom_bounds.1,
            zoom_bounds.2,
            zoom_bounds.3,
        )
        .expect("crop");
        let (cw, ch, cfmt) = (cropped.width(), cropped.height(), cropped.format);
        draw_coordinate_grid(
            &mut cropped.pixels,
            cw,
            ch,
            cfmt,
            &GridOverlaySpec {
                bounds_norm: zoom_bounds,
                click_marker: Some((140.0, 120.0)),
            },
        );
        let zoom_png = crate::diff::encode_png(&cropped).expect("encode zoom png");
        std::fs::write("/tmp/vayu-live-zoom-grid.png", zoom_png).expect("write /tmp/vayu-live-zoom-grid.png");
        eprintln!(
            "samples saved: full_jpg={}B ({}x{}), full_png={}x{}, zoom_png={}x{}",
            full_jpg.jpeg.len(),
            full_jpg.encoded_size.0,
            full_jpg.encoded_size.1,
            resized.width(),
            resized.height(),
            cropped.width(),
            cropped.height(),
        );
    }
}
