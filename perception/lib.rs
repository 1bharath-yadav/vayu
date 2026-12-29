//! Fast pure-Rust frame diffing, perceptual hashing, PNG coding, and grid/layout helpers.

pub mod adapters;
pub mod diff;
pub mod fusion;
pub mod grid_overlay;
pub mod layout;
pub mod live_frame;
pub mod ocr;

pub use adapters::{
    PerceptionAdapterInfo, find_vlm_gguf_pair, find_vlm_gguf_pair_in, observe_next_hint,
    parse_rapidocr_json, parse_vlm_elements_json, probe_perception_adapters, run_llama_mtmd_vlm,
    run_rapidocr_uv,
};

pub use diff::{
    ScrollVerify, TileRect, compute_dhash, decode_png, dirty_bbox, dirty_tiles, encode_png,
    hamming_distance, is_settled, tile_hashes, verify_scroll_shift,
};
pub use layout::{UiElement, bounds_to_cell, cell_to_bounds, render_ascii_map, resolve_model_path};
pub use live_frame::{
    DEFAULT_JPEG_QUALITY, DEFAULT_MAX_FRAME_EDGE, DEFAULT_MIN_DIRTY_TILES, DEFAULT_TILE_SIZE,
    LiveFrame, LiveFrameEncoder, crop_norm_rect, encode_frame_jpeg, encode_frame_jpeg_with_overlay,
    fit_within_max_edge, logical_to_norm, norm_to_logical, phys_bbox_center_to_logical,
};
pub use fusion::{
    is_ax_sparse, merge_ax_and_vision, parse_accessibility_payload, parse_android_bounds,
    parse_android_uiautomator_xml, parse_windows_uia_json,
};
pub use grid_overlay::{GridOverlaySpec, draw_coordinate_grid, pick_grid_step};
pub use ocr::{GroundedElement, enrich_elements, parse_tesseract_tsv, run_tesseract_ocr};
