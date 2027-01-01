//! Prototype of a native Nebula Office Notes: Rust and GPUI, no browser inside.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod editor;
mod dialog;
mod history;
mod icons;
mod menu;
mod nav;
mod organize;
mod page;
mod panes;
mod pictures;
mod ribbon;
mod theme;

use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{actions, div, point, prelude::*, px, size, App, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, KeyBinding, PathPromptOptions, Task, TitlebarOptions, Window, WindowBounds, WindowOptions};
use serde_json::{json, Value};

use editor::Editor;
use menu::{Act, View};
use notes_core::notes::{now, read_json, read_page, Notes, Sort};
use page::{Kit, Page, Tool};
use theme::Theme;

actions!(shell, [NewSubpage, NewSection, MakeSubpage, PromoteSubpage, LockAll, NextPage, PreviousPage, NewPage, SaveNow, FullPage, FindNotes, CloseMenu]);

const SAVE_AFTER: Duration = Duration::from_millis(700);
const TRY_AGAIN: Duration = Duration::from_secs(5);
/// Pages read before the results on screen are brought up to date.
const SEARCH_STEP: usize = 50;
const RECENT: usize = 50;
/// What this app remembers, beside the notes.
const PREFS: &str = "native.json";

/// A page found by the search, or a recent one.
#[derive(Clone)]
struct Hit {
    section: usize,
    id: String,
    text: String,
    marks: Vec<Range<usize>>,
}

/// Something whose name is being changed.
#[derive(Clone, PartialEq)]
enum Named {
    Notebook(usize),
    Section(String),
    Page(String),
}

struct Shell {
    root: PathBuf,
    notes: Notes,
    section: usize,
    page: Option<Entity<Page>>,
    /// The page on screen, or that could not be opened.
    current: Option<String>,
    dirty: bool,
    error: Option<String>,
    focus: FocusHandle,

    view: View,
    nav: bool,
    pages: bool,
    full: bool,
    ribbon: bool,
    tab: usize,
    sort: Sort,
    kit: Kit,
    prefs: Value,
    dialogs: Vec<dialog::Dialog>,
    /// What had the keyboard before the dialogs.
    back: Option<FocusHandle>,
    toasts: Vec<dialog::Toast>,
    said: usize,
    /// What a menu or a key of the panes acts on; the page on screen if none.
    target: Option<String>,
    /// The row clicked last.
    row: Option<String>,
    menu_at: gpui::Point<gpui::Pixels>,
    /// The menus open beside the menu, by the row they are of, and where.
    sub: Vec<usize>,
    subs: Rc<RefCell<Vec<Bounds<gpui::Pixels>>>>,
    /// The row something is dragged over.
    drop: Option<(String, organize::Mark)>,
    drop_level: u8,
    extra: Option<panes::Extra>,
    list: panes::TagList,
    tagged: Vec<panes::Found>,
    finding: Task<()>,
    /// When each version of the page is from, and its text.
    versions: Vec<(String, String)>,
    used: Instant,
    locking: Task<()>,
    /// The last colors used.
    marker: &'static str,
    letters: &'static str,
    menu: Option<&'static str>,
    /// Rows and columns under the mouse in the table picker.
    picked: (usize, usize),
    /// The menu a click just closed.
    closed: Option<(&'static str, Instant)>,
    renaming: Option<(Named, Entity<Editor>)>,
    /// "Tell me".
    ask: Entity<Editor>,

    query: Entity<Editor>,
    /// Pages that match, or none while there is nothing to search.
    found: Option<Vec<Hit>>,
    recent: Vec<Hit>,
    /// Dropping a task stops it.
    searching: Task<()>,
    saving: Task<()>,
    _tour: Task<()>,
}

impl Shell {
    fn new(root: PathBuf, notes: Notes, tour: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| Editor::line("", "Search notes", 13.0, 2000.0, window, cx));
        cx.subscribe_in(&query, window, |this, _, event, window, cx| match event {
            editor::Event::Changed => this.search(cx),
            editor::Event::Escape => this.run(Act::View(View::Notebooks), window, cx),
            editor::Event::Enter => {
                if let Some(id) = this.found.as_ref().and_then(|f| f.first()).map(|h| h.id.clone()) {
                    this.open(&id, window, cx);
                }
            }
            _ => {}
        })
        .detach();
        let ask = cx.new(|cx| Editor::line("", "Tell me", 13.0, 2000.0, window, cx));
        cx.subscribe_in(&ask, window, |this, ask, event, window, cx| {
            match event {
                editor::Event::Changed => this.menu = (!ask.read(cx).rich.text.trim().is_empty()).then_some("ask"),
                editor::Event::Enter => {
                    let first = this.items("ask", &Theme::of(window), cx).into_iter().find_map(|i| if let menu::Item::Row(r) = i { r.act() } else { None });
                    if let Some(act) = first.filter(|_| this.menu == Some("ask")) {
                        this.menu = None;
                        this.run(act, window, cx);
                    }
                }
                editor::Event::Escape => this.menu = None,
                _ => {}
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();
        cx.on_app_quit(|this, cx| {
            this.save(cx);
            this.remember(cx);
            async {}
        })
        .detach();
        let prefs = read_json(&notes.files, PREFS).ok().flatten().unwrap_or_default();
        theme::choose(prefs["theme"].as_u64().unwrap_or(0) as u8);
        let tour = if tour { Self::tour(window, cx) } else { Task::ready(()) };
        let first = notes.sections.iter().position(|s| s.group.is_none()).unwrap_or(0);
        let mut shell = Self {
            root,
            notes,
            section: first,
            page: None,
            current: None,
            dirty: false,
            error: None,
            focus: cx.focus_handle(),
            view: View::Notebooks,
            nav: true,
            pages: true,
            full: false,
            ribbon: prefs["ribbon"] != false,
            tab: 0,
            sort: [Sort::Manual, Sort::Created, Sort::Modified, Sort::Name][prefs["sort"].as_u64().unwrap_or(0).min(3) as usize],
            kit: Kit { to_shape: prefs["inkToShape"] == true, ..Kit::default() },
            prefs,
            dialogs: Vec::new(),
            back: None,
            toasts: Vec::new(),
            said: 0,
            target: None,
            row: None,
            menu_at: Default::default(),
            sub: Vec::new(),
            subs: Rc::default(),
            drop: None,
            drop_level: 0,
            extra: None,
            list: panes::TagList { group: 0, scope: 2, open: false },
            tagged: Vec::new(),
            finding: Task::ready(()),
            versions: Vec::new(),
            used: Instant::now(),
            locking: Task::ready(()),
            marker: "#fff176",
            letters: "#c00000",
            menu: None,
            picked: (0, 0),
            closed: None,
            renaming: None,
            ask,
            query,
            found: None,
            recent: Vec::new(),
            searching: Task::ready(()),
            saving: Task::ready(()),
            _tour: tour,
        };
        match shell.prefs["lastPage"].as_str().map(str::to_owned).filter(|id| shell.notes.sections.iter().any(|s| s.pages.iter().any(|p| p.id == *id))) {
            Some(last) => shell.open(&last, window, cx),
            None => shell.select(first, window, cx),
        }
        shell
    }

    /// The notebook on screen.
    fn notebook(&self) -> usize {
        self.notes.sections.get(self.section).map_or(0, |s| s.notebook)
    }

    fn can_add_page(&self) -> bool {
        self.notes.sections.get(self.section).is_some_and(|s| !s.locked && s.group.is_none())
    }

    /// Shows an error of the disk, if there was one.
    fn told<T>(&mut self, what: &str, done: std::io::Result<T>, cx: &mut Context<Self>) -> Option<T> {
        cx.notify();
        match done {
            Ok(value) => Some(value),
            Err(err) => {
                self.fail(format!("{what}: {err}"), cx);
                None
            }
        }
    }

    fn remember(&mut self, cx: &mut Context<Self>) {
        let sort = [Sort::Manual, Sort::Created, Sort::Modified, Sort::Name].iter().position(|s| *s == self.sort);
        for (key, value) in [("theme", json!(theme::choice())), ("ribbon", json!(self.ribbon)), ("inkToShape", json!(self.kit.to_shape)), ("sort", json!(sort)), ("lastPage", json!(self.current))] {
            self.prefs[key] = value;
        }
        let saved = self.notes.files.write(PREFS, self.prefs.to_string().as_bytes());
        self.told("Could not save the settings", saved, cx);
    }

    fn select(&mut self, section: usize, window: &mut Window, cx: &mut Context<Self>) {
        // The page seen last there, or the first.
        let first = self.notes.sections.get(section).filter(|s| !s.locked).and_then(|s| {
            let last = self.prefs["sectionPages"][&s.id].as_str();
            s.pages.iter().find(|p| Some(p.id.as_str()) == last).or(s.pages.first()).map(|p| p.id.clone())
        });
        match first {
            Some(id) => self.open(&id, window, cx),
            None if self.save(cx) => {
                self.section = section;
                self.page = None;
                self.current = None;
                self.read_versions();
            }
            None => {}
        }
        cx.notify();
    }

    /// A section that was clicked. Its password is asked for if it has one.
    fn choose(&mut self, section: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.notes.sections.get(section).filter(|s| s.locked).map(|s| s.id.clone()) {
            Some(id) => self.ask_password(id, None, window, cx),
            None => self.select(section, window, cx),
        }
    }

    fn open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // A page that can't be saved stays open.
        if self.page.as_ref().is_some_and(|p| p.read(cx).id() == id) || !self.save(cx) {
            return;
        }
        match self.notes.page(id) {
            Ok(value) => {
                let mut guard = None;
                if let Some(section) = self.notes.sections.iter().position(|s| s.pages.iter().any(|p| p.id == id)) {
                    self.section = section;
                    let section = &self.notes.sections[section];
                    guard = section.protected.then(|| section.id.clone());
                    self.prefs["sectionPages"][&section.id] = json!(id);
                }
                self.current = Some(id.to_owned());
                self.read_versions();
                let root = self.root.clone();
                let kit = self.kit.clone();
                let page = cx.new(|cx| Page::new(value, &root, kit, window, cx));
                page.update(cx, |p, _| p.guard = guard);
                cx.subscribe(&page, |this, _, event: &page::Event, cx| {
                    if matches!(event, page::Event::Edited) {
                        this.dirty = true;
                        this.save_later(SAVE_AFTER, cx);
                    }
                    if let page::Event::Failed(why) = event {
                        this.fail(why.clone(), cx);
                    }
                    // The ribbon shows how the text at the caret looks.
                    cx.notify();
                })
                .detach();
                self.page = Some(page);
            }
            Err(err) => {
                self.fail(format!("Couldn't open this page: {err}"), cx);
                self.page = None;
                self.current = Some(id.to_owned());
            }
        }
        cx.notify();
    }

    fn rename(&mut self, what: Named, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let editor = cx.new(|cx| Editor::line(name, "", 14.0, 2000.0, window, cx));
        editor.update(cx, |e, _| e.select_all());
        cx.subscribe_in(&editor, window, |this, editor, event, _, cx| {
            let keep = match event {
                editor::Event::Enter | editor::Event::Blurred => true,
                editor::Event::Escape => false,
                _ => return,
            };
            // Leaving the box comes after the key that closed it, too.
            let Some((what, _)) = this.renaming.take_if(|(_, e)| e == editor) else { return };
            let name = editor.read(cx).rich.text.trim().to_owned();
            cx.notify();
            if !keep || (name.is_empty() && !matches!(what, Named::Page(_))) {
                return;
            }
            let done = match &what {
                Named::Notebook(i) => this.notes.rename_notebook(*i, &name),
                Named::Section(id) => this.notes.rename_section(id, &name),
                Named::Page(id) => match this.page.clone().filter(|p| p.read(cx).id() == id) {
                    Some(page) => {
                        let title = page.read(cx).title.clone();
                        title.update(cx, |t, cx| {
                            t.select_all();
                            t.write(&name, cx);
                        });
                        Ok(())
                    }
                    None => this.notes.page(id).and_then(|mut page| {
                        page["title"] = json!(name);
                        this.notes.save(&mut page)
                    }),
                },
            };
            this.told("Could not change the name", done, cx);
        })
        .detach();
        let focus = editor.focus_handle(cx);
        window.focus(&focus, cx);
        self.renaming = Some((what, editor));
        cx.notify();
    }

    fn run(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        if self.organize(&act, window, cx) {
            self.target = self.target.take().filter(|_| !self.dialogs.is_empty());
            return cx.notify();
        }
        let active = self.page.as_ref().and_then(|p| p.read(cx).active());
        let on_text = |change: &dyn Fn(&mut Editor, &mut Context<Editor>), cx: &mut Context<Self>| {
            if let Some(editor) = &active {
                editor.update(cx, |e, cx| change(e, cx));
            }
        };
        let set = |this: &mut Self, key: &str, value: Option<&str>, cx: &mut Context<Self>| {
            if let Some(page) = this.page.clone() {
                page.update(cx, |p, cx| p.set(key, value.map_or(Value::Null, |v| json!(v)), cx));
            }
        };
        match act {
            Act::Format(format) => {
                // The button keeps the last color picked in its menu.
                if let editor::Format::Style(property, Some(hue)) = &format {
                    let known = |list: &[&'static str]| list.iter().find(|c| *c == hue).copied();
                    match *property {
                        "background-color" => self.marker = known(&notes_core::colors::MARKERS).unwrap_or(self.marker),
                        "color" => self.letters = known(&notes_core::colors::LETTERS).unwrap_or(self.letters),
                        _ => {}
                    }
                }
                if let Some(page) = self.page.clone() {
                    page.update(cx, |page, cx| page.format(format, cx));
                }
            }
            Act::Cut => on_text(&|e, cx| e.cut(cx), cx),
            Act::Copy => on_text(&|e, cx| e.copy(cx), cx),
            Act::Paste => on_text(&|e, cx| e.paste(cx), cx),
            Act::Undo | Act::Redo => {
                if let Some(page) = self.page.clone() {
                    page.update(cx, |p, cx| p.step(matches!(act, Act::Undo), window, cx));
                }
            }
            Act::Table(rows, columns) => {
                if let Some(page) = self.page.clone() {
                    page.update(cx, |p, cx| p.insert_table(rows, columns, window, cx));
                    self.tab = ribbon::TABLE;
                }
            }
            Act::Change(change) => {
                if let Some(page) = self.page.clone() {
                    page.update(cx, |p, cx| p.change(change, window, cx));
                }
            }
            Act::Select(what) => {
                if let Some(page) = self.page.clone() {
                    page.update(cx, |p, cx| p.select(what, cx));
                }
            }
            Act::Tool(tool) => {
                self.kit.tool = tool;
                self.take_up(window, cx);
            }
            Act::Shape(shape) => {
                (self.kit.tool, self.kit.shape) = (Tool::Shape, shape);
                self.take_up(window, cx);
            }
            Act::Pen(pen) => {
                self.kit.take(pen);
                let Kit { color, width, highlighter, .. } = self.kit.clone();
                self.set_pen(Some(&color), Some(width), Some(highlighter), window, cx);
            }
            Act::Ink(color, width, highlighter) => {
                self.kit.pen = None;
                self.kit.color = color.map_or(std::mem::take(&mut self.kit.color), Into::into);
                self.kit.width = width.unwrap_or(self.kit.width);
                self.kit.highlighter = highlighter.unwrap_or(self.kit.highlighter);
                self.set_pen(color, width, highlighter, window, cx);
            }
            Act::ToShape => {
                self.kit.to_shape = !self.kit.to_shape;
                if self.kit.to_shape {
                    self.kit.tool = Tool::Pen;
                }
                self.take_up(window, cx);
                self.remember(cx);
            }
            Act::DeleteInk => {
                if let Some(page) = &self.page {
                    page.update(cx, |p, cx| p.delete_selected(cx));
                }
            }
            Act::Files(attach) => self.ask_files(attach, window, cx),
            Act::Date => on_text(&|e, cx| e.write(&notes_core::dates::short(&now()), cx), cx),
            Act::Time => on_text(&|e, cx| e.write(&notes_core::dates::time(&now()), cx), cx),
            Act::DateTime => on_text(&|e, cx| e.write(&format!("{} {}", notes_core::dates::short(&now()), notes_core::dates::time(&now())), cx), cx),
            Act::Email | Act::CopyPage => {
                let Some(page) = self.page.clone() else { return };
                let value = page.update(cx, |p, cx| p.commit(cx));
                let text = notes_core::parts::page_text(&value);
                if matches!(act, Act::CopyPage) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                } else {
                    let (title, body) = text.split_once('\n').unwrap_or((&text, ""));
                    // Windows cuts longer addresses.
                    let body: String = body.chars().take(600).collect();
                    cx.open_url(&format!("mailto:?subject={}&body={}", escaped(title), escaped(&body)));
                }
            }
            Act::NewPage => {
                self.new_page(false, window, cx);
            }
            Act::Extra(which) => {
                self.show_extra(which, cx);
                self.read_versions();
            }
            Act::TagGroup(to) => self.list.group = to,
            Act::TagScope(to) => {
                self.list.scope = to;
                self.find_tags(cx);
            }
            Act::RestoreVersion(page, at) => self.restore_version(&page, &at, window, cx),
            Act::Unlock => self.choose(self.section, window, cx),
            Act::Again => {
                if let Some(id) = self.current.clone() {
                    self.open(&id, window, cx);
                }
            }
            Act::Reply(reply) => self.reply(reply, window, cx),
            Act::DefaultRules => {
                let now = self.page.as_ref().map(|p| p.read(cx).value["rules"].clone()).filter(Value::is_string).unwrap_or_else(|| json!("college"));
                self.prefs["defaultRules"] = if self.prefs["defaultRules"].is_string() { Value::Null } else { now };
                self.remember(cx);
            }
            Act::NewSection | Act::NewNotebook => {
                if !self.save(cx) {
                    return;
                }
                let book = matches!(act, Act::NewNotebook);
                let added = if book { self.notes.add_notebook() } else { self.notes.add_section(self.notebook()) };
                if let Some(section) = self.told("Could not create it", added, cx) {
                    self.select(section, window, cx);
                    let section = &self.notes.sections[section];
                    let (what, name) = if book { (Named::Notebook(section.notebook), section.notebook_name.clone()) } else { (Named::Section(section.id.clone()), section.name.clone()) };
                    self.rename(what, &name, window, cx);
                }
            }
            Act::RenameNotebook => {
                let notebook = self.notebook();
                if let Some(book) = self.notes.notebooks().into_iter().nth(notebook) {
                    self.rename(Named::Notebook(notebook), &book.name, window, cx);
                }
            }
            Act::Notebook(i) => {
                if let Some(section) = self.notes.sections.iter().position(|s| s.notebook == i && s.group.is_none()) {
                    self.select(section, window, cx);
                }
            }
            Act::Save => {
                self.save(cx);
            }
            Act::View(view) => {
                self.view = view;
                self.nav = true;
                self.full = false;
                let focus = if view == View::Search { self.query.focus_handle(cx) } else { self.focus.clone() };
                if view == View::Recent {
                    self.recent = self.recent_pages();
                }
                window.focus(&focus, cx);
            }
            Act::Sections => self.nav = !self.nav,
            Act::Pages => self.pages = !self.pages,
            Act::FullPage => self.full = !self.full,
            Act::Ribbon => {
                self.ribbon = !self.ribbon;
                self.remember(cx);
            }
            Act::Paper(color) => set(self, "color", color, cx),
            Act::Rules(kind) => set(self, "rules", kind, cx),
            Act::Theme(choice) => {
                theme::choose(choice);
                self.remember(cx);
                window.refresh();
            }
            Act::Sort(sort) => {
                self.sort = sort;
                self.remember(cx);
            }
            Act::Menu(menu) => self.open_menu(menu, cx),
            Act::Source => cx.open_url(env!("CARGO_PKG_REPOSITORY")),
            // Done above.
            _ => {}
        }
        cx.notify();
    }

    /// What is in the place of the page when there is none.
    fn empty_page(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let section = self.notes.sections.get(self.section).filter(|s| s.group.is_none());
        let (icon, title, text, label, act) = match section {
            Some(s) if s.locked => ("lock", "This section is password protected", "Enter its password to see its pages.", "Unlock", Act::Unlock),
            Some(_) if self.current.is_some() => ("cloudOff", "This page can't be opened", "Its file may be damaged.", "Try again", Act::Again),
            Some(_) => ("newPage", "No pages in this section", "Add a page to start writing.", "Add page", Act::NewPage),
            None if self.notes.notebooks().is_empty() => ("notebook", "No notebooks yet", "Add a notebook to start writing.", "Add notebook", Act::NewNotebook),
            None => ("notebook", "No sections yet", "Add a section to start writing.", "Add section", Act::NewSection),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_color(theme.text3)
            .child(icons::glyph(icon, 32., theme.text3, theme, cx))
            .child(div().mt(px(8.)).text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(theme.text2).child(title))
            .child(div().mt(px(4.)).mb(px(12.)).child(text))
            .child(self.button(label, true, false, theme).on_click(cx.listener(move |this, _, window, cx| this.run(act.clone(), window, cx))))
    }

    fn take_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kit = self.kit.clone();
        if let Some(page) = &self.page {
            page.update(cx, |p, cx| p.set_kit(kit, window, cx));
        }
    }

    /// Changes the ink selected, or takes the pen when there is none.
    fn set_pen(&mut self, color: Option<&str>, width: Option<f64>, highlighter: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.page.clone().filter(|p| p.read(cx).has_selected().0);
        if let Some(page) = &chosen {
            page.update(cx, |p, cx| p.restyle(color, width, highlighter, cx));
        } else {
            self.kit.tool = Tool::Pen;
        }
        self.take_up(window, cx);
    }

    fn ask_files(&mut self, attach: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.page.as_ref().map(Entity::downgrade) else { return };
        let asked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Insert".into()) });
        cx.spawn_in(window, async move |this, cx| match asked.await {
            Ok(Ok(Some(files))) => {
                // The page may have been left meanwhile.
                let _ = page.update_in(cx, |page, window, cx| page.import(files, attach, window, cx));
            }
            Ok(Err(err)) => {
                let _ = this.update(cx, |this, _| this.error = Some(format!("Could not ask for files: {err}")));
            }
            _ => {}
        })
        .detach();
    }

    fn recent_pages(&self) -> Vec<Hit> {
        let mut all: Vec<(&str, usize, &str)> = self.notes.sections.iter().enumerate().filter(|(_, s)| !s.locked).flat_map(|(i, s)| s.pages.iter().map(move |p| (p.modified.as_str(), i, p.id.as_str()))).collect();
        all.sort_by(|a, b| b.cmp(a));
        all.into_iter().take(RECENT).map(|(_, section, id)| Hit { section, id: id.into(), text: String::new(), marks: Vec::new() }).collect()
    }

    fn save_later(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.saving = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            // The window may have closed, which saves too.
            let _ = this.update(cx, |this, cx| this.save(cx));
        });
    }

    /// Writes what was edited. False if it couldn't.
    fn save(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.page.clone().filter(|_| self.dirty) else { return true };
        let saved = page.update(cx, |page, cx| self.notes.save(&mut page.commit(cx)));
        self.dirty = saved.is_err();
        self.error = saved.err().map(|err| format!("Could not save: {err}"));
        if self.dirty {
            self.save_later(TRY_AGAIN, cx);
        }
        cx.notify();
        !self.dirty
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
        let words: Vec<String> = notes_core::parts::fold(&self.query.read(cx).rich.text).split_whitespace().map(Into::into).collect();
        self.found = (!words.is_empty()).then(Vec::new);
        cx.notify();
        if words.is_empty() {
            self.searching = Task::ready(());
            return;
        }
        let pages: Vec<(usize, String)> = self.notes.sections.iter().enumerate().filter(|(_, s)| !s.locked).flat_map(|(i, s)| s.pages.iter().map(move |p| (i, p.id.clone()))).collect();
        let root = self.root.clone();
        self.searching = cx.spawn(async move |this, cx| {
            // Waits for the rest of the word.
            cx.background_executor().timer(Duration::from_millis(120)).await;
            for step in pages.chunks(SEARCH_STEP) {
                let (step, words, root) = (step.to_vec(), words.clone(), root.clone());
                // One page in memory at a time.
                let found = cx.background_executor().spawn(async move {
                    let Ok(files) = notes_core::Storage::open(root) else { return Vec::new() };
                    let hit = |(section, id): (usize, String)| {
                        let value = read_page(&files, &id)?;
                        let text = notes_core::parts::page_text(&value);
                        let folded = notes_core::parts::fold(&text);
                        words.iter().all(|w| folded.contains(w)).then(|| {
                            let (text, marks) = notes_core::parts::snippet(&text, &words);
                            Hit { section, id, text, marks }
                        })
                    };
                    step.into_iter().filter_map(hit).collect::<Vec<_>>()
                });
                let found = found.await;
                let added = this.update(cx, |this, cx| {
                    this.found.get_or_insert_default().extend(found);
                    cx.notify();
                });
                if added.is_err() {
                    return;
                }
            }
        });
    }

    /// Opens every photo page and then searches, to measure memory.
    fn tour(window: &Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(8)).await;
            let photos = this.update(cx, |this, _| this.notes.sections.iter().flat_map(|s| &s.pages).filter(|p| p.title.starts_with("Foto")).map(|p| p.id.clone()).collect::<Vec<_>>());
            for id in photos.unwrap_or_default() {
                let _ = this.update_in(cx, |this, window, cx| this.open(&id, window, cx));
                cx.background_executor().timer(Duration::from_millis(450)).await;
            }
            cx.background_executor().timer(Duration::from_secs(14)).await;
            let _ = this.update(cx, |this, cx| {
                this.view = View::Search;
                let query = this.query.clone();
                query.update(cx, |q, cx| q.replace(0..0, "linea", cx));
            });
        })
    }
}

/// Text to go in an address.
fn escaped(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        if let Some(page) = &self.page {
            page.update(cx, |page, cx| page.find_active(window, cx));
        }
        // The tab of tables is there only while one is being written.
        if self.tab == ribbon::TABLE && self.page.as_ref().is_none_or(|p| p.read(cx).table().is_none()) {
            self.tab = 0;
        }
        let paper = div().relative().flex_1().h_full().min_w_0().bg(theme.paper);
        let paper = match &self.page {
            Some(page) => paper.child(page.clone()),
            None => paper.child(self.empty_page(&theme, cx)),
        };
        let paper = paper.when(self.full, |d| {
            d.child(
                div()
                    .id("exit")
                    .absolute()
                    .top(px(10.))
                    .right(px(18.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(32.))
                    .px(px(14.))
                    .border_1()
                    .border_color(theme.line_strong)
                    .rounded(px(6.))
                    .bg(theme.input)
                    .child(icons::glyph("exitFullPage", 16., theme.text, &theme, cx))
                    .child("Exit Full Page View")
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, window, cx| this.run(Act::FullPage, window, cx))),
            )
        });
        let notebooks = self.view == View::Notebooks;
        let work = div()
            .flex()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(theme.line)
            .bg(theme.pane)
            .when(!self.full, |d| {
                d.child(self.rail(&theme, cx))
                    .when(!notebooks, |d| d.child(self.side(&theme, cx)))
                    .when(notebooks && self.nav, |d| d.child(self.sections(&theme, cx)))
                    .when(notebooks && self.nav && self.pages, |d| d.child(self.page_list(&theme, cx)))
            })
            .child(paper)
            .children(self.extra.filter(|_| !self.full).map(|which| self.extra_pane(which, &theme, cx)));
        let context = self.menu("context", &theme, cx);
        let dialogs = self.show_dialogs(&theme, cx);
        let toasts = self.show_toasts(&theme, cx);
        div()
            .key_context("Shell")
            .relative()
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.used = Instant::now()))
            .capture_key_down(cx.listener(|this, _, _, _| this.used = Instant::now()))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
                if this.dialogs.is_empty() && this.focus.is_focused(window) && !held.control && !held.platform && this.pane_key(key, held.alt && held.shift, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &NewPage, window, cx| this.run(Act::NewPage, window, cx)))
            .on_action(cx.listener(|this, _: &SaveNow, window, cx| this.run(Act::Save, window, cx)))
            .on_action(cx.listener(|this, _: &FullPage, window, cx| this.run(Act::FullPage, window, cx)))
            .on_action(cx.listener(|this, _: &NewSubpage, window, cx| this.run(Act::NewSubpage, window, cx)))
            .on_action(cx.listener(|this, _: &NewSection, window, cx| this.run(Act::NewSection, window, cx)))
            .on_action(cx.listener(|this, _: &MakeSubpage, window, cx| this.run(Act::Level(true), window, cx)))
            .on_action(cx.listener(|this, _: &PromoteSubpage, window, cx| this.run(Act::Level(false), window, cx)))
            .on_action(cx.listener(|this, _: &LockAll, window, cx| this.run(Act::LockAll, window, cx)))
            .on_action(cx.listener(|this, _: &NextPage, window, cx| this.run(Act::StepPage(true), window, cx)))
            .on_action(cx.listener(|this, _: &PreviousPage, window, cx| this.run(Act::StepPage(false), window, cx)))
            .on_action(cx.listener(|this, _: &FindNotes, window, cx| this.run(Act::View(View::Search), window, cx)))
            .on_action(cx.listener(|this, _: &CloseMenu, window, cx| {
                if this.menu.take().is_none() {
                    this.reply(dialog::Reply::Close, window, cx);
                }
                cx.notify();
            }))
            .size_full()
            .flex()
            .flex_col()
            .font_family(theme::UI_FONT)
            .text_size(px(13.))
            .line_height(gpui::relative(1.35))
            .bg(theme.chrome)
            .text_color(theme.text)
            // Its buttons act on the text being written, so they leave it the focus.
            .child(
                div()
                    .flex_none()
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                    .child(self.title_bar(&theme, cx))
                    .child(self.ribbon(&theme, window, cx)),
            )
            .child(work)
            .children(context)
            .children(dialogs)
            .children(toasts)
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(root) = args.next().map(PathBuf::from) else {
        eprintln!("usage: nebula-notes-desktop <notes folder> [--tour]");
        std::process::exit(2);
    };
    let tour = args.any(|a| a == "--tour");
    let notes = match Notes::open(&root) {
        Ok(notes) => notes,
        Err(err) => {
            eprintln!("could not open the notes: {err}");
            std::process::exit(1);
        }
    };
    gpui_platform::application().run(move |cx: &mut App| {
        cx.bind_keys(editor::keys());
        cx.bind_keys([
            KeyBinding::new(concat!(cmd!(), "-n"), NewPage, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-alt-n"), NewPage, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-alt-shift-n"), NewSubpage, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-alt-t"), NewSection, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-alt-]"), MakeSubpage, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-alt-["), PromoteSubpage, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-alt-l"), LockAll, Some("Shell")),
            KeyBinding::new("ctrl-pagedown", NextPage, Some("Shell")),
            KeyBinding::new("ctrl-pageup", PreviousPage, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-alt-f"), FindNotes, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-s"), SaveNow, Some("Shell")),
            KeyBinding::new(concat!(cmd!(), "-e"), FindNotes, Some("Shell")),
            KeyBinding::new("f11", FullPage, Some("Shell")),
            KeyBinding::new("escape", CloseMenu, Some("Shell")),
        ]);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        // To try the app on another screen without taking the keyboard.
        let apart = notes_core::window_place();
        let room = size(px(1280.), px(820.));
        let bounds = apart.map_or_else(|| Bounds::centered(None, room, cx), |(x, y)| Bounds::new(point(px(x as f32), px(y as f32)), room));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: cx.displays().iter().find(|d| d.bounds().contains(&bounds.center())).map(|d| d.id()),
            focus: apart.is_none(),
            titlebar: Some(TitlebarOptions { title: Some("Nebula Office Notes".into()), ..Default::default() }),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let shell = cx.new(|cx| Shell::new(root, notes, tour, window, cx));
            // Closing the window saves before the note goes.
            let closing = shell.downgrade();
            window.on_window_should_close(cx, move |_, cx| closing.update(cx, |shell, cx| shell.save(cx)).unwrap_or(true));
            shell
        })
        .detach();
        if apart.is_none() {
            cx.activate(true);
        }
    });
}
