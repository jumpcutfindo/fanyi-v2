pub mod preferences;
pub mod presets;
pub mod screenshot;
mod storage;

pub use storage::{init as init_stores, Stores};
