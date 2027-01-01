//! The colors of Nebula Office Notes (its tokens.css), light and dark.

use std::sync::atomic::{AtomicU8, Ordering};

use gpui::{rgb, rgba, Hsla, Window, WindowAppearance};

/// Letters of notes.
#[cfg(windows)]
pub const FONT: &str = "Segoe UI";
#[cfg(not(windows))]
pub const FONT: &str = ".SystemUIFont";
/// Letters of the app around them.
#[cfg(windows)]
pub const UI_FONT: &str = "Segoe UI Variable Text";
#[cfg(not(windows))]
pub const UI_FONT: &str = ".SystemUIFont";

/// What the person chose: 0 the system's, 1 light, 2 dark.
static CHOICE: AtomicU8 = AtomicU8::new(0);

pub fn choice() -> u8 {
    CHOICE.load(Ordering::Relaxed)
}

pub fn choose(choice: u8) {
    CHOICE.store(choice, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    /// Device pixels in each pixel.
    pub scale: f32,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub accent_soft: Hsla,
    pub chrome: Hsla,
    pub card: Hsla,
    pub rail: Hsla,
    pub pane: Hsla,
    pub paper: Hsla,
    pub input: Hsla,
    pub menu: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub selected: Hsla,
    pub selected_strong: Hsla,
    pub tip: Hsla,
    pub text: Hsla,
    pub text2: Hsla,
    pub text3: Hsla,
    pub disabled: Hsla,
    pub on_tip: Hsla,
    pub line: Hsla,
    pub line2: Hsla,
    pub line_strong: Hsla,
    pub card_line: Hsla,
    pub focus: Hsla,
    pub danger: Hsla,
    pub frame: Hsla,
    pub frame_bar: Hsla,
    pub meta: Hsla,
    pub title_line: Hsla,
    pub rule: Hsla,
    pub found: Hsla,
    pub note: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
    pub marker: Hsla,
    pub pressed: Hsla,
}

impl Theme {
    pub fn of(window: &Window) -> Self {
        let dark = match choice() {
            0 => matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
            n => n == 2,
        };
        let c = |light: u32, night: u32| -> Hsla { rgb(if dark { night } else { light }).into() };
        let t = |light: u32, night: u32| -> Hsla { rgba(if dark { night } else { light }).into() };
        Self {
            dark,
            scale: window.scale_factor(),
            accent: c(0x7a22c9, 0xc086e0),
            accent_text: c(0x7a22c9, 0xcf9de9),
            accent_soft: c(0xf1e8fc, 0x3a2a45),
            chrome: c(0xf5f5f5, 0x1f1f1f),
            card: c(0xfbfbfb, 0x2b2b2b),
            rail: c(0xf3f3f3, 0x232323),
            pane: c(0xf9f9f9, 0x262626),
            paper: c(0xffffff, 0x1e1e1e),
            input: c(0xffffff, 0x1f1f1f),
            menu: c(0xffffff, 0x2d2d2d),
            hover: t(0x0000000d, 0xffffff0f),
            active: t(0x00000017, 0xffffff1a),
            selected: c(0xe1e1e1, 0x3a3a3a),
            selected_strong: c(0xd2d2d2, 0x444444),
            tip: c(0x2b2b2b, 0xf0f0f0),
            text: c(0x242424, 0xececec),
            text2: c(0x4c4c4c, 0xc8c8c8),
            text3: c(0x6e6e6e, 0xa3a3a3),
            disabled: c(0xa6a6a6, 0x6b6b6b),
            on_tip: c(0xf5f5f5, 0x1f1f1f),
            line: c(0xe1e1e1, 0x3a3a3a),
            line2: c(0xececec, 0x333333),
            line_strong: c(0xc8c8c8, 0x4f4f4f),
            card_line: c(0xe5e5e5, 0x383838),
            focus: c(0x2b6fd6, 0x6ea4ef),
            danger: c(0xc42b1c, 0xff8a7f),
            frame: c(0xc6c6c6, 0x555555),
            frame_bar: c(0xededed, 0x3a3a3a),
            meta: c(0x6e6e6e, 0xa3a3a3),
            title_line: c(0xa0a0a0, 0x6b6b6b),
            rule: c(0xc5d9ee, 0x2f4256),
            found: c(0xffe36e, 0x7a6400),
            note: c(0x1b1b1b, 0xe8e8e8),
            link: c(0x1a5fb4, 0x7fb2f0),
            selection: t(0x2b6fd644, 0x6ea4ef55),
            marker: t(0xffe500aa, 0xffe58a55),
            pressed: t(0x007aff24, 0x0a84ff33),
        }
    }
}
