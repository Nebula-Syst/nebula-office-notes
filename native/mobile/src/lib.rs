//! Nebula Office Notes for phones: Rust and Slint over the same notes.

mod art;
mod draw;
mod menu;
mod organize;
mod page;

use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notes_core::colors;
use notes_core::ink::{self, Kit, Tool as Kind};
use notes_core::look::markdown;
use notes_core::notes::{listed, now, read_json, read_page, text, Meta, Notes, Section, Sort};
use notes_core::parts::{fold, page_text, snippet};
use notes_core::Storage;
use serde_json::{json, Value};
use slint::{ComponentHandle, Model, ModelRc, SharedString, StyledText, Timer, TimerMode, VecModel, Weak};

use page::{Now, Page, Spot};

slint::include_modules!();

const SAVE_AFTER: Duration = Duration::from_millis(700);
const TRY_AGAIN: Duration = Duration::from_secs(5);

const ZOOMS: [f32; 13] = [0.25, 0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0];
const SORTS: [Sort; 4] = [Sort::Manual, Sort::Created, Sort::Modified, Sort::Name];
const RECENT: usize = 50;
/// What this app remembers, beside the notes.
const PREFS: &str = "native.json";

/// A page with the words of the search.
struct Found {
    section: usize,
    id: String,
    text: String,
    marks: Vec<Range<usize>>,
}

struct State {
    ui: Weak<App>,
    root: PathBuf,
    notes: Notes,
    section: usize,
    page: Option<Page>,
    /// The caret or what is selected, in bytes of the paragraph being written.
    at: Range<usize>,
    dirty: bool,
    saving: Timer,
    /// The latest search: older ones stop when it moves on.
    search: Arc<AtomicU64>,
    found: Arc<Mutex<Vec<Found>>>,
    sort: Sort,
    theme: u8,
    dark: bool,
    /// The last colors used.
    marker: &'static str,
    letters: &'static str,
    menu: String,
    kit: Kit,
    prefs: Value,
    /// What is asked over the app, the last one on top.
    asked: Vec<organize::Asked>,
    said: usize,
    /// What a menu or a panel is about; the page on screen if none.
    target: Option<String>,
    /// The page a new one goes beside.
    beside: Option<String>,
    list: notes_core::tags::Options,
    tagged: Vec<notes_core::tags::Found>,
    /// The tags another thread has read.
    reading: Arc<Mutex<Option<Vec<notes_core::tags::Found>>>>,
    used: Instant,
    locking: Timer,
}

type Shared = Rc<RefCell<State>>;

fn model<T: Clone + 'static>(list: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(list))
}

/// Changes only the rows that are not the same, so the others stay as they are.
fn update<T: Clone + PartialEq + 'static>(old: &ModelRc<T>, new: Vec<T>) -> Option<ModelRc<T>> {
    if old.row_count() != new.len() {
        return Some(model(new));
    }
    for (i, row) in new.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&row) {
            old.set_row_data(i, row);
        }
    }
    None
}

/// Makes a model hold these rows, leaving alone those that are the same.
fn fill<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, row) in rows.into_iter().enumerate() {
        match model.row_data(i) {
            None => model.push(row),
            Some(old) if old != row => model.set_row_data(i, row),
            Some(_) => {}
        }
    }
}

fn titled(title: &str) -> SharedString {
    if title.trim().is_empty() { "Untitled Page".into() } else { title.trim().into() }
}

fn hit(section: &Section, page: &Meta, found: Option<(String, Vec<Range<usize>>)>, dark: bool) -> Hit {
    let (text, marks) = found.unwrap_or_default();
    let mut pieces = Vec::new();
    let mut at = 0;
    for mark in marks {
        pieces.push((text[at..mark.start].to_owned(), Default::default()));
        pieces.push((text[mark.clone()].to_owned(), notes_core::look::Style { bold: true, ..Default::default() }));
        at = mark.end;
    }
    pieces.push((text[at..].to_owned(), Default::default()));
    Hit {
        id: page.id.as_str().into(),
        title: titled(&page.title),
        place: format!("{} › {}", section.notebook_name, section.name).into(),
        when: notes_core::dates::relative(&page.modified).into(),
        text: StyledText::from_markdown(&markdown(&pieces, "")).unwrap_or_else(|_| StyledText::from_plain_text(&text)),
        color: art::color(colors::section(&section.color, dark)),
    }
}

impl State {
    fn ui(&self) -> Option<App> {
        self.ui.upgrade()
    }

    fn fail(&self, what: &str, err: &dyn std::fmt::Display) {
        if let Some(ui) = self.ui() {
            ui.set_error(format!("{what}: {err}").into());
        }
    }

    fn told<T>(&self, what: &str, done: std::io::Result<T>) -> Option<T> {
        done.map_err(|err| self.fail(what, &err)).ok()
    }

    fn notebook(&self) -> usize {
        self.notes.sections.get(self.section).map_or(0, |s| s.notebook)
    }

    fn show_sections(&self) {
        let Some(ui) = self.ui() else { return };
        let notebook = self.notebook();
        let list = self.notes.sections.iter().enumerate().filter(|(_, s)| s.notebook == notebook && !s.hidden).map(|(i, s)| Row {
            id: s.id.as_str().into(),
            title: s.name.as_str().into(),
            color: art::color(colors::section(&s.color, self.dark)),
            indent: f32::from(s.depth) * 16.0,
            selected: i == self.section && s.group.is_none(),
            group: s.group.is_some(),
            locked: s.locked,
            open: s.protected && !s.locked,
            twisty: s.group.map_or(0, |folded| if folded { 2 } else { 1 }),
            ..Default::default()
        });
        ui.set_sections(model(list.collect()));
        if let Some(book) = self.notes.notebooks().into_iter().nth(notebook) {
            ui.set_notebook(book.name.into());
            ui.set_cover(art::color(colors::section(&book.color, self.dark)));
        }
    }

    fn show_pages(&self) {
        let (Some(section), Some(ui)) = (self.notes.sections.get(self.section), self.ui()) else { return };
        let list = listed(&section.pages, self.sort).into_iter().map(|(at, level, parent)| {
            let page = &section.pages[at];
            Row {
                id: page.id.as_str().into(),
                title: titled(&page.title),
                faint: page.title.trim().is_empty(),
                indent: 7.0 + f32::from(level) * 16.0 - if parent { 12.0 } else { 0.0 },
                selected: ui.get_page() == page.id.as_str(),
                twisty: if parent { 1 + i32::from(page.collapsed) } else { 0 },
                ..Default::default()
            }
        });
        ui.set_section(section.name.as_str().into());
        ui.set_pages(model(list.collect()));
    }

    fn show_recent(&self) {
        let mut all: Vec<_> = self.notes.sections.iter().filter(|s| !s.locked).flat_map(|s| s.pages.iter().map(move |p| (s, p))).collect();
        all.sort_by(|a, b| b.1.modified.cmp(&a.1.modified));
        if let Some(ui) = self.ui() {
            ui.set_hits(model(all.into_iter().take(RECENT).map(|(s, p)| hit(s, p, None, self.dark)).collect()));
        }
    }

    fn now(&self) -> Option<Now> {
        let block = usize::try_from(self.ui()?.get_editing()).ok()?;
        self.page.as_ref()?.now(block, self.at.clone())
    }

    fn about<'a>(&'a self, ui: &App, now: Option<&'a Now>) -> menu::About<'a> {
        menu::About {
            dark: self.dark,
            theme: self.theme,
            sort: self.sort,
            marker: self.marker,
            letters: self.letters,
            now,
            kit: &self.kit,
            selected: self.page.as_ref().is_some_and(|p| p.has_selected().1),
            undo: self.page.as_ref().map_or((false, false), Page::can_undo),
            table: usize::try_from(ui.get_editing()).ok().and_then(|block| self.page.as_ref()?.table(block)),
            paper: self.page.as_ref().and_then(|p| p.value["color"].as_str()),
            screen: ui.get_screen(),
            open_section: self.notes.sections.get(self.section).is_some_and(|s| !s.locked && s.group.is_none()),
        }
    }

    fn show_tools(&self) {
        let Some(ui) = self.ui().filter(|ui| ui.get_screen() == 2) else { return };
        let now = self.now();
        let in_table = self.about(&ui, None).table.is_some();
        ui.set_in_table(in_table);
        if !in_table && ui.get_tab() == menu::TABLE {
            ui.set_tab(1);
        }
        let tools = menu::tools(ui.get_tab(), &self.about(&ui, now.as_ref()));
        if let Some(new) = update(&ui.get_tools(), tools) {
            ui.set_tools(new);
        }
    }

    fn show_menu(&mut self, id: &str) {
        let Some(ui) = self.ui() else { return };
        self.menu = id.to_owned();
        let now = self.now();
        let (mut items, swatches) = menu::items(id, &self.about(&ui, now.as_ref()));
        if id == "notebooks" {
            let row = |id: String, label: &str| Item { id: id.into(), label: label.into(), can: true, ..Default::default() };
            items.push(Item { kind: 2, label: "Notebooks".into(), ..Default::default() });
            let here = self.notebook();
            items.extend(self.notes.notebooks().iter().enumerate().map(|(i, n)| Item { swatch: art::color(colors::section(&n.color, self.dark)), checked: i == here, ..row(format!("notebook:{i}"), &n.name) }));
            items.push(Item { kind: 1, ..Default::default() });
            items.extend(self.notebook_items());
        }
        items.extend(self.context_items(id));
        ui.set_swatches(model(swatches));
        ui.set_items(model(items));
    }

    fn show_paper(&self) {
        if let (Some(ui), Some(page)) = (self.ui(), &self.page) {
            let paper = colors::paper(text(&page.value, "color"), self.dark).unwrap_or_default();
            ui.set_paper(art::color(paper));
        }
    }

    /// Draws everything again in the colors there are now.
    fn show_all(&mut self) {
        let Some(ui) = self.ui() else { return };
        self.dark = ui.get_dark();
        ui.global::<Art>().set_share(art::command("share", self.dark, false));
        self.show_sections();
        self.show_pages();
        if ui.get_view() == 2 {
            self.show_recent();
        }
        let dark = self.dark;
        if let Some(page) = &mut self.page {
            page.set_dark(dark);
        }
        self.show_paper();
        self.show_tools();
    }

    fn open(&mut self, id: &str) {
        if !self.save() {
            return;
        }
        let value = self.notes.page(id);
        let (Some(value), Some(ui)) = (self.told("Could not open the page", value), self.ui()) else { return };
        if let Some(section) = self.notes.sections.iter().position(|s| s.pages.iter().any(|p| p.id == id)) {
            self.section = section;
        }
        let created = text(&value, "created").to_owned();
        let mut page = Page::new(value, &self.root, self.dark, &ui);
        page.kit = self.kit.clone();
        ui.set_page(id.into());
        ui.set_page_title(page.title().into());
        ui.set_day(notes_core::dates::long(&created).into());
        ui.set_hour(notes_core::dates::time(&created).into());
        ui.set_renaming(false);
        ui.set_editing(-1);
        ui.set_blocks(page.blocks());
        ui.set_notes(page.notes());
        ui.set_ink(page.ink());
        ui.invoke_show_top();
        ui.set_screen(2);
        self.page = Some(page);
        self.show_paper();
        self.measure();
        self.show_tools();
    }

    /// Writes what was edited. False if it couldn't.
    fn save(&mut self) -> bool {
        self.used = Instant::now();
        let Some(page) = self.page.as_mut().filter(|_| self.dirty) else { return true };
        let saved = self.notes.save(&mut page.commit());
        if self.told("Could not save", saved).is_none() {
            return false;
        }
        self.dirty = false;
        if let Some(ui) = self.ui() {
            ui.set_error(SharedString::new());
        }
        true
    }

    fn remember(&mut self) {
        for (key, value) in [("theme", json!(self.theme)), ("inkToShape", json!(self.kit.to_shape)), ("sort", json!(SORTS.iter().position(|s| *s == self.sort)))] {
            self.prefs[key] = value;
        }
        self.told("Could not save the settings", self.notes.files.write(PREFS, self.prefs.to_string().as_bytes()));
    }

    /// How big the paper is, and what the tools show over it.
    fn measure(&self) {
        let (Some(ui), Some(page)) = (self.ui(), &self.page) else { return };
        let (wide, tall) = page.extent((ui.get_paper_width().into(), ui.get_paper_height().into()));
        ui.set_wide(wide as f32);
        ui.set_tall(tall as f32);
        ui.set_over(page.over());
        ui.set_tool(self.kit.tool != Kind::Type);
    }

    /// Takes the tools as they are now to the page.
    fn take_up(&mut self) {
        let kit = self.kit.clone();
        if let Some(page) = &mut self.page {
            if !matches!(kit.tool, Kind::Type | Kind::Lasso) {
                page.clear_selection();
            }
            page.kit = kit;
        }
        if let Some(ui) = self.ui().filter(|_| self.kit.tool != Kind::Type) {
            ui.set_editing(-1);
            if let Some(page) = &mut self.page {
                page.leave_empty(None);
            }
        }
        self.measure();
        self.show_tools();
    }

    /// Changes the ink selected, or takes the pen when there is none. True
    /// if the page changed.
    fn set_pen(&mut self, color: Option<&str>, width: Option<f64>, highlighter: Option<bool>) -> bool {
        let chosen = self.page.as_mut().filter(|p| p.has_selected().0);
        let changed = chosen.is_some();
        if let Some(page) = chosen {
            page.restyle(color, width, highlighter);
        } else {
            self.kit.tool = Kind::Pen;
        }
        self.take_up();
        changed
    }

    /// Goes on writing there, and takes away a note left empty elsewhere.
    fn write_at(&mut self, spot: Option<Spot>) {
        let (Some(spot), Some(page)) = (spot, &mut self.page) else { return };
        if page.has_selected().1 {
            page.clear_selection();
        }
        let block = spot.block - page.leave_empty(Some(spot.block));
        let spot = Spot { block, ..spot };
        self.at = spot.caret..spot.caret;
        self.focus(spot);
        self.measure();
        self.show_tools();
    }

    fn step(&mut self, back: bool) -> bool {
        let Some(ui) = self.ui() else { return false };
        ui.set_editing(-1);
        let done = self.page.as_mut().is_some_and(|p| p.step(back));
        if let Some(page) = &self.page {
            ui.set_page_title(page.title().into());
        }
        self.show_paper();
        self.measure();
        self.show_tools();
        done
    }

    /// The paragraph to write in, with its caret.
    fn focus(&self, spot: Spot) {
        if let Some(ui) = self.ui() {
            let (row, column) = self.page.as_ref().and_then(Page::cell).map_or((-1, -1), |c| (c.0 as i32, c.1 as i32));
            ui.set_cell_row(row);
            ui.set_cell_column(column);
            ui.set_caret(spot.caret as i32);
            ui.set_caret_from(spot.from as i32);
            ui.set_editing(spot.block as i32);
            // The box it replaces takes the keyboard with it when it goes, so the
            // new one asks for it after that.
            let ui = self.ui.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(ui) = ui.upgrade() {
                    ui.set_focus_count(ui.get_focus_count().wrapping_add(1));
                }
            });
        }
    }

    /// The section a row of the list stands for.
    fn row_section(&self, row: i32) -> Option<usize> {
        let id = self.ui()?.get_sections().row_data(row as usize)?.id;
        self.notes.sections.iter().position(|s| s.id == id.as_str())
    }

    fn fold_section(&mut self, section: usize) {
        let id = self.notes.sections[section].id.clone();
        let folded = self.notes.fold(&id);
        self.told("Could not fold it", folded);
        self.show_sections();
    }

    /// Goes up to a list, closing the page if one is open.
    fn leave(&mut self, screen: i32) {
        // A page that can't be saved stays open.
        let Some(ui) = self.ui().filter(|_| self.save()) else { return };
        ui.set_renaming(false);
        if ui.get_screen() == 2 {
            ui.set_editing(-1);
            ui.set_blocks(ModelRc::default());
            ui.set_notes(ModelRc::default());
            ui.set_ink(ModelRc::default());
            self.page = None;
        }
        ui.set_screen(screen);
        self.show_sections();
        self.show_pages();
        if ui.get_view() == 2 {
            self.show_recent();
        }
    }

    fn new_page(&mut self, sub: bool) -> Option<String> {
        let can = self.notes.sections.get(self.section).is_some_and(|s| !s.locked && s.group.is_none());
        let beside = self.beside.take().or_else(|| self.page.as_ref().map(|p| p.id().to_owned()));
        if !can || !self.save() {
            return None;
        }
        let added = self.notes.add_page_by(self.section, beside.as_deref(), sub);
        let id = self.told("Could not create the page", added)?;
        self.open(&id);
        Some(id)
    }

    /// Adds a section, or a notebook with its first one, and asks its name.
    fn new_section(&mut self, notebook: bool) {
        if !self.save() {
            return;
        }
        let added = if notebook { self.notes.add_notebook() } else { self.notes.add_section(self.notebook()) };
        if let Some(section) = self.told("Could not create it", added) {
            self.section = section;
            self.leave(0);
            if let Some(ui) = self.ui() {
                ui.set_view(0);
                if notebook {
                    ui.set_renaming(true);
                } else {
                    ui.set_naming(self.notes.sections[section].id.as_str().into());
                }
            }
        }
    }

    fn rename(&mut self, name: &str) {
        let Some(ui) = self.ui().filter(|ui| ui.get_renaming()) else { return };
        ui.set_renaming(false);
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let done = if ui.get_screen() == 0 {
            self.notes.rename_notebook(self.notebook(), name)
        } else {
            let id = self.notes.sections[self.section].id.clone();
            self.notes.rename_section(&id, name)
        };
        self.told("Could not change the name", done);
        self.show_sections();
        self.show_pages();
    }
}

/// Runs a command that is not about the text being written. False if it is.
fn command(state: &Shared, id: &str) -> bool {
    let mut s = state.borrow_mut();
    let Some(ui) = s.ui() else { return true };
    let (what, value) = id.split_once(':').unwrap_or((id, ""));
    match what {
        "new-page" => _ = s.new_page(false),
        "new-section" => s.new_section(false),
        "new-notebook" => s.new_section(true),
        "rename" => ui.set_renaming(true),
        "save" => {
            s.save();
        }
        "copy-page" => {
            if let Some(page) = &mut s.page {
                let text = page_text(&page.commit());
                drop(s);
                ui.invoke_copy_text(text.into());
            }
        }
        "theme" => {
            s.theme = value.parse().unwrap_or(0);
            s.remember();
            let theme = s.theme;
            // The colors change at once, and that runs `themed`.
            drop(s);
            ui.global::<Look>().set_theme(theme.into());
            state.borrow().show_tools();
        }
        "sort" => {
            s.sort = SORTS[value.parse::<usize>().unwrap_or(0).min(3)];
            s.remember();
            s.show_pages();
        }
        "notebook" => {
            let wanted = value.parse().ok();
            if let Some(section) = s.notes.sections.iter().position(|x| Some(x.notebook) == wanted) {
                s.section = section;
                s.show_sections();
            }
        }
        "table" => {
            let block = usize::try_from(ui.get_editing()).ok();
            let spot = block.and_then(|block| {
                let page = s.page.as_mut()?;
                page.remember(None);
                let spot = page.change(block, value);
                if spot.is_none() {
                    page.forget();
                }
                spot
            });
            drop(s);
            go_on(state, spot);
        }
        "undo" | "redo" => {
            let done = s.step(what == "undo");
            drop(s);
            if done {
                edited(state);
            }
        }
        "tool" => {
            s.kit.tool = match value {
                "lasso" => Kind::Lasso,
                "space" => Kind::Space,
                "eraser" => Kind::Eraser,
                _ => Kind::Type,
            };
            s.take_up();
        }
        "shape" => {
            if let Some((shape, _)) = ink::SHAPES.iter().find(|x| x.0 == value) {
                (s.kit.tool, s.kit.shape) = (Kind::Shape, shape);
                s.take_up();
            }
        }
        "pen" | "pen-width" | "pen-kind" => {
            let changed = match what {
                "pen" => {
                    s.kit.take(value.parse::<usize>().unwrap_or(0).min(ink::PENS.len() - 1));
                    let kit = s.kit.clone();
                    s.set_pen(Some(&kit.color), Some(kit.width), Some(kit.highlighter))
                }
                "pen-width" => {
                    let width = value.parse().unwrap_or(2.5);
                    (s.kit.pen, s.kit.width) = (None, width);
                    s.set_pen(None, Some(width), None)
                }
                _ => {
                    let marker = !s.kit.highlighter;
                    (s.kit.pen, s.kit.highlighter) = (None, marker);
                    s.set_pen(None, None, Some(marker))
                }
            };
            drop(s);
            if changed {
                edited(state);
            }
        }
        "to-shape" => {
            s.kit.to_shape = !s.kit.to_shape;
            if s.kit.to_shape {
                s.kit.tool = Kind::Pen;
            }
            s.take_up();
            s.remember();
        }
        "delete-ink" => {
            ui.set_editing(-1);
            if let Some(page) = s.page.as_mut().filter(|p| p.has_selected().1) {
                page.delete_selected();
                s.measure();
                s.show_tools();
                drop(s);
                edited(state);
            }
        }
        "zoom" => {
            let now = ui.get_zoom();
            let to = match value {
                "in" => ZOOMS.into_iter().find(|z| *z > now + 0.001),
                "out" => ZOOMS.into_iter().rev().find(|z| *z < now - 0.001),
                "fit" => s.page.as_ref().map(|p| (ui.get_paper_width() as f64 / p.right()).clamp(0.25, 2.0) as f32),
                _ => Some(1.0),
            };
            drop(s);
            if let Some(to) = to {
                ui.invoke_zoom_to(to, ui.get_paper_width() / 2.0, ui.get_paper_height() / 2.0);
            }
        }
        "no-paper" => set_paper(s, state, Value::Null),
        _ => return false,
    }
    true
}

/// Goes on writing where a change left the caret.
fn go_on(state: &Shared, spot: Option<Spot>) {
    let Some(spot) = spot else { return };
    let mut s = state.borrow_mut();
    s.at = spot.from..spot.caret;
    s.focus(spot);
    s.show_tools();
    drop(s);
    edited(state);
}

fn set_paper(mut s: std::cell::RefMut<State>, state: &Shared, color: Value) {
    if let Some(page) = &mut s.page {
        page.remember(None);
        page.value["color"] = color;
        s.show_paper();
        drop(s);
        edited(state);
    }
}

fn format(state: &Shared, command: &str, range: Range<usize>) {
    let mut s = state.borrow_mut();
    let Some(block) = s.ui().and_then(|ui| usize::try_from(ui.get_editing()).ok()) else { return };
    let command = match command {
        "mark" => format!("mark:{}", s.marker),
        "ink" => format!("ink:{}", s.letters),
        "date" => format!("write:{}", notes_core::dates::short(&now())),
        "time" => format!("write:{}", notes_core::dates::time(&now())),
        "dateTime" => format!("write:{} {}", notes_core::dates::short(&now()), notes_core::dates::time(&now())),
        other => other.to_owned(),
    };
    let spot = s.page.as_mut().and_then(|p| {
        p.remember(None);
        let spot = p.format(block, &command, range);
        if spot.is_none() {
            p.forget();
        }
        spot
    });
    if let Some(spot) = spot {
        s.at = spot.from..spot.caret;
        s.focus(spot);
        s.show_tools();
        drop(s);
        edited(state);
    }
}

fn save_later(state: &Shared, after: Duration) {
    let again = state.clone();
    state.borrow().saving.start(TimerMode::SingleShot, after, move || {
        let saved = again.borrow_mut().save();
        if !saved {
            save_later(&again, TRY_AGAIN);
        }
    });
}

fn edited(state: &Shared) {
    state.borrow_mut().dirty = true;
    save_later(state, SAVE_AFTER);
}

fn search(state: &Shared, query: &str) {
    let mut s = state.borrow_mut();
    s.save();
    let id = s.search.fetch_add(1, Ordering::SeqCst) + 1;
    let words: Vec<String> = fold(query).split_whitespace().map(Into::into).collect();
    let Some(ui) = s.ui() else { return };
    ui.set_searched(!words.is_empty());
    ui.set_hits(ModelRc::default());
    if words.is_empty() {
        return;
    }
    let pages: Vec<(usize, String)> = s.notes.sections.iter().enumerate().filter(|(_, s)| !s.locked).flat_map(|(i, s)| s.pages.iter().map(move |p| (i, p.id.clone()))).collect();
    let (latest, root, ui, found) = (s.search.clone(), s.root.clone(), s.ui.clone(), s.found.clone());
    std::thread::spawn(move || {
        let Ok(files) = Storage::open(root) else { return };
        let mut pages_found = Vec::new();
        // One page in memory at a time.
        for (section, page) in pages {
            if latest.load(Ordering::SeqCst) != id {
                return;
            }
            let Some(value) = read_page(&files, &page) else { continue };
            let text = page_text(&value);
            let folded = fold(&text);
            if words.iter().all(|w| folded.contains(w)) {
                let (text, marks) = snippet(&text, &words);
                pages_found.push(Found { section, id: page, text, marks });
            }
        }
        // The window may be gone.
        let _ = ui.upgrade_in_event_loop(move |ui| {
            if latest.load(Ordering::SeqCst) == id {
                if let Ok(mut found) = found.lock() {
                    *found = pages_found;
                }
                ui.invoke_found();
            }
        });
    });
}

/// The icons of one color: Slint paints them in the one each needs.
fn draw_art(art: &Art) {
    let icon = |name: &str| art::line(name, 1.75, "#000000");
    art.set_back(icon("chevLeft"));
    art.set_cloud(icon("cloudCheck"));
    art.set_more(icon("more"));
    art.set_sort(icon("sort"));
    art.set_plus(icon("plus"));
    art.set_notebooks(icon("notebooks"));
    art.set_search(icon("search"));
    art.set_recent(icon("recent"));
    art.set_close(icon("x"));
    art.set_down(icon("chevDown"));
    art.set_right(icon("chevRight"));
    art.set_check(icon("check"));
    art.set_group(icon("sectionGroup"));
    art.set_lock(icon("lock"));
    art.set_unlock(icon("unlock"));
}

pub fn run(root: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let notes = Notes::open(&root)?;
    let ui = App::new()?;
    let prefs = read_json(&notes.files, PREFS).ok().flatten().unwrap_or_default();
    let theme = prefs["theme"].as_u64().unwrap_or(0).min(2) as u8;
    ui.global::<Look>().set_theme(theme.into());
    draw_art(&ui.global::<Art>());
    let section = notes.sections.iter().position(|s| s.group.is_none()).unwrap_or(0);
    let state: Shared = Rc::new(RefCell::new(State {
        ui: ui.as_weak(),
        root,
        notes,
        section,
        page: None,
        at: 0..0,
        dirty: false,
        saving: Timer::default(),
        search: Arc::default(),
        found: Arc::default(),
        sort: SORTS[prefs["sort"].as_u64().unwrap_or(0).min(3) as usize],
        theme,
        dark: false,
        marker: "#fff176",
        letters: "#c00000",
        menu: String::new(),
        kit: Kit { to_shape: prefs["inkToShape"] == true, ..Kit::default() },
        prefs,
        asked: Vec::new(),
        said: 0,
        target: None,
        beside: None,
        list: Default::default(),
        tagged: Vec::new(),
        reading: Arc::default(),
        used: Instant::now(),
        locking: Timer::default(),
    }));
    state.borrow_mut().show_all();

    let s = state.clone();
    ui.on_themed(move || s.borrow_mut().show_all());
    let s = state.clone();
    ui.on_go(move |view| {
        let mut s = s.borrow_mut();
        let Some(ui) = s.ui() else { return };
        s.search.fetch_add(1, Ordering::SeqCst);
        ui.set_searched(false);
        ui.set_hits(ModelRc::default());
        ui.set_view(view);
        s.leave(0);
    });
    let s = state.clone();
    ui.on_open_section(move |i| {
        let mut s = s.borrow_mut();
        let Some(section) = s.row_section(i) else { return };
        if s.notes.sections[section].group.is_some() {
            s.fold_section(section);
        } else if s.notes.sections[section].locked {
            let id = s.notes.sections[section].id.clone();
            s.ask_password(&id, None);
        } else {
            s.section = section;
            s.leave(1);
        }
    });
    let s = state.clone();
    ui.on_fold_section(move |i| {
        let mut s = s.borrow_mut();
        if let Some(section) = s.row_section(i) {
            s.fold_section(section);
        }
    });
    let s = state.clone();
    ui.on_open_page(move |i| {
        let row = s.borrow().ui().and_then(|ui| ui.get_pages().row_data(i as usize));
        if let Some(row) = row {
            s.borrow_mut().open(&row.id);
        }
    });
    let s = state.clone();
    ui.on_fold_page(move |i| {
        let mut s = s.borrow_mut();
        let row = s.ui().and_then(|ui| ui.get_pages().row_data(i as usize));
        if let Some(row) = row {
            let folded = s.notes.fold(&row.id);
            s.told("Could not fold it", folded);
            s.show_pages();
        }
    });
    let s = state.clone();
    ui.on_open_hit(move |i| {
        let row = s.borrow().ui().and_then(|ui| ui.get_hits().row_data(i as usize));
        if let Some(row) = row {
            s.borrow_mut().open(&row.id);
        }
    });
    let s = state.clone();
    ui.on_new_section(move || s.borrow_mut().new_section(false));
    let s = state.clone();
    ui.on_renamed(move |name| {
        // Leaving the box may come while something else is being done.
        if let Ok(mut s) = s.try_borrow_mut() {
            s.rename(&name);
        }
    });
    let s = state.clone();
    ui.on_found(move || {
        let s = s.borrow();
        let (Some(ui), Ok(found)) = (s.ui(), s.found.lock()) else { return };
        let hits = found.iter().filter_map(|f| {
            let section = s.notes.sections.get(f.section)?;
            let page = section.pages.iter().find(|p| p.id == f.id)?;
            Some(hit(section, page, Some((f.text.clone(), f.marks.clone())), s.dark))
        });
        ui.set_hits(model(hits.collect()));
    });
    let s = state.clone();
    ui.on_save(move || {
        s.borrow_mut().save();
    });
    let s = state.clone();
    ui.on_moved(move |_, from, to| {
        if let Ok(mut s) = s.try_borrow_mut() {
            s.at = from as usize..to as usize;
            s.show_tools();
        }
    });
    let s = state.clone();
    ui.on_choose_tab(move |tab| {
        let s = s.borrow();
        if let Some(ui) = s.ui() {
            ui.set_tab(tab);
            s.show_tools();
        }
    });
    let s = state.clone();
    ui.on_open_menu(move |id| s.borrow_mut().show_menu(&id));
    let s = state.clone();
    ui.on_run(move |id, from, to| {
        s.borrow_mut().show_menu("");
        if !organize::command(&s, &id) && !command(&s, &id) {
            format(&s, &id, from as usize..to as usize);
        }
    });
    let s = state.clone();
    ui.on_pick_color(move |i, from, to| {
        let mut state = s.borrow_mut();
        let (menu, i) = (state.menu.clone(), i as usize);
        state.show_menu("");
        match menu.as_str() {
            "table" => {
                let block = state.ui().and_then(|ui| usize::try_from(ui.get_editing()).ok());
                let size = (i / menu::PICKER.1 + 1, i % menu::PICKER.1 + 1);
                let spot = state.page.as_mut().and_then(|p| {
                    let (block, byte) = match block {
                        Some(block) => (block, to as usize),
                        None => p.end().map(|s| (s.block, s.caret))?,
                    };
                    p.remember(None);
                    p.insert_table(block, byte, size)
                });
                if let Some(ui) = state.ui().filter(|_| spot.is_some()) {
                    ui.set_in_table(true);
                    ui.set_tab(menu::TABLE);
                }
                drop(state);
                return go_on(&s, spot);
            }
            "tableShading" => {
                let color = colors::MARKERS.iter().chain(&menu::SHADES).nth(i).copied().unwrap_or_default();
                let block = state.ui().and_then(|ui| usize::try_from(ui.get_editing()).ok());
                let spot = block.and_then(|block| {
                    let page = state.page.as_mut()?;
                    page.remember(None);
                    page.change(block, &format!("shade:{color}"))
                });
                drop(state);
                return go_on(&s, spot);
            }
            "penSettings" => {
                let color = ink::COLORS[i];
                (state.kit.pen, state.kit.color) = (None, color.into());
                let changed = state.set_pen(Some(color), None, None);
                drop(state);
                if changed {
                    edited(&s);
                }
                return;
            }
            "paper" => return set_paper(state, &s, json!(colors::PAPERS[i].id)),
            "markers" => state.marker = colors::MARKERS[i],
            _ => state.letters = colors::LETTERS[i],
        }
        drop(state);
        format(&s, if menu == "markers" { "mark" } else { "ink" }, from as usize..to as usize);
    });
    let s = state.clone();
    ui.on_picture(move |id, asset, picture| {
        // The page may have been left meanwhile.
        if let Some(page) = s.borrow_mut().page.as_mut().filter(|p| p.is(&id)) {
            page.picture(&asset, picture);
        }
    });
    let s = state.clone();
    ui.on_new_page(move || {
        s.borrow_mut().new_page(false);
    });
    let s = state.clone();
    ui.on_held(move |id, x, y| {
        let mut s = s.borrow_mut();
        let Some(ui) = s.ui() else { return };
        s.target = Some(id.into());
        ui.invoke_menu_at(x, y);
        s.show_menu("context");
    });
    let s = state.clone();
    ui.on_named(move |id, name| organize::named(&s, &id, &name));
    let s = state.clone();
    ui.on_answer(move |id| {
        organize::command(&s, &id);
    });
    let s = state.clone();
    ui.on_typed(move || {
        if let Ok(mut s) = s.try_borrow_mut() {
            s.show_asked(false);
        }
    });
    let weak = ui.as_weak();
    ui.on_unsaid(move |id| {
        if let Some(ui) = weak.upgrade() {
            ui.set_said(model(ui.get_said().iter().filter(|s| s.id != id).collect()));
        }
    });
    let s = state.clone();
    ui.on_back(move || {
        let mut s = s.borrow_mut();
        let Some(ui) = s.ui() else { return };
        // From a page found or a recent one, back to where it was.
        let up = if ui.get_screen() == 2 && ui.get_view() == 0 { 1 } else { 0 };
        s.leave(up);
    });
    let s = state.clone();
    ui.on_search(move |query| search(&s, &query));
    let s = state.clone();
    ui.on_title_edited(move |title| {
        if let Some(page) = &mut s.borrow_mut().page {
            page.remember(Some(usize::MAX));
            page.set_title(&title);
        }
        edited(&s);
    });
    let s = state.clone();
    ui.on_edit(move |block, caret| {
        let mut s = s.borrow_mut();
        let spot = s.page.as_mut().map(|p| p.edit(block as usize, usize::try_from(caret).ok()));
        s.write_at(spot);
    });
    let s = state.clone();
    ui.on_edit_cell(move |block, row, column| {
        let mut s = s.borrow_mut();
        let spot = s.page.as_mut().and_then(|p| p.enter(block as usize, (row as usize, column as usize)));
        s.write_at(spot);
    });
    let s = state.clone();
    ui.on_edited(move |block, text, caret| {
        let spot = s.borrow_mut().page.as_mut().and_then(|p| {
            p.remember(Some(block as usize));
            p.rewrite(block as usize, &text, caret as usize)
        });
        if let Some(spot) = spot {
            s.borrow().focus(spot);
        }
        edited(&s);
    });
    let s = state.clone();
    ui.on_join(move |block| {
        let spot = s.borrow_mut().page.as_mut().and_then(|p| {
            p.remember(None);
            p.join(block as usize)
        });
        if let Some(spot) = spot {
            s.borrow().focus(spot);
            edited(&s);
        }
    });
    let s = state.clone();
    ui.on_tick(move |block| {
        let ticked = s.borrow_mut().page.as_mut().is_some_and(|p| {
            p.remember(None);
            p.tick(block as usize)
        });
        if ticked {
            edited(&s);
        }
    });
    let s = state.clone();
    ui.on_title_done(move || {
        let mut s = s.borrow_mut();
        let spot = s.page.as_mut().and_then(Page::first);
        s.write_at(spot);
    });
    let s = state.clone();
    ui.on_touched(move |x, y| {
        let mut s = s.borrow_mut();
        let Some(page) = &mut s.page else { return };
        let at = (x.into(), y.into());
        if page.pick(at) {
            if let Some(ui) = s.ui() {
                ui.set_editing(-1);
            }
            s.measure();
            s.show_tools();
            return;
        }
        let spot = page.add_note(at.0, at.1);
        s.write_at(spot);
    });
    let s = state.clone();
    ui.on_drawing(move |what, x, y| {
        let mut state = s.borrow_mut();
        let tool = state.kit.tool;
        let at = (x.into(), y.into());
        let Some(page) = &mut state.page else { return };
        let changed = match what {
            0 => {
                page.start(tool, at);
                false
            }
            1 => {
                page.hold(at);
                false
            }
            2 => page.release(),
            _ => {
                page.abandon();
                false
            }
        };
        state.measure();
        if what > 1 {
            state.show_tools();
        }
        drop(state);
        if changed {
            edited(&s);
        }
    });
    let s = state.clone();
    ui.on_grab(move |note, x, y| {
        let mut s = s.borrow_mut();
        if let Some(page) = &mut s.page {
            page.grab(usize::try_from(note).ok(), (x.into(), y.into()));
        }
        s.show_tools();
    });
    let s = state.clone();
    ui.on_grab_width(move |note, x, y| {
        if let Some(page) = &mut s.borrow_mut().page {
            page.grab_width(note as usize, (x.into(), y.into()));
        }
    });
    let s = state.clone();
    ui.on_sized(move |note, w, h| {
        // It may be told while the page is being changed.
        let again = s.clone();
        Timer::single_shot(Duration::ZERO, move || {
            let mut s = again.borrow_mut();
            if let Some(page) = &mut s.page {
                page.sizes.insert(note as usize, (w.into(), h.into()));
                page.show_notes();
                s.measure();
            }
        });
    });
    let s = state.clone();
    ui.on_resized(move || {
        if let Ok(s) = s.try_borrow() {
            s.measure();
        }
    });
    if let Some((x, y)) = notes_core::window_place() {
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }
    ui.run()?;
    state.borrow_mut().save();
    Ok(())
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    let root = app.internal_data_path().expect("apps have a folder").join("notes");
    slint::android::init(app).expect("only started once");
    if let Err(err) = run(root) {
        panic!("{err}");
    }
}
