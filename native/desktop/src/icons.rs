//! Icons, drawn once for each size and color.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{img, prelude::*, px, App, Hsla, ImageSource, RenderImage, Rgba, Styled};

use crate::theme::Theme;
use notes_core::icons;

thread_local! {
    static DRAWN: RefCell<HashMap<String, Option<Arc<RenderImage>>>> = RefCell::default();
}

fn hex(color: Hsla) -> String {
    let c = Rgba::from(color);
    let byte = |v: f32| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
}

fn drawn(key: String, theme: &Theme, cx: &App, svg: impl FnOnce() -> Option<String>) -> Option<Arc<RenderImage>> {
    DRAWN.with_borrow_mut(|all| all.entry(key).or_insert_with(|| cx.svg_renderer().render_single_frame(svg()?.as_bytes(), theme.scale).ok()).clone())
}

/// A one-color icon as a picture.
pub fn line(name: &str, size: f32, stroke: f32, color: Hsla, theme: &Theme, cx: &App) -> Option<Arc<RenderImage>> {
    let color = hex(color);
    drawn(format!("{name} {size} {stroke} {color} {}", theme.scale), theme, cx, || icons::line(name, size, stroke, &color))
}

fn shown(picture: Option<Arc<RenderImage>>, size: f32) -> gpui::Div {
    gpui::div().flex_none().size(px(size)).children(picture.map(|p| img(ImageSource::Render(p)).size(px(size))))
}

/// An arrow, a cross or an icon of the navigation.
pub fn glyph(name: &str, size: f32, color: Hsla, theme: &Theme, cx: &App) -> gpui::Div {
    shown(line(name, size, 1.75, color, theme, cx), size)
}

/// The icon of a command, in its own colors.
pub fn command(name: &str, size: f32, faded: bool, under: Hsla, theme: &Theme, cx: &App) -> gpui::Div {
    pen(name, "#1f1f1f", size, faded, under, theme, cx)
}

pub fn pen(name: &str, ink: &str, size: f32, faded: bool, under: Hsla, theme: &Theme, cx: &App) -> gpui::Div {
    let under = hex(under);
    let key = format!("{name} {ink} {size} {faded} {under} {} {}", theme.dark, theme.scale);
    shown(drawn(key, theme, cx, || icons::command(name, size, theme.dark, faded, &under, ink)), size)
}

pub fn logo(size: f32, theme: &Theme, cx: &App) -> gpui::Div {
    let svg = || Some(icons::LOGO.replacen("<svg ", &format!("<svg width=\"{size}\" height=\"{size}\" "), 1));
    shown(drawn(format!("logo {size} {}", theme.scale), theme, cx, svg), size)
}
