//! The journal itself: applying changes and drawing pages. No files and no network, so the
//! same code runs in the build and, as WebAssembly, in the owner's browser.

mod cuisines;
mod ops;
mod render;
mod save;
#[cfg(target_arch = "wasm32")]
mod wasm;

use domain::{Dataset, Uuid, validate};
use serde::Serialize;

pub use render::{Ctx, pages};
pub use save::save;

pub type Result<T> = std::result::Result<T, String>;

pub fn check(data: &Dataset) -> Result<()> {
    let errors = validate(data);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// The exact text stored in `data/`.
pub fn to_json<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string_pretty(value)
        .map(|text| text + "\n")
        .map_err(|e| e.to_string())
}

/// Short content hash for file names and versions.
pub fn hash(bytes: &[u8]) -> String {
    let id = Uuid::new_v5(&Uuid::NAMESPACE_URL, bytes);
    id.simple().to_string()[..10].to_string()
}
