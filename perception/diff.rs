//! Pure-Rust RGBA frame diffing (FNV-1a tile hashes), 9x8 dHash, and PNG encode/decode.

use std::collections::HashMap;
use std::io::Cursor;

use png::{BitDepth, ColorType, Decoder, Encoder, Transformations};
use serde::{Deserialize, Serialize};
use vayu_core::{CapturedFrame, PixelFormat, Result, VayuError};

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TileRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

fn expected_len(frame: &CapturedFrame) -> Result<usize> {
    frame
        .expected_len()
        .ok_or_else(|| VayuError::InvalidArgs("frame dimensions overflow buffer size".into()))
}

#[inline]
fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Compute FNV-1a 64-bit hashes for each `tile x tile` region (stride-aware `Rgb8` / `Rgba8`).
pub fn tile_hashes(frame: &CapturedFrame, tile: u32) -> Vec<(TileRect, u64)> {
    let fw = frame.width();
    let fh = frame.height();
    if tile == 0 || fw == 0 || fh == 0 {
        return Vec::new();
    }
    let Ok(expected) = expected_len(frame) else {
        return Vec::new();
    };
    if frame.pixels.len() < expected {
        return Vec::new();
    }

    let bpp = frame.format.bytes_per_pixel();
    let stride = (fw as usize) * bpp;
    let tiles_x = fw.div_ceil(tile) as usize;
    let tiles_y = fh.div_ceil(tile) as usize;
    let mut out = Vec::with_capacity(tiles_x.saturating_mul(tiles_y));

    let mut ty = 0u32;
    while ty < fh {
        let th = (fh - ty).min(tile);
        let mut tx = 0u32;
        while tx < fw {
            let tw = (fw - tx).min(tile);
            let mut hash = FNV_OFFSET_BASIS;
            let row_bytes = (tw as usize) * bpp;
            let x_byte = (tx as usize) * bpp;
            for row in 0..th {
                let start = ((ty + row) as usize) * stride + x_byte;
                if let Some(slice) = frame.pixels.get(start..start + row_bytes) {
                    hash = fnv1a_update(hash, slice);
                }
            }
            out.push((TileRect { x: tx, y: ty, w: tw, h: th }, hash));
            tx = tx.saturating_add(tile);
        }
        ty = ty.saturating_add(tile);
    }
    out
}

/// Return tiles present in `curr` whose hash differs from `prev` (or whose rect is new).
pub fn dirty_tiles(prev: &[(TileRect, u64)], curr: &[(TileRect, u64)]) -> Vec<TileRect> {
    if prev.len() == curr.len() && prev.iter().zip(curr.iter()).all(|((pr, _), (cr, _))| pr == cr) {
        return prev
            .iter()
            .zip(curr.iter())
            .filter_map(|((_, ph), (cr, ch))| if ph != ch { Some(*cr) } else { None })
            .collect();
    }

    let prev_map: HashMap<TileRect, u64> = prev.iter().copied().collect();
    curr.iter()
        .filter_map(|(rect, hash)| match prev_map.get(rect) {
            Some(old) if old == hash => None,
            _ => Some(*rect),
        })
        .collect()
}

/// Compute the minimal enclosing `TileRect` covering dirty tiles, optionally intersected with `clip`.
/// Pure Rust and cross-platform; returns `None` for empty diffs, zero-area clips/tiles, or no overlap.
pub fn dirty_bbox(
    prev: &[(TileRect, u64)],
    curr: &[(TileRect, u64)],
    clip: Option<TileRect>,
) -> Option<TileRect> {
    if let Some(c) = clip
        && (c.w == 0 || c.h == 0)
    {
        return None;
    }
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;

    for tile in dirty_tiles(prev, curr) {
        if tile.w == 0 || tile.h == 0 {
            continue;
        }
        let (tx0, ty0) = (tile.x, tile.y);
        let (tx1, ty1) = (tile.x.saturating_add(tile.w), tile.y.saturating_add(tile.h));
        let (x0, y0, x1, y1) = if let Some(c) = clip {
            let cx1 = c.x.saturating_add(c.w);
            let cy1 = c.y.saturating_add(c.h);
            let ix0 = tx0.max(c.x);
            let iy0 = ty0.max(c.y);
            let ix1 = tx1.min(cx1);
            let iy1 = ty1.min(cy1);
            if ix1 <= ix0 || iy1 <= iy0 {
                continue;
            }
            (ix0, iy0, ix1, iy1)
        } else {
            (tx0, ty0, tx1, ty1)
        };
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
        found = true;
    }

    found.then_some(TileRect {
        x: min_x,
        y: min_y,
        w: max_x.saturating_sub(min_x),
        h: max_y.saturating_sub(min_y),
    })
}

/// Return true when at most `max_dirty_tiles` changed between `prev` and `curr`.
pub fn is_settled(prev: &[(TileRect, u64)], curr: &[(TileRect, u64)], max_dirty_tiles: usize) -> bool {
    dirty_tiles(prev, curr).len() <= max_dirty_tiles
}

/// Compute a 64-bit 9x8 grayscale horizontal difference hash (dHash, stride-aware `Rgb8` / `Rgba8`).
pub fn compute_dhash(frame: &CapturedFrame) -> u64 {
    let fw = frame.width();
    let fh = frame.height();
    if fw == 0 || fh == 0 {
        return 0;
    }
    let Ok(expected) = expected_len(frame) else {
        return 0;
    };
    if frame.pixels.len() < expected {
        return 0;
    }

    let bpp = frame.format.bytes_per_pixel();
    let w = fw as usize;
    let h = fh as usize;
    let mut grid = [[0u32; 9]; 8];

    for (gy, row) in grid.iter_mut().enumerate() {
        let y0 = (gy * h) / 8;
        let y1 = (((gy + 1) * h) / 8).max(y0 + 1).min(h);
        for (gx, cell) in row.iter_mut().enumerate() {
            let x0 = (gx * w) / 9;
            let x1 = (((gx + 1) * w) / 9).max(x0 + 1).min(w);
            let mut sum = 0u64;
            let mut count = 0u64;
            for y in y0..y1 {
                let row_off = y * w * bpp;
                for x in x0..x1 {
                    let i = row_off + x * bpp;
                    let r = frame.pixels[i] as u64;
                    let g = frame.pixels[i + 1] as u64;
                    let b = frame.pixels[i + 2] as u64;
                    sum += (77 * r + 150 * g + 29 * b) >> 8;
                    count += 1;
                }
            }
            *cell = if count > 0 { (sum / count) as u32 } else { 0 };
        }
    }

    let mut hash = 0u64;
    for (gy, row) in grid.iter().enumerate() {
        for gx in 0..8 {
            if row[gx] > row[gx + 1] {
                hash |= 1u64 << (gy * 8 + gx);
            }
        }
    }
    hash
}

/// Bitwise Hamming distance between two hashes.
#[inline]
pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Encode an `Rgb8` or `Rgba8` `CapturedFrame` into PNG bytes.
pub fn encode_png(frame: &CapturedFrame) -> Result<Vec<u8>> {
    let fw = frame.width();
    let fh = frame.height();
    if fw == 0 || fh == 0 {
        return Err(VayuError::InvalidArgs("frame width and height must be > 0".into()));
    }
    let expected = expected_len(frame)?;
    if frame.pixels.len() != expected {
        return Err(VayuError::InvalidArgs(format!(
            "frame pixel buffer length {} does not match {}x{}x{} ({})",
            frame.pixels.len(),
            fw,
            fh,
            frame.format.bytes_per_pixel(),
            expected
        )));
    }

    let mut buf = Vec::new();
    let mut encoder = Encoder::new(&mut buf, fw, fh);
    let ct = match frame.format {
        PixelFormat::Rgb8 => ColorType::Rgb,
        PixelFormat::Rgba8 => ColorType::Rgba,
    };
    encoder.set_color(ct);
    encoder.set_depth(BitDepth::Eight);
    encoder.set_compression(png::Compression::NoCompression);
    let mut writer = encoder
        .write_header()
        .map_err(|e| VayuError::Runtime(format!("png header write failed: {e}")))?;
    writer
        .write_image_data(&frame.pixels)
        .map_err(|e| VayuError::Runtime(format!("png encode failed: {e}")))?;
    drop(writer);
    Ok(buf)
}

/// Decode PNG bytes into an `Rgba8` `CapturedFrame`.
pub fn decode_png(bytes: &[u8]) -> Result<CapturedFrame> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| VayuError::Runtime(format!("png decode header failed: {e}")))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| VayuError::Runtime("png output buffer size overflow".into()))?;
    let mut raw = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut raw)
        .map_err(|e| VayuError::Runtime(format!("png decode frame failed: {e}")))?;
    let data = &raw[..info.buffer_size()];

    let pixels = match info.color_type {
        ColorType::Rgba => data.to_vec(),
        ColorType::Rgb => data
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        ColorType::GrayscaleAlpha => data
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        other => {
            return Err(VayuError::Runtime(format!(
                "unsupported decoded png color type: {other:?}"
            )));
        }
    };

    Ok(CapturedFrame::rgba_identity(info.width, info.height, pixels))
}

/// Result of direction-verified 1D row-projection scroll detection (OpenSky `bench:scroll` style).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollVerify {
    pub confirmed: bool,
    pub shift_px: i32,
    pub ncc: f32,
    pub changed_fraction: f32,
    pub reason: &'static str,
}

/// Verify that content inside `prev_luma`/`next_luma` (grayscale `width x height`) genuinely
/// scrolled in `expected_dy_sign` (`< 0` = wheel down / content moves up; `> 0` = wheel up / content moves down).
/// Crops top 12% and bottom 10% to ignore sticky headers, tab strips, and carets; rejects uniform pages,
/// dimming/flashes, small blinking carets, and opposite-direction shifts.
pub fn verify_scroll_shift(
    prev_luma: &[u8],
    next_luma: &[u8],
    width: usize,
    height: usize,
    expected_dy_sign: i32,
    max_shift: usize,
) -> ScrollVerify {
    let fail = |reason: &'static str, shift_px: i32, ncc: f32, changed_fraction: f32| ScrollVerify {
        confirmed: false,
        shift_px,
        ncc,
        changed_fraction,
        reason,
    };
    let Some(expected_len) = width.checked_mul(height) else {
        return fail("invalid_frame", 0, 0.0, 0.0);
    };
    if width == 0 || height < 24 || prev_luma.len() < expected_len || next_luma.len() < expected_len {
        return fail("invalid_frame", 0, 0.0, 0.0);
    }
    let y0 = (height * 12) / 100;
    let y1 = height - (height * 10) / 100;
    let crop_h = y1.saturating_sub(y0);
    if crop_h < 16 {
        return fail("crop_too_small", 0, 0.0, 0.0);
    }
    let mut r_prev = vec![0.0_f64; crop_h];
    let mut r_next = vec![0.0_f64; crop_h];
    let mut changed_px = 0usize;
    let inv_w = 1.0 / width as f64;
    for row in 0..crop_h {
        let base = (y0 + row) * width;
        let (mut sp, mut sn) = (0u64, 0u64);
        for x in 0..width {
            let p = prev_luma[base + x];
            let n = next_luma[base + x];
            sp += u64::from(p);
            sn += u64::from(n);
            if p.abs_diff(n) >= 6 {
                changed_px += 1;
            }
        }
        r_prev[row] = sp as f64 * inv_w;
        r_next[row] = sn as f64 * inv_w;
    }
    let changed_frac = (changed_px as f32) / (width * crop_h) as f32;
    if changed_frac < 0.15 {
        return fail("insufficient_change", 0, 0.0, changed_frac);
    }
    let std_of = |v: &[f64]| {
        let m = v.iter().sum::<f64>() / v.len() as f64;
        (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / v.len() as f64).sqrt()
    };
    if std_of(&r_prev) < 1.5 || std_of(&r_next) < 1.5 {
        return fail("uniform_content", 0, 0.0, changed_frac);
    }
    let min_shift = 4isize;
    let lim = (max_shift.min(crop_h / 2)) as isize;
    if lim < min_shift {
        return fail("crop_too_small", 0, 0.0, changed_frac);
    }
    let corr_at = |shift: isize| -> Option<f64> {
        let y_start = (-shift).max(0) as usize;
        let y_end = (crop_h as isize - shift).min(crop_h as isize) as usize;
        if y_end <= y_start + 8 {
            return None;
        }
        let (mut sum_a, mut sum_b, mut n) = (0.0_f64, 0.0_f64, 0usize);
        for y in y_start..y_end {
            sum_a += r_prev[(y as isize + shift) as usize];
            sum_b += r_next[y];
            n += 1;
        }
        let ma = sum_a / n as f64;
        let mb = sum_b / n as f64;
        let (mut num, mut da, mut db) = (0.0_f64, 0.0_f64, 0.0_f64);
        for y in y_start..y_end {
            let a = r_prev[(y as isize + shift) as usize] - ma;
            let b = r_next[y] - mb;
            num += a * b;
            da += a * a;
            db += b * b;
        }
        let denom = (da * db).sqrt();
        (denom >= 1e-6).then_some(num / denom)
    };
    let ncc_zero = corr_at(0).unwrap_or(0.0);
    let mut best_shift = 0isize;
    let mut best_ncc = f64::NEG_INFINITY;
    for shift in -lim..=lim {
        if shift.abs() < min_shift {
            continue;
        }
        if let Some(ncc) = corr_at(shift)
            && ncc > best_ncc
        {
            best_ncc = ncc;
            best_shift = shift;
        }
    }
    let ncc_f = if best_ncc.is_finite() { best_ncc as f32 } else { 0.0 };
    // Reject static or repeating-row pages that merely dimmed/flashed without actually scrolling.
    if best_ncc <= ncc_zero + 0.02 {
        return fail("static_or_dimmed", 0, ncc_f, changed_frac);
    }
    if ncc_f < 0.88 {
        return fail("low_correlation", best_shift as i32, ncc_f, changed_frac);
    }
    let dir_ok = if expected_dy_sign < 0 {
        best_shift > 0
    } else if expected_dy_sign > 0 {
        best_shift < 0
    } else {
        best_shift != 0
    };
    if !dir_ok {
        return fail("wrong_direction", best_shift as i32, ncc_f, changed_frac);
    }
    ScrollVerify {
        confirmed: true,
        shift_px: best_shift as i32,
        ncc: ncc_f,
        changed_fraction: changed_frac,
        reason: "ok",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_frame(width: u32, height: u32, rgba: [u8; 4]) -> CapturedFrame {
        let count = (width as usize) * (height as usize);
        let mut pixels = Vec::with_capacity(count * 4);
        for _ in 0..count {
            pixels.extend_from_slice(&rgba);
        }
        CapturedFrame::rgba_identity(width, height, pixels)
    }

    fn gradient_frame(width: u32, height: u32) -> CapturedFrame {
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for y in 0..height {
            for x in 0..width {
                let v = (((x * 255) / width.max(1)) as u8).saturating_sub(((y * 16) / height.max(1)) as u8);
                pixels.extend_from_slice(&[v, v, v, 255]);
            }
        }
        CapturedFrame::rgba_identity(width, height, pixels)
    }

    #[test]
    fn identical_and_changed_tile_diff() {
        let a = solid_frame(8, 8, [10, 20, 30, 255]);
        let mut b = a.clone();
        let ha = tile_hashes(&a, 4);
        assert_eq!(ha.len(), 4);
        assert!(dirty_tiles(&ha, &ha).is_empty());

        // Mutate one pixel in bottom-right tile (4,4).
        let idx = ((5 * 8) + 6) * 4;
        b.pixels[idx] = 250;
        let hb = tile_hashes(&b, 4);
        let changed = dirty_tiles(&ha, &hb);
        assert_eq!(changed, vec![TileRect { x: 4, y: 4, w: 4, h: 4 }]);
    }

    #[test]
    fn partial_edge_tiles_and_guards() {
        let f = solid_frame(10, 7, [1, 2, 3, 255]);
        let tiles = tile_hashes(&f, 4);
        assert_eq!(tiles.len(), 6);
        assert_eq!(tiles[2].0, TileRect { x: 8, y: 0, w: 2, h: 4 });
        assert_eq!(tiles[5].0, TileRect { x: 8, y: 4, w: 2, h: 3 });

        assert!(tile_hashes(&f, 0).is_empty());
        let short = CapturedFrame::rgba_identity(4, 4, vec![0; 10]);
        assert!(tile_hashes(&short, 2).is_empty());
        assert_eq!(compute_dhash(&short), 0);
    }

    #[test]
    fn dirty_tiles_handles_resized_layout() {
        let prev = tile_hashes(&solid_frame(4, 4, [0, 0, 0, 255]), 4);
        let curr = tile_hashes(&solid_frame(8, 4, [0, 0, 0, 255]), 4);
        let changed = dirty_tiles(&prev, &curr);
        assert_eq!(changed, vec![TileRect { x: 4, y: 0, w: 4, h: 4 }]);
    }

    #[test]
    fn dhash_stability_and_hamming() {
        let g = gradient_frame(36, 16);
        let h1 = compute_dhash(&g);
        let h2 = compute_dhash(&g);
        assert_eq!(h1, h2);
        assert_eq!(hamming_distance(h1, h2), 0);

        // Inverted horizontal gradient should differ across nearly all 64 bits.
        let mut rev = g.clone();
        for y in 0..g.height() as usize {
            for x in 0..g.width() as usize {
                let src = (y * g.width() as usize + (g.width() as usize - 1 - x)) * 4;
                let dst = (y * g.width() as usize + x) * 4;
                rev.pixels[dst..dst + 4].copy_from_slice(&g.pixels[src..src + 4]);
            }
        }
        let hr = compute_dhash(&rev);
        assert!(hamming_distance(h1, hr) >= 56);
    }

    #[test]
    fn rgb8_dhash_tile_diff_and_png_roundtrip() {
        let rgba = gradient_frame(36, 16);
        let rgb_px: Vec<u8> = rgba.pixels.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        let rgb = CapturedFrame::rgb(36, 16, rgb_px, (36, 16), (0, 0), 1.0);
        assert_eq!(compute_dhash(&rgb), compute_dhash(&rgba));

        let ha = tile_hashes(&rgb, 8);
        let mut rgb2 = rgb.clone();
        rgb2.pixels[0] ^= 0xff;
        let hb = tile_hashes(&rgb2, 8);
        assert_eq!(dirty_tiles(&ha, &hb), vec![TileRect { x: 0, y: 0, w: 8, h: 8 }]);

        let png = encode_png(&rgb).unwrap();
        let dec = decode_png(&png).unwrap();
        assert_eq!(dec.physical_size, rgb.physical_size);
        assert_eq!(dec.pixels, rgba.pixels);
    }

    #[test]
    fn png_roundtrip_and_invalid_bytes() {
        let frame = gradient_frame(11, 9);
        let bytes = encode_png(&frame).expect("encode_png failed");
        let decoded = decode_png(&bytes).expect("decode_png failed");
        assert_eq!(decoded.width(), frame.width());
        assert_eq!(decoded.height(), frame.height());
        assert_eq!(decoded.pixels, frame.pixels);

        assert!(decode_png(b"not a png").is_err());
        let bad = CapturedFrame::rgba_identity(2, 2, vec![0; 4]);
        assert!(encode_png(&bad).is_err());
    }

    #[test]
    fn dirty_bbox_and_is_settled_handle_clip_zero_area_and_boundaries() {
        let t0 = TileRect { x: 0, y: 0, w: 16, h: 16 };
        let t1 = TileRect { x: 32, y: 16, w: 16, h: 16 };
        let prev = vec![(t0, 1u64), (t1, 2u64)];
        let curr = vec![(t0, 9u64), (t1, 8u64)];

        assert_eq!(dirty_bbox(&prev, &prev, None), None);
        assert_eq!(dirty_bbox(&prev, &curr, None), Some(TileRect { x: 0, y: 0, w: 48, h: 32 }));
        assert_eq!(
            dirty_bbox(&prev, &curr, Some(TileRect { x: 8, y: 8, w: 12, h: 12 })),
            Some(TileRect { x: 8, y: 8, w: 8, h: 8 })
        );
        assert_eq!(
            dirty_bbox(&prev, &curr, Some(TileRect { x: 100, y: 100, w: 20, h: 20 })),
            None
        );
        assert_eq!(
            dirty_bbox(&prev, &curr, Some(TileRect { x: 0, y: 0, w: 0, h: 10 })),
            None
        );
        assert_eq!(
            dirty_bbox(
                &[(TileRect { x: 0, y: 0, w: 8, h: 8 }, 1)],
                &[(TileRect { x: 20, y: 20, w: 8, h: 8 }, 2)],
                Some(TileRect { x: 0, y: 0, w: 10, h: 10 }),
            ),
            None
        );
        assert!(is_settled(&prev, &curr, 2));
        assert!(!is_settled(&prev, &curr, 1));
    }

    #[test]
    fn verify_scroll_shift_confirms_direction_and_rejects_false_positives() {
        let (w, h) = (32usize, 100usize);
        let make_page = |offset: isize| -> Vec<u8> {
            let mut buf = vec![0u8; w * h];
            for y in 0..h {
                let sy = (y as isize + offset).max(0) as f64;
                let row = (128.0 + 90.0 * (sy * 0.21).sin() + 30.0 * (sy * 0.07).cos()).clamp(0.0, 255.0) as u8;
                for x in 0..w {
                    buf[y * w + x] = row;
                }
            }
            buf
        };
        let p0 = make_page(0);
        let p_down = make_page(12);
        let ok = verify_scroll_shift(&p0, &p_down, w, h, -1, 30);
        assert!(ok.confirmed, "expected scroll down confirm, got {ok:?}");
        assert!((ok.shift_px - 12).abs() <= 1);
        assert!(ok.ncc >= 0.95);

        let wrong = verify_scroll_shift(&p0, &p_down, w, h, 1, 30);
        assert!(!wrong.confirmed);
        assert_eq!(wrong.reason, "wrong_direction");

        let dimmed: Vec<u8> = p0.iter().map(|v| v / 2).collect();
        let dim_res = verify_scroll_shift(&p0, &dimmed, w, h, -1, 30);
        assert!(!dim_res.confirmed);
        assert_eq!(dim_res.reason, "static_or_dimmed");

        let mut caret = p0.clone();
        for i in 0..20 {
            caret[w * 40 + i] = 255;
        }
        assert!(!verify_scroll_shift(&p0, &caret, w, h, -1, 30).confirmed);

        let flat = vec![200u8; w * h];
        assert!(!verify_scroll_shift(&flat, &flat, w, h, -1, 30).confirmed);
    }
}
