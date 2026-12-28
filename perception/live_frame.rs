//! Pure-Rust aspect-ratio frame downscaler, post-resize tile differ, and JPEG encoder
//! supporting both `PixelFormat::Rgb8` (`grim -t ppm`) and `PixelFormat::Rgba8` (GDI / Android).

use std::borrow::Cow;
use std::time::Instant;

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use jpeg_encoder::{ColorType as JpegColorType, Encoder as JpegEncoder};
use vayu_core::{CapturedFrame, PixelFormat, Result, VayuError};

use crate::diff::{TileRect, dirty_tiles, tile_hashes};

pub const DEFAULT_MAX_FRAME_EDGE: u32 = 1024;
pub const DEFAULT_JPEG_QUALITY: u8 = 75;
pub const DEFAULT_TILE_SIZE: u32 = 16;
/// Ignore `<= 2` dirty `16x16` tiles on idle/proactive checks (cursor blinks, clock ticks).
pub const DEFAULT_MIN_DIRTY_TILES: usize = 3;
/// Normalized half-window (`±60` in `[0..1000]`) checked for local UI changes around a click.
pub const DEFAULT_CLICK_DRIFT_HALF_NORM: f32 = 60.0;
pub const CLICK_LOCAL_DIRTY_THRESHOLD_PCT: f32 = 20.0;
pub const CLICK_GLOBAL_DIRTY_THRESHOLD_PCT: f32 = 35.0;
pub const CLICK_AGED_GLOBAL_DIRTY_THRESHOLD_PCT: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameDrift {
    pub has_baseline: bool,
    pub age_ms: u64,
    pub global_dirty_pct: f32,
    pub local_dirty_pct: f32,
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveFrame {
    /// Source display's logical dimensions in points (used for `[0, 1000]` mapping).
    pub logical_size: (u32, u32),
    /// Aspect-ratio-preserving dimensions actually encoded into `jpeg`.
    pub encoded_size: (u32, u32),
    /// Virtual desktop top-left origin of the captured monitor/region.
    pub origin: (i32, i32),
    /// DPI scale factor of the captured monitor.
    pub scale_factor: f32,
    /// Number of `tile_size x tile_size` tiles that differed on the resized buffer.
    pub dirty_count: usize,
    /// Whether this frame bypassed the dirty-tile threshold (`ActivityStart`, post-action, `inspect_screen`).
    pub forced: bool,
    pub jpeg: Vec<u8>,
}

impl LiveFrame {
    /// Map normalized `[0.0, 1000.0]` coordinates back to logical display pixels.
    pub fn norm_to_logical(&self, nx: f32, ny: f32) -> (f32, f32) {
        norm_to_logical(nx, ny, self.logical_size)
    }

    /// Map normalized `[0.0, 1000.0]` coordinates to virtual desktop logical coordinates (adding `origin`).
    pub fn norm_to_desktop_logical(&self, nx: f32, ny: f32) -> (f32, f32) {
        let (lx, ly) = self.norm_to_logical(nx, ny);
        (self.origin.0 as f32 + lx, self.origin.1 as f32 + ly)
    }

    /// Map logical display pixels to normalized `[0.0, 1000.0]` coordinates.
    pub fn logical_to_norm(&self, x: f32, y: f32) -> (f32, f32) {
        logical_to_norm(x, y, self.logical_size)
    }
}

#[inline]
pub fn norm_to_logical(nx: f32, ny: f32, logical_size: (u32, u32)) -> (f32, f32) {
    (
        (nx.clamp(0.0, 1000.0) * 0.001) * logical_size.0 as f32,
        (ny.clamp(0.0, 1000.0) * 0.001) * logical_size.1 as f32,
    )
}

#[inline]
pub fn logical_to_norm(x: f32, y: f32, logical_size: (u32, u32)) -> (f32, f32) {
    let w = logical_size.0.max(1) as f32;
    let h = logical_size.1.max(1) as f32;
    (
        (x / w * 1000.0).clamp(0.0, 1000.0),
        (y / h * 1000.0).clamp(0.0, 1000.0),
    )
}

/// Convert a physical-image bbox center (from OCR on a captured frame) into global logical
/// display coordinates using the frame's dynamic `physical_size`, `logical_size`, and `origin`.
/// Works identically for scale `1.0`, `1.25`, `1.5`, `2.0`, or rotated displays — never hardcoded.
#[inline]
pub fn phys_bbox_center_to_logical(
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    physical_size: (u32, u32),
    logical_size: (u32, u32),
    origin: (i32, i32),
) -> (i32, i32) {
    let pw = physical_size.0.max(1) as f64;
    let ph = physical_size.1.max(1) as f64;
    let lw = if logical_size.0 > 0 { logical_size.0 } else { physical_size.0.max(1) } as f64;
    let lh = if logical_size.1 > 0 { logical_size.1 } else { physical_size.1.max(1) } as f64;
    let cx = x as f64 + (w as f64 * 0.5);
    let cy = y as f64 + (h as f64 * 0.5);
    (
        origin.0 + (cx * (lw / pw)).round() as i32,
        origin.1 + (cy * (lh / ph)).round() as i32,
    )
}

/// Crop a y-first `[ymin, xmin, ymax, xmax]` normalized `[0..1000]` box at native 1:1 physical pixels.
pub fn crop_norm_rect(
    src: &CapturedFrame,
    ymin: f32,
    xmin: f32,
    ymax: f32,
    xmax: f32,
) -> Result<CapturedFrame> {
    let pw = src.width().max(1) as f32;
    let ph = src.height().max(1) as f32;
    let y0 = ymin.min(ymax).clamp(0.0, 999.0);
    let y1 = ymin.max(ymax).clamp(y0 + 1.0, 1000.0);
    let x0 = xmin.min(xmax).clamp(0.0, 999.0);
    let x1 = xmin.max(xmax).clamp(x0 + 1.0, 1000.0);
    let px = (x0 * 0.001 * pw).floor() as i32;
    let py = (y0 * 0.001 * ph).floor() as i32;
    let cw = (((x1 - x0) * 0.001 * pw).ceil() as u32).max(16).min(src.width().max(1));
    let ch = (((y1 - y0) * 0.001 * ph).ceil() as u32).max(16).min(src.height().max(1));
    src.crop_region(px, py, cw, ch)
}

/// Encode a `CapturedFrame` (e.g. native zoom crop) straight to JPEG without mutating encoder diff state.
pub fn encode_frame_jpeg(src: &CapturedFrame, max_edge: u32, quality: u8) -> Result<LiveFrame> {
    encode_frame_jpeg_with_overlay(src, max_edge, quality, None)
}

/// Encode a `CapturedFrame` with an optional post-diff coordinate grid overlay, without mutating diff state.
pub fn encode_frame_jpeg_with_overlay(
    src: &CapturedFrame,
    max_edge: u32,
    quality: u8,
    overlay: Option<&crate::grid_overlay::GridOverlaySpec>,
) -> Result<LiveFrame> {
    let mut enc = LiveFrameEncoder::new(max_edge, quality, DEFAULT_TILE_SIZE, 0);
    enc.encode_with_overlay(src, true, overlay)?
        .ok_or_else(|| VayuError::Runtime("forced JPEG encode returned None".into()))
}

/// Uniformly scale `(width, height)` to fit within `max_edge` without upscaling or distorting aspect ratio.
pub fn fit_within_max_edge(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let w = width.max(1);
    let h = height.max(1);
    let cap = max_edge.max(1);
    let longest = w.max(h);
    if longest <= cap {
        return (w, h);
    }
    let scale = cap as f64 / longest as f64;
    let nw = ((w as f64 * scale).round() as u32).clamp(1, cap);
    let nh = ((h as f64 * scale).round() as u32).clamp(1, cap);
    (nw, nh)
}

/// Stateful pure-Rust frame pipeline: resize → tile-hash diff (post-resize) → SIMD JPEG encode.
pub struct LiveFrameEncoder {
    max_edge: u32,
    quality: u8,
    tile_size: u32,
    min_dirty_tiles: usize,
    resizer: Resizer,
    prev_hashes: Option<((u32, u32), PixelFormat, Vec<(TileRect, u64)>)>,
    last_sent_at: Option<Instant>,
}

impl Default for LiveFrameEncoder {
    fn default() -> Self {
        Self::new(
            DEFAULT_MAX_FRAME_EDGE,
            DEFAULT_JPEG_QUALITY,
            DEFAULT_TILE_SIZE,
            DEFAULT_MIN_DIRTY_TILES,
        )
    }
}

impl LiveFrameEncoder {
    pub fn new(max_edge: u32, quality: u8, tile_size: u32, min_dirty_tiles: usize) -> Self {
        Self {
            max_edge: max_edge.max(1),
            quality: quality.clamp(1, 100),
            tile_size: tile_size.max(1),
            min_dirty_tiles,
            resizer: Resizer::new(),
            prev_hashes: None,
            last_sent_at: None,
        }
    }

    pub fn reset(&mut self) {
        self.prev_hashes = None;
        self.last_sent_at = None;
    }

    fn prepare_resized<'a>(&mut self, src: &'a CapturedFrame) -> Result<(Cow<'a, CapturedFrame>, (u32, u32))> {
        let sw = src.width();
        let sh = src.height();
        if sw == 0 || sh == 0 {
            return Err(VayuError::InvalidArgs("source frame dimensions must be > 0".into()));
        }
        if src.logical_size.0 == 0 || src.logical_size.1 == 0 {
            return Err(VayuError::InvalidArgs("logical_size dimensions must be > 0".into()));
        }
        let expected = src
            .expected_len()
            .ok_or_else(|| VayuError::InvalidArgs("source frame byte size overflow".into()))?;
        if src.pixels.len() != expected {
            return Err(VayuError::InvalidArgs(format!(
                "source {:?} length {} does not match {}x{}x{} ({expected})",
                src.format,
                src.pixels.len(),
                sw,
                sh,
                src.format.bytes_per_pixel()
            )));
        }
        let encoded_size = fit_within_max_edge(sw, sh, self.max_edge);
        let (ew, eh) = encoded_size;
        if ew > u16::MAX as u32 || eh > u16::MAX as u32 {
            return Err(VayuError::InvalidArgs("encoded dimensions exceed JPEG u16 limit".into()));
        }
        let px_type = match src.format {
            PixelFormat::Rgb8 => PixelType::U8x3,
            PixelFormat::Rgba8 => PixelType::U8x4,
        };
        let resized = if encoded_size == (sw, sh) {
            Cow::Borrowed(src)
        } else {
            let src_img = ImageRef::new(sw, sh, &src.pixels, px_type)
                .map_err(|e| VayuError::Runtime(format!("invalid source image: {e}")))?;
            let mut dst_img = Image::new(ew, eh, px_type);
            let opts = ResizeOptions::new()
                .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
                .use_alpha(false);
            self.resizer
                .resize(&src_img, &mut dst_img, &opts)
                .map_err(|e| VayuError::Runtime(format!("resize failed: {e}")))?;
            Cow::Owned(CapturedFrame {
                format: src.format,
                pixels: dst_img.into_vec(),
                physical_size: encoded_size,
                logical_size: src.logical_size,
                origin: src.origin,
                scale_factor: src.scale_factor,
            })
        };
        Ok((resized, encoded_size))
    }

    /// Record a freshly captured full-display frame as the baseline the model just saw
    /// (e.g. when `zoom_region` sends a native crop derived from `src`).
    pub fn record_baseline(&mut self, src: &CapturedFrame) -> Result<()> {
        let (resized, encoded_size) = self.prepare_resized(src)?;
        let hashes = tile_hashes(&resized, self.tile_size);
        self.prev_hashes = Some((encoded_size, src.format, hashes));
        self.last_sent_at = Some(Instant::now());
        Ok(())
    }

    /// Compare a newly captured frame against the last baseline sent to the model.
    /// Flags `stale = true` when the area around `target_norm` changed (`>= 20%`), the overall
    /// screen changed substantially (`>= 35%`), or the baseline aged past `max_age_ms` with
    /// non-trivial change — while allowing instant clicks on unchanged static screens.
    pub fn assess_click_drift(
        &mut self,
        src: &CapturedFrame,
        target_norm: (f32, f32),
        max_age_ms: u64,
    ) -> Result<FrameDrift> {
        let age_ms = self.last_sent_at.map(|t| t.elapsed().as_millis() as u64).unwrap_or(u64::MAX);
        let (resized, encoded_size) = self.prepare_resized(src)?;
        let hashes = tile_hashes(&resized, self.tile_size);
        let (Some((prev_size, prev_fmt, prev)), total) = (&self.prev_hashes, hashes.len()) else {
            return Ok(FrameDrift {
                has_baseline: false,
                age_ms,
                global_dirty_pct: 100.0,
                local_dirty_pct: 100.0,
                stale: true,
            });
        };
        if *prev_size != encoded_size || *prev_fmt != src.format || total == 0 {
            return Ok(FrameDrift {
                has_baseline: false,
                age_ms,
                global_dirty_pct: 100.0,
                local_dirty_pct: 100.0,
                stale: true,
            });
        }
        let dirty = dirty_tiles(prev, &hashes);
        let global_dirty_pct = (dirty.len() as f32 / total as f32) * 100.0;
        let (ew, eh) = encoded_size;
        let tx0 = (((target_norm.0 - DEFAULT_CLICK_DRIFT_HALF_NORM).clamp(0.0, 1000.0) * 0.001) * ew as f32).floor() as u32;
        let ty0 = (((target_norm.1 - DEFAULT_CLICK_DRIFT_HALF_NORM).clamp(0.0, 1000.0) * 0.001) * eh as f32).floor() as u32;
        let tx1 = (((target_norm.0 + DEFAULT_CLICK_DRIFT_HALF_NORM).clamp(0.0, 1000.0) * 0.001) * ew as f32).ceil() as u32;
        let ty1 = (((target_norm.1 + DEFAULT_CLICK_DRIFT_HALF_NORM).clamp(0.0, 1000.0) * 0.001) * eh as f32).ceil() as u32;
        let overlaps = |r: &TileRect| r.x < tx1 && r.x + r.w > tx0 && r.y < ty1 && r.y + r.h > ty0;
        let local_total = hashes.iter().filter(|(r, _)| overlaps(r)).count();
        let local_dirty = dirty.iter().filter(|r| overlaps(r)).count();
        let local_dirty_pct = if local_total == 0 { 0.0 } else { (local_dirty as f32 / local_total as f32) * 100.0 };
        let aged = age_ms >= max_age_ms;
        let stale = local_dirty_pct >= CLICK_LOCAL_DIRTY_THRESHOLD_PCT
            || global_dirty_pct >= CLICK_GLOBAL_DIRTY_THRESHOLD_PCT
            || (aged && (local_dirty_pct > 0.0 || global_dirty_pct >= CLICK_AGED_GLOBAL_DIRTY_THRESHOLD_PCT));
        Ok(FrameDrift { has_baseline: true, age_ms, global_dirty_pct, local_dirty_pct, stale })
    }

    /// Downscale `src` (`Rgb8` or `Rgba8`), run `diff::tile_hashes()` on the resized buffer,
    /// and JPEG-encode if `force` is true or at least `min_dirty_tiles` changed since the last sent frame.
    pub fn encode_if_dirty(&mut self, src: &CapturedFrame, force: bool) -> Result<Option<LiveFrame>> {
        self.encode_with_overlay(src, force, None)
    }

    /// Like `encode_if_dirty()`, drawing `overlay` strictly AFTER `tile_hashes()` so grid lines
    /// never inflate `dirty_count` and never mutate the caller's clean `CapturedFrame`.
    pub fn encode_with_overlay(
        &mut self,
        src: &CapturedFrame,
        force: bool,
        overlay: Option<&crate::grid_overlay::GridOverlaySpec>,
    ) -> Result<Option<LiveFrame>> {
        let (resized, encoded_size) = self.prepare_resized(src)?;
        let (ew, eh) = encoded_size;
        let jpeg_ct = match src.format {
            PixelFormat::Rgb8 => JpegColorType::Rgb,
            PixelFormat::Rgba8 => JpegColorType::Rgba,
        };

        let hashes = tile_hashes(&resized, self.tile_size);
        let dirty_count = match &self.prev_hashes {
            Some((prev_size, prev_fmt, prev))
                if *prev_size == encoded_size && *prev_fmt == src.format =>
            {
                dirty_tiles(prev, &hashes).len()
            }
            _ => hashes.len(),
        };

        if !force && dirty_count < self.min_dirty_tiles {
            return Ok(None);
        }

        let mut out_pixels: Cow<'_, [u8]> = Cow::Borrowed(&resized.pixels);
        if let Some(spec) = overlay {
            crate::grid_overlay::draw_coordinate_grid(
                out_pixels.to_mut(),
                ew,
                eh,
                src.format,
                spec,
            );
        }

        let mut jpeg = Vec::with_capacity((ew as usize * eh as usize) / 8);
        JpegEncoder::new(&mut jpeg, self.quality)
            .encode(&out_pixels, ew as u16, eh as u16, jpeg_ct)
            .map_err(|e| VayuError::Runtime(format!("jpeg encode failed: {e}")))?;

        self.prev_hashes = Some((encoded_size, src.format, hashes));
        self.last_sent_at = Some(Instant::now());

        Ok(Some(LiveFrame {
            logical_size: src.logical_size,
            encoded_size,
            origin: src.origin,
            scale_factor: src.scale_factor,
            dirty_count,
            forced: force,
            jpeg,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn synth_frame(w: u32, h: u32, format: PixelFormat) -> CapturedFrame {
        let bpp = format.bytes_per_pixel();
        let mut pixels = vec![0u8; (w * h) as usize * bpp];
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize * bpp;
                pixels[idx] = ((x * 3 + y) & 0xff) as u8;
                pixels[idx + 1] = ((x + y * 5) & 0xff) as u8;
                pixels[idx + 2] = ((x ^ y) & 0xff) as u8;
                if bpp == 4 {
                    pixels[idx + 3] = 255;
                }
            }
        }
        CapturedFrame {
            format,
            pixels,
            physical_size: (w, h),
            logical_size: (1536, 864),
            origin: (100, 50),
            scale_factor: 1.25,
        }
    }

    fn paint_rect(frame: &mut CapturedFrame, x0: u32, y0: u32, rw: u32, rh: u32, rgb: [u8; 3]) {
        let bpp = frame.format.bytes_per_pixel();
        let w = frame.width();
        let h = frame.height();
        for y in y0..(y0 + rh).min(h) {
            for x in x0..(x0 + rw).min(w) {
                let idx = (y * w + x) as usize * bpp;
                frame.pixels[idx] = rgb[0];
                frame.pixels[idx + 1] = rgb[1];
                frame.pixels[idx + 2] = rgb[2];
                if bpp == 4 {
                    frame.pixels[idx + 3] = 255;
                }
            }
        }
    }

    #[test]
    fn preserves_aspect_ratio_and_never_upscales() {
        assert_eq!(fit_within_max_edge(1920, 1080, 1024), (1024, 576));
        assert_eq!(fit_within_max_edge(2560, 1440, 1024), (1024, 576));
        assert_eq!(fit_within_max_edge(1080, 1920, 1024), (576, 1024));
        assert_eq!(fit_within_max_edge(800, 600, 1024), (800, 600));
        assert_eq!(fit_within_max_edge(1536, 864, 1024), (1024, 576));
    }

    #[test]
    fn maps_normalized_coords_to_logical_and_desktop() {
        let f = LiveFrame {
            logical_size: (1536, 864),
            encoded_size: (1024, 576),
            origin: (1920, 0),
            scale_factor: 1.25,
            dirty_count: 10,
            forced: true,
            jpeg: vec![],
        };
        let (lx, ly) = f.norm_to_logical(500.0, 250.0);
        assert_eq!((lx, ly), (768.0, 216.0));
        assert_eq!(f.norm_to_desktop_logical(500.0, 250.0), (2688.0, 216.0));
        let (nx, ny) = f.logical_to_norm(lx, ly);
        assert!((nx - 500.0).abs() < 0.01);
        assert!((ny - 250.0).abs() < 0.01);
    }

    #[test]
    fn maps_phys_bbox_center_dynamically_for_any_scale() {
        // scale 1.0 identity
        assert_eq!(phys_bbox_center_to_logical(100, 200, 80, 40, (1920, 1080), (1920, 1080), (0, 0)), (140, 220));
        // scale 1.25 (1920x1080 -> 1536x864)
        assert_eq!(phys_bbox_center_to_logical(100, 900, 100, 50, (1920, 1080), (1536, 864), (0, 0)), (120, 740));
        // scale 1.5 with multi-monitor origin
        assert_eq!(phys_bbox_center_to_logical(300, 150, 120, 60, (2880, 1620), (1920, 1080), (1536, 0)), (1776, 120));
    }

    #[test]
    fn crops_norm_rect_at_native_resolution_and_encodes_jpeg() {
        let src = synth_frame(200, 100, PixelFormat::Rgb8);
        let cropped = crop_norm_rect(&src, 200.0, 100.0, 600.0, 500.0).unwrap();
        assert_eq!(cropped.physical_size, (80, 40));
        let jpeg = encode_frame_jpeg(&cropped, 1024, 85).unwrap();
        assert_eq!(jpeg.encoded_size, (80, 40));
        assert!(jpeg.jpeg.starts_with(&[0xff, 0xd8]));
    }

    #[test]
    fn overlay_runs_after_tile_diff_so_identical_frames_stay_skipped() {
        let src = synth_frame(320, 180, PixelFormat::Rgb8);
        let mut enc = LiveFrameEncoder::new(320, 75, 16, 3);
        let first = enc.encode_with_overlay(&src, true, Some(&crate::GridOverlaySpec::FULL_SCREEN)).unwrap();
        assert!(first.is_some());
        let second = enc.encode_with_overlay(&src, false, Some(&crate::GridOverlaySpec::FULL_SCREEN)).unwrap();
        assert!(second.is_none(), "static overlay must not trigger false dirty frames");
    }

    #[test]
    fn skips_cursor_blink_honors_force_and_encodes_rgb8_and_rgba8() {
        for fmt in [PixelFormat::Rgb8, PixelFormat::Rgba8] {
            let mut enc = LiveFrameEncoder::default();
            let mut f = synth_frame(1920, 1080, fmt);

            let first = enc.encode_if_dirty(&f, false).unwrap().unwrap();
            assert_eq!(first.logical_size, (1536, 864));
            assert_eq!(first.origin, (100, 50));
            assert_eq!(first.scale_factor, 1.25);
            assert_eq!(first.encoded_size, (1024, 576));
            assert!(first.jpeg.starts_with(&[0xff, 0xd8, 0xff]));
            assert!(first.jpeg.ends_with(&[0xff, 0xd9]));

            assert!(enc.encode_if_dirty(&f, false).unwrap().is_none());

            paint_rect(&mut f, 40, 40, 8, 16, [255, 255, 255]);
            assert!(enc.encode_if_dirty(&f, false).unwrap().is_none());

            let forced = enc.encode_if_dirty(&f, true).unwrap().unwrap();
            assert!(forced.forced);

            paint_rect(&mut f, 300, 300, 240, 180, [20, 200, 120]);
            let changed = enc.encode_if_dirty(&f, false).unwrap().unwrap();
            assert!(!changed.forced);
            assert!(changed.dirty_count >= DEFAULT_MIN_DIRTY_TILES);
        }
    }

    #[test]
    fn assess_click_drift_allows_static_and_blocks_changed_target() {
        let mut enc = LiveFrameEncoder::default();
        let mut f = synth_frame(640, 360, PixelFormat::Rgba8);

        // No baseline -> stale so model must inspect fresh frame first.
        let d0 = enc.assess_click_drift(&f, (500.0, 500.0), 900).unwrap();
        assert!(d0.stale && !d0.has_baseline);

        let _ = enc.encode_if_dirty(&f, true).unwrap().unwrap();
        // Unchanged screen -> allowed immediately.
        let d1 = enc.assess_click_drift(&f, (500.0, 500.0), 900).unwrap();
        assert!(!d1.stale && d1.has_baseline && d1.local_dirty_pct == 0.0);

        // Mutate far corner slightly -> target at center remains safe.
        paint_rect(&mut f, 0, 0, 40, 40, [255, 0, 0]);
        let d2 = enc.assess_click_drift(&f, (500.0, 500.0), 900).unwrap();
        assert!(!d2.stale, "distant small change should not block click: {d2:?}");

        // Mutate directly under click target -> blocked as stale!
        paint_rect(&mut f, 290, 150, 80, 60, [0, 255, 128]);
        let d3 = enc.assess_click_drift(&f, (500.0, 500.0), 900).unwrap();
        assert!(d3.stale && d3.local_dirty_pct >= CLICK_LOCAL_DIRTY_THRESHOLD_PCT, "expected stale: {d3:?}");
    }

    #[test]
    fn rejects_invalid_dimensions_and_byte_length() {
        let mut enc = LiveFrameEncoder::default();
        let bad = CapturedFrame::rgba_identity(10, 10, vec![0; 10]);
        assert!(enc.encode_if_dirty(&bad, true).is_err());
        let mut ok = synth_frame(16, 16, PixelFormat::Rgb8);
        ok.logical_size = (0, 16);
        assert!(enc.encode_if_dirty(&ok, true).is_err());
    }

    #[test]
    fn bench_live_frame_pipeline_1080p_and_1440p() {
        for (fmt, label) in [(PixelFormat::Rgb8, "Rgb8"), (PixelFormat::Rgba8, "Rgba8")] {
            for (w, h) in [(1920u32, 1080u32), (2560u32, 1440u32)] {
                let mut enc = LiveFrameEncoder::default();
                let mut f = synth_frame(w, h, fmt);
                let _ = enc.encode_if_dirty(&f, true).unwrap();
                let runs = 10;
                let mut total_ms = 0.0f64;
                let mut bytes = 0usize;
                for i in 0..runs {
                    paint_rect(&mut f, (i * 40) % 600, 200, 120, 120, [(i * 23) as u8, 128, 220]);
                    let t0 = Instant::now();
                    let out = enc.encode_if_dirty(&f, false).unwrap().unwrap();
                    total_ms += t0.elapsed().as_secs_f64() * 1000.0;
                    bytes = out.jpeg.len();
                }
                println!(
                    "live_frame {label} {w}x{h} -> 1024x576 q={DEFAULT_JPEG_QUALITY}: avg={:.2}ms jpeg={bytes}B",
                    total_ms / runs as f64
                );
            }
        }
    }
}
