//! What is asked and done about notebooks, sections and pages: the panels
//! over the app, the messages at its foot and their commands.

use std::io;
use std::time::{Duration, Instant};

use notes_core::colors;
use notes_core::notes::{Notes, Section};
use notes_core::parts::{fold, page_text};
use notes_core::rich::find_tag;
use notes_core::tags::{self, grouped, set_done, summary, GROUPS, SCOPES};
use serde_json::{json, Value};
use slint::{Timer, TimerMode};

use crate::{art, model, Answer, Choice, Item, Panel, Said, Shared, State};

/// A section that was opened locks again after this long without use.
const LOCK_AFTER: Duration = Duration::from_secs(600);

pub enum Kind {
    /// What to run if it is so.
    Confirm(String),
    /// A protected section, and what to run once it is open.
    Unlock(String, Option<String>),
    Password(String),
    /// What is moved, and where to.
    Move(String, Option<String>),
    Deleted,
    Tags,
    Versions,
    Read,
}

pub struct Asked {
    pub kind: Kind,
    pub panel: Panel,
    /// What was typed in it, while another is over it.
    typed: [String; 2],
    answers: Vec<Answer>,
}

pub enum Aim {
    Page(usize, usize),
    Section(usize),
}

fn answer(id: impl Into<String>, label: &str, main: bool, danger: bool) -> Answer {
    Answer { id: id.into().into(), label: label.into(), main, danger }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl State {
    /// A message that goes away by itself, with what undoes what it tells.
    pub fn say(&mut self, text: impl Into<String>, undo: Option<String>, bad: bool) {
        self.said += 1;
        let (id, long) = (self.said as i32, if undo.is_some() { 8 } else { 4 });
        let Some(ui) = self.ui() else { return };
        let mut all: Vec<Said> = slint::Model::iter(&ui.get_said()).collect();
        all.push(Said { id, text: text.into().into(), act: undo.unwrap_or_default().into(), bad });
        if all.len() > 3 {
            all.remove(0);
        }
        ui.set_said(model(all));
        let ui = self.ui.clone();
        Timer::single_shot(Duration::from_secs(long), move || {
            if let Some(ui) = ui.upgrade() {
                ui.invoke_unsaid(id);
            }
        });
    }

    pub fn aim(&self) -> Option<Aim> {
        let id = match &self.target {
            Some(id) => id.as_str(),
            None => self.page.as_ref()?.id(),
        };
        if let Some(at) = self.notes.sections.iter().position(|s| s.id == id) {
            return Some(Aim::Section(at));
        }
        self.notes.sections.iter().enumerate().find_map(|(i, s)| Some(Aim::Page(i, s.pages.iter().position(|p| p.id == id)?)))
    }

    fn aimed(&self) -> String {
        match self.aim() {
            Some(Aim::Page(s, p)) => self.notes.sections[s].pages[p].id.clone(),
            Some(Aim::Section(s)) => self.notes.sections[s].id.clone(),
            None => String::new(),
        }
    }

    pub fn name_of(&self, id: &str) -> String {
        let all = &self.notes.sections;
        let page = || all.iter().flat_map(|s| &s.pages).find(|p| p.id == id).map(|p| crate::titled(&p.title).to_string());
        all.iter().find(|s| s.id == id).map(|s| s.name.clone()).or_else(page).unwrap_or_default()
    }

    fn section_of(&self, id: &str) -> Option<&Section> {
        self.notes.sections.iter().find(|s| s.id == id)
    }

    /// Changes the library and shows what there is then. None if it could not
    /// be, which is told.
    pub fn rearrange<T>(&mut self, what: &str, change: impl FnOnce(&mut Notes) -> io::Result<T>) -> Option<T> {
        if !self.save() {
            self.say("What you wrote could not be saved, so nothing was changed.", None, true);
            return None;
        }
        let (section, notebook) = self.notes.sections.get(self.section).map_or((String::new(), 0), |s| (s.id.clone(), s.notebook));
        let done = change(&mut self.notes);
        let open = self.page.as_ref().map(|p| p.id().to_owned());
        let all = &self.notes.sections;
        let of_page = open.as_ref().and_then(|id| all.iter().position(|s| s.pages.iter().any(|p| p.id == *id)));
        let same = all.iter().position(|s| s.id == section && s.group.is_none());
        let next = of_page.or(same);
        let lost = next.is_none();
        let other = || all.iter().position(|s| s.notebook == notebook && s.group.is_none()).or_else(|| all.iter().position(|s| s.group.is_none())).unwrap_or(0);
        self.section = next.unwrap_or_else(other);
        if open.is_some() && of_page.is_none() {
            self.leave(i32::from(!lost));
        } else if lost && self.ui().is_some_and(|ui| ui.get_screen() == 1) {
            self.leave(0);
        }
        self.show_sections();
        self.show_pages();
        match done {
            Ok(value) => Some(value),
            Err(err) => {
                let why = if err.kind() == io::ErrorKind::PermissionDenied { "Unlock the protected section first.".into() } else { err.to_string() };
                self.say(format!("{what}: {why}"), None, true);
                None
            }
        }
    }

    fn told_deleted(&mut self, name: &str) {
        let undo = self.notes.deleted().into_iter().next().map(|d| format!("restore:{}", d.id));
        self.say(format!("{name} moved to Deleted Notes"), undo, false);
    }

    // ------------------------------------------------------------- panels

    pub fn ask(&mut self, kind: Kind, panel: Panel, answers: Vec<Answer>) {
        if let (Some(ui), Some(under)) = (self.ui(), self.asked.last_mut()) {
            under.typed = [ui.get_typed1().into(), ui.get_typed2().into()];
        }
        self.asked.push(Asked { kind, panel, typed: Default::default(), answers });
        self.show_asked(true);
    }

    fn confirm(&mut self, title: &str, message: String, ok: &str, danger: bool, run: String) {
        let panel = Panel { title: title.into(), message: message.into(), ..Default::default() };
        self.ask(Kind::Confirm(run), panel, vec![answer("close", "Cancel", false, false), answer("ok", ok, true, danger)]);
    }

    pub fn ask_password(&mut self, section: &str, then: Option<String>) {
        let message = format!("\"{}\" is password protected. Enter its password to see its pages.", self.name_of(section));
        let panel = Panel { title: "Protected Section".into(), message: message.into(), fields: model(vec!["Password".into()]), secret: true, ..Default::default() };
        self.ask(Kind::Unlock(section.into(), then), panel, vec![answer("close", "Cancel", false, false), answer("ok", "Unlock", true, false)]);
    }

    fn password_panel(&mut self, section: &str) {
        let Some(found) = self.section_of(section) else { return };
        if found.locked {
            return self.ask_password(section, Some("password".into()));
        }
        let (new, name) = (!found.protected, found.name.clone());
        let panel = Panel {
            title: if new { "Password Protection" } else { "Change Password" }.into(),
            message: if new { format!("Pages in \"{name}\" will be encrypted with this password. They lock again after 10 minutes without use, or with Lock All.") } else { format!("Change the password for \"{name}\", or remove it.") }.into(),
            fields: model(vec![if new { "Enter password" } else { "New password" }.into(), "Confirm password".into()]),
            hint: "Keep the password safe. If you forget it, nobody can recover these notes.".into(),
            secret: true,
            ..Default::default()
        };
        let mut answers = vec![answer("close", "Cancel", false, false)];
        if !new {
            answers = vec![answer("remove-password", "Remove", false, false)];
        }
        answers.push(answer("ok", if new { "Protect" } else { "Change Password" }, true, false));
        self.ask(Kind::Password(section.into()), panel, answers);
    }

    pub fn close_panel(&mut self) -> bool {
        if self.asked.pop().is_none() {
            return false;
        }
        if self.asked.is_empty() {
            self.target = None;
        }
        self.show_asked(true);
        true
    }

    /// Shows the panel on top. `new`: it is another than before.
    pub fn show_asked(&mut self, new: bool) {
        let Some(ui) = self.ui() else { return };
        if new {
            let typed = self.asked.last().map(|a| a.typed.clone()).unwrap_or_default();
            ui.set_typed1(typed[0].as_str().into());
            ui.set_typed2(typed[1].as_str().into());
        }
        let choices = self.choices(&ui.get_typed1());
        ui.set_choices(model(choices));
        ui.set_answers(model(self.asked.last().map(|a| a.answers.clone()).unwrap_or_default()));
        let panel: Vec<Panel> = self.asked.last().map(|a| a.panel.clone()).into_iter().collect();
        // Its boxes lose what is written in them if they are made again.
        if new {
            ui.set_panel(model(panel));
        } else if let Some(panel) = panel.into_iter().next() {
            slint::Model::set_row_data(&ui.get_panel(), 0, panel);
        }
    }

    fn wrong(&mut self, text: impl Into<String>) {
        if let Some(asked) = self.asked.last_mut() {
            asked.panel.error = text.into().into();
        }
        self.show_asked(false);
    }

    fn choices(&self, words: &str) -> Vec<Choice> {
        let row = || Choice { can: true, ..Default::default() };
        match self.asked.last().map(|a| &a.kind) {
            Some(Kind::Move(id, to)) => self.places(id, to.as_deref(), &fold(words)),
            Some(Kind::Deleted) => self
                .notes
                .deleted()
                .into_iter()
                .map(|d| {
                    let icon = match d.kind.as_str() {
                        "page" => "fileText",
                        "notebook" => "notebook",
                        _ => "folder",
                    };
                    Choice {
                        title: d.name.as_str().into(),
                        note: format!("{} · deleted {} · {} left", d.from, notes_core::dates::short(&d.at), plural(d.days, "day")).into(),
                        icon: art::command(icon, self.dark, false),
                        answers: model(vec![answer(format!("restore:{}", d.id), "Restore", false, false), answer(format!("ask-purge:{}", d.id), "Delete", false, true)]),
                        ..row()
                    }
                })
                .collect(),
            Some(Kind::Versions) => {
                let Some(id) = self.page.as_ref().map(|p| p.id().to_owned()) else { return Vec::new() };
                let versions = self.notes.versions(&id).into_iter();
                versions
                    .map(|(at, page)| {
                        let text = page_text(&page);
                        let short: String = if text.is_empty() { "(empty page)".into() } else { text.chars().take(140).collect() };
                        Choice {
                            title: notes_core::dates::when(&at).into(),
                            note: short.into(),
                            answers: model(vec![answer(format!("preview:{at}"), "Preview", false, false), answer(format!("ask-version:{at}"), "Restore", false, false)]),
                            ..row()
                        }
                    })
                    .collect()
            }
            Some(Kind::Tags) => {
                let o = self.list;
                let boxed = |id: &str, title: &str, value: &str| Choice { kind: 2, id: id.into(), title: title.into(), note: value.into(), ..row() };
                let mut all = vec![
                    boxed("menu:tagGroup", "Group tags by", GROUPS[o.group]),
                    boxed("menu:tagScope", "Search", SCOPES[o.scope]),
                    Choice { kind: 3, id: "only-open".into(), title: "Show only unchecked items".into(), tick: 1 + i32::from(o.open), ..row() },
                ];
                let groups = grouped(&self.tagged, o);
                if groups.is_empty() {
                    all.push(Choice { kind: 4, title: "No tagged notes found.".into(), ..Default::default() });
                }
                for (name, items) in groups {
                    all.push(Choice { kind: 1, title: format!("{name} ({})", items.len()).into(), ..Default::default() });
                    all.extend(items.into_iter().map(|i| {
                        let f = &self.tagged[i];
                        let icon = find_tag(&f.tag.tag).map_or_else(Default::default, |k| art::command(&format!("tag:{}", k.id), self.dark, false));
                        Choice {
                            id: format!("{i}").into(),
                            title: if f.tag.text.is_empty() { "(empty)".into() } else { f.tag.text.as_str().into() },
                            note: format!("{} · {}", f.title, f.section).into(),
                            icon,
                            tick: if f.check() { 1 + i32::from(f.tag.done) } else { 0 },
                            ..row()
                        }
                    }));
                }
                all
            }
            _ => Vec::new(),
        }
    }

    /// Where something can be moved to. A place is a section, or a notebook
    /// and a group of it.
    fn places(&self, id: &str, to: Option<&str>, words: &str) -> Vec<Choice> {
        let page = self.section_of(id).is_none();
        let has = |name: &str| fold(name).contains(words.trim());
        let row = |place: Option<String>, title: &str, depth: u8| Choice {
            on: place.is_some() && place.as_deref() == to,
            can: place.is_some(),
            id: place.map(|p| format!("to:{p}")).unwrap_or_default().into(),
            title: title.into(),
            indent: f32::from(depth) * 16.0,
            ..Default::default()
        };
        let mut all = Vec::new();
        for (n, book) in self.notes.notebooks().into_iter().enumerate() {
            let mut sub = Vec::new();
            let mut skip: Option<u8> = None;
            for s in self.notes.sections.iter().filter(|s| s.notebook == n) {
                if skip.is_some_and(|depth| s.depth > depth) {
                    continue;
                }
                skip = (s.id == id).then_some(s.depth);
                if skip.is_some() {
                    continue;
                }
                if s.group.is_some() && (page || has(&s.name)) {
                    sub.push(Choice { icon: art::command("sectionGroup", self.dark, page), ..row((!page).then(|| format!("{n}:{}", s.id)), &s.name, s.depth + 1) });
                } else if s.group.is_none() && page && !s.locked && (has(&s.name) || has(&book.name)) {
                    sub.push(Choice { swatch: art::color(colors::section(&s.color, self.dark)), ..row(Some(s.id.clone()), &s.name, s.depth + 1) });
                }
            }
            if if page { sub.iter().any(|s| s.can) } else { has(&book.name) || !sub.is_empty() } {
                all.push(Choice { icon: art::command("notebook", self.dark, page), ..row((!page).then(|| format!("{n}:")), &book.name, 0) });
                all.extend(sub);
            }
        }
        all
    }

    fn find_tags(&mut self) {
        self.save();
        let page = self.page.as_ref().map(|p| p.id().to_owned());
        let pages = tags::scope(&self.notes, self.list.scope, self.section, page.as_deref());
        let (root, ui, out) = (self.root.clone(), self.ui.clone(), self.reading.clone());
        std::thread::spawn(move || {
            let found = tags::find(root, pages);
            if let Ok(mut out) = out.lock() {
                *out = Some(found);
            }
            // The window may be gone.
            let _ = ui.upgrade_in_event_loop(|ui| ui.invoke_answer("tags-read".into()));
        });
    }

    fn unlock(&mut self, section: String, then: Option<String>, typed: &str) -> Option<String> {
        if typed.is_empty() {
            self.wrong("Enter the password.");
            return None;
        }
        match self.notes.unlock(&section, typed) {
            Ok(true) => {
                let target = self.target.clone();
                self.close_panel();
                self.target = target;
                if then.is_none() {
                    if let Some(at) = self.notes.sections.iter().position(|s| s.id == section) {
                        self.section = at;
                        self.leave(1);
                    }
                }
                return then;
            }
            Ok(false) => self.wrong("That password is not correct. Passwords are case-sensitive."),
            Err(err) => self.wrong(err.to_string()),
        }
        None
    }

    fn protect(&mut self, section: &str, first: &str, second: &str) -> bool {
        if first.chars().count() < 4 {
            self.wrong("Use at least 4 characters.");
            return false;
        }
        if first != second {
            self.wrong("The passwords don't match.");
            return false;
        }
        let new = self.section_of(section).is_some_and(|s| !s.protected);
        let name = self.name_of(section);
        if self.rearrange("Couldn't protect the section", |notes| notes.protect(section, first)).is_none() {
            return false;
        }
        self.close_panel();
        self.say(if new { format!("\"{name}\" is now password protected") } else { "Password changed".into() }, None, false);
        true
    }

    fn move_to(&mut self, id: &str, to: &str, copy: bool) {
        let name = self.name_of(id);
        let done = self.rearrange(&format!("Couldn't {} \"{name}\"", if copy { "copy" } else { "move" }), |notes| {
            Ok(match (to.split_once(':'), copy) {
                (None, true) => notes.copy_page(id, Some(to)).map(|_| true)?,
                (None, false) => notes.move_page(id, to, None, Some(0))?,
                (Some((notebook, group)), copy) => {
                    let notebook = notebook.parse().unwrap_or(0);
                    let group = Some(group).filter(|g| !g.is_empty());
                    if copy {
                        let copied = notes.copy_section(id, notebook)?;
                        group.is_none() || notes.move_section(&copied, notebook, group, None)?
                    } else {
                        notes.move_section(id, notebook, group, None)?
                    }
                }
            })
        });
        match done {
            Some(true) => {
                self.close_panel();
                if let Some(at) = self.notes.sections.iter().position(|s| !copy && s.id == id && s.group.is_none()) {
                    self.section = at;
                    self.show_sections();
                }
                self.say(format!("{} \"{name}\"", if copy { "Copied" } else { "Moved" }), None, false);
            }
            Some(false) => self.say("Can't move it there.", None, false),
            None => {}
        }
    }

    /// Locks a section, or all of them, and goes out of it.
    pub fn lock(&mut self, section: Option<&str>) {
        if !self.save() {
            return;
        }
        let done = match section {
            Some(id) => self.notes.lock(id),
            None => self.notes.lock_all(),
        };
        if let Err(err) = done {
            self.say(format!("Could not lock the section: {err}"), None, true);
        }
        self.tagged.clear();
        if self.notes.sections.get(self.section).is_some_and(|s| s.locked) {
            self.asked.clear();
            self.show_asked(true);
            self.leave(0);
        }
        if let Some(ui) = self.ui().filter(|ui| ui.get_view() > 0) {
            ui.set_hits(Default::default());
        }
        self.show_sections();
    }

    // -------------------------------------------------------------- menus

    fn hues(&self, now: &str, act: &str) -> Vec<Item> {
        let row = |c: &colors::Named| Item { id: format!("{act}:{}", c.id).into(), label: colors::label(c.id).into(), swatch: art::color(if self.dark { c.dark } else { c.light }), checked: c.id == now, can: true, ..Default::default() };
        colors::SECTIONS.iter().map(row).collect()
    }

    /// The rows of the menus about notebooks, sections and pages.
    pub fn context_items(&self, id: &str) -> Vec<Item> {
        let row = |id: &str, label: &str, icon: &str| Item { id: id.into(), label: label.into(), icon: art::command(icon, self.dark, false), can: true, more: id.starts_with("menu:"), ..Default::default() };
        let when = |can: bool, item: Item, icon: &str| Item { can, icon: art::command(icon, self.dark, !can), ..item };
        let danger = |label: &str, id: &str| Item { danger: true, ..row(id, label, "trash") };
        let line = || Item { kind: 1, ..Default::default() };
        let book = self.notes.notebooks().into_iter().nth(self.notebook());
        match id {
            "notebookColor" => return self.hues(&book.map(|b| b.color).unwrap_or_default(), "notebook-color"),
            "sectionColor" => return if let Some(Aim::Section(at)) = self.aim() { self.hues(&self.notes.sections[at].color, "section-color") } else { Vec::new() },
            "tagGroup" | "tagScope" => {
                let (names, now): (&[&str], _) = if id == "tagGroup" { (&GROUPS, self.list.group) } else { (&SCOPES, self.list.scope) };
                return names.iter().enumerate().map(|(i, n)| Item { id: format!("{id}:{i}").into(), label: (*n).into(), checked: i == now, can: true, ..Default::default() }).collect();
            }
            "context" => {}
            _ => return Vec::new(),
        }
        match self.aim() {
            Some(Aim::Section(at)) => {
                let s = &self.notes.sections[at];
                if let Some(folded) = s.group {
                    return vec![
                        row("rename-row", "Rename", "penLine"),
                        row("fold", if folded { "Expand" } else { "Collapse" }, if folded { "expand" } else { "collapse" }),
                        line(),
                        row("new-section-in", "New Section", "newSection"),
                        row("new-group-in", "New Section Group", "sectionGroup"),
                        row("move", "Move or Copy...", "folderOpen"),
                        line(),
                        danger("Delete", "ask-delete-section"),
                    ];
                }
                let mut all = vec![
                    row("rename-row", "Rename", "penLine"),
                    row("menu:sectionColor", "Section Color", "palette"),
                    row("move", "Move or Copy...", "folderOpen"),
                    row("copy-link", "Copy Link to Section", "link"),
                    row("password", if s.protected { "Password Protection..." } else { "Password Protect This Section..." }, "lock"),
                ];
                if s.protected && !s.locked {
                    all.push(row("lock-section", "Lock Section", "lock"));
                }
                all.extend([
                    when(false, row("export-section", "Export Section", ""), "download"),
                    line(),
                    row("new-section", "New Section", "newSection"),
                    row("new-group", "New Section Group", "sectionGroup"),
                    line(),
                    danger("Delete", "ask-delete-section"),
                ]);
                all
            }
            Some(Aim::Page(section, at)) => {
                let pages = &self.notes.sections[section].pages;
                let page = &pages[at];
                let parent = pages.get(at + 1).is_some_and(|p| p.level > page.level);
                vec![
                    row("new-page-by", "New Page", "newPage"),
                    row("new-subpage-by", "New Subpage", "subpage"),
                    line(),
                    row("rename-row", "Rename", "penLine"),
                    when(at > 0 && page.level < 2, row("deeper", "Make Subpage", ""), "subpage"),
                    when(page.level > 0, row("promote", "Promote Subpage", ""), "promote"),
                    when(parent, row("fold", if page.collapsed { "Expand Subpages" } else { "Collapse Subpages" }, ""), if page.collapsed { "expand" } else { "collapse" }),
                    line(),
                    row("move", "Move or Copy...", "folderOpen"),
                    row("duplicate", "Duplicate Page", "copy"),
                    row("copy-link", "Copy Link to Page", "link"),
                    line(),
                    danger("Delete Page", "delete-page"),
                ]
            }
            None => Vec::new(),
        }
    }

    pub fn notebook_items(&self) -> Vec<Item> {
        let (at, all) = (self.notebook(), self.notes.notebooks().len());
        let row = |id: &str, label: &str, icon: &str, can: bool| Item { id: id.into(), label: label.into(), icon: art::command(icon, self.dark, !can), can, more: id.starts_with("menu:"), ..Default::default() };
        vec![
            row("new-notebook", "Add Notebook", "plus", true),
            Item { kind: 1, ..Default::default() },
            row("rename", "Rename Notebook...", "penLine", all > 0),
            row("menu:notebookColor", "Notebook Color", "palette", all > 0),
            row("notebook-up", "Move Up", "up", at > 0),
            row("notebook-down", "Move Down", "down", at + 1 < all),
            row("export-notebook", "Export Notebook Backup", "download", false),
            Item { kind: 1, ..Default::default() },
            Item { danger: true, ..row("ask-delete-notebook", "Delete Notebook", "trash", all > 0) },
        ]
    }

    fn page_with(&mut self, title: &str, notes: Value) {
        let Some(id) = self.new_page(false) else { return };
        let done = self.notes.page(&id).and_then(|mut page| {
            page["title"] = title.into();
            page["outlines"] = notes;
            self.notes.save(&mut page)
        });
        self.told("Could not write the page", done);
        self.dirty = false;
        self.open(&id);
    }
}

/// The commands about all this, and the answers to what was asked. False if
/// it is not one of them.
pub fn command(state: &Shared, id: &str) -> bool {
    let mut s = state.borrow_mut();
    let Some(ui) = s.ui() else { return true };
    let (what, value) = id.split_once(':').unwrap_or((id, ""));
    let aimed = s.aimed();
    let notebook = s.notebook();
    let typed: (String, String) = (ui.get_typed1().into(), ui.get_typed2().into());
    // What goes on once this is done, with the state free again.
    let mut next: Option<String> = None;
    match what {
        "menu" => s.show_menu(value),
        "close" => _ = s.close_panel(),
        "ok" | "copy" if !s.asked.is_empty() => match s.asked.last().map(|a| &a.kind) {
            Some(Kind::Confirm(run)) => {
                let (run, target) = (run.clone(), s.target.clone());
                s.close_panel();
                s.target = target;
                next = Some(run);
            }
            Some(Kind::Unlock(section, then)) => {
                let (section, then) = (section.clone(), then.clone());
                next = s.unlock(section, then, &typed.0);
                lock_later(&mut s, state);
            }
            Some(Kind::Password(section)) => {
                let section = section.clone();
                if s.protect(&section, &typed.0, &typed.1) {
                    lock_later(&mut s, state);
                }
            }
            Some(Kind::Move(id, to)) => {
                let (id, to) = (id.clone(), to.clone());
                match to {
                    Some(to) => s.move_to(&id, &to, what == "copy"),
                    None => {
                        let text = if s.section_of(&id).is_some() { "Pick a notebook or section group." } else { "Pick a section." };
                        s.say(text, None, false);
                    }
                }
            }
            _ => {}
        },
        "to" => {
            if let Some(Asked { kind: Kind::Move(_, to), .. }) = s.asked.last_mut() {
                *to = Some(value.to_owned());
            }
            s.show_asked(false);
        }
        "password" => {
            let section = match s.aim() {
                Some(Aim::Section(_)) => aimed,
                _ => s.notes.sections.get(s.section).map(|s| s.id.clone()).unwrap_or_default(),
            };
            s.target = Some(section.clone());
            s.password_panel(&section);
            return true;
        }
        "remove-password" => {
            if let Some(Kind::Password(section)) = s.asked.last().map(|a| &a.kind) {
                let section = section.clone();
                let message = format!("\"{}\" will no longer be encrypted. Anyone who can use this device will be able to read it.", s.name_of(&section));
                s.confirm("Remove password?", message, "Remove", false, format!("unprotect:{section}"));
            }
        }
        "unprotect" => {
            if s.rearrange("Couldn't remove the password", |notes| notes.unprotect(value)).is_some() {
                s.close_panel();
                s.say("Password removed", None, false);
            }
        }
        "lock-section" => s.lock(Some(&aimed)),
        "lock-all" => {
            let some = s.notes.sections.iter().any(|s| s.protected && !s.locked);
            s.lock(None);
            s.say(if some { "All protected sections are locked" } else { "No protected sections are unlocked" }, None, false);
        }
        "rename-row" => {
            // From the page itself, its title is what is written.
            ui.set_naming(aimed.into());
        }
        "fold" => {
            let done = s.notes.fold(&aimed);
            s.told("Could not fold it", done);
            s.show_sections();
            s.show_pages();
        }
        "section-color" => {
            let done = s.notes.color_section(&aimed, value);
            s.told("Could not change the color", done);
            s.show_sections();
        }
        "notebook-color" => {
            let done = s.notes.color_notebook(notebook, value);
            s.told("Could not change the color", done);
            s.show_sections();
        }
        "notebook-up" | "notebook-down" => {
            let to = if what == "notebook-down" { notebook + 1 } else { notebook.saturating_sub(1) };
            s.rearrange("Could not move the notebook", |notes| notes.move_notebook(notebook, to));
        }
        "new-group" | "new-group-in" => {
            let within = (what == "new-group-in").then_some(aimed);
            let added = s.rearrange("Could not create it", |notes| {
                let id = notes.add_group(notebook)?;
                if within.is_some() {
                    notes.move_section(&id, notebook, within.as_deref(), None)?;
                }
                Ok(id)
            });
            if let Some(id) = added {
                if ui.get_screen() > 0 {
                    s.leave(0);
                }
                ui.set_naming(id.into());
            }
        }
        "new-section-in" => {
            if let Some(at) = s.rearrange("Could not create it", |notes| notes.add_section_in(&aimed)) {
                let id = s.notes.sections[at].id.clone();
                s.section = at;
                s.leave(0);
                ui.set_naming(id.into());
            }
        }
        "new-subpage" => _ = s.new_page(true),
        "new-page-by" | "new-subpage-by" => {
            let Some(Aim::Page(section, _)) = s.aim() else { return true };
            s.section = section;
            s.beside = Some(aimed);
            s.new_page(what == "new-subpage-by");
        }
        "deeper" | "promote" => {
            let done = s.notes.move_level(&aimed, what == "deeper");
            s.told("Could not move the page", done);
            s.show_pages();
        }
        "duplicate" => {
            let name = s.name_of(&aimed);
            if s.rearrange(&format!("Couldn't duplicate \"{name}\""), |notes| notes.copy_page(&aimed, None)).is_some() {
                s.show_pages();
            }
        }
        "move" => {
            let (section, name) = (s.section_of(&aimed), s.name_of(&aimed));
            let group = section.is_some_and(|s| s.group.is_some());
            let title = if section.is_some() { "Move or Copy Section" } else { "Move or Copy Page" };
            let panel = Panel { title: title.into(), message: format!("Pick where \"{name}\" should go.").into(), fields: model(vec!["".into()]), empty: "No locations match.".into(), ..Default::default() };
            let mut answers = vec![answer("close", "Cancel", false, false)];
            if !group {
                answers.push(answer("copy", "Copy", false, false));
            }
            answers.push(answer("ok", "Move", true, false));
            s.ask(Kind::Move(aimed, None), panel, answers);
        }
        "copy-link" => {
            let kind = if matches!(s.aim(), Some(Aim::Page(..))) { "page" } else { "section" };
            s.say("Link copied", None, false);
            s.target = None;
            drop(s);
            ui.invoke_copy_text(format!("#{kind}={aimed}").into());
            return true;
        }
        "delete-page" => {
            let name = s.name_of(&aimed);
            if s.rearrange("Could not delete the page", |notes| notes.delete_page(&aimed)).is_some() {
                s.told_deleted(&format!("Page \"{name}\""));
            }
        }
        "ask-delete-section" => {
            let (name, group) = (s.name_of(&aimed), s.section_of(&aimed).is_some_and(|s| s.group.is_some()));
            let message = format!("\"{name}\" and its pages will be moved to Deleted Notes. You can restore it from there for 60 days.");
            s.confirm(if group { "Delete section group?" } else { "Delete section?" }, message, "Delete", true, format!("delete-section:{aimed}"));
        }
        "delete-section" => {
            let name = s.name_of(value);
            if s.rearrange("Could not delete it", |notes| notes.delete_section(value)).is_some() {
                s.told_deleted(&format!("\"{name}\""));
            }
        }
        "ask-delete-notebook" => {
            if let Some(book) = s.notes.notebooks().into_iter().nth(notebook) {
                s.confirm("Delete notebook?", format!("\"{}\" will be moved to Deleted Notes. You can restore it from there for 60 days.", book.name), "Delete", true, "delete-notebook".into());
            }
        }
        "delete-notebook" => {
            let name = s.notes.notebooks().into_iter().nth(notebook).map(|b| b.name).unwrap_or_default();
            if s.rearrange("Could not delete the notebook", |notes| notes.delete_notebook(notebook)).is_some() {
                s.leave(0);
                s.told_deleted(&format!("\"{name}\""));
            }
        }
        "restore" => {
            let name = s.notes.deleted().into_iter().find(|d| d.id == value).map(|d| d.name).unwrap_or_default();
            if s.rearrange("Couldn't restore it", |notes| notes.restore(value)).is_some() {
                s.say(format!("Restored \"{name}\""), None, false);
            }
            s.show_asked(false);
        }
        "ask-purge" => {
            let name = s.notes.deleted().into_iter().find(|d| d.id == value).map(|d| d.name).unwrap_or_default();
            s.confirm("Delete permanently?", format!("\"{name}\" will be deleted for good. This can't be undone."), "Delete", true, format!("purge:{value}"));
        }
        "ask-empty" => {
            if !s.notes.deleted().is_empty() {
                s.confirm("Empty Deleted Notes?", "Everything in Deleted Notes will be deleted for good.".into(), "Empty", true, "purge:".into());
            }
        }
        "purge" => {
            let done = if value.is_empty() { s.notes.empty_trash() } else { s.notes.purge(value) };
            s.told("Could not delete it", done);
            s.show_asked(false);
        }
        "trash" => {
            if s.save() {
                let panel = Panel { title: "Deleted Notes".into(), empty: "Deleted Notes is empty. Deleted pages, sections and notebooks stay here for 60 days.".into(), ..Default::default() };
                s.ask(Kind::Deleted, panel, vec![answer("ask-empty", "Empty Deleted Notes", false, true), answer("close", "Close", true, false)]);
            }
        }
        "history" => {
            if s.save() {
                let panel = Panel {
                    title: "Page Versions".into(),
                    message: "Earlier versions of this page. Restoring keeps the current version as a version too.".into(),
                    empty: "No earlier versions yet. A version is kept each time you come back to edit a page after a while.".into(),
                    full: true,
                    ..Default::default()
                };
                s.ask(Kind::Versions, panel, Vec::new());
            }
        }
        "preview" | "ask-version" => {
            let Some(page) = s.page.as_ref().map(|p| p.id().to_owned()) else { return true };
            let when = notes_core::dates::when(value);
            if what == "ask-version" {
                s.confirm("Restore this version?", format!("The page will go back to how it was on {when}."), "Restore", false, format!("version:{value}"));
            } else if let Some((_, old)) = s.notes.versions(&page).into_iter().find(|v| v.0 == value) {
                let text = page_text(&old);
                let panel = Panel { title: format!("Version from {when}").into(), message: if text.is_empty() { "(empty page)".into() } else { text.into() }, ..Default::default() };
                s.ask(Kind::Read, panel, vec![answer("close", "Close", true, false)]);
            }
        }
        "version" => {
            let Some(page) = s.page.as_ref().map(|p| p.id().to_owned()) else { return true };
            if s.rearrange("Couldn't restore this version", |notes| notes.restore_version(&page, value)).is_some() {
                s.close_panel();
                s.open(&page);
                s.say("Version restored", None, false);
            }
        }
        "findTags" => {
            let panel = Panel { title: "Tags Summary".into(), full: true, ..Default::default() };
            s.ask(Kind::Tags, panel, vec![answer("find-again", "Refresh Results", false, false), answer("summary", "Create Summary Page", false, false)]);
            s.find_tags();
        }
        "find-again" => s.find_tags(),
        "tags-read" => {
            let found = s.reading.lock().ok().and_then(|mut f| f.take());
            if let Some(found) = found {
                s.tagged = found;
                if matches!(s.asked.last(), Some(Asked { kind: Kind::Tags, .. })) {
                    s.show_asked(false);
                }
            }
        }
        "only-open" => {
            s.list.open = !s.list.open;
            s.show_asked(false);
        }
        "tagGroup" => {
            s.list.group = value.parse::<usize>().unwrap_or(0).min(GROUPS.len() - 1);
            s.show_asked(false);
        }
        "tagScope" => {
            s.list.scope = value.parse::<usize>().unwrap_or(2).min(SCOPES.len() - 1);
            s.find_tags();
            s.show_asked(false);
        }
        "summary" => match summary(&s.tagged, s.list.open) {
            Some(notes) => {
                s.close_panel();
                s.page_with("Tags Summary", notes);
            }
            None => s.say("There are no tagged notes to summarize.", None, false),
        },
        _ if what.starts_with("tick-") => {
            let at = what[5..].parse::<usize>().unwrap_or(usize::MAX);
            let Some((page, done)) = s.tagged.get(at).map(|f| (f.page.clone(), !f.tag.done)) else { return true };
            if !s.save() {
                return true;
            }
            let ticked = s.notes.page(&page).and_then(|mut value| {
                let there = set_done(&mut value, &s.tagged[at].tag, done);
                if there {
                    s.notes.save(&mut value)?;
                }
                Ok(there)
            });
            match ticked {
                Ok(true) => {
                    s.tagged[at].tag.done = done;
                    if s.page.as_ref().is_some_and(|p| p.is(&page)) {
                        s.open(&page);
                    }
                }
                _ => s.say("That note has changed. Refresh Results and try again.", None, false),
            }
            s.show_asked(false);
        }
        _ if matches!(s.asked.last(), Some(Asked { kind: Kind::Tags, .. })) => {
            if let Some(page) = what.parse::<usize>().ok().and_then(|at| s.tagged.get(at)).map(|f| f.page.clone()) {
                s.close_panel();
                s.open(&page);
            }
        }
        _ => return false,
    }
    // What a menu was of is forgotten unless something is still being asked.
    if s.asked.is_empty() && what != "menu" && next.is_none() {
        s.target = None;
    }
    drop(s);
    if let Some(next) = next {
        command(state, &next);
    }
    true
}

/// Protected sections lock again some time after they were used last.
pub fn lock_later(s: &mut State, state: &Shared) {
    s.used = Instant::now();
    let again = state.clone();
    s.locking.start(TimerMode::Repeated, Duration::from_secs(20), move || {
        let Ok(mut s) = again.try_borrow_mut() else { return };
        if s.used.elapsed() >= LOCK_AFTER {
            s.locking.stop();
            s.lock(None);
        }
    });
}

/// The name written in a row.
pub fn named(state: &Shared, id: &str, name: &str) {
    // Leaving the box may come while something else is being done.
    let Ok(mut s) = state.try_borrow_mut() else { return };
    let Some(ui) = s.ui().filter(|ui| ui.get_naming() == id) else { return };
    ui.set_naming("".into());
    let name = name.trim();
    if s.section_of(id).is_some() {
        if !name.is_empty() {
            let done = s.notes.rename_section(id, name);
            s.told("Could not change the name", done);
        }
    } else {
        let done = s.notes.page(id).and_then(|mut page| {
            page["title"] = json!(name);
            s.notes.save(&mut page)
        });
        s.told("Could not change the name", done);
    }
    s.show_sections();
    s.show_pages();
}
