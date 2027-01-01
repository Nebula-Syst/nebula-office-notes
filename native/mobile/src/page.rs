//! The open page as a column of paragraphs, which fits a phone. A paragraph
//! is written as plain text; only the letters that change lose or take format.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use notes_core::assets;
use notes_core::grid::{At, Grid};
use notes_core::grid::Cell as Held;
use notes_core::ink::{Item, Kit};
use notes_core::look::{bullets, hex, markdown, pieces, Look, Style, BODY};
use notes_core::notes::text;
use notes_core::parts::{parts, Part};
use notes_core::rich::{name, tag_icon, Object, Rich, OBJECT};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, StyledText, VecModel, Weak};

use crate::draw::{Doing, Drawn};
use crate::menu::SIZES;
use crate::{art, App, Block, Cell, Column, Ink, Note};

/// Wide enough for a phone's sharpest screens.
const PICTURE: u32 = 1080;
/// Letters written one after another are undone at once.
const BURST: Duration = Duration::from_millis(350);
/// Steps to undo, and the characters they may take.
const STEPS: usize = 200;
const BUDGET: usize = 8_000_000;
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

pub struct Outline {
    /// Its place in the file.
    pub at: usize,
    parts: Vec<Part>,
    edited: bool,
    /// Deleted, or left empty. It keeps its place until the page is closed.
    pub gone: bool,
}

/// What a block on screen stands for.
#[derive(Clone)]
struct Source {
    outline: usize,
    part: usize,
    /// Its characters in the part's text, and how many at the start are note
    /// tags and their space, which are drawn apart.
    range: Range<usize>,
    lead: usize,
    /// A picture or a file, which is not written in.
    object: bool,
}

pub struct Page {
    pub value: Value,
    pub dark: bool,
    /// Changed in place, so the cell being written keeps the keyboard.
    tables: HashMap<(usize, usize), ModelRc<Column>>,
    /// The cell being written: its note, its part and where it is there.
    cell: Option<(usize, usize, At)>,
    pub outlines: Vec<Outline>,
    sources: Vec<Source>,
    model: Rc<VecModel<Block>>,
    pictures: HashMap<String, Image>,
    note_rows: Rc<VecModel<Note>>,
    pub ink: Vec<Drawn>,
    pub ink_rows: Rc<VecModel<Ink>>,
    pub kit: Kit,
    pub doing: Option<Doing>,
    /// The ink and the notes selected.
    pub chosen: HashSet<String>,
    pub notes: BTreeSet<usize>,
    /// How big each note is on screen.
    pub sizes: HashMap<usize, (f64, f64)>,
    /// The whole page as it was before each change.
    undo: Vec<String>,
    redo: Vec<String>,
    typing: Option<(usize, Instant)>,
}

impl Page {
    pub fn new(value: Value, root: &Path, dark: bool, ui: &App) -> Self {
        let mut page = Self::read(value);
        page.dark = dark;
        page.read_pictures(root, ui.as_weak());
        page.refresh();
        page.show_ink();
        page
    }

    fn read(value: Value) -> Self {
        let mut outlines: Vec<Outline> = value["outlines"].as_array().into_iter().flatten().enumerate().map(|(at, o)| Outline { at, parts: parts(text(o, "html")), edited: false, gone: false }).collect();
        // Notes lie anywhere on the paper: here they go from top to bottom.
        let place = |o: &Outline| {
            let n = |key: &str| value["outlines"][o.at][key].as_f64().unwrap_or_default();
            (n("y"), n("x"))
        };
        outlines.sort_by(|a, b| place(a).partial_cmp(&place(b)).unwrap_or(std::cmp::Ordering::Equal));
        let ink = value["ink"].as_array().into_iter().flatten().filter_map(Item::parse).map(Drawn::new).collect();
        Self {
            value,
            dark: false,
            tables: HashMap::new(),
            cell: None,
            outlines,
            sources: Vec::new(),
            model: Rc::default(),
            pictures: HashMap::new(),
            note_rows: Rc::default(),
            ink,
            ink_rows: Rc::default(),
            kit: Kit::default(),
            doing: None,
            chosen: HashSet::new(),
            notes: BTreeSet::new(),
            sizes: HashMap::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
        }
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
        self.show_ink();
    }

    pub fn blocks(&self) -> ModelRc<Block> {
        self.model.clone().into()
    }

    pub fn notes(&self) -> ModelRc<Note> {
        self.note_rows.clone().into()
    }

    pub fn ink(&self) -> ModelRc<Ink> {
        self.ink_rows.clone().into()
    }

    /// Where a note is, and its width if it was given one.
    pub fn place(&self, note: usize) -> (f64, f64, Option<f64>) {
        let place = &self.value["outlines"][self.outlines[note].at];
        (place["x"].as_f64().unwrap_or(48.0), place["y"].as_f64().unwrap_or(130.0), place["w"].as_f64())
    }

    pub fn show_notes(&mut self) {
        let mut rows = Vec::new();
        for note in (0..self.outlines.len()).filter(|i| !self.outlines[*i].gone) {
            let mine = |s: &&Source| s.outline == note;
            let Some(first) = self.sources.iter().position(|s| mine(&s)) else { continue };
            let (x, y, w) = self.place(note);
            let by = self.moved(note);
            let w = self.widened(note).or(w).unwrap_or_default();
            let size = self.sizes.get(&note).copied().unwrap_or((40.0, 30.0));
            let count = self.sources.iter().filter(mine).count() as i32;
            rows.push(Note { id: note as i32, x: (x + by.0) as f32, y: (y + by.1) as f32, w: w as f32, wide: size.0 as f32, tall: size.1 as f32, first: first as i32, count, chosen: self.notes.contains(&note) });
        }
        crate::fill(&self.note_rows, rows);
    }

    /// Everything that can be undone.
    fn snapshot(&mut self) -> String {
        let value = self.commit();
        json!({ "title": value["title"], "color": value["color"], "rules": value["rules"], "outlines": value["outlines"], "ink": value["ink"] }).to_string()
    }

    /// Keeps the page as it is now, before a change. Writing in the same
    /// paragraph goes on with the last one.
    pub fn remember(&mut self, typing: Option<usize>) {
        let goes_on = typing.is_some() && self.typing.is_some_and(|(block, last)| Some(block) == typing && last.elapsed() < BURST);
        self.typing = typing.map(|block| (block, Instant::now()));
        if goes_on {
            return;
        }
        let now = self.snapshot();
        self.redo.clear();
        self.undo.push(now);
        while self.undo.len() > STEPS || (self.undo.len() > 10 && self.undo.iter().map(String::len).sum::<usize>() > BUDGET) {
            self.undo.remove(0);
        }
    }

    /// What was remembered last came to nothing.
    pub fn forget(&mut self) {
        self.undo.pop();
    }

    pub fn can_undo(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }

    /// Undoes the last change, or does it again.
    pub fn step(&mut self, back: bool) -> bool {
        let to = if back { self.undo.pop() } else { self.redo.pop() };
        let Some(Value::Object(to)) = to.and_then(|to| serde_json::from_str(&to).ok()) else { return false };
        let now = self.snapshot();
        (if back { &mut self.redo } else { &mut self.undo }).push(now);
        for (key, value) in to {
            self.value[&key] = if key == "ink" && value.is_null() { json!([]) } else { value };
        }
        let old = Self::read(std::mem::take(&mut self.value));
        (self.value, self.outlines, self.ink) = (old.value, old.outlines, old.ink);
        (self.cell, self.typing, self.doing) = (None, None, None);
        self.tables.clear();
        self.sizes.clear();
        self.refresh();
        self.clear_selection();
        true
    }

    /// Starts a note at a point of the paper.
    pub fn add_note(&mut self, x: f64, y: f64) -> Option<Spot> {
        self.cell = None;
        let list = self.value["outlines"].as_array_mut()?;
        let id = notes_core::notes::new_id('o');
        list.push(json!({ "id": id, "x": x.round().max(8.0), "y": (y - 12.0).round().max(108.0), "w": null, "html": "<p></p>" }));
        self.outlines.push(Outline { at: list.len() - 1, parts: parts("<p></p>"), edited: false, gone: false });
        self.refresh();
        Some(self.spot(self.sources.len() - 1, None))
    }

    /// Notes left empty go, except the one being written. Returns how many
    /// blocks went before it.
    pub fn leave_empty(&mut self, editing: Option<usize>) -> usize {
        let here = editing.and_then(|block| self.sources.get(block)).map(|s| s.outline);
        let empty = |o: &Outline| o.parts.iter().all(|p| matches!(p, Part::Text(rich) if rich.text.trim().is_empty()));
        let mut left = HashSet::new();
        for (i, outline) in self.outlines.iter_mut().enumerate().filter(|(i, o)| Some(*i) != here && !o.gone && empty(o)) {
            outline.gone = true;
            left.insert(i);
            self.notes.remove(&i);
        }
        let before = self.sources.iter().take(editing.unwrap_or_default()).filter(|s| left.contains(&s.outline)).count();
        if !left.is_empty() {
            self.refresh();
        }
        before
    }

    /// Where the widest note ends, with some room.
    pub fn right(&self) -> f64 {
        let notes = (0..self.outlines.len()).filter(|i| !self.outlines[*i].gone);
        notes.map(|i| self.place(i).0 + self.sizes.get(&i).map_or(40.0, |s| s.0)).fold(300.0, f64::max) + 40.0
    }

    /// Reads pictures on another thread, one at a time, and keeps only the size shown.
    fn read_pictures(&self, root: &Path, ui: Weak<App>) {
        let texts = self.outlines.iter().flat_map(|o| &o.parts).filter_map(|p| if let Part::Text(rich) = p { Some(rich) } else { None });
        let wanted: Vec<String> = texts.flat_map(Rich::objects).filter_map(|(_, o)| if let Object::Picture { asset, .. } = o { Some(asset) } else { None }).collect();
        if wanted.is_empty() {
            return;
        }
        let root = root.to_owned();
        let id = text(&self.value, "id").to_owned();
        std::thread::spawn(move || {
            for asset in wanted {
                let Some(small) = assets::path(&root, &asset).and_then(|p| assets::read(&p, PICTURE)) else { continue };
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
    pub fn refresh(&mut self) {
        self.sources.clear();
        let mut blocks = Vec::new();
        let (pictures, dark) = (&self.pictures, self.dark);
        for (o, outline) in self.outlines.iter().enumerate().filter(|(_, o)| !o.gone) {
            for (p, part) in outline.parts.iter().enumerate() {
                let framed = Block { above: 4.0, below: 4.0, ..Default::default() };
                match part {
                    Part::Text(rich) => text_blocks(rich, self.dark, |range, lead, object, block| {
                        self.sources.push(Source { outline: o, part: p, range, lead, object: object.is_some() });
                        blocks.push(match object {
                            Some(object) => draw(object, block, pictures, dark),
                            None => block,
                        });
                    }),
                    Part::Table(grid) => {
                        let new = columns(grid);
                        let model = self.tables.entry((o, p)).or_insert_with(ModelRc::default);
                        let same = model.row_count() == new.len() && model.iter().zip(&new).all(|(a, b)| a.cells.row_count() == b.len());
                        if same {
                            for (column, cells) in model.iter().zip(new) {
                                for (i, cell) in cells.into_iter().enumerate() {
                                    if column.cells.row_data(i).as_ref() != Some(&cell) {
                                        column.cells.set_row_data(i, cell);
                                    }
                                }
                            }
                        } else {
                            *model = ModelRc::new(VecModel::from(new.into_iter().map(|c| Column { cells: ModelRc::new(VecModel::from(c)) }).collect::<Vec<_>>()));
                        }
                        let written = self.cell.filter(|c| (c.0, c.1) == (o, p)).and_then(|c| grid.rows().nth(c.2 .0)?.get(c.2 .1));
                        let plain = if let Some(Held::Text(rich)) = written { rich.text.as_str().into() } else { Default::default() };
                        self.sources.push(Source { outline: o, part: p, range: 0..0, lead: 0, object: false });
                        blocks.push(Block { kind: 2, columns: model.clone(), lines: !grid.borders_hidden(), plain, ..framed });
                    }
                    Part::Other { text, .. } => {
                        self.sources.push(Source { outline: o, part: p, range: 0..0, lead: 0, object: true });
                        blocks.push(Block { kind: 3, plain: text.into(), ..framed });
                    }
                }
            }
        }
        crate::fill(&self.model, blocks);
        self.show_notes();
    }

    /// The text of a block: a paragraph's note, or the cell being written.
    fn text(&self, block: usize) -> Option<(Source, &Rich)> {
        let source = self.sources.get(block).filter(|s| !s.object)?.clone();
        match &self.outlines[source.outline].parts[source.part] {
            Part::Text(rich) => Some((source, rich)),
            Part::Table(grid) => {
                let (row, column) = self.cell.filter(|c| (c.0, c.1) == (source.outline, source.part))?.2;
                let Held::Text(rich) = grid.rows().nth(row)?.get(column)? else { return None };
                Some((Source { range: 0..rich.len(), ..source }, rich))
            }
            Part::Other { .. } => None,
        }
    }

    fn rich(&mut self, block: usize) -> Option<(Source, &mut Rich)> {
        let source = self.text(block)?.0;
        match &mut self.outlines[source.outline].parts[source.part] {
            Part::Text(rich) => Some((source, rich)),
            Part::Table(grid) => match grid.cell(self.cell?.2)? {
                Held::Text(rich) => Some((source, rich)),
                Held::Still(_) => None,
            },
            Part::Other { .. } => None,
        }
    }

    fn in_cell(&self, source: &Source) -> bool {
        matches!(self.outlines[source.outline].parts[source.part], Part::Table(_))
    }

    /// Goes to a cell of a table, if it can be written in.
    pub fn enter(&mut self, block: usize, at: At) -> Option<Spot> {
        let source = self.sources.get(block)?;
        self.cell = Some((source.outline, source.part, at));
        self.refresh();
        self.text(block).is_some().then(|| self.spot(block, None))
    }

    /// Where the cell being written is.
    pub fn cell(&self) -> Option<At> {
        self.cell.map(|c| c.2)
    }

    /// The table being written in: whether it has lines and a header.
    pub fn table(&self, block: usize) -> Option<(bool, bool)> {
        let source = self.sources.get(block)?;
        let Part::Table(grid) = &self.outlines[source.outline].parts[source.part] else { return None };
        self.cell.is_some().then(|| (!grid.borders_hidden(), grid.has_header()))
    }

    /// Changes the table being written in.
    pub fn change(&mut self, block: usize, what: &str) -> Option<Spot> {
        let source = self.sources.get(block)?.clone();
        let (_, _, mut at) = self.cell?;
        let Part::Table(grid) = &mut self.outlines[source.outline].parts[source.part] else { return None };
        let (what, value) = what.split_once(':').unwrap_or((what, ""));
        let mut text = None;
        match what {
            "above" => grid.insert_row(at.0),
            "below" => {
                grid.insert_row(at.0 + 1);
                at.0 += 1;
            }
            "left" => grid.insert_column(at.1),
            "right" => {
                grid.insert_column(at.1 + 1);
                at.1 += 1;
            }
            "borders" => grid.toggle_borders(),
            "header" => grid.toggle_header(),
            "shade" => grid.set_shade((at, at), (!value.is_empty()).then_some(value)),
            "sort" => grid.sort(at.1, value == "down"),
            "rows" if grid.delete_rows(at.0, at.0) => {}
            "columns" if grid.delete_columns(at.1, at.1) => {}
            "text" => text = Some(grid.to_text()),
            "rows" | "columns" | "delete" => text = Some("<p><br></p>".into()),
            _ => return None,
        }
        if let Some(html) = text {
            self.outlines[source.outline].parts.splice(source.part..=source.part, parts(&html));
            self.tables.clear();
            self.cell = None;
            self.touched(&source);
            return self.find(&Source { range: 0..0, ..source }, 0);
        }
        self.cell = Some((source.outline, source.part, grid.near(at)));
        self.touched(&source);
        Some(self.spot(block, None))
    }

    /// Puts a table at a byte of a block's text.
    pub fn insert_table(&mut self, block: usize, byte: usize, (rows, columns): (usize, usize)) -> Option<Spot> {
        let (source, rich) = self.text(block)?;
        let mut new = parts(&Grid::new(rows, columns));
        let outline = &self.outlines[source.outline].parts;
        let last = source.part + 1 == outline.len();
        let mut part = source.part;
        let from = if self.in_cell(&source) {
            // Under the table, not inside it.
            part += 1;
            part
        } else {
            let plain = self.model.row_data(block)?.plain;
            let at = source.range.start + source.lead + plain.get(..byte).unwrap_or(&plain).chars().count();
            let (before, after) = rich.parted(at);
            part += usize::from(before.is_some());
            let end = after.map(Part::Text);
            new = before.map(Part::Text).into_iter().chain(new).chain(end).collect();
            source.part
        };
        if last && matches!(new.last(), Some(Part::Table(_))) {
            new.extend(parts("<p><br></p>"));
        }
        let until = if from == source.part { from + 1 } else { from };
        self.outlines[source.outline].parts.splice(from..until, new);
        self.tables.clear();
        self.cell = Some((source.outline, part, (0, 0)));
        self.touched(&source);
        let block = self.sources.iter().position(|s| (s.outline, s.part) == (source.outline, part))?;
        Some(self.spot(block, None))
    }

    fn touched(&mut self, source: &Source) {
        self.outlines[source.outline].edited = true;
        self.refresh();
    }

    /// The block that shows a paragraph, with the caret at a character of the part's text.
    fn find(&self, source: &Source, at: usize) -> Option<Spot> {
        if self.in_cell(source) {
            let block = self.sources.iter().position(|s| (s.outline, s.part) == (source.outline, source.part))?;
            let caret = self.text(block)?.1.bytes(at);
            return Some(Spot { block, caret, from: caret });
        }
        let (block, found) = self.sources.iter().enumerate().find(|(_, s)| !s.object && s.outline == source.outline && s.part == source.part && s.range.start <= at && at <= s.range.end)?;
        let plain = self.model.row_data(block)?.plain;
        let caret = plain.char_indices().nth(at.saturating_sub(found.range.start + found.lead)).map_or(plain.len(), |(i, _)| i);
        Some(Spot { block, caret, from: caret })
    }

    /// Goes to a paragraph.
    pub fn edit(&mut self, block: usize, caret: Option<usize>) -> Spot {
        self.cell = None;
        self.spot(block, caret)
    }

    pub fn spot(&self, block: usize, caret: Option<usize>) -> Spot {
        let end = self.model.row_data(block).map_or(0, |b| b.plain.len());
        let caret = caret.unwrap_or(end).min(end);
        Spot { block, caret, from: caret }
    }

    /// The end of the last note, or a new one when the page has none to write
    /// in.
    pub fn end(&mut self) -> Option<Spot> {
        self.cell = None;
        if let Some(block) = self.sources.len().checked_sub(1).filter(|block| self.text(*block).is_some()) {
            return Some(self.spot(block, None));
        }
        let under = (0..self.outlines.len()).filter(|i| !self.outlines[*i].gone).map(|i| self.place(i).1 + self.sizes.get(&i).map_or(100.0, |s| s.1) + 24.0).fold(140.0, f64::max);
        self.add_note(48.0, under)
    }

    /// The first note, from the title.
    pub fn first(&mut self) -> Option<Spot> {
        self.cell = None;
        if let Some(note) = self.sources.iter().position(|s| !s.object) {
            return Some(Spot { block: note, caret: 0, from: 0 });
        }
        self.add_note(48.0, 140.0)
    }

    /// Takes what a paragraph's box holds now. Says where to go on writing if
    /// the paragraph was split.
    pub fn rewrite(&mut self, block: usize, new: &str, caret: usize) -> Option<Spot> {
        let (source, rich) = self.rich(block)?;
        let from = source.range.start + source.lead;
        rich.rewrite(from..source.range.end, new);
        let at = from + new.get(..caret).unwrap_or(new).chars().count();
        self.touched(&source);
        // A cell holds all its lines in one box.
        (new.contains('\n') && !self.in_cell(&source)).then(|| self.find(&source, at)).flatten()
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
        // Before it there is another paragraph, a picture or a file.
        if source.range.start == 0 {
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
        let (source, rich) = self.text(block)?;
        let from = source.range.start + source.lead;
        let chars = |byte: usize| from + plain.get(..byte).unwrap_or(&plain).chars().count();
        let (start, end) = (chars(range.start), chars(range.end));
        // A caret looks at the letter before it.
        let at = if start == end { start.saturating_sub(1).max(from) } else { start };
        let style = rich.mark_at(at).map(|m| Style::of(m)).unwrap_or_default();
        let para = &rich.paras[rich.para_at(start)];
        let look = Look::of(para, BODY);
        let list = para.blocks.iter().rev().find_map(|b| match name(&b.tag) {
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
            tags: rich.tags_at(start),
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
            "up" | "down" if source.range.start != 0 || source.lead != 0 || what == "down" => {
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
            let html: String = outline.parts.iter().map(Part::html).collect();
            self.value["outlines"][outline.at]["html"] = json!(html);
            outline.edited = false;
        }
        if !self.ink.is_empty() || self.value["ink"].is_array() {
            self.value["ink"] = self.ink.iter().map(|d| d.item.value()).collect();
        }
        let gone: HashSet<usize> = self.outlines.iter().filter(|o| o.gone).map(|o| o.at).collect();
        let mut value = self.value.clone();
        if let Some(list) = value["outlines"].as_array_mut() {
            let mut at = 0..;
            list.retain(|_| at.next().is_some_and(|i| !gone.contains(&i)));
        }
        value
    }
}

/// A picture or a file, where its paragraph goes.
fn draw(object: Object, place: Block, pictures: &HashMap<String, Image>, dark: bool) -> Block {
    match object {
        Object::Picture { asset, width } => {
            let picture = pictures.get(&asset).cloned().unwrap_or_default();
            let size = picture.size();
            let known = size.width > 0;
            let ratio = if known { size.height as f32 / size.width as f32 } else { 0.6 };
            Block { kind: 1, picture, ratio, wide: width.unwrap_or(if known { size.width as f32 } else { 600.0 }), ..place }
        }
        Object::File { name, size, kind, .. } => {
            let icon = art::line(assets::icon(&kind, &name), 1.75, if dark { "#cf9de9" } else { "#7a22c9" });
            Block { kind: 4, plain: name.into(), label: assets::size(size).into(), tag: icon, ..place }
        }
    }
}

/// The cells of a table by columns, which are as wide as their longest cell.
fn columns(grid: &Grid) -> Vec<Vec<Cell>> {
    let rows: Vec<&[Held]> = grid.rows().collect();
    let text = |cell: &Held| match cell {
        // Written in by its own text; one with pictures says their names.
        Held::Text(rich) if !rich.text.contains(OBJECT) => (rich.text.clone(), true),
        other => (other.text(), false),
    };
    let heights: Vec<f32> = rows.iter().map(|r| r.iter().map(|c| text(c).0.split('\n').count()).max().unwrap_or(1) as f32 * BODY * 1.38 + 5.0).collect();
    let count = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let cell = |row: &[Held], i: usize, height: f32| {
        let Some(cell) = row.get(i) else { return Cell { height, ..Default::default() } };
        let (text, can) = text(cell);
        let shade = cell.shade().and_then(|c| hex(&c));
        let bold = cell.is_header() || matches!(cell, Held::Text(rich) if rich.has(0..rich.len(), &["b", "strong"]));
        Cell { text: text.into(), bold, height, can, align: cell.align() as i32, shade: art::color(shade.as_deref().unwrap_or_default()) }
    };
    (0..count).map(|i| rows.iter().zip(&heights).map(|(row, height)| cell(row, i, *height)).collect()).collect()
}

fn text_blocks(rich: &Rich, dark: bool, mut each: impl FnMut(Range<usize>, usize, Option<Object>, Block)) {
    let mut start = 0;
    let night = usize::from(dark);
    let lines = rich.text.split('\n').zip(pieces(rich)).zip(bullets(&rich.paras));
    for (i, (para, ((line, mut pieces), bullet))) in rich.paras.iter().zip(lines).enumerate() {
        let len = line.chars().count();
        // Its tags go apart from its letters.
        let tags: Vec<_> = (start..start + len).map_while(|at| rich.mark_at(at)?.atom.clone().filter(|raw| raw.contains("\"nt-tag\""))).collect();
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
        let lead = len - plain.chars().count();
        let last = i + 1 == rich.paras.len();
        // Pictures and files cut the paragraph: each goes in a row of its own.
        let mut at = start + lead;
        let mut rest = plain;
        let mut pieces = pieces.into_iter().peekable();
        let mut bullet = bullet;
        let mut above = look.above;
        let mut first = true;
        loop {
            let text = rest.split(OBJECT).next().unwrap_or_default();
            let own: Vec<(String, Style)> = std::iter::from_fn(|| pieces.next_if(|p| !p.0.contains(OBJECT))).collect();
            rest = &rest[text.len()..];
            let count = text.chars().count();
            let object = rich.object_at(at + count).filter(|_| !rest.is_empty());
            let tagged = first && !tags.is_empty();
            if !text.is_empty() || tagged || (object.is_none() && (first || last)) {
                let size = own.iter().filter_map(|p| p.1.size).reduce(f32::max).unwrap_or(look.size);
                let source = if text.is_empty() { EMPTY.into() } else { markdown(&own, LINK[night]) };
                let shown = StyledText::from_markdown(&source).unwrap_or_else(|_| StyledText::from_plain_text(text));
                let icon = |i: usize| {
                    tags.get(i).filter(|_| tagged).map_or_else(Image::default, |raw| {
                        let (icon, color) = tag_icon(raw);
                        art::line(icon, 2.0, color)
                    })
                };
                let block = Block {
                    shown,
                    plain: text.into(),
                    size,
                    bold: !own.is_empty() && own.iter().all(|p| p.1.bold),
                    italic: !own.is_empty() && own.iter().all(|p| p.1.italic),
                    light: look.light,
                    quote: look.quote,
                    color: art::color(look.color.unwrap_or(TEXT)[night]),
                    indent: look.indent,
                    above: std::mem::take(&mut above),
                    // Slint's rows are this much lower than the original's.
                    below: size * 0.05 + if object.is_none() { look.below } else { 0.0 },
                    align: look.align as i32,
                    bullet: bullet.take().unwrap_or_default().into(),
                    tags: if tagged { tags.len() as i32 } else { 0 },
                    tag: icon(0),
                    tag2: icon(1),
                    check: tagged && line.starts_with(['☐', '☑']),
                    checked: tagged && line.starts_with('☑'),
                    ..Default::default()
                };
                let lead = if first { lead } else { 0 };
                each(at - lead..at + count, lead, None, block);
            }
            at += count;
            first = false;
            let Some(object) = object else { break };
            let place = Block { indent: look.indent, above: std::mem::take(&mut above) + 2.0, below: 2.0, bullet: bullet.take().unwrap_or_default().into(), size: look.size, align: look.align as i32, ..Default::default() };
            each(at..at + 1, 0, Some(object), place);
            at += 1;
            rest = &rest[OBJECT.len_utf8()..];
            pieces.next();
        }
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
    fn writes_in_a_table() {
        let mut p = page("<p>uno dos</p>");
        let spot = p.insert_table(1, 3, (1, 2)).unwrap();
        assert_eq!((spot.block, p.cell()), (2, Some((0, 0))));
        assert_eq!(p.rewrite(2, "a\nb", 3), None);
        assert_eq!(p.format(2, "bold", 0..1), Some(Spot { block: 2, caret: 1, from: 0 }));
        assert!(p.now(2, 0..1).unwrap().bold && p.now(1, 0..0).is_some());
        p.change(2, "below").unwrap();
        assert_eq!((p.cell(), p.table(2)), (Some((1, 0)), Some((true, false))));
        p.rewrite(2, "c", 1);
        let first = "<td><b>a</b><br>b</td>";
        assert_eq!(html(&mut p), format!("<p>uno</p><table><tbody><tr>{first}<td><br></td></tr><tr><td>c</td><td><br></td></tr></tbody></table><p> dos</p>"));
        p.enter(2, (0, 1)).unwrap();
        p.change(2, "columns").unwrap();
        p.change(2, "shade:#d9d9d9").unwrap();
        assert!(html(&mut p).contains("<td style=\"background-color: #d9d9d9\"><b>a</b>"));
        p.change(2, "rows").unwrap();
        // Without its last row there is no table.
        assert_eq!(p.change(2, "rows").map(|s| (s.block, s.caret)), Some((2, 0)));
        assert_eq!(html(&mut p), "<p>uno</p><p><br></p><p> dos</p>");
        assert!(p.cell().is_none() && p.change(2, "rows").is_none());
    }

    #[test]
    fn pictures_and_files_go_in_rows_of_their_own() {
        let mut p = page("<p>a<img data-asset=\"x.png\" style=\"width: 40px\"> b</p><p><span class=\"nt-file\" data-asset=\"y.pdf\" data-name=\"Y.pdf\" data-size=\"2048\"></span></p>");
        let rows: Vec<_> = p.model.iter().skip(1).map(|b| (b.kind, b.plain.to_string())).collect();
        assert_eq!(rows, [(0, "a".into()), (1, String::new()), (0, " b".into()), (4, "Y.pdf".into()), (0, String::new())]);
        assert_eq!(p.model.row_data(4).unwrap().label, "2.0 KB");
        assert!(p.now(2, 0..0).is_none() && p.rewrite(4, "no", 0).is_none());
        p.rewrite(3, " bc", 3);
        // Backspace after a picture takes it out.
        assert_eq!(p.join(3), Some(Spot { block: 1, caret: 1, from: 1 }));
        assert_eq!(p.join(3).map(|s| s.block), Some(2));
        assert_eq!(html(&mut p), "<p>a bc</p><p></p>");
    }

    #[test]
    fn an_empty_page_gets_a_note() {
        let mut p = Page::read(json!({ "id": "p", "outlines": [] }));
        assert_eq!(p.end(), Some(Spot { block: 0, caret: 0, from: 0 }));
        p.rewrite(0, "hola", 4);
        assert_eq!(html(&mut p), "<p>hola</p>");
    }
}
