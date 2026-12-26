//! Fast pure-Rust frame diffing, perceptual hashing, PNG coding, and grid/layout helpers.

pub mod adapters;
pub mod diff;
pub mod fusion;
pub mod layout;
pub mod ocr;

pub use adapters::{
    PerceptionAdapterInfo, build_oa_deep_args, find_vlm_gguf_pair, find_vlm_gguf_pair_in,
    observe_next_hint, parse_rapidocr_json, parse_vlm_elements_json, probe_perception_adapters,
    run_llama_mtmd_vlm, run_rapidocr_uv,
};

pub use diff::{
    TileRect, compute_dhash, decode_png, dirty_tiles, encode_png, hamming_distance, tile_hashes,
};
pub use layout::{UiElement, bounds_to_cell, cell_to_bounds, render_ascii_map, resolve_model_path};
pub use fusion::{
    is_ax_sparse, merge_ax_and_vision, parse_accessibility_payload, parse_android_bounds,
    parse_android_uiautomator_xml, parse_windows_uia_json,
};
pub use ocr::{GroundedElement, enrich_elements, parse_tesseract_tsv, run_tesseract_ocr};
