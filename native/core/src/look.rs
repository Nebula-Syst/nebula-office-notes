//! How formatted text looks, apart from who draws it.

use crate::parts::css;
use crate::rich::{name, Mark, Para, Rich};

/// Letters of a note, 11 points.
pub const BODY: f32 = 44.0 / 3.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A paragraph, as the original's page.css draws it.
pub struct Look {
    pub size: f32,
    pub italic: bool,
    pub light: bool,
    /// A heading of a table.
    pub bold: bool,
    pub indent: f32,
    /// Height of a row, in letter sizes.
    pub row: f32,
    pub above: f32,
    pub below: f32,
    /// On light paper and on dark paper.
    pub color: Option<[&'static str; 2]>,
    pub quote: bool,
    pub align: Align,
}

impl Look {
    pub fn of(para: &Para, size: f32) -> Self {
        let mut look = Self { size, italic: false, light: false, bold: false, indent: 0.0, row: 1.38, above: 0.0, below: 0.0, color: None, quote: false, align: Align::Left };
        for block in &para.blocks {
            let tag = &block.tag;
            let heading = match name(tag) {
                "h1" => Some((16.0, ["#1e4e8c", "#8fbaf0"])),
                "h2" => Some((13.5, ["#2e75b6", "#8fbaf0"])),
                "h3" | "h4" => Some((12.0, ["#2e75b6", "#8fbaf0"])),
                "h5" | "h6" => Some((11.0, ["#3b6e2f", "#9fd18f"])),
                _ => None,
            };
            if let Some((points, color)) = heading {
                look.size = points * 4.0 / 3.0;
                look.italic |= matches!(name(tag), "h4" | "h6");
                (look.row, look.above, look.below) = (1.25, look.size * 0.2, look.size * 0.1);
                look.color = Some(color);
            }
            match name(tag) {
                "ul" | "ol" => look.indent += size * 1.6,
                "th" => look.bold = true,
                "blockquote" => {
                    look.indent += 13.0;
                    (look.italic, look.quote, look.color) = (true, true, Some(["#595959", "#c4c4c4"]));
                }
                "p" if tag.contains("nt-pagetitle") => (look.size, look.light) = (80.0 / 3.0, true),
                "p" if tag.contains("nt-cite") => (look.size, look.color) = (12.0, Some(["#595959", "#b3b3b3"])),
                _ => {}
            }
            look.indent += css(tag, "margin-left").and_then(|m| m.trim_end_matches("px").parse::<f32>().ok()).unwrap_or_default().max(0.0);
            match css(tag, "text-align").or_else(|| crate::rich::attr(tag, "align")).as_deref() {
                Some("center") => look.align = Align::Center,
                Some("right" | "end") => look.align = Align::Right,
                Some(_) => look.align = Align::Left,
                None => {}
            }
        }
        look
    }
}

/// A run of letters. Colors are `#rgb` or `#rrggbb`.
#[derive(Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub link: bool,
    pub marked: bool,
    pub color: Option<String>,
    pub background: Option<String>,
    /// The first name of its `font-family`.
    pub font: Option<String>,
    /// In pixels.
    pub size: Option<f32>,
}

impl Style {
    pub fn of(mark: &Mark) -> Self {
        let mut style = Self::default();
        for tag in &mark.tags {
            match name(tag) {
                "b" | "strong" => style.bold = true,
                "i" | "em" | "cite" => style.italic = true,
                "u" | "ins" => style.underline = true,
                "s" | "strike" | "del" => style.strike = true,
                "mark" => style.marked = true,
                "a" => style.link = true,
                _ => {}
            }
            style.color = css(tag, "color").and_then(|c| hex(&c)).or(style.color);
            style.background = css(tag, "background-color").and_then(|c| hex(&c)).or(style.background);
            style.font = css(tag, "font-family").and_then(|f| Some(f.split(',').next()?.trim_matches(['"', '\'', ' ']).to_owned())).or(style.font);
            style.size = css(tag, "font-size").and_then(|s| s.strip_suffix("pt").and_then(|n| n.parse::<f32>().ok()).map(|n| n * 4.0 / 3.0).or_else(|| s.strip_suffix("px")?.parse().ok())).or(style.size);
            style.bold |= css(tag, "font-weight").is_some_and(|w| w == "bold" || w.parse().is_ok_and(|w: u32| w >= 600));
            style.italic |= css(tag, "font-style").is_some_and(|s| s == "italic");
            let line = css(tag, "text-decoration").or_else(|| css(tag, "text-decoration-line")).unwrap_or_default();
            style.underline |= line.contains("underline");
            style.strike |= line.contains("line-through");
        }
        style
    }
}

/// A color as `#rrggbb`, whichever way it was written.
pub fn hex(value: &str) -> Option<String> {
    if let Some(list) = value.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let n: Vec<u8> = list.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
        return (n.len() == 3).then(|| format!("#{:02x}{:02x}{:02x}", n[0], n[1], n[2]));
    }
    let digits = value.strip_prefix('#').filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    match digits.len() {
        6 => Some(value.to_owned()),
        3 => Some(digits.chars().fold("#".into(), |all, c| all + &format!("{c}{c}"))),
        _ => None,
    }
}

fn roman(mut n: usize) -> String {
    const PARTS: [(usize, &str); 13] = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut out = String::new();
    for (value, letters) in PARTS {
        while n >= value && out.len() < 20 {
            out += letters;
            n -= value;
        }
    }
    out
}

/// The marks a list can have: its kind, the mark and its name.
pub const LIST_STYLES: [(&str, &str, &str); 11] = [
    ("ul", "disc", "Filled Round Bullet"),
    ("ul", "circle", "Hollow Round Bullet"),
    ("ul", "square", "Filled Square Bullet"),
    ("ul", "\"– \"", "Dash Bullet"),
    ("ul", "\"→ \"", "Arrow Bullet"),
    ("ul", "\"✓ \"", "Check Mark Bullet"),
    ("ol", "decimal", "1. 2. 3."),
    ("ol", "lower-alpha", "a. b. c."),
    ("ol", "upper-alpha", "A. B. C."),
    ("ol", "lower-roman", "i. ii. iii."),
    ("ol", "upper-roman", "I. II. III."),
];

/// The mark of each paragraph that starts a list item.
pub fn bullets(paras: &[Para]) -> Vec<Option<String>> {
    let mut count: Vec<(u32, usize)> = Vec::new();
    let mut out = Vec::with_capacity(paras.len());
    for (i, para) in paras.iter().enumerate() {
        let item = para.blocks.iter().rposition(|b| name(&b.tag) == "li");
        // A second line of the same item has no mark of its own.
        let starts = item.is_some_and(|b| i == 0 || paras[i - 1].blocks.get(b) != para.blocks.get(b));
        out.push(item.filter(|b| starts && *b > 0).map(|b| {
            let list = &para.blocks[b - 1];
            if name(&list.tag) != "ol" {
                let over = para.blocks[..b - 1].iter().filter(|b| matches!(name(&b.tag), "ul" | "ol")).count();
                let own = crate::parts::css(&list.tag, "list-style-type");
                // As browsers do it, each list inside another has its own mark.
                let kind = own.as_deref().unwrap_or(["disc", "circle", "square"][over.min(2)]);
                return match kind { "circle" => "◦", "square" => "▪", k if k.starts_with(['"', '\'']) => k.trim_matches(['"', '\'', ' ']), _ => "•" }.into();
            }
            let at = count.iter().position(|c| c.0 == list.id()).unwrap_or_else(|| {
                let first: usize = crate::rich::attr(&list.tag, "start").and_then(|s| s.parse().ok()).unwrap_or(1);
                count.push((list.id(), first.saturating_sub(1)));
                count.len() - 1
            });
            count[at].1 += 1;
            let n = count[at].1;
            // After the z comes aa.
            let letters = |mut n: usize| {
                let mut out = Vec::new();
                while n > 0 {
                    out.push((b'a' + ((n - 1) % 26) as u8) as char);
                    n = (n - 1) / 26;
                }
                out.iter().rev().collect::<String>()
            };
            match crate::parts::css(&list.tag, "list-style-type").as_deref() {
                Some("lower-alpha" | "lower-latin") => format!("{}.", letters(n)),
                Some("upper-alpha" | "upper-latin") => format!("{}.", letters(n).to_uppercase()),
                Some("lower-roman") => format!("{}.", roman(n)),
                Some("upper-roman") => format!("{}.", roman(n).to_uppercase()),
                _ => format!("{n}."),
            }
        }));
    }
    out
}

/// Each paragraph cut where its format changes.
pub fn pieces(rich: &Rich) -> Vec<Vec<(String, Style)>> {
    let mut out = vec![Vec::new()];
    for_each_run(rich, |text, mark| {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                out.push(Vec::new());
            }
            if let (false, Some(last)) = (line.is_empty(), out.last_mut()) {
                last.push((line.to_owned(), Style::of(mark)));
            }
        }
    });
    out
}

fn for_each_run(rich: &Rich, mut each: impl FnMut(&str, &Mark)) {
    let mut rest = rich.text.as_str();
    for (n, mark) in &rich.runs {
        let end = rest.char_indices().nth(*n).map_or(rest.len(), |(i, _)| i);
        each(&rest[..end], mark);
        rest = &rest[end..];
    }
}

/// Slint draws no background behind letters: highlighted ones take this color.
const HIGHLIGHT: &str = "#d08700";

/// A paragraph in the Markdown that Slint draws.
pub fn markdown(pieces: &[(String, Style)], link: &str) -> String {
    let mut out = String::new();
    for (text, style) in pieces {
        // Markdown wants no spaces just inside its marks.
        let inner = text.trim();
        if inner.is_empty() {
            out.push_str(text);
            continue;
        }
        let at = text.len() - text.trim_start().len();
        out.push_str(&text[..at]);
        let lit = style.marked || style.background.is_some();
        let color = lit.then_some(HIGHLIGHT).or(style.color.as_deref()).or(style.link.then_some(link));
        let marks = [(style.bold, "**", "**"), (style.italic, "*", "*"), (style.strike, "~~", "~~"), (style.underline || style.link, "<u>", "</u>")];
        if let Some(color) = color {
            out.push_str(&format!("<font color=\"{color}\">"));
        }
        marks.iter().filter(|m| m.0).for_each(|m| out.push_str(m.1));
        for c in inner.chars() {
            if c.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(c);
        }
        marks.iter().rev().filter(|m| m.0).for_each(|m| out.push_str(m.2));
        if color.is_some() {
            out.push_str("</font>");
        }
        out.push_str(&text[at + inner.len()..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_markdown() {
        let rich = Rich::parse("<p>a*<b>b </b><i>c</i></p><p><a href=\"x\">d</a><span style=\"color:rgb(1,2,255)\">e</span><mark>f</mark></p><p></p>").unwrap();
        let lines: Vec<_> = pieces(&rich).iter().map(|p| markdown(p, "#00f")).collect();
        assert_eq!(lines, ["a\\***b** *c*", "<font color=\"#00f\"><u>d</u></font><font color=\"#0102ff\">e</font><font color=\"#d08700\">f</font>", ""]);
    }

    #[test]
    fn numbers_lists() {
        let rich = Rich::parse("<ol><li>a</li><li>b<ul><li>c</li></ul></li><li>d</li></ol>").unwrap();
        let marks: Vec<_> = bullets(&rich.paras).into_iter().map(Option::unwrap).collect();
        assert_eq!(marks, ["1.", "2.", "◦", "3."]);
    }
}
