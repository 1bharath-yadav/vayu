//! Fast pure-Rust frame diffing, perceptual hashing, PNG coding, and grid/layout helpers.

pub mod diff;
pub mod layout;
pub mod ocr;

pub use diff::{
    TileRect, compute_dhash, decode_png, dirty_tiles, encode_png, hamming_distance, tile_hashes,
};
pub use layout::{UiElement, bounds_to_cell, cell_to_bounds, render_ascii_map, resolve_model_path};
pub use ocr::{GroundedElement, enrich_elements, parse_tesseract_tsv, run_tesseract_ocr};
