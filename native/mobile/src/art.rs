//! Icons as Slint's pictures, made once for each size and color.

use std::cell::RefCell;
use std::collections::HashMap;

use notes_core::icons;
use slint::{Color, Image};

thread_local! {
    static DRAWN: RefCell<HashMap<String, Image>> = RefCell::default();
}

fn drawn(key: String, svg: impl FnOnce() -> Option<String>) -> Image {
    DRAWN.with_borrow_mut(|all| all.entry(key).or_insert_with(|| svg().and_then(|svg| Image::load_from_svg_data(svg.as_bytes()).ok()).unwrap_or_default()).clone())
}

/// A one-color icon.
pub fn line(name: &str, stroke: f32, color: &str) -> Image {
    drawn(format!("{name} {stroke} {color}"), || icons::line(name, 24.0, stroke, color))
}

/// The icon of a command, in its own colors.
pub fn command(name: &str, dark: bool, faded: bool) -> Image {
    pen(name, "#1f1f1f", dark, faded)
}

pub fn pen(name: &str, ink: &str, dark: bool, faded: bool) -> Image {
    drawn(format!("{name} {ink} {dark} {faded}"), || icons::command(name, 20.0, dark, faded, if dark { "#2b2b2b" } else { "#fbfbfb" }, ink))
}

/// `#rrggbb`, or nothing at all.
pub fn color(hex: &str) -> Color {
    hex.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok()).map_or(Color::default(), |n| Color::from_argb_encoded(n | 0xff00_0000))
}
