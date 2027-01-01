//! Equations, laid out as KaTeX does and drawn as pictures.

use std::cell::OnceCell;

use image::RgbaImage;
use katex_native::{katex, Color, Family, Item, Layout, PathCommand, FONTS};
use tiny_skia::{FillRule, Mask, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Transform};

thread_local! {
    static CONTEXT: OnceCell<katex::KatexContext> = const { OnceCell::new() };
}

fn context<T>(with: impl FnOnce(&katex::KatexContext) -> T) -> T {
    CONTEXT.with(|c| with(c.get_or_init(katex::KatexContext::default)))
}

pub struct Equation {
    pub image: RgbaImage,
    /// From its top, in pixels.
    pub baseline: f32,
}

struct Outline<'a>(&'a mut PathBuilder);

impl ttf_parser::OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn face(font: katex_native::Font) -> Option<ttf_parser::Face<'static>> {
    let near = |f: &&katex_native::FontFile| (f.font.family == font.family, f.font.bold == font.bold, f.font.italic == font.italic);
    let file = FONTS.iter().filter(|f| f.font.family == font.family || f.font.family == Family::Main).max_by_key(near)?;
    ttf_parser::Face::parse(file.data, 0).ok()
}

fn draw(layout: &Layout, into: &mut Pixmap, (left, base): (f32, f32), em: f32, color: [u8; 3]) {
    let paint = |own: &Option<Color>| {
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        match own {
            Some(c) => paint.set_color_rgba8(c.r, c.g, c.b, c.a),
            None => paint.set_color_rgba8(color[0], color[1], color[2], 255),
        }
        paint
    };
    let place = Transform::from_row(em, 0.0, 0.0, em, left, base);
    for item in &layout.items {
        match item {
            Item::Text { x, y, text, font, size, color } => {
                let Some(face) = face(*font) else { continue };
                let scale = *size as f32 / f32::from(face.units_per_em());
                let mut at = *x as f32;
                for glyph in text.chars().filter_map(|c| face.glyph_index(c)) {
                    let mut path = PathBuilder::new();
                    face.outline_glyph(glyph, &mut Outline(&mut path));
                    if let Some(path) = path.finish() {
                        let to = place.pre_concat(Transform::from_row(scale, 0.0, 0.0, -scale, at, *y as f32));
                        into.fill_path(&path, &paint(color), FillRule::Winding, to, None);
                    }
                    at += f32::from(face.glyph_hor_advance(glyph).unwrap_or(0)) * scale;
                }
            }
            Item::Rect { x, y, width, height, color } => {
                // Thinner than a pixel, a fraction's line would fade.
                let high = (*height as f32).max(1.0 / em);
                if let Some(rect) = Rect::from_xywh(*x as f32, *y as f32, *width as f32, high) {
                    into.fill_rect(rect, &paint(color), place, None);
                }
            }
            Item::Path { commands, clip, color } => {
                let mut path = PathBuilder::new();
                for command in commands {
                    match *command {
                        PathCommand::MoveTo(x, y) => path.move_to(x as f32, y as f32),
                        PathCommand::LineTo(x, y) => path.line_to(x as f32, y as f32),
                        PathCommand::CubicTo(a, b, c, d, x, y) => path.cubic_to(a as f32, b as f32, c as f32, d as f32, x as f32, y as f32),
                        PathCommand::Close => path.close(),
                    }
                }
                let Some(path) = path.finish() else { continue };
                let mask = Rect::from_xywh(clip.x as f32, clip.y as f32, clip.width as f32, clip.height as f32).and_then(|r| {
                    let mut mask = Mask::new(into.width(), into.height())?;
                    mask.fill_path(&PathBuilder::from_rect(r), FillRule::Winding, true, place);
                    Some(mask)
                });
                into.fill_path(&path, &paint(color), FillRule::Winding, place, mask.as_ref());
            }
            Item::Line { from, to, thickness, color } => {
                let mut path = PathBuilder::new();
                path.move_to(from.0 as f32, from.1 as f32);
                path.line_to(to.0 as f32, to.1 as f32);
                if let Some(path) = path.finish() {
                    into.stroke_path(&path, &paint(color), &tiny_skia::Stroke { width: *thickness as f32, ..Default::default() }, place, None);
                }
            }
            _ => {}
        }
    }
}

/// An equation with letters `em` pixels tall, or what is wrong with it.
pub fn picture(tex: &str, em: f32, color: [u8; 3]) -> Result<Equation, String> {
    let layout = context(|c| katex_native::layout(c, tex, false)).map_err(|err| err.to_string())?;
    // What leans may stick out a little.
    let pad = (em * 0.1).ceil();
    let side = |ems: f64| ((ems as f32 * em).ceil() + pad * 2.0).clamp(1.0, 8000.0) as u32;
    let base = (layout.height as f32 * em).ceil() + pad;
    let mut map = Pixmap::new(side(layout.width), side(layout.height + layout.depth) + 1).ok_or("It is too big.")?;
    draw(&layout, &mut map, (pad, base), em, color);
    let (w, h) = (map.width(), map.height());
    let straight = |p: &PremultipliedColorU8| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] };
    let image = RgbaImage::from_raw(w, h, map.pixels().iter().flat_map(straight).collect()).ok_or("It is too big.")?;
    Ok(Equation { image, baseline: base })
}

/// An equation for a web page, which browsers draw themselves.
pub fn mathml(tex: &str) -> String {
    let settings = katex::Settings::builder().output(katex::OutputFormat::Mathml).throw_on_error(false).build();
    context(|c| katex::render_to_string(c, tex, &settings)).unwrap_or_else(|_| crate::rich::escape(tex))
}

/// As the original offers them: what the button says, and what it writes.
pub const SNIPPETS: [(&str, &str); 20] = [
    ("Superscript", "x^{2}"),
    ("Subscript", "x_{i}"),
    ("Fraction", "\\frac{a}{b}"),
    ("Square root", "\\sqrt{x}"),
    ("Root", "\\sqrt[n]{x}"),
    ("Sum", "\\sum_{i=1}^{n}"),
    ("Integral", "\\int_{a}^{b}"),
    ("Limit", "\\lim_{x \\to \\infty}"),
    ("Matrix", "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}"),
    ("Alpha", "\\alpha"),
    ("Beta", "\\beta"),
    ("Pi", "\\pi"),
    ("Theta", "\\theta"),
    ("Infinity", "\\infty"),
    ("Plus or minus", "\\pm"),
    ("Not equal", "\\neq"),
    ("Less or equal", "\\leq"),
    ("Greater or equal", "\\geq"),
    ("Times", "\\times"),
    ("Arrow", "\\rightarrow"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_equations() {
        for (name, tex) in SNIPPETS {
            let eq = picture(tex, 20.0, [0, 0, 0]).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert!(eq.baseline > 0.0 && eq.baseline <= eq.image.height() as f32, "{name}");
            assert!(eq.image.pixels().any(|p| p[3] > 150), "{name} is empty");
            assert!(mathml(tex).contains("<math"), "{name}");
        }
        assert!(picture("\\frac{1}{", 20.0, [0, 0, 0]).is_err());
    }
}
