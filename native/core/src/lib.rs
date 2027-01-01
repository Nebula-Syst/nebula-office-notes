//! What every Nebula Office Notes shares, whatever draws it: notebooks on
//! disk, formatted text and search.

pub mod assets;
pub mod colors;
pub mod crypto;
pub mod dates;
pub mod exchange;
pub mod grid;
pub mod icons;
pub mod html;
pub mod ink;
mod icons_data;
pub mod library;
pub mod look;
pub mod markdown;
pub mod math;
pub mod notes;
pub mod parts;
pub mod paste;
pub mod rich;
pub mod tags;
pub mod templates;

pub use nebula_storage::Storage;

/// Where to open the window, from `NOTES_AT=x,y`.
pub fn window_place() -> Option<(i32, i32)> {
    let at = std::env::var("NOTES_AT").ok()?;
    let (x, y) = at.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}
