pub mod dictionary;
pub mod keybinds;
pub mod ocr;
pub mod preferences;
pub mod presets;
pub mod screenshot;
pub mod screenshot_handoff;
mod storage;

pub use storage::{init as init_stores, Stores};
