pub mod ai;
pub mod db;
pub mod insights;
pub mod llm;
pub mod settings;
pub mod templates;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");
