pub mod keybinds;
pub mod preferences;
pub mod preset_triggers;
pub mod presets;
pub mod screenshot;
mod storage;

pub use storage::{init as init_stores, Stores};
