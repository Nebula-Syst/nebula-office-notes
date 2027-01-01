//! What is done to notebooks, sections and pages from the panes.

use gpui::{div, prelude::*, px, Context, Focusable, Window};
use serde_json::json;

use crate::menu::{row, Act, Item};
use crate::theme::Theme;
use crate::{editor::color, Named, Shell};
use notes_core::colors;
use notes_core::notes::{listed, Notes, Sort};

/// A row of the panes being dragged.
pub struct Dragged {
    pub id: String,
    pub page: bool,
    pub name: String,
}

/// What goes under the mouse meanwhile.
pub struct Ghost(pub String);

impl Render for Ghost {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        div().px(px(10.)).py(px(6.)).rounded(px(6.)).bg(theme.menu).border_1().border_color(theme.line_strong).text_color(theme.text).text_size(px(13.)).font_family(crate::theme::UI_FONT).child(self.0.clone())
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Before,
    After,
    Into,
}

/// What the commands of a menu or a key act on.
pub enum Aim {
    /// Its section and its place there.
    Page(usize, usize),
    Section(usize),
}

impl Shell {
    fn aim(&self) -> Option<Aim> {
        let id = match &self.target {
            Some(id) => id.as_str(),
            None => self.current.as_deref()?,
        };
        if let Some(at) = self.notes.sections.iter().position(|s| s.id == id) {
            return Some(Aim::Section(at));
        }
        self.notes.sections.iter().enumerate().find_map(|(i, s)| Some(Aim::Page(i, s.pages.iter().position(|p| p.id == id)?)))
    }

    /// The name of a section, a group or a page.
    pub fn name_of(&self, id: &str) -> String {
        let all = &self.notes.sections;
        let page = || all.iter().flat_map(|s| &s.pages).find(|p| p.id == id).map(|p| if p.title.trim().is_empty() { "Untitled Page".into() } else { p.title.clone() });
        all.iter().find(|s| s.id == id).map(|s| s.name.clone()).or_else(page).unwrap_or_default()
    }

    /// Changes the library and shows what there is then. None if what was
    /// written could not be saved first. `again`: the page's file is another.
    pub fn rearrange<T>(&mut self, again: bool, change: impl FnOnce(&mut Notes) -> std::io::Result<T>, window: &mut Window, cx: &mut Context<Self>) -> Option<std::io::Result<T>> {
        if !self.save(cx) {
            self.fail("What you wrote could not be saved, so nothing was changed.", cx);
            return None;
        }
        let (section, notebook) = self.notes.sections.get(self.section).map_or((String::new(), 0), |s| (s.id.clone(), s.notebook));
        let done = change(&mut self.notes);
        let guard = self.page.as_ref().map(|p| p.read(cx).guard.clone());
        let here = self.current.as_ref().and_then(|id| self.notes.sections.iter().position(|s| s.pages.iter().any(|p| p.id == *id)));
        match here {
            Some(at) => {
                self.section = at;
                let now = self.notes.sections[at].protected.then(|| self.notes.sections[at].id.clone());
                if again || guard != Some(now) {
                    self.page = None;
                    if let Some(id) = self.current.clone() {
                        self.open(&id, window, cx);
                    }
                }
            }
            None => {
                self.page = None;
                self.current = None;
                let all = &self.notes.sections;
                let real = |s: &notes_core::notes::Section| s.group.is_none();
                let next = all.iter().position(|s| s.id == section && real(s)).or_else(|| all.iter().position(|s| s.notebook == notebook && real(s))).or_else(|| all.iter().position(real)).unwrap_or(0);
                self.select(next, window, cx);
            }
        }
        cx.notify();
        Some(done)
    }

    fn tell<T>(&mut self, what: &str, done: Option<std::io::Result<T>>, cx: &mut Context<Self>) -> Option<T> {
        match done? {
            Ok(value) => Some(value),
            Err(err) => {
                self.fail(format!("{what}: {err}"), cx);
                None
            }
        }
    }

    pub fn restore(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let done = self.rearrange(false, |notes| notes.restore(id), window, cx);
        if let Some(Err(err)) = &done {
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                self.fail("Unlock the protected section first to restore this page.", cx);
                return false;
            }
        }
        let Some(back) = self.tell("Couldn't restore it", done, cx) else { return false };
        if let Some(back) = back {
            match self.notes.sections.iter().position(|s| s.id == back && s.group.is_none()) {
                Some(at) => self.select(at, window, cx),
                None => self.open(&back, window, cx),
            }
        }
        true
    }

    fn told_deleted(&mut self, name: &str, cx: &mut Context<Self>) {
        let undo = self.notes.deleted().into_iter().next().map(|d| ("Undo", Act::Restore(d.id)));
        self.say(format!("{name} moved to Deleted Notes"), undo, cx);
    }

    /// The acts on what is aimed at. False if it is not one of them.
    pub fn organize(&mut self, act: &Act, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let aim = self.aim();
        let id = match aim {
            Some(Aim::Page(s, p)) => self.notes.sections[s].pages[p].id.clone(),
            Some(Aim::Section(s)) => self.notes.sections[s].id.clone(),
            None => String::new(),
        };
        let notebook = self.notebook();
        match act {
            Act::NewGroup(within) => {
                let (within, rename) = (within.clone(), !self.notes.notebooks().is_empty());
                if !rename {
                    return true;
                }
                let done = self.rearrange(
                    false,
                    |notes| {
                        let id = notes.add_group(notebook)?;
                        if within.is_some() {
                            notes.move_section(&id, notebook, within.as_deref(), None)?;
                        }
                        Ok(id)
                    },
                    window,
                    cx,
                );
                if let Some(id) = self.tell("Could not create it", done, cx) {
                    self.rename(Named::Section(id), "New Section Group", window, cx);
                }
            }
            Act::NewSectionIn(group) => {
                let done = self.rearrange(false, |notes| notes.add_section_in(group), window, cx);
                if let Some(at) = self.tell("Could not create it", done, cx) {
                    self.select(at, window, cx);
                    self.run(Act::NewPage, window, cx);
                }
            }
            Act::Rename => match aim {
                Some(Aim::Page(s, p)) => {
                    let title = self.notes.sections[s].pages[p].title.clone();
                    self.rename(Named::Page(id), &title, window, cx);
                }
                Some(Aim::Section(s)) => {
                    let name = self.notes.sections[s].name.clone();
                    self.rename(Named::Section(id), &name, window, cx);
                }
                None => {}
            },
            Act::Fold => {
                let done = self.notes.fold(&id);
                self.told("Could not fold it", done, cx);
            }
            Act::ColorTo(color) => {
                let done = self.notes.color_section(&id, color);
                self.told("Could not change the color", done, cx);
            }
            Act::NotebookColor(color) => {
                let done = self.notes.color_notebook(notebook, color);
                self.told("Could not change the color", done, cx);
            }
            Act::NotebookMove(down) => {
                let to = if *down { notebook + 1 } else { notebook.saturating_sub(1) };
                let done = self.rearrange(false, |notes| notes.move_notebook(notebook, to), window, cx);
                self.tell("Could not move the notebook", done, cx);
            }
            Act::MoveOrCopy => self.move_dialog(id, window, cx),
            Act::CopyLink => {
                let kind = if matches!(aim, Some(Aim::Page(..))) { "page" } else { "section" };
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!("#{kind}={id}")));
                self.say("Link copied", None, cx);
            }
            Act::Password => {
                // From a menu it is a section; else the one on screen.
                let section = match aim {
                    Some(Aim::Section(_)) => id,
                    _ => self.notes.sections.get(self.section).map(|s| s.id.clone()).unwrap_or_default(),
                };
                self.target = Some(section.clone());
                self.password_dialog(section, window, cx);
            }
            Act::Unprotect(section) => {
                let done = self.rearrange(true, |notes| notes.unprotect(section), window, cx);
                if self.tell("Couldn't remove the password", done, cx).is_some() {
                    self.run(Act::Reply(crate::dialog::Reply::Close), window, cx);
                    self.say("Password removed", None, cx);
                }
            }
            Act::LockSection => self.lock(Some(&id), cx),
            Act::LockAll => {
                let some = self.notes.sections.iter().any(|s| s.protected && !s.locked);
                self.lock(None, cx);
                self.say(if some { "All protected sections are locked" } else { "No protected sections are unlocked" }, None, cx);
            }
            Act::NewSubpage => _ = self.new_page(true, window, cx),
            Act::NewPageBy(sub) => {
                self.open(&id, window, cx);
                self.new_page(*sub, window, cx);
            }
            Act::Level(deeper) => {
                let done = self.notes.move_level(&id, *deeper);
                self.told("Could not move the page", done, cx);
            }
            Act::Duplicate => {
                let done = self.rearrange(false, |notes| notes.copy_page(&id, None), window, cx);
                if let Some(copy) = self.tell(&format!("Couldn't duplicate \"{}\"", self.name_of(&id)), done, cx) {
                    self.open(&copy, window, cx);
                }
            }
            Act::DeletePage => {
                let Some(Aim::Page(section, at)) = aim else { return true };
                let name = self.name_of(&id);
                let open = self.current.clone();
                let done = self.rearrange(false, |notes| notes.delete_page(&id), window, cx);
                if self.tell("Could not delete the page", done, cx).is_some() {
                    let left = &self.notes.sections[section].pages;
                    let next = left.get(at).or(left.last()).map(|p| p.id.clone());
                    if let Some(next) = next.filter(|_| open != self.current) {
                        self.open(&next, window, cx);
                    }
                    self.told_deleted(&format!("Page \"{name}\""), cx);
                }
            }
            Act::DeleteSection(sure) => {
                let Some(Aim::Section(at)) = aim else { return true };
                let (name, group) = (self.name_of(&id), self.notes.sections[at].group.is_some());
                if !sure {
                    let title = if group { "Delete section group?" } else { "Delete section?" };
                    self.confirm(title, format!("\"{name}\" and its pages will be moved to Deleted Notes. You can restore it from there for 60 days."), "Delete", true, Act::DeleteSection(true), window, cx);
                    return true;
                }
                let done = self.rearrange(false, |notes| notes.delete_section(&id), window, cx);
                if self.tell("Could not delete it", done, cx).is_some() {
                    self.told_deleted(&format!("\"{name}\""), cx);
                }
            }
            Act::DeleteNotebook(sure) => {
                let Some(book) = self.notes.notebooks().into_iter().nth(notebook) else { return true };
                if !sure {
                    self.confirm("Delete notebook?", format!("\"{}\" will be moved to Deleted Notes. You can restore it from there for 60 days.", book.name), "Delete", true, Act::DeleteNotebook(true), window, cx);
                    return true;
                }
                let done = self.rearrange(false, |notes| notes.delete_notebook(notebook), window, cx);
                if self.tell("Could not delete the notebook", done, cx).is_some() {
                    self.told_deleted(&format!("\"{}\"", book.name), cx);
                }
            }
            Act::Restore(id) => _ = self.restore(id, window, cx),
            Act::Purge(id) => {
                let done = match id {
                    Some(id) => self.notes.purge(id),
                    None => self.notes.empty_trash(),
                };
                self.told("Could not delete it", done, cx);
            }
            Act::DeletedNotes => self.deleted_dialog(window, cx),
            Act::StepPage(forward) => {
                let Some(section) = self.notes.sections.get(self.section) else { return true };
                let shown = listed(&section.pages, self.sort);
                let here = shown.iter().position(|p| Some(&section.pages[p.0].id) == self.current.as_ref());
                let next = here.and_then(|i| if *forward { i.checked_add(1) } else { i.checked_sub(1) }).and_then(|i| shown.get(i));
                if let Some(id) = next.map(|p| section.pages[p.0].id.clone()) {
                    self.open(&id, window, cx);
                }
            }
            _ => return false,
        }
        true
    }

    pub fn new_page(&mut self, sub: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        if let Some(locked) = self.notes.sections.get(self.section).filter(|s| s.locked).map(|s| s.id.clone()) {
            self.ask_password(locked, Some(Act::NewPage), window, cx);
            return None;
        }
        if !self.can_add_page() {
            self.run(Act::NewSection, window, cx);
        }
        if !self.can_add_page() || !self.save(cx) {
            return None;
        }
        let added = self.notes.add_page_by(self.section, self.current.as_deref(), sub);
        let id = self.told("Could not create the page", added, cx)?;
        self.view = crate::menu::View::Notebooks;
        self.open(&id, window, cx);
        if let Some(page) = self.page.clone() {
            if let Some(kind) = self.prefs["defaultRules"].as_str().map(str::to_owned) {
                page.update(cx, |p, cx| p.set("rules", json!(kind), cx));
            }
            let focus = page.read(cx).title.focus_handle(cx);
            window.focus(&focus, cx);
        }
        Some(id)
    }

    /// A row was left on another one.
    pub fn dropped(&mut self, dragged: &Dragged, window: &mut Window, cx: &mut Context<Self>) {
        let Some((onto, mark)) = self.drop.take() else { return };
        cx.notify();
        if onto == dragged.id {
            return;
        }
        let id = dragged.id.clone();
        if dragged.page {
            if mark == Mark::Into {
                if self.notes.sections.iter().any(|s| s.id == onto && s.locked) {
                    return self.fail("Unlock that section before moving pages into it.", cx);
                }
                let done = self.rearrange(false, |notes| notes.move_page(&id, &onto, None, Some(0)), window, cx);
                if self.tell("Could not move the page", done, cx) == Some(true) {
                    self.say("Page moved", None, cx);
                }
                return;
            }
            let Some(section) = self.notes.sections.get(self.section) else { return };
            let Some(at) = section.pages.iter().position(|p| p.id == onto) else { return };
            let over = &section.pages[at];
            let after = if over.collapsed { (at + 1..section.pages.len()).find(|i| section.pages[*i].level <= over.level).unwrap_or(section.pages.len()) } else { at + 1 };
            let to = if mark == Mark::Before { at } else { after };
            let most = to.checked_sub(1).map_or(0, |i| section.pages[i].level + 1);
            let level = u64::from(self.drop_level.min(most));
            let section = section.id.clone();
            let done = self.rearrange(false, |notes| notes.move_page(&id, &section, Some(to), Some(level)), window, cx);
            self.tell("Could not move the page", done, cx);
        } else {
            let done = self.rearrange(
                false,
                |notes| {
                    if mark == Mark::Into {
                        let Some((notebook, ..)) = notes.place(&onto) else { return Ok(false) };
                        return notes.move_section(&id, notebook, Some(&onto), Some(0));
                    }
                    let Some((notebook, parent, at)) = notes.place(&onto) else { return Ok(false) };
                    notes.move_section(&id, notebook, parent.as_deref(), Some(if mark == Mark::Before { at } else { at + 1 }))
                },
                window,
                cx,
            );
            self.tell("Could not move the section", done, cx);
        }
    }

    /// A key while a row of the panes is the last thing clicked.
    pub fn pane_key(&mut self, key: &str, alt_shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (had, before) = (self.target.take(), self.dialogs.len());
        self.target = self.row.clone();
        let used = self.row_key(key, alt_shift, window, cx);
        if self.dialogs.len() == before {
            self.target = had;
        }
        used
    }

    fn row_key(&mut self, key: &str, alt_shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(aim) = self.aim() else { return false };
        let on_page = matches!(aim, Aim::Page(..));
        // The rows shown: what each is, its level and whether it is folded.
        let rows: Vec<(String, u8, Option<bool>)> = match aim {
            Aim::Page(s, _) => {
                let pages = &self.notes.sections[s].pages;
                listed(pages, self.sort).into_iter().map(|(i, level, parent)| (pages[i].id.clone(), level, parent.then_some(pages[i].collapsed))).collect()
            }
            Aim::Section(s) => {
                let notebook = self.notes.sections[s].notebook;
                self.notes.sections.iter().filter(|s| s.notebook == notebook && !s.hidden).map(|s| (s.id.clone(), s.depth, s.group)).collect()
            }
        };
        let id = self.target.clone().or_else(|| self.current.clone()).unwrap_or_default();
        let Some(i) = rows.iter().position(|r| r.0 == id) else { return false };
        if alt_shift {
            let down = match key {
                "down" => true,
                "up" => false,
                _ => return false,
            };
            if on_page && self.sort != Sort::Manual {
                self.say("Pages are sorted. Sort by None to move them.", None, cx);
                return true;
            }
            let section = self.notes.sections.get(self.section).map(|s| s.id.clone()).unwrap_or_default();
            let done = self.rearrange(
                false,
                |notes| {
                    if on_page {
                        return notes.beside(&id, down).map_or(Ok(false), |to| notes.move_page(&id, &section, Some(to), None));
                    }
                    let Some((notebook, parent, at)) = notes.place(&id) else { return Ok(false) };
                    let to = if down { Some(at + 2) } else { at.checked_sub(1) };
                    to.map_or(Ok(false), |to| notes.move_section(&id, notebook, parent.as_deref(), Some(to)))
                },
                window,
                cx,
            );
            self.tell("Could not move it", done, cx);
            return true;
        }
        let go = |this: &mut Self, to: usize, window: &mut Window, cx: &mut Context<Self>| {
            let Some((id, ..)) = rows.get(to) else { return };
            this.row = Some(id.clone());
            match this.notes.sections.iter().position(|s| s.id == *id) {
                Some(at) if this.notes.sections[at].group.is_none() => this.select(at, window, cx),
                Some(_) => {}
                None => this.open(id, window, cx),
            }
            cx.notify();
        };
        match (key, rows[i].2) {
            ("down", _) => go(self, i + 1, window, cx),
            ("up", _) => go(self, i.saturating_sub(1), window, cx),
            ("home", _) => go(self, 0, window, cx),
            ("end", _) => go(self, rows.len() - 1, window, cx),
            ("right", Some(true)) | ("left", Some(false)) => return self.organize(&Act::Fold, window, cx),
            ("right", Some(false)) => go(self, i + 1, window, cx),
            ("left", _) => {
                if let Some(up) = (0..i).rev().find(|k| rows[*k].1 < rows[i].1) {
                    go(self, up, window, cx);
                }
            }
            ("enter", fold) if !on_page && fold.is_some() => return self.organize(&Act::Fold, window, cx),
            ("enter", _) if !on_page => {
                if let Some(at) = self.notes.sections.iter().position(|s| s.id == id) {
                    self.choose(at, window, cx);
                }
            }
            ("enter", _) => {
                if let Some(page) = &self.page {
                    let focus = page.read(cx).title.focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }
            ("delete", _) => self.run(if on_page { Act::DeletePage } else { Act::DeleteSection(false) }, window, cx),
            ("f2", _) => self.run(Act::Rename, window, cx),
            _ => return false,
        }
        true
    }

    /// The colors a section or a notebook can have.
    fn hues(now: &str, act: fn(&'static str) -> Act, theme: &Theme) -> Vec<Item> {
        colors::SECTIONS.iter().map(|c| row(colors::label(c.id), "", act(c.id)).swatch(color(if theme.dark { c.dark } else { c.light })).checked(c.id == now).into()).collect()
    }

    pub fn notebook_items(&self, theme: &Theme) -> Vec<Item> {
        let (at, all) = (self.notebook(), self.notes.notebooks());
        let Some(book) = all.get(at) else { return Vec::new() };
        vec![
            row("Rename Notebook...", "penLine", Act::RenameNotebook).into(),
            row("Notebook Color", "palette", None).sub(Self::hues(&book.color, Act::NotebookColor, theme)).into(),
            row("Move Up", "up", Act::NotebookMove(false)).when(at > 0).into(),
            row("Move Down", "down", Act::NotebookMove(true)).when(at + 1 < all.len()).into(),
            row("Export Notebook Backup", "download", None).into(),
            Item::Line,
            row("Delete Notebook", "trash", Act::DeleteNotebook(false)).danger().into(),
        ]
    }

    /// The menu of a row of the panes.
    pub fn context_items(&self, theme: &Theme) -> Vec<Item> {
        match self.aim() {
            Some(Aim::Section(at)) => {
                let s = &self.notes.sections[at];
                if let Some(folded) = s.group {
                    return vec![
                        row("Rename", "penLine", Act::Rename).keys("F2").into(),
                        row(if folded { "Expand" } else { "Collapse" }, if folded { "expand" } else { "collapse" }, Act::Fold).into(),
                        Item::Line,
                        row("New Section", "newSection", Act::NewSectionIn(s.id.clone())).into(),
                        row("New Section Group", "sectionGroup", Act::NewGroup(Some(s.id.clone()))).into(),
                        row("Move or Copy...", "folderOpen", Act::MoveOrCopy).into(),
                        Item::Line,
                        row("Delete", "trash", Act::DeleteSection(false)).danger().into(),
                    ];
                }
                let mut items = vec![
                    row("Rename", "penLine", Act::Rename).keys("F2").into(),
                    row("Section Color", "palette", None).sub(Self::hues(&s.color, Act::ColorTo, theme)).into(),
                    row("Move or Copy...", "folderOpen", Act::MoveOrCopy).into(),
                    row("Copy Link to Section", "link", Act::CopyLink).into(),
                    row(if s.protected { "Password Protection..." } else { "Password Protect This Section..." }, "lock", Act::Password).into(),
                ];
                if s.protected && !s.locked {
                    items.push(row("Lock Section", "lock", Act::LockSection).into());
                }
                items.extend([
                    row("Export Section", "download", None).into(),
                    Item::Line,
                    row("New Section", "newSection", Act::NewSection).into(),
                    row("New Section Group", "sectionGroup", Act::NewGroup(None)).into(),
                    Item::Line,
                    row("Delete", "trash", Act::DeleteSection(false)).danger().keys("Delete").into(),
                ]);
                items
            }
            Some(Aim::Page(section, at)) => {
                let pages = &self.notes.sections[section].pages;
                let page = &pages[at];
                let parent = pages.get(at + 1).is_some_and(|p| p.level > page.level);
                vec![
                    row("New Page", "newPage", Act::NewPageBy(false)).into(),
                    row("New Subpage", "subpage", Act::NewPageBy(true)).into(),
                    Item::Line,
                    row("Rename", "penLine", Act::Rename).keys("F2").into(),
                    row("Make Subpage", "subpage", Act::Level(true)).keys("Ctrl+Alt+]").when(at > 0 && page.level < 2).into(),
                    row("Promote Subpage", "promote", Act::Level(false)).keys("Ctrl+Alt+[").when(page.level > 0).into(),
                    row(if page.collapsed { "Expand Subpages" } else { "Collapse Subpages" }, if page.collapsed { "expand" } else { "collapse" }, Act::Fold).when(parent).into(),
                    Item::Line,
                    row("Move or Copy...", "folderOpen", Act::MoveOrCopy).into(),
                    row("Duplicate Page", "copy", Act::Duplicate).into(),
                    row("Copy Link to Page", "link", Act::CopyLink).into(),
                    Item::Line,
                    row("Delete Page", "trash", Act::DeletePage).danger().keys("Delete").into(),
                ]
            }
            None => Vec::new(),
        }
    }
}
