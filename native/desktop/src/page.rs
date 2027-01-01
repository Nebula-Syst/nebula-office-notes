//! The page on screen: its notes and ink.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    canvas, div, fill, point, prelude::*, px, rgb, size, transparent_black, AnyElement, Bounds, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, SharedString,
    ScrollHandle, TextRun, WeakEntity, Window,
};
use serde_json::{json, Value};

use crate::editor::{self, color, Editor, Format, State, Way};
use crate::history::{Log, Spot, Step};
use crate::pictures::Pictures;
use notes_core::assets;
use notes_core::grid::{At, Cell, Grid};
use notes_core::ink::Item;
use notes_core::look::{Align, BODY};
use notes_core::notes::{now, text};
use notes_core::parts::{parts, Part};
use notes_core::rich::attr;
use crate::theme::{Theme, FONT};

/// Widest a note gets before its lines break.
const WIDEST: f32 = 640.0;
/// Room at the sides of a cell, and its line.
const CELL: f32 = 13.0;
const NARROWEST: f32 = 60.0;

mod draw;
pub use draw::{Drawn, Kit, Tool};

/// What is done to a table, from the cell being written.
#[derive(Clone, Copy, PartialEq)]
pub enum Change {
    Above,
    Below,
    Left,
    Right,
    DeleteTable,
    DeleteColumns,
    DeleteRows,
    Borders,
    Header,
    Shade(Option<&'static str>),
    Align(&'static str),
    Sort(bool),
    ToText,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Select {
    Table,
    Column,
    Row,
    Cell,
}


pub struct Page {
    pub value: Value,
    pub title: Entity<Editor>,
    /// The protected section it is in, whose files are encrypted.
    pub guard: Option<String>,
    outlines: Vec<Outline>,
    pictures: Entity<Pictures>,
    scroll: ScrollHandle,
    /// The text last written in, which the toolbar formats.
    active: Option<WeakEntity<Editor>>,
    /// The last note was made by a click and has nothing in it yet.
    fresh: bool,
    /// The cells selected, by a corner and the one across.
    selected: Option<(Spot, At, At)>,
    log: Log,
    /// Has the keyboard while no text is being written.
    focus: FocusHandle,
    ink: Vec<Rc<Drawn>>,
    ink_edited: bool,
    kit: Kit,
    doing: Option<draw::Doing>,
    /// The ink and the notes selected.
    chosen: HashSet<String>,
    notes: BTreeSet<usize>,
    nudged: Option<Instant>,
    /// Where each note was drawn last, in the window.
    places: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
}

pub enum Event {
    Edited,
    Failed(String),
    /// The caret moved, so the ribbon may look otherwise.
    Moved,
}

impl EventEmitter<Event> for Page {}

struct Outline {
    /// Its place in the file.
    at: usize,
    parts: Vec<Shown>,
    edited: bool,
    /// Deleted, though it may come back. It keeps its place until then.
    gone: bool,
}

enum Shown {
    Text(Entity<Editor>),
    Table(Sheet),
    /// Only shown: its HTML and its text.
    Still(String, String),
}

/// A table with its cells taken out, each in a box of its own.
struct Sheet {
    grid: Grid,
    cells: Vec<Vec<Slot>>,
}

struct Slot {
    shade: Option<Hsla>,
    header: bool,
    align: Align,
    shown: Result<Entity<Editor>, (String, String)>,
}

impl Shown {
    fn html(&self, cx: &gpui::App) -> String {
        match self {
            Self::Text(editor) => editor.read(cx).rich.html(),
            Self::Table(sheet) => {
                let cell = |slot: &Slot| slot.shown.as_ref().map_or_else(|still| still.0.clone(), |e| e.read(cx).rich.html());
                sheet.grid.html_of(&sheet.cells.iter().map(|r| r.iter().map(cell).collect()).collect::<Vec<_>>())
            }
            Self::Still(html, _) => html.clone(),
        }
    }
}

impl Page {
    pub fn new(value: Value, root: &Path, kit: Kit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let log = Log::default();
        let title = cx.new(|cx| Editor::line(text(&value, "title"), "", 80.0 / 3.0, 900.0, window, cx).fitting(284.0).light().logging(&log, None));
        cx.subscribe_in(&title, window, |this, _, event, window, cx| match event {
            editor::Event::Changed => cx.emit(Event::Edited),
            editor::Event::History(back) => this.step(*back, window, cx),
            _ => {}
        })
        .detach();
        cx.observe(&title, |_, _, cx| cx.emit(Event::Moved)).detach();
        let pictures = cx.new(|cx| Pictures::new(root.to_owned(), cx));
        cx.observe(&pictures, |_, _, cx| cx.notify()).detach();
        let ink = value["ink"].as_array().into_iter().flatten().filter_map(Item::parse).map(|item| Rc::new(Drawn::new(item))).collect();
        let mut page = Self {
            value,
            title,
            guard: None,
            outlines: Vec::new(),
            pictures,
            scroll: ScrollHandle::new(),
            active: None,
            fresh: false,
            selected: None,
            log,
            focus: cx.focus_handle(),
            ink,
            ink_edited: false,
            kit,
            doing: None,
            chosen: HashSet::new(),
            notes: BTreeSet::new(),
            nudged: None,
            places: Rc::default(),
        };
        for at in 0..page.value["outlines"].as_array().map_or(0, Vec::len) {
            page.show_outline(at, window, cx);
        }
        page
    }

    pub fn id(&self) -> &str {
        text(&self.value, "id")
    }

    fn show_outline(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let parts = self.build(self.outlines.len(), at, window, cx);
        self.outlines.push(Outline { at, parts, edited: false, gone: false });
    }

    /// The boxes of a note, from its HTML.
    fn build(&self, index: usize, at: usize, window: &mut Window, cx: &mut Context<Self>) -> Vec<Shown> {
        let place = &self.value["outlines"][at];
        // A note that was never resized is as wide as its text.
        let wide = place["w"].as_f64().map(|w| (w as f32).clamp(40.0, 4000.0));
        let store = self.pictures.clone();
        let log = self.log.clone();
        let show = |(part, piece): (usize, Part), window: &mut Window, cx: &mut Context<Self>| match piece {
            Part::Text(rich) => {
                let editor = cx.new(|cx| {
                    let editor = Editor::new(rich, wide.unwrap_or(WIDEST), window, cx).with(&store).logging(&log, Some(Spot { outline: index, part, cell: None }));
                    if wide.is_some() { editor } else { editor.fitting(40.0) }
                });
                Self::watch(&editor, index, window, cx);
                Shown::Text(editor)
            }
            Part::Table(mut grid) => {
                let mut slot = |at: At, cell: Cell| {
                    let shade = cell.shade().as_deref().and_then(color);
                    let (header, align) = (cell.is_header(), cell.align());
                    let shown = match cell {
                        Cell::Text(rich) => {
                            let editor = cx.new(|cx| Editor::new(rich, WIDEST, window, cx).with(&store).cell(shade).logging(&log, Some(Spot { outline: index, part, cell: Some(at) })));
                            Self::watch(&editor, index, window, cx);
                            Ok(editor)
                        }
                        still => Err((still.html(), still.text())),
                    };
                    Slot { shade, header, align, shown }
                };
                let cells = grid.take().into_iter().enumerate().map(|(r, row)| row.into_iter().enumerate().map(|(c, cell)| slot((r, c), cell)).collect()).collect();
                Shown::Table(Sheet { grid, cells })
            }
            Part::Other { html, text } => Shown::Still(html, text),
        };
        parts(text(place, "html")).into_iter().enumerate().map(|part| show(part, window, cx)).collect()
    }

    fn watch(editor: &Entity<Editor>, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe(editor, |_, _, cx| cx.emit(Event::Moved)).detach();
        cx.subscribe_in(editor, window, move |this, editor, event, window, cx| match event {
            editor::Event::Changed => {
                this.outlines[index].edited = true;
                this.fresh &= index + 1 < this.outlines.len();
                this.selected = None;
                cx.emit(Event::Edited);
            }
            editor::Event::Leave(way) => this.leave(editor, *way, window, cx),
            editor::Event::History(back) => this.step(*back, window, cx),
            editor::Event::Files(files) => this.import(files.clone(), false, window, cx),
            editor::Event::Picture(bytes, ext) => {
                let (bytes, name) = (bytes.clone(), format!("picture.{ext}"));
                let guard = this.guard.clone();
                this.keep(move |root| vec![assets::add(root, guard.as_deref(), &name, &bytes)], window, cx);
            }
            editor::Event::Open(asset, name) => this.open_file(asset, name, cx),
            _ => {}
        })
        .detach();
    }

    /// Every text of the notes, in the order they are read.
    fn texts(&self) -> Vec<(Spot, &Entity<Editor>)> {
        let mut out = Vec::new();
        for (outline, o) in self.outlines.iter().enumerate() {
            for (part, shown) in o.parts.iter().enumerate() {
                match shown {
                    Shown::Text(editor) => out.push((Spot { outline, part, cell: None }, editor)),
                    Shown::Table(sheet) => {
                        for (r, row) in sheet.cells.iter().enumerate() {
                            out.extend(row.iter().enumerate().filter_map(|(c, slot)| Some((Spot { outline, part, cell: Some((r, c)) }, slot.shown.as_ref().ok()?))));
                        }
                    }
                    Shown::Still(..) => {}
                }
            }
        }
        out
    }

    fn spot_of(&self, editor: &Entity<Editor>) -> Option<Spot> {
        self.texts().into_iter().find(|(_, e)| *e == editor).map(|(s, _)| s)
    }

    fn at(&self, spot: Spot) -> Option<Entity<Editor>> {
        self.texts().into_iter().find(|(s, _)| *s == spot).map(|(_, e)| e.clone())
    }

    /// Where the caret is or was last, if it is in a note.
    fn here(&self) -> Option<Spot> {
        self.spot_of(&self.active()?)
    }

    fn sheet(&self, spot: Spot) -> Option<&Sheet> {
        match self.outlines.get(spot.outline)?.parts.get(spot.part)? {
            Shown::Table(sheet) => Some(sheet),
            _ => None,
        }
    }

    /// The table being written in: whether it has lines and a header, and how
    /// the cell there is aligned.
    pub fn table(&self) -> Option<(bool, bool, Align)> {
        let here = self.here()?;
        let (row, column) = here.cell?;
        let sheet = self.sheet(here)?;
        Some((!sheet.grid.borders_hidden(), sheet.cells[0].first().is_some_and(|c| c.header), sheet.cells[row][column].align))
    }

    /// Puts the caret in a text.
    fn go(&mut self, editor: &Entity<Editor>, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        editor.update(cx, |e, cx| e.set_caret(at, cx));
        self.focus_text(editor, window, cx);
    }

    fn focus_text(&mut self, editor: &Entity<Editor>, window: &mut Window, cx: &mut Context<Self>) {
        let focus = editor.focus_handle(cx);
        window.focus(&focus, cx);
        self.find_active(window, cx);
        cx.notify();
    }

    /// A key took the caret out of a text, to the one beside it in its note.
    fn leave(&mut self, editor: &Entity<Editor>, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.spot_of(editor) else { return };
        let forward = matches!(way, Way::Down | Way::Right | Way::Next);
        let texts: Vec<_> = self.texts().into_iter().filter(|(s, _)| s.outline == from.outline).map(|(s, e)| (s, e.clone())).collect();
        let Some(i) = texts.iter().position(|(s, _)| *s == from) else { return };
        let out = |s: &Spot| s.part != from.part;
        let next = match way {
            Way::Up | Way::Down => {
                // In a table, to the cell over it or under it.
                let (row, column) = from.cell.unwrap_or_default();
                let to = if forward { Some(row + 1) } else { row.checked_sub(1) };
                let cell = texts.iter().find(|(s, _)| from.cell.is_some() && !out(s) && s.cell == to.map(|r| (r, column)));
                cell.or_else(|| {
                    let beside = if forward { texts[i..].iter().find(|(s, _)| out(s)) } else { texts[..i].iter().rev().find(|(s, _)| out(s)) };
                    // Into a table from under it: to its last row, at the left.
                    beside.filter(|_| forward).or_else(|| beside.map(|(b, _)| texts.iter().find(|(s, _)| s.part == b.part && s.cell.map(|c| c.0) == b.cell.map(|c| c.0)))?)
                })
            }
            _ => if forward { texts.get(i + 1) } else { i.checked_sub(1).map(|i| &texts[i]) },
        };
        let tab = matches!(way, Way::Next | Way::Before);
        let Some((_, next)) = next.filter(|(s, _)| !tab || s.part == from.part) else {
            if way == Way::Next {
                // Tab in the last cell makes another row.
                self.change(Change::Below, window, cx);
                if let Some(spot) = self.here().and_then(|s| Some(Spot { cell: Some((s.cell?.0, 0)), ..s })) {
                    if let Some(first) = self.at(spot) {
                        self.go(&first, None, window, cx);
                    }
                }
            }
            return;
        };
        self.go(next, (forward && !tab).then_some(0), window, cx);
        if tab {
            next.update(cx, |e, _| e.select_all());
        }
    }

    /// The HTML of each part of a note.
    fn htmls(&self, outline: usize, cx: &gpui::App) -> Vec<String> {
        self.outlines[outline].parts.iter().map(|p| p.html(cx)).collect()
    }

    /// Writes a note another way, and makes its boxes again.
    fn rewrite(&mut self, outline: usize, html: String, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.outlines[outline].at;
        self.value["outlines"][at]["html"] = json!(html);
        self.outlines[outline].parts = self.build(outline, at, window, cx);
        self.outlines[outline].edited = true;
        self.fresh &= outline + 1 < self.outlines.len();
        cx.emit(Event::Edited);
        cx.notify();
    }

    fn remember(&mut self, outline: usize, spot: Spot, cx: &gpui::App) {
        let step = Step::Note(outline, self.htmls(outline, cx).concat(), Some(spot));
        self.log.borrow_mut().push(step);
    }

    pub fn can_undo(&self) -> (bool, bool) {
        let log = self.log.borrow();
        (!log.undo.is_empty(), !log.redo.is_empty())
    }

    /// Undoes the last thing done to the page, or does it again.
    pub fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let step = self.log.borrow_mut().side(back).pop();
        let Some(step) = step else { return };
        self.nudged = None;
        self.selected = None;
        let was = match step {
            Step::Text(spot, rich, caret) => {
                let Some(editor) = spot.map_or_else(|| Some(self.title.clone()), |s| self.at(s)) else { return };
                let (rich, before) = editor.update(cx, |e, cx| e.restore(rich, caret, cx));
                self.focus_text(&editor, window, cx);
                Step::Text(spot, rich, before)
            }
            Step::Note(outline, html, spot) => {
                let was = Step::Note(outline, self.htmls(outline, cx).concat(), self.here().filter(|s| s.outline == outline).or(spot));
                self.rewrite(outline, html, window, cx);
                let first = || self.texts().into_iter().find(|(s, _)| s.outline == outline).map(|(_, e)| e.clone());
                if let Some(editor) = spot.and_then(|s| self.at(s)).or_else(first) {
                    self.go(&editor, None, window, cx);
                }
                was
            }
            Step::Layout(layout) => {
                let mut was = self.layout();
                was.places.truncate(layout.places.len());
                self.set_layout(layout, window, cx);
                self.focus_page(window, cx);
                Step::Layout(was)
            }
        };
        self.log.borrow_mut().side(!back).push(was);
    }

    /// The cells a command acts on: the selected ones, or that of the caret.
    fn cells(&self) -> Option<(Spot, At, At)> {
        let here = self.here()?;
        let cell = here.cell?;
        let (a, b) = self.selected.filter(|(s, ..)| (s.outline, s.part) == (here.outline, here.part)).map_or((cell, cell), |(_, a, b)| (a, b));
        Some((here, (a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1))))
    }

    pub fn change(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let Some((here, from, to)) = self.cells() else { return };
        let mut htmls = self.htmls(here.outline, cx);
        let Some(mut grid) = Grid::parse(&htmls[here.part]) else { return };
        self.remember(here.outline, here, cx);
        let mut caret = here.cell.unwrap_or_default();
        let mut gone = None;
        match change {
            Change::Above => {
                grid.insert_row(from.0);
                caret.0 = from.0;
            }
            Change::Below => {
                grid.insert_row(to.0 + 1);
                caret.0 = to.0 + 1;
            }
            Change::Left => {
                grid.insert_column(from.1);
                caret.1 += 1;
            }
            Change::Right => grid.insert_column(to.1 + 1),
            Change::DeleteTable => gone = Some("<p><br></p>".to_owned()),
            Change::DeleteRows | Change::DeleteColumns => {
                let left = if change == Change::DeleteRows { grid.delete_rows(from.0, to.0) } else { grid.delete_columns(from.1, to.1) };
                caret = from;
                gone = (!left).then(|| "<p><br></p>".into());
            }
            Change::Borders => grid.toggle_borders(),
            Change::Header => grid.toggle_header(),
            Change::Shade(color) => grid.set_shade((from, to), color),
            Change::Align(way) => grid.set_align((from, to), way),
            Change::Sort(down) => grid.sort(caret.1, down),
            Change::ToText => gone = Some(grid.to_text()),
        }
        let paints = matches!(change, Change::Shade(_) | Change::Align(_) | Change::Borders | Change::Header);
        self.selected = self.selected.filter(|_| paints);
        let text = gone.is_some();
        htmls[here.part] = gone.unwrap_or_else(|| {
            caret = grid.near(caret);
            grid.html()
        });
        // Text in place of the table joins the one before it.
        let before = here.part.checked_sub(1).and_then(|p| if let Shown::Text(e) = &self.outlines[here.outline].parts[p] { Some((p, e.read(cx).rich.len() + 1)) } else { None });
        self.rewrite(here.outline, htmls.concat(), window, cx);
        let (part, at) = if text { before.unwrap_or((here.part, 0)) } else { (here.part, 0) };
        let spot = Spot { outline: here.outline, part, cell: (!text).then_some(caret) };
        if let Some(editor) = self.at(spot) {
            self.go(&editor, text.then_some(at), window, cx);
        }
    }

    pub fn select(&mut self, what: Select, cx: &mut Context<Self>) {
        let Some(here) = self.here() else { return };
        let (Some((row, column)), Some(sheet)) = (here.cell, self.sheet(here)) else { return };
        let (rows, columns) = (sheet.cells.len() - 1, sheet.cells.iter().map(Vec::len).max().unwrap_or(1) - 1);
        let (a, b) = match what {
            Select::Table => ((0, 0), (rows, columns)),
            Select::Column => ((0, column), (rows, column)),
            Select::Row => ((row, 0), (row, columns)),
            Select::Cell => ((row, column), (row, column)),
        };
        self.selected = Some((here, a, b));
        cx.notify();
    }

    /// The caret's text, or that of a new note when it is in none.
    fn writing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Spot> {
        if let Some(here) = self.here() {
            // One left empty comes back.
            self.outlines[here.outline].gone = false;
            return Some(here);
        }
        // Under the others.
        let y = (0..self.outlines.len()).filter(|i| !self.outlines[*i].gone).filter_map(|i| self.place_of(i)).fold(128.0, |low: f64, r| low.max(r.y + r.h + 24.0)) - 12.0;
        self.start_note(48.0, y as f32, window, cx);
        self.here()
    }

    pub fn insert_table(&mut self, rows: usize, columns: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(here) = self.writing(window, cx) else { return };
        let Some(editor) = self.at(here) else { return };
        self.remember(here.outline, here, cx);
        let mut htmls = self.htmls(here.outline, cx);
        let (mut part, line) = (here.part, "<p><br></p>");
        let last = here.part + 1 == htmls.len();
        if here.cell.is_some() {
            // Under the table, not inside it.
            part += 1;
            htmls.insert(part, Grid::new(rows, columns) + if last { line } else { "" });
        } else {
            let editor = editor.read(cx);
            let (before, after) = editor.rich.parted(editor.caret());
            part += usize::from(before.is_some());
            let after = after.map_or_else(|| if last { line.into() } else { String::new() }, |r| r.html());
            htmls[here.part] = format!("{}{}{after}", before.map(|r| r.html()).unwrap_or_default(), Grid::new(rows, columns));
        }
        self.selected = None;
        self.rewrite(here.outline, htmls.concat(), window, cx);
        if let Some(first) = self.at(Spot { outline: here.outline, part, cell: Some((0, 0)) }) {
            self.go(&first, None, window, cx);
        }
    }

    /// Puts files at the caret: pictures are seen, unless they are to be attached.
    pub fn import(&mut self, files: Vec<PathBuf>, attach: bool, window: &mut Window, cx: &mut Context<Self>) {
        let guard = self.guard.clone();
        self.keep(move |root| files.iter().map(|f| assets::import(root, guard.as_deref(), f, attach)).collect(), window, cx);
    }

    /// Writes files beside the notes, away from the screen's thread, and then
    /// what shows them at the caret there was.
    fn keep(&mut self, write: impl FnOnce(&Path) -> Vec<std::io::Result<String>> + Send + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.writing(window, cx).and_then(|s| self.at(s)) else { return };
        let root = self.pictures.read(cx).root.clone();
        let folder = root.clone();
        let written = cx.background_executor().spawn(async move { write(&folder) });
        cx.spawn_in(window, async move |this, cx| {
            let (mut kept, mut failed) = (Vec::new(), None);
            for done in written.await {
                match done {
                    Ok(html) => kept.push(html),
                    Err(err) => failed = Some(err),
                }
            }
            let shown = this.update_in(cx, |this, window, cx| {
                if let Some(err) = failed {
                    cx.emit(Event::Failed(format!("Could not add the file: {err}")));
                }
                // A table changed meanwhile has other boxes.
                let editor = if this.spot_of(&editor).is_some() { Some(editor) } else { this.writing(window, cx).and_then(|s| this.at(s)) };
                if let Some(editor) = editor {
                    editor.update(cx, |e, cx| e.insert_objects(&kept, cx));
                }
            });
            if shown.is_err() {
                // The page was closed: nothing shows them.
                for path in kept.iter().filter_map(|html| assets::path(&root, &attr(html, "data-asset")?)) {
                    let _ = std::fs::remove_file(path);
                }
            }
        })
        .detach();
    }

    /// Opens a copy of a file with the system. What could run is only shown in its folder.
    fn open_file(&mut self, asset: &str, name: &str, cx: &mut Context<Self>) {
        let (root, asset, name) = (self.pictures.read(cx).root.clone(), asset.to_owned(), name.to_owned());
        let copied = cx.background_executor().spawn(async move { assets::export(&root, &asset, &name) });
        cx.spawn(async move |this, cx| {
            let copied = copied.await;
            // The window may have closed.
            let _ = this.update(cx, |_, cx| match copied {
                Ok((path, true)) => cx.open_with_system(&path),
                Ok((path, false)) => cx.reveal_path(&path),
                Err(err) => cx.emit(Event::Failed(format!("Could not open the file: {err}"))),
            });
        })
        .detach();
    }

    /// What to write in the page's file.
    pub fn commit(&mut self, cx: &gpui::App) -> Value {
        self.value["title"] = json!(self.title.read(cx).rich.text);
        for outline in self.outlines.iter_mut().filter(|o| o.edited) {
            let html: String = outline.parts.iter().map(|part| part.html(cx)).collect();
            self.value["outlines"][outline.at]["html"] = json!(html);
            outline.edited = false;
        }
        if std::mem::take(&mut self.ink_edited) {
            self.value["ink"] = self.ink.iter().map(|d| d.item.value()).collect();
        }
        let mut value = self.value.clone();
        if let Some(list) = value["outlines"].as_array_mut() {
            if self.fresh {
                list.pop();
            }
            let gone: HashSet<usize> = self.outlines.iter().filter(|o| o.gone).map(|o| o.at).collect();
            let mut at = 0..;
            list.retain(|_| at.next().is_some_and(|i| !gone.contains(&i)));
        }
        value
    }

    /// What a command acts on: the note or title written in last.
    pub fn active(&self) -> Option<Entity<Editor>> {
        self.active.as_ref().and_then(WeakEntity::upgrade)
    }

    /// Learns which text has the focus.
    pub fn find_active(&mut self, window: &Window, cx: &mut Context<Self>) {
        let found = self.texts().into_iter().map(|(_, e)| e).chain([&self.title]).find(|e| e.focus_handle(cx).is_focused(window)).map(Entity::downgrade);
        if found.is_none() && !self.focus.is_focused(window) {
            return;
        }
        // Only one text has something selected, and a note left empty goes.
        if let Some(old) = self.active().filter(|old| found.as_ref().is_none_or(|new| old.entity_id() != new.entity_id())) {
            old.update(cx, |e, cx| e.let_go(cx));
            let to = found.as_ref().and_then(WeakEntity::upgrade).and_then(|e| self.spot_of(&e)).map(|s| s.outline);
            let left = self.spot_of(&old).map(|s| s.outline).filter(|left| Some(*left) != to);
            if let Some(left) = left.filter(|i| !self.outlines[*i].gone && self.is_empty(*i, cx)) {
                self.outlines[left].gone = true;
                cx.emit(Event::Edited);
            }
        }
        if found.is_some() {
            self.active = found;
            if self.kit.tool == Tool::Type {
                self.clear_selection(cx);
            }
        }
    }

    /// Whether nothing was written in a note.
    fn is_empty(&self, outline: usize, cx: &gpui::App) -> bool {
        self.outlines[outline].parts.iter().all(|p| matches!(p, Shown::Text(e) if e.read(cx).rich.text.trim().is_empty()))
    }

    /// Makes the boxes of a note again, for another width.
    fn rebuild(&mut self, outline: usize, window: &mut Window, cx: &mut Context<Self>) {
        let html = self.htmls(outline, cx).concat();
        self.rewrite(outline, html, window, cx);
    }

    /// How the text being written looks, if any is.
    pub fn state(&self, window: &Window, cx: &gpui::App) -> Option<State> {
        let editor = self.active()?;
        editor.focus_handle(cx).is_focused(window).then(|| editor.read(cx).state())
    }

    pub fn set(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        self.value[key] = value;
        cx.emit(Event::Edited);
        cx.notify();
    }

    pub fn format(&mut self, format: Format, cx: &mut Context<Self>) {
        let Some((here, from, to)) = self.cells().filter(|_| self.selected.is_some()) else {
            if let Some(editor) = self.active() {
                editor.update(cx, |editor, cx| editor.format(format, cx));
            }
            return;
        };
        let inside = |s: &Spot| (s.outline, s.part) == (here.outline, here.part) && s.cell.is_some_and(|c| (from.0..=to.0).contains(&c.0) && (from.1..=to.1).contains(&c.1));
        let editors: Vec<_> = self.texts().into_iter().filter(|(s, _)| inside(s)).map(|(_, e)| e.clone()).collect();
        for editor in editors {
            editor.update(cx, |editor, cx| editor.format_all(format.clone(), cx));
        }
    }

    /// A click on the paper starts a note there.
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The window would take the focus back after this.
        window.prevent_default();
        let at = self.point(event.position);
        if self.pick(at, window, cx) {
            return;
        }
        self.clear_selection(cx);
        self.start_note(at.0 as f32, at.1 as f32 - 20.0, window, cx);
    }

    /// Escape leaves the text and selects its note.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(here) = self.here().filter(|_| !self.focus.is_focused(window)) else { return };
        cx.stop_propagation();
        self.focus_page(window, cx);
        if !self.outlines[here.outline].gone {
            self.clear_selection(cx);
            self.notes.insert(here.outline);
            cx.notify();
        }
    }

    /// Ctrl+A with all of a text selected takes the whole page.
    fn select_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.here().is_some() && self.active().is_some_and(|e| e.read(cx).is_all_selected()) {
            cx.stop_propagation();
            self.select_everything(window, cx);
        }
    }

    fn start_note(&mut self, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = (x.round().max(8.0), y.round().max(90.0));
        self.selected = None;
        if self.fresh {
            // The empty one moves here instead.
            if let Some(last) = self.outlines.last_mut() {
                last.gone = false;
            }
            let place = &mut self.value["outlines"][self.outlines.len() - 1];
            (place["x"], place["y"]) = (json!(x), json!(y));
        } else {
            let id = format!("o{}", now().replace(|c: char| !c.is_ascii_digit(), ""));
            let Some(list) = self.value["outlines"].as_array_mut() else { return };
            list.push(json!({ "id": id, "x": x, "y": y, "w": null, "html": "<p></p>" }));
            let index = list.len() - 1;
            self.show_outline(index, window, cx);
            self.fresh = true;
        }
        if let Some(Shown::Text(editor)) = self.outlines.last().and_then(|o| o.parts.first()) {
            let editor = editor.clone();
            self.go(&editor, None, window, cx);
        }
        cx.notify();
    }

    /// Delete with cells selected empties them.
    fn empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((here, from, to)) = self.cells().filter(|_| self.selected.is_some()) else { return };
        cx.stop_propagation();
        let mut htmls = self.htmls(here.outline, cx);
        let Some(mut grid) = Grid::parse(&htmls[here.part]) else { return };
        self.remember(here.outline, here, cx);
        grid.clear((from, to));
        htmls[here.part] = grid.html();
        self.selected = None;
        self.rewrite(here.outline, htmls.concat(), window, cx);
        if let Some(editor) = self.at(here) {
            self.go(&editor, None, window, cx);
        }
    }

    fn drop_files(&mut self, files: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.mouse_position() - self.scroll.bounds().origin - self.scroll.offset();
        self.start_note(at.x.into(), at.y.into(), window, cx);
        self.import(files.paths().to_vec(), false, window, cx);
    }

    fn part(&self, index: usize, part: usize, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match &self.outlines[index].parts[part] {
            Shown::Text(editor) => editor.clone().into_any_element(),
            Shown::Table(_) => self.show_table(Spot { outline: index, part, cell: None }, theme, window, cx),
            Shown::Still(_, text) => div().px_1().bg(theme.hover).child(text.clone()).into_any_element(),
        }
    }

    /// The width of each column: that of its longest line, or a share of the
    /// note when they don't fit.
    fn widths(&self, spot: Spot, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Vec<Pixels> {
        let Some(sheet) = self.sheet(spot) else { return Vec::new() };
        let room = self.widened(spot.outline).or(self.value["outlines"][self.outlines[spot.outline].at]["w"].as_f64()).map_or(WIDEST, |w| w as f32);
        let most = px((room - CELL).max(NARROWEST));
        let count = sheet.cells.iter().map(Vec::len).max().unwrap_or(0);
        let mut wide = vec![NARROWEST; count];
        for row in &sheet.cells {
            for (slot, wide) in row.iter().zip(&mut wide) {
                let natural = match &slot.shown {
                    Ok(editor) => editor.update(cx, |e, cx| e.natural(most, window, theme, cx)),
                    Err((_, text)) => natural(text, slot.header, window),
                };
                *wide = wide.max(f32::from(natural) + CELL);
            }
        }
        // The narrow columns keep theirs, and the others share the rest.
        let (mut left, mut open) = (room, (0..count).collect::<Vec<_>>());
        while wide.iter().sum::<f32>() > room && !open.is_empty() {
            let share = (left / open.len() as f32).max(NARROWEST);
            let (fit, over): (Vec<_>, Vec<_>) = open.iter().partition(|i| wide[**i] <= share);
            if fit.is_empty() {
                over.iter().for_each(|i| wide[*i] = share.floor());
                break;
            }
            left -= fit.iter().map(|i| wide[*i]).sum::<f32>();
            open = over;
        }
        let wide: Vec<Pixels> = wide.into_iter().map(px).collect();
        for row in &sheet.cells {
            for (slot, wide) in row.iter().zip(&wide) {
                if let Ok(editor) = &slot.shown {
                    editor.update(cx, |e, _| e.set_width(*wide - px(CELL)));
                }
            }
        }
        wide
    }

    fn show_table(&self, spot: Spot, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let widths = self.widths(spot, theme, window, cx);
        let Some(sheet) = self.sheet(spot) else { return div().into_any_element() };
        let line: Hsla = if sheet.grid.borders_hidden() { transparent_black() } else { rgb(0xa6a6a6).into() };
        let chosen = self.cells().filter(|(s, ..)| self.selected.is_some() && (s.outline, s.part) == (spot.outline, spot.part));
        let on = |r: usize, c: usize| chosen.is_some_and(|(_, a, b)| (a.0..=b.0).contains(&r) && (a.1..=b.1).contains(&c));
        let mut rows = Vec::with_capacity(sheet.cells.len());
        for (r, row) in sheet.cells.iter().enumerate() {
            let cells = row.iter().zip(&widths).enumerate().map(|(c, (slot, width))| {
                let here = Spot { cell: Some((r, c)), ..spot };
                let cell = div().relative().flex_none().w(*width).min_h(px(25.)).px(px(6.)).py(px(2.)).border_r_1().border_b_1().border_color(line);
                let cell = cell.when_some(slot.shade, |d, shade| d.bg(shade)).when(on(r, c), |d| d.child(div().absolute().inset_0().bg(theme.focus.opacity(0.18))));
                match &slot.shown {
                    Ok(editor) => {
                        let editor = editor.clone();
                        cell.cursor_text()
                            .child(editor.clone())
                            // Under the text of a cell lower than those beside it.
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.go(&editor, None, window, cx);
                                }),
                            )
                            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| this.reach(here, event, cx)))
                            .into_any_element()
                    }
                    Err((_, text)) => cell.when(slot.header, |d| d.font_weight(gpui::FontWeight::SEMIBOLD)).child(text.clone()).into_any_element(),
                }
            });
            rows.push(div().flex().children(cells));
        }
        div().my(px(2.)).flex().flex_col().border_t_1().border_l_1().border_color(line).children(rows).into_any_element()
    }

    /// The mouse, held since another cell, is over this one.
    fn reach(&mut self, over: Spot, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(here) = self.here().filter(|_| event.pressed_button == Some(MouseButton::Left)) else { return };
        let (Some(from), Some(to)) = (here.cell, over.cell) else { return };
        let same = (here.outline, here.part) == (over.outline, over.part);
        let next = (same && (from != to || self.selected.is_some())).then_some((here, from, to));
        if next.is_some() && next != self.selected {
            self.selected = next;
            cx.notify();
        }
    }

    fn outline(&self, index: usize, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let outline = &self.outlines[index];
        let place = &self.value["outlines"][outline.at];
        let n = |key: &str, or: f64| place[key].as_f64().unwrap_or(or) as f32;
        let (x, y) = (n("x", 48.0), n("y", 130.0));
        let active = self.here().is_some_and(|s| s.outline == index) && self.active().is_some_and(|e| e.focus_handle(cx).is_focused(window));
        let chosen = self.notes.contains(&index);
        let moved = self.moved(index);
        let (x, y) = (x + moved.0 as f32, y + moved.1 as f32);
        let places = self.places.clone();
        let measure = canvas(move |bounds, _, _| _ = places.borrow_mut().insert(index, bounds), |_, _, _, _| ()).absolute().top_0().left_0().size_full();
        let parts: Vec<_> = (0..outline.parts.len()).map(|p| self.part(index, p, theme, window, cx)).collect();
        let group = SharedString::from(format!("note {index}"));
        let (line, bar) = (theme.frame, theme.frame_bar);
        let none = transparent_black();
        let dots = crate::icons::glyph("more", 12., theme.text3, theme, cx).opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)).when(active, |d| d.opacity(1.));
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .pr(px(80.))
            .pb(px(200.))
            .child(
                div()
                    .group(group.clone())
                    .relative()
                    .min_w(px(40.))
                    .pt(px(9.))
                    .child(measure)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(-6.))
                            .right(px(-6.))
                            .bottom(px(-6.))
                            .border_1()
                            .border_color(if chosen { theme.focus } else if active { line } else { none })
                            .when(!chosen, |d| d.group_hover(group.clone(), move |s| s.border_color(if active { line } else { line.opacity(0.55) }))),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(-6.))
                            .right(px(-6.))
                            .h(px(9.))
                            .flex()
                            .justify_center()
                            .items_center()
                            .overflow_hidden()
                            .cursor_move()
                            .border_1()
                            .border_color(if active { line } else { none })
                            .when(active || chosen, |d| d.bg(bar))
                            .group_hover(group.clone(), move |s| s.bg(if active { bar } else { bar.opacity(0.7) }))
                            .child(dots)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event, window, cx| this.grab_note(index, event, window, cx)),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .right(px(-10.))
                            .bottom(px(-6.))
                            .w(px(7.))
                            .cursor_ew_resize()
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event, window, cx| this.grab_width(index, event, window, cx))),
                    )
                    .child(div().relative().flex().flex_col().items_start().children(parts)),
            )
            .into_any_element()
    }
}

/// How wide a text that is only shown would be in one line.
fn natural(text: &str, bold: bool, window: &Window) -> Pixels {
    let mut run = TextRun { len: 0, font: gpui::font(FONT), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    if bold {
        run.font.weight = gpui::FontWeight::SEMIBOLD;
    }
    let wide = text.split('\n').map(|line| {
        run.len = line.len();
        window.text_system().shape_line(line.to_owned().into(), px(BODY), &[run.clone()], None).width()
    });
    wide.fold(px(0.), Pixels::max).ceil()
}

/// Ruled or squared paper.
fn rules(kind: &str, color: Hsla) -> impl IntoElement {
    let step = match kind {
        "narrow" | "grid-medium" => 20.0,
        "standard" => 29.0,
        "wide" => 34.0,
        "grid-small" => 13.0,
        "grid-large" => 32.0,
        "grid-xl" => 48.0,
        _ => 24.0_f32,
    };
    let squared = kind.starts_with("grid");
    canvas(
        |_, _, _| (),
        move |paper, _, window, _| {
            let view = window.content_mask().bounds;
            let lines = |from: Pixels, until: Pixels, origin: Pixels| {
                let first = (f32::from(from - origin) / step).floor().max(1.0);
                (0..).map(move |i| origin + px((first + i as f32) * step - 1.0)).take_while(move |at| *at < until)
            };
            for y in lines(view.top(), view.bottom(), paper.top()) {
                window.paint_quad(fill(Bounds::new(point(view.left(), y), size(view.size.width, px(1.))), color));
            }
            for x in lines(view.left(), view.right(), paper.left()).take_while(|_| squared) {
                window.paint_quad(fill(Bounds::new(point(x, view.top()), size(px(1.), view.size.height)), color));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let end = self.ink_end();
        let paper = notes_core::colors::paper(text(&self.value, "color"), theme.dark).and_then(color).unwrap_or(theme.paper);
        let rule = color(text(&self.value, "ruleColor")).unwrap_or(theme.rule);
        let created = text(&self.value, "created");
        let meta = div()
            .flex()
            .gap(px(28.))
            .pt(px(6.))
            .pl(px(14.))
            .text_size(px(38.0 / 3.0))
            .text_color(theme.meta)
            .children([notes_core::dates::long(created), notes_core::dates::time(created)].map(|s| div().whitespace_nowrap().child(s)));
        div()
            .id("paper")
            .relative()
            .size_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .bg(paper)
            .text_color(theme.note)
            .font_family(FONT)
            .text_size(px(BODY))
            .line_height(px(BODY * 1.38))
            // Whatever is clicked, the cells selected are no longer so.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                if this.selected.take().is_some() {
                    cx.notify();
                }
            }))
            .capture_action(cx.listener(|this, _: &editor::Delete, window, cx| this.empty(window, cx)))
            .capture_action(cx.listener(|this, _: &editor::Backspace, window, cx| this.empty(window, cx)))
            .on_drop(cx.listener(Self::drop_files))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .capture_action(cx.listener(|this, _: &editor::Escape, window, cx| this.escape(window, cx)))
            .capture_action(cx.listener(|this, _: &editor::SelectAll, window, cx| this.select_more(window, cx)))
            .children(self.value["rules"].as_str().map(|kind| rules(kind, rule)))
            .child(self.show_ink(true, &theme))
            // Room to go on drawing.
            .child(div().absolute().top_0().left_0().w(px(end.0 as f32 + 80.)).h(px(end.1 as f32 + 200.)))
            .child(
                div()
                    .absolute()
                    .left(px(36.))
                    .top(px(44.))
                    .child(div().px(px(2.)).pb(px(4.)).border_b_1().border_color(theme.title_line).child(self.title.clone()))
                    .child(meta),
            )
            .children((0..self.outlines.len()).filter(|i| !self.outlines[*i].gone).map(|i| self.outline(i, &theme, window, cx)).collect::<Vec<_>>())
            .child(self.show_ink(false, &theme))
            .children(self.show_tools(&theme, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    fn open<'a>(html: &str, cx: &'a mut TestAppContext) -> (Entity<Page>, PathBuf, &'a mut VisualTestContext) {
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("notas-pagina-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        cx.update(|cx| cx.bind_keys(editor::keys()));
        let value = json!({ "id": "p", "title": "t", "outlines": [{ "id": "o", "x": 48, "y": 130, "html": html }] });
        let folder = root.clone();
        let (page, cx) = cx.add_window_view(|window, cx| Page::new(value, &folder, Kit::default(), window, cx));
        page.update_in(cx, |p, window, cx| {
            let first = p.texts()[0].1.clone();
            p.go(&first, Some(0), window, cx);
        });
        cx.run_until_parked();
        (page, root, cx)
    }

    fn html(page: &Entity<Page>, cx: &mut VisualTestContext) -> String {
        page.update(cx, |p, cx| text(&p.commit(cx)["outlines"][0], "html").to_owned())
    }

    fn change(page: &Entity<Page>, change: Change, cx: &mut VisualTestContext) {
        page.update_in(cx, |p, window, cx| p.change(change, window, cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn writes_in_a_new_table(cx: &mut TestAppContext) {
        let (page, root, cx) = open("<p>uno dos</p>", cx);
        page.update_in(cx, |p, window, cx| {
            let text = p.texts()[0].1.clone();
            p.go(&text, Some(3), window, cx);
            p.insert_table(1, 2, window, cx);
        });
        cx.run_until_parked();
        cx.simulate_input("a");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("b");
        // Tab in the last cell makes a row.
        cx.simulate_keystrokes("tab");
        cx.simulate_input("c");
        let table = "<table><tbody><tr><td>a</td><td>b</td></tr><tr><td>c</td><td><br></td></tr></tbody></table>";
        assert_eq!(html(&page, cx), format!("<p>uno</p>{table}<p> dos</p>"));
        cx.simulate_keystrokes("shift-tab ctrl-b");
        cx.simulate_keystrokes("up");
        cx.simulate_input("!");
        assert!(html(&page, cx).starts_with("<p>uno!</p>"));
        // Down into the table and out of it.
        cx.simulate_keystrokes("down down down");
        cx.simulate_input("?");
        assert!(html(&page, cx).ends_with("<p>? dos</p>"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui::test]
    fn undoes_what_is_done_to_a_table(cx: &mut TestAppContext) {
        let start = "<table><tbody><tr><td>b</td></tr><tr><td>a</td></tr></tbody></table><p>fin</p>";
        let (page, root, cx) = open(start, cx);
        cx.simulate_input("x");
        change(&page, Change::Sort(false), cx);
        change(&page, Change::DeleteTable, cx);
        assert_eq!(html(&page, cx), "<p><br></p><p>fin</p>");
        cx.simulate_input("z");
        cx.simulate_keystrokes("ctrl-z ctrl-z");
        let sorted = "<table><tbody><tr><td>a</td></tr><tr><td>xb</td></tr></tbody></table><p>fin</p>";
        assert_eq!(html(&page, cx), sorted);
        cx.simulate_keystrokes("ctrl-z");
        assert!(html(&page, cx).contains("<td>xb</td></tr><tr><td>a</td>"));
        cx.simulate_keystrokes("ctrl-y");
        assert_eq!(html(&page, cx), sorted);
        cx.simulate_keystrokes("ctrl-y");
        assert_eq!(html(&page, cx), "<p><br></p><p>fin</p>");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui::test]
    fn undoes_ink_writing_and_moves_in_order(cx: &mut TestAppContext) {
        let (page, root, cx) = open("<p>uno</p>", cx);
        cx.simulate_input("a");
        let item = |x: f64| json!({ "id": format!("i{x}"), "type": "shape", "kind": "rect", "color": "#1f1f1f", "width": 2, "x1": x, "y1": 300, "x2": x + 50.0, "y2": 340 });
        page.update_in(cx, |p, window, cx| {
            p.ink = [item(10.0), item(200.0)].iter().filter_map(Item::parse).map(|i| Rc::new(Drawn::new(i))).collect();
            p.select_everything(window, cx);
        });
        let places = |page: &Entity<Page>, cx: &mut VisualTestContext| {
            page.update(cx, |p, cx| {
                let value = p.commit(cx);
                (value["outlines"][0]["x"].as_f64(), value["ink"].as_array().map_or(0, Vec::len), value["ink"][0]["x1"].as_f64())
            })
        };
        // Everything stops at the edge together, and two arrows are one step.
        cx.simulate_keystrokes("left left down");
        assert_eq!(places(&page, cx), (Some(39.0), 2, Some(1.0)));
        cx.simulate_keystrokes("delete");
        assert_eq!(places(&page, cx), (None, 0, None));
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(places(&page, cx), (Some(39.0), 2, Some(1.0)));
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(places(&page, cx), (Some(48.0), 2, Some(10.0)));
        assert_eq!(html(&page, cx), "<p>auno</p>");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(html(&page, cx), "<p>uno</p>");
        cx.simulate_keystrokes("ctrl-y ctrl-y ctrl-y");
        assert_eq!(places(&page, cx), (None, 0, None));
        // Escape selects the note and Enter goes back to it.
        cx.simulate_keystrokes("ctrl-z ctrl-z ctrl-z ctrl-y");
        cx.simulate_keystrokes("escape");
        page.update(cx, |p, _| assert!(p.has_selected().1));
        cx.simulate_keystrokes("enter");
        cx.simulate_input("z");
        assert_eq!(html(&page, cx), "<p>aunoz</p>");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui::test]
    fn commands_act_on_the_cells_selected(cx: &mut TestAppContext) {
        let (page, root, cx) = open("<table><tbody><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></tbody></table>", cx);
        page.update_in(cx, |p, _, cx| {
            p.select(Select::Column, cx);
            p.format(editor::BOLD, cx);
        });
        assert!(html(&page, cx).contains("<td><b>a</b></td><td>b</td></tr><tr><td><b>c</b></td><td>d</td>"));
        page.update(cx, |p, cx| p.select(Select::Row, cx));
        change(&page, Change::Shade(Some("#d9d9d9")), cx);
        assert_eq!(html(&page, cx).matches("background-color: #d9d9d9").count(), 2);
        // They stay selected after a color, and Delete empties them.
        cx.simulate_keystrokes("delete");
        assert!(html(&page, cx).contains("<td style=\"background-color: #d9d9d9\"><br></td><td style=\"background-color: #d9d9d9\"><br></td></tr><tr><td><b>c</b>"));
        page.update(cx, |p, cx| p.select(Select::Column, cx));
        change(&page, Change::DeleteColumns, cx);
        change(&page, Change::ToText, cx);
        assert_eq!(html(&page, cx), "<p><br></p><p>d</p>");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui::test]
    fn puts_pictures_and_files_at_the_caret(cx: &mut TestAppContext) {
        let (page, root, cx) = open("<p>ab</p>", cx);
        let photo = root.join("foto.png");
        image::RgbaImage::new(900, 300).save(&photo).unwrap();
        std::fs::write(root.join("plan.pdf"), "x").unwrap();
        cx.simulate_keystrokes("right");
        page.update_in(cx, |p, window, cx| p.import(vec![photo.clone(), root.join("plan.pdf")], false, window, cx));
        cx.run_until_parked();
        let written = html(&page, cx);
        assert!(written.starts_with("<p>a<img data-asset=\"a") && written.contains("width: 600px") && written.contains("data-name=\"plan.pdf\"") && written.ends_with("</span>b</p>"), "{written}");
        assert_eq!(std::fs::read_dir(root.join("assets")).unwrap().count(), 2);
        // One key takes each out, and they come back.
        cx.simulate_keystrokes("backspace backspace");
        assert_eq!(html(&page, cx), "<p>ab</p>");
        cx.simulate_keystrokes("ctrl-z");
        assert!(html(&page, cx).contains("<img") && !html(&page, cx).contains("nt-file"));
        page.update_in(cx, |p, window, cx| p.import(vec![root.join("nada.png")], false, window, cx));
        cx.run_until_parked();
        assert!(!html(&page, cx).contains("nada"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
