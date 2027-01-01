//! The open page as a column of paragraphs, which fits a phone. A paragraph
//! is written as plain text; only the letters that change lose or take format.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use notes_core::look::{bullets, markdown, pieces, Look, Style, BODY};
use notes_core::notes::{now, text};
use notes_core::parts::{parts, Part};
use notes_core::rich::{name, tag_icon, Rich};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, StyledText, VecModel, Weak};

use crate::menu::SIZES;
use crate::{art, App, Block, Cell, Column};

/// Wide enough for a phone's sharpest screens.
const PICTURE: u32 = 1080;
const LINK: [&str; 2] = ["#1a5fb4", "#7fb2f0"];
const TEXT: [&str; 2] = ["#1b1b1b", "#e8e8e8"];
/// Kept with a paragraph without letters, which would take no room.
const EMPTY: &str = "\u{a0}";

/// How the text at the caret looks.
pub struct Now {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub list: &'static str,
    pub font: String,
    pub points: f32,
    pub align: i32,
    pub tags: Vec<String>,
}

/// Where to write: a block, and a byte of its text.
#[derive(Debug, PartialEq)]
pub struct Spot {
    pub block: usize,
    pub caret: usize,
    /// Where what is selected starts, if anything is.
    pub from: usize,
}

struct Outline {
    /// Its place in the file.
    at: usize,
    parts: Vec<Part>,
    edited: bool,
}

/// What a block on screen stands for.
#[derive(Clone)]
struct Source {
    outline: usize,
    part: usize,
    para: usize,
    /// Its characters in the part's text, and how many at the start are note
    /// tags and their space, which are drawn apart.
    range: Range<usize>,
    lead: usize,
}

pub struct Page {
    pub value: Value,
    dark: bool,
    /// Tables are never written in: their cells are made once.
    tables: HashMap<(usize, usize), ModelRc<Column>>,
    outlines: Vec<Outline>,
    sources: Vec<Source>,
    model: Rc<VecModel<Block>>,
    pictures: HashMap<String, Image>,
}

impl Page {
    pub fn new(value: Value, root: &Path, dark: bool, ui: &App) -> Self {
        let mut page = Self::read(value);
        page.dark = dark;
        page.read_pictures(root, ui.as_weak());
        page.refresh();
        page
    }

    fn read(value: Value) -> Self {
        let mut outlines: Vec<Outline> = value["outlines"].as_array().into_iter().flatten().enumerate().map(|(at, o)| Outline { at, parts: parts(text(o, "html")), edited: false }).collect();
        // Notes lie anywhere on the paper: here they go from top to bottom.
        let place = |o: &Outline| {
            let n = |key: &str| value["outlines"][o.at][key].as_f64().unwrap_or_default();
            (n("y"), n("x"))
        };
        outlines.sort_by(|a, b| place(a).partial_cmp(&place(b)).unwrap_or(std::cmp::Ordering::Equal));
        Self { value, dark: false, tables: HashMap::new(), outlines, sources: Vec::new(), model: Rc::new(VecModel::default()), pictures: HashMap::new() }
    }

    pub fn title(&self) -> &str {
        text(&self.value, "title")
    }

    pub fn set_title(&mut self, title: &str) {
        self.value["title"] = json!(title);
    }

    pub fn id(&self) -> &str {
        text(&self.value, "id")
    }

    pub fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        self.refresh();
    }

    pub fn blocks(&self) -> ModelRc<Block> {
        self.model.clone().into()
    }

    /// Reads pictures on another thread, one at a time, and keeps only the size shown.
    fn read_pictures(&self, root: &Path, ui: Weak<App>) {
        let wanted: Vec<String> = self.outlines.iter().flat_map(|o| &o.parts).filter_map(|p| if let Part::Picture { asset, .. } = p { Some(asset.clone()) } else { None }).collect();
        if wanted.is_empty() {
            return;
        }
        let assets = root.join("assets");
        let id = text(&self.value, "id").to_owned();
        std::thread::spawn(move || {
            for asset in wanted {
                let read = || image::ImageReader::open(assets.join(&asset)).ok()?.with_guessed_format().ok()?.decode().ok();
                let Some(full) = read() else { continue };
                let small = if full.width() > PICTURE { full.thumbnail(PICTURE, u32::MAX) } else { full };
                let small = small.into_rgba8();
                let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(small.as_raw(), small.width(), small.height());
                let id = id.clone();
                // The window may be gone.
                let _ = ui.upgrade_in_event_loop(move |ui| ui.invoke_picture(id.into(), asset.into(), Image::from_rgba8(pixels)));
            }
        });
    }

    pub fn is(&self, id: &str) -> bool {
        self.id() == id
    }

    pub fn picture(&mut self, asset: &str, picture: Image) {
        self.pictures.insert(asset.into(), picture);
        self.refresh();
    }

    /// Makes the blocks again, leaving alone those that are the same.
    fn refresh(&mut self) {
        self.sources.clear();
        let mut blocks = Vec::new();
        for (o, outline) in self.outlines.iter().enumerate() {
            let first = blocks.len();
            for (p, part) in outline.parts.iter().enumerate() {
                let framed = Block { above: 4.0, below: 4.0, ..Default::default() };
                match part {
                    Part::Text(rich) => text_blocks(rich, self.dark, |para, range, lead, block| {
                        self.sources.push(Source { outline: o, part: p, para, range, lead });
                        blocks.push(block);
                    }),
                    Part::Picture { asset, .. } => {
                        let picture = self.pictures.get(asset).cloned().unwrap_or_default();
                        let size = picture.size();
                        let ratio = if size.width > 0 { size.height as f32 / size.width as f32 } else { 0.6 };
                        self.sources.push(Source { outline: o, part: p, para: 0, range: 0..0, lead: 0 });
                        blocks.push(Block { kind: 1, picture, ratio, ..framed });
                    }
                    Part::Table { rows, .. } => {
                        let columns = self.tables.entry((o, p)).or_insert_with(|| columns(rows)).clone();
                        self.sources.push(Source { outline: o, part: p, para: 0, range: 0..0, lead: 0 });
                        blocks.push(Block { kind: 2, columns, ..framed });
                    }
                    Part::Other { text, .. } => {
                        self.sources.push(Source { outline: o, part: p, para: 0, range: 0..0, lead: 0 });
                        blocks.push(Block { kind: 3, plain: text.into(), ..framed });
                    }
                }
            }
            // Each note is a box of its own on the paper.
            if let Some(block) = blocks.get_mut(first).filter(|_| o > 0) {
                block.above += 18.0;
            }
        }
        while self.model.row_count() > blocks.len() {
            self.model.remove(self.model.row_count() - 1);
        }
        for (i, block) in blocks.into_iter().enumerate() {
            match self.model.row_data(i) {
                None => self.model.push(block),
                Some(old) if old != block => self.model.set_row_data(i, block),
                Some(_) => {}
            }
        }
    }

    fn rich(&mut self, block: usize) -> Option<(Source, &mut Rich)> {
        let source = self.sources.get(block)?.clone();
        let outline = &mut self.outlines[source.outline];
        match &mut outline.parts[source.part] {
            Part::Text(rich) => Some((source, rich)),
            _ => None,
        }
    }

    fn touched(&mut self, source: &Source) {
        self.outlines[source.outline].edited = true;
        self.refresh();
    }

    /// The block that shows a paragraph, with the caret at a character of the part's text.
    fn find(&self, source: &Source, at: usize) -> Option<Spot> {
        let (block, found) = self.sources.iter().enumerate().find(|(_, s)| s.outline == source.outline && s.part == source.part && s.range.start <= at && at <= s.range.end)?;
        let plain = self.model.row_data(block)?.plain;
        let caret = plain.char_indices().nth(at.saturating_sub(found.range.start + found.lead)).map_or(plain.len(), |(i, _)| i);
        Some(Spot { block, caret, from: caret })
    }

    pub fn spot(&self, block: usize, caret: Option<usize>) -> Spot {
        let end = self.model.row_data(block).map_or(0, |b| b.plain.len());
        let caret = caret.unwrap_or(end).min(end);
        Spot { block, caret, from: caret }
    }

    /// The last paragraph, or a new note when the page has none to write in.
    pub fn end(&mut self) -> Option<Spot> {
        if let Some(block) = self.sources.len().checked_sub(1) {
            if self.rich(block).is_some() {
                return Some(self.spot(block, None));
            }
        }
        let list = self.value["outlines"].as_array_mut()?;
        // Below the others, where the computer's app shows it too.
        let below = list.iter().filter_map(|o| o["y"].as_f64()).fold(f64::NEG_INFINITY, f64::max);
        let y = if below.is_finite() { below + 400.0 } else { 130.0 };
        let id = format!("o{}", now().replace(|c: char| !c.is_ascii_digit(), ""));
        list.push(json!({ "id": id, "x": 48, "y": y, "w": null, "html": "<p></p>" }));
        self.outlines.push(Outline { at: list.len() - 1, parts: parts("<p></p>"), edited: false });
        self.refresh();
        Some(self.spot(self.sources.len() - 1, None))
    }

    /// Takes what a paragraph's box holds now. Says where to go on writing if
    /// the paragraph was split.
    pub fn rewrite(&mut self, block: usize, new: &str, caret: usize) -> Option<Spot> {
        let (source, rich) = self.rich(block)?;
        let from = source.range.start + source.lead;
        rich.rewrite(from..source.range.end, new);
        let at = from + new.get(..caret).unwrap_or(new).chars().count();
        self.touched(&source);
        new.contains('\n').then(|| self.find(&source, at)).flatten()
    }

    /// Joins a paragraph to the one above it in the same note.
    pub fn join(&mut self, block: usize) -> Option<Spot> {
        let (source, rich) = self.rich(block)?;
        if source.lead > 0 {
            // First go its tags.
            rich.remove(source.range.start..source.range.start + source.lead);
            self.touched(&source);
            return self.find(&source, source.range.start);
        }
        if source.para == 0 {
            return None;
        }
        let at = source.range.start - 1;
        rich.remove(at..at + 1);
        self.touched(&source);
        self.find(&source, at)
    }

    pub fn tick(&mut self, block: usize) -> bool {
        let Some((source, rich)) = self.rich(block) else { return false };
        if !rich.tick(source.range.start) {
            return false;
        }
        self.touched(&source);
        true
    }

    /// How the text there looks. `range` is in bytes of the block's text.
    pub fn now(&self, block: usize, range: Range<usize>) -> Option<Now> {
        let plain = self.model.row_data(block)?.plain;
        let source = self.sources.get(block)?;
        let Part::Text(rich) = &self.outlines[source.outline].parts[source.part] else { return None };
        let from = source.range.start + source.lead;
        let chars = |byte: usize| from + plain.get(..byte).unwrap_or(&plain).chars().count();
        let (start, end) = (chars(range.start), chars(range.end));
        // A caret looks at the letter before it.
        let at = if start == end { start.saturating_sub(1).max(from) } else { start };
        let style = rich.mark_at(at).map(|m| Style::of(m)).unwrap_or_default();
        let look = Look::of(&rich.paras[source.para], BODY);
        let list = rich.paras[source.para].blocks.iter().rev().find_map(|b| match name(&b.tag) {
            "ul" => Some("ul"),
            "ol" => Some("ol"),
            _ => None,
        });
        Some(Now {
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            strike: style.strike,
            list: list.unwrap_or_default(),
            font: style.font.unwrap_or_else(|| "Default".into()),
            points: (style.size.unwrap_or(look.size) * 1.5).round() / 2.0,
            align: look.align as i32,
            tags: rich.tags_at(source.range.start),
        })
    }

    /// Runs a command of the ribbon. `range` is in bytes of the block's text.
    pub fn format(&mut self, block: usize, command: &str, range: Range<usize>) -> Option<Spot> {
        let points = self.now(block, range.clone())?.points;
        let plain = self.model.row_data(block)?.plain;
        let (source, rich) = self.rich(block)?;
        let from = source.range.start + source.lead;
        let chars = |byte: usize| from + plain.get(..byte).unwrap_or(&plain).chars().count();
        let (mut start, mut at) = (chars(range.start), chars(range.end));
        let all = from..source.range.end;
        // With nothing selected, the whole paragraph.
        let letters = if start == at { all.clone() } else { start..at };
        let before = rich.len();
        let (what, value) = command.split_once(':').unwrap_or((command, ""));
        let size = |points: f32| Some(format!("{points}pt"));
        match what {
            "bold" => rich.toggle(letters, &["b", "strong"]),
            "italic" => rich.toggle(letters, &["i", "em"]),
            "underline" => rich.toggle(letters, &["u", "ins"]),
            "strike" => rich.toggle(letters, &["s", "strike", "del"]),
            "mark" => rich.set_style(letters, "background-color", Some(value)),
            "no-mark" => rich.set_style(letters, "background-color", None),
            "ink" => rich.set_style(letters, "color", Some(value)),
            "no-ink" => rich.set_style(letters, "color", None),
            // All the letters of a paragraph are drawn in one size.
            "size" => rich.set_style(all, "font-size", size(value.parse().ok()?).as_deref()),
            "grow" => rich.set_style(all, "font-size", size(*SIZES.iter().find(|s| **s > points)?).as_deref()),
            "shrink" => rich.set_style(all, "font-size", size(*SIZES.iter().rev().find(|s| **s < points)?).as_deref()),
            "clear" => rich.clear_format(letters),
            "ul" | "ol" => rich.toggle_list(at..at, if what == "ul" { "ul" } else { "ol" }),
            "indent" | "outdent" => rich.indent(at..at, what == "indent"),
            "align" => rich.set_para_style(at..at, "text-align", (value != "left").then_some(value)),
            "block" => rich.set_block(at..at, value),
            "tag" => rich.toggle_tag(at, value),
            "no-tags" => rich.remove_tags(at),
            "up" | "down" => {
                let to = rich.move_para(source.range.start, what == "down")?;
                let moved = to + at - source.range.start;
                self.touched(&source);
                return self.find(&source, moved);
            }
            "write" => {
                rich.remove(start..at);
                at = start + rich.insert(value, start);
                self.touched(&source);
                return self.find(&source, at);
            }
            _ => return None,
        }
        let moved = |at: usize| (at + rich.len()).saturating_sub(before);
        (start, at) = (moved(start), moved(at));
        self.touched(&source);
        let spot = self.find(&source, at)?;
        // What was selected stays so.
        Some(Spot { from: self.find(&source, start).filter(|s| s.block == spot.block).map_or(spot.caret, |s| s.caret), ..spot })
    }

    /// What to write in the page's file.
    pub fn commit(&mut self) -> Value {
        for outline in self.outlines.iter_mut().filter(|o| o.edited) {
            let html: String = outline
                .parts
                .iter()
                .map(|part| match part {
                    Part::Text(rich) => rich.html(),
                    Part::Picture { html, .. } | Part::Table { html, .. } | Part::Other { html, .. } => html.clone(),
                })
                .collect();
            self.value["outlines"][outline.at]["html"] = json!(html);
            outline.edited = false;
        }
        self.value.clone()
    }
}

/// A table by columns, which are as wide as their longest cell.
fn columns(rows: &[Vec<notes_core::parts::Cell>]) -> ModelRc<Column> {
    let heights: Vec<f32> = rows.iter().map(|r| r.iter().map(|c| c.text.split('\n').count()).max().unwrap_or(1) as f32 * BODY * 1.38 + 5.0).collect();
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let column = |i: usize| {
        let cells = rows.iter().zip(&heights).map(|(row, height)| {
            let cell = row.get(i);
            Cell { text: cell.map(|c| c.text.as_str()).unwrap_or_default().into(), bold: cell.is_some_and(|c| c.bold), height: *height }
        });
        Column { cells: ModelRc::new(VecModel::from(cells.collect::<Vec<_>>())) }
    };
    ModelRc::new(VecModel::from((0..count).map(column).collect::<Vec<_>>()))
}

fn text_blocks(rich: &Rich, dark: bool, mut each: impl FnMut(usize, Range<usize>, usize, Block)) {
    let mut start = 0;
    let night = usize::from(dark);
    let lines = rich.text.split('\n').zip(pieces(rich)).zip(bullets(&rich.paras));
    for (i, (para, ((line, mut pieces), bullet))) in rich.paras.iter().zip(lines).enumerate() {
        let len = line.chars().count();
        // Its tags go apart from its letters.
        let tags: Vec<_> = (start..start + len).map_while(|at| rich.mark_at(at)?.atom.clone()).collect();
        let mut plain = line;
        let mut drop_first = |plain: &mut &str| {
            let Some(c) = plain.chars().next() else { return };
            *plain = &plain[c.len_utf8()..];
            if let Some(first) = pieces.first_mut() {
                first.0.remove(0);
                if first.0.is_empty() {
                    pieces.remove(0);
                }
            }
        };
        tags.iter().for_each(|_| drop_first(&mut plain));
        if !tags.is_empty() && plain.starts_with([' ', '\u{a0}']) {
            drop_first(&mut plain);
        }
        let look = Look::of(para, BODY);
        if look.italic {
            pieces.iter_mut().for_each(|p| p.1.italic = true);
        }
        let size = pieces.iter().filter_map(|p| p.1.size).reduce(f32::max).unwrap_or(look.size);
        let source = if plain.is_empty() { EMPTY.into() } else { markdown(&pieces, LINK[night]) };
        let shown = StyledText::from_markdown(&source).unwrap_or_else(|_| StyledText::from_plain_text(plain));
        let icon = |i: usize| {
            tags.get(i).map_or_else(Image::default, |raw| {
                let (icon, color) = tag_icon(raw);
                art::line(icon, 2.0, color)
            })
        };
        let first = tags.first();
        let block = Block {
            shown,
            plain: plain.into(),
            size,
            bold: !pieces.is_empty() && pieces.iter().all(|p| p.1.bold),
            italic: !pieces.is_empty() && pieces.iter().all(|p| p.1.italic),
            light: look.light,
            quote: look.quote,
            color: art::color(look.color.unwrap_or(TEXT)[night]),
            indent: look.indent,
            above: look.above,
            // Slint's rows are this much lower than the original's.
            below: look.below + size * 0.05,
            align: look.align as i32,
            bullet: bullet.unwrap_or_default().into(),
            tags: tags.len() as i32,
            tag: icon(0),
            tag2: icon(1),
            check: line.starts_with(['☐', '☑']) && first.is_some(),
            checked: line.starts_with('☑') && first.is_some(),
            ..Default::default()
        };
        each(i, start..start + len, len - plain.chars().count(), block);
        start += len + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODO: &str = "<span class=\"nt-tag\" data-tag=\"todo\" data-done=\"false\" contenteditable=\"false\"></span>";

    fn page(html: &str) -> Page {
        let mut page = Page::read(json!({ "id": "p", "title": "t", "outlines": [{ "html": html, "x": 1, "y": 9 }, { "html": "<p>arriba</p>", "y": 1 }] }));
        page.refresh();
        page
    }

    fn html(page: &mut Page) -> String {
        text(&page.commit()["outlines"][0], "html").to_owned()
    }

    #[test]
    fn writes_keeping_format() {
        let mut p = page("<p>uno <b>dos</b></p><ul><li>tres</li></ul>");
        assert_eq!(p.model.iter().map(|b| b.plain.to_string()).collect::<Vec<_>>(), ["arriba", "uno dos", "tres"]);
        assert_eq!(p.rewrite(1, "uno doños", 9), None);
        assert_eq!(html(&mut p), "<p>uno <b>doños</b></p><ul><li>tres</li></ul>");
        // Enter splits the paragraph and goes on in the new one.
        assert_eq!(p.rewrite(2, "tr\nes", 3), Some(Spot { block: 3, caret: 0, from: 0 }));
        assert_eq!(html(&mut p), "<p>uno <b>doños</b></p><ul><li>tr</li><li>es</li></ul>");
        assert_eq!(p.join(3), Some(Spot { block: 2, caret: 2, from: 2 }));
        assert_eq!(p.join(0), None);
        assert_eq!(html(&mut p), "<p>uno <b>doños</b></p><ul><li>tres</li></ul>");
    }

    #[test]
    fn todo_boxes_are_drawn_apart() {
        let mut p = page(&format!("<p>{TODO} leche</p>"));
        let block = p.model.row_data(1).unwrap();
        assert_eq!((block.tags, block.check, block.checked, block.plain.as_str()), (1, true, false, "leche"));
        assert!(p.tick(1));
        assert!(p.model.row_data(1).unwrap().checked);
        p.rewrite(1, "leche y pan", 11);
        assert_eq!(html(&mut p), format!("<p>{} leche y pan</p>", TODO.replace("false\" c", "true\" c")));
        p.join(1);
        assert_eq!(html(&mut p), "<p>leche y pan</p>");
        assert_eq!(p.format(1, "tag:todo", 5..5).map(|s| s.caret), Some(5));
        assert!(p.model.row_data(1).unwrap().check);
    }

    #[test]
    fn formats_what_is_selected() {
        let mut p = page("<p>año nuevo</p>");
        assert_eq!(p.format(1, "bold", 0..4), Some(Spot { block: 1, caret: 4, from: 0 }));
        assert!(p.now(1, 0..4).unwrap().bold && !p.now(1, 10..10).unwrap().bold);
        p.format(1, "block:h1", 0..0);
        assert_eq!(html(&mut p), "<h1><b>año</b> nuevo</h1>");
        assert_eq!(p.now(1, 0..0).unwrap().points, 16.0);
        p.format(1, "grow", 0..0);
        assert_eq!(p.now(1, 0..0).unwrap().points, 18.0);
        assert_eq!(p.format(1, "write:¡", 0..0).map(|s| s.caret), Some(2));
        assert_eq!(p.model.row_data(1).unwrap().plain, "¡año nuevo");
        p.rewrite(1, "a\nb", 3);
        assert_eq!(p.format(1, "down", 0..0).map(|s| s.block), Some(2));
        assert_eq!(p.model.row_data(1).unwrap().plain, "b");
    }

    #[test]
    fn an_empty_page_gets_a_note() {
        let mut p = Page::read(json!({ "id": "p", "outlines": [] }));
        assert_eq!(p.end(), Some(Spot { block: 0, caret: 0, from: 0 }));
        p.rewrite(0, "hola", 4);
        assert_eq!(html(&mut p), "<p>hola</p>");
    }
}
