//! What is done to notebooks, sections and pages as a whole: moving, copying,
//! deleting, bringing back, earlier versions and passwords.

use std::collections::HashSet;
use std::io;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use crate::notes::{empty_page, new_id, now, read_json, text, write_json, Notes};
use crate::{assets, crypto};

const TRASH_DAYS: i64 = 60;
/// A page keeps how it was at most once in this many minutes.
const VERSION_MINUTES: i64 = 10;
const MOST_VERSIONS: usize = 20;
const DEEPEST: u64 = 2;

/// Something in Deleted Notes.
pub struct Deleted {
    pub id: String,
    /// "page", "section", "group" or "notebook".
    pub kind: String,
    pub name: String,
    /// What it is and where it was.
    pub from: String,
    pub at: String,
    /// Until it is deleted for good.
    pub days: usize,
    /// Of a protected section that is not open.
    pub locked: bool,
}

fn denied(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, what)
}

fn gone() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "it is not there any more")
}

fn age(iso: &str) -> Option<chrono::TimeDelta> {
    Some(Utc::now() - DateTime::parse_from_rfc3339(iso).ok()?.with_timezone(&Utc))
}

fn children(node: &mut Value) -> Option<&mut Vec<Value>> {
    let inner = if node["type"] == "group" { "children" } else { "pages" };
    node.get_mut(inner)?.as_array_mut()
}

/// Takes a section, a group or a page out of its list: it, its place and the
/// group or section it was in.
fn take(nodes: &mut Vec<Value>, id: &str, parent: Option<&str>) -> Option<(Value, usize, Option<String>)> {
    if let Some(at) = nodes.iter().position(|n| n["id"] == id) {
        return Some((nodes.remove(at), at, parent.map(Into::into)));
    }
    nodes.iter_mut().find_map(|node| {
        let own = text(node, "id").to_owned();
        take(children(node)?, id, Some(&own))
    })
}

fn level(page: &Value) -> u64 {
    page["level"].as_f64().unwrap_or_default().max(0.0) as u64
}

/// The first page is at the top and none is more than one deeper than the one
/// above.
fn level_out(pages: &mut [Value]) {
    let mut most = 0;
    for page in pages {
        let level = level(page).min(DEEPEST).min(most);
        page["level"] = json!(level);
        most = level + 1;
    }
}

/// Where a page and its subpages end.
fn end_of(pages: &[Value], at: usize) -> usize {
    let top = level(&pages[at]);
    (at + 1..pages.len()).find(|i| level(&pages[*i]) <= top).unwrap_or(pages.len())
}

/// Every section in a list, also those in groups.
fn sections<'a>(nodes: &'a Value, out: &mut Vec<&'a Value>) {
    for node in nodes.as_array().into_iter().flatten() {
        if node["type"] == "group" {
            sections(&node["children"], out);
        } else {
            out.push(node);
        }
    }
}

/// The pages of something deleted. Those of a locked section say only their ids.
fn deleted_pages(entry: &Value) -> Vec<String> {
    let of = |node: &Value| -> Vec<String> {
        let pages = node["pages"].as_array().into_iter().flatten().map(|p| text(p, "id").to_owned());
        let ids = node["pageIds"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(Into::into));
        let pages: Vec<String> = pages.collect();
        if pages.is_empty() { ids.collect() } else { pages }
    };
    if entry["kind"] == "page" {
        return of(entry);
    }
    let mut all = Vec::new();
    let one = json!([entry["node"]]);
    sections(if entry["kind"] == "notebook" { &entry["notebook"]["sections"] } else { &one }, &mut all);
    all.into_iter().flat_map(of).collect()
}

/// Decrypts the page list of something deleted from a protected section.
fn open_entry(entry: &mut Value, key: &crypto::Key) -> io::Result<()> {
    if entry["sealedPages"].is_string() {
        entry["pages"] = crypto::open_json(key, &entry["sealedPages"]).ok_or_else(|| denied("it can't be opened with this password"))?;
        // Left there, it would be read again with another key.
        if let Some(entry) = entry.as_object_mut() {
            entry.shift_remove("sealedPages");
        }
    }
    Ok(())
}

/// Encrypts the page lists of protected sections, which nobody may read.
pub fn seal_lists(value: &mut Value) -> io::Result<()> {
    if value["kind"] == "page" && value["lockedSection"].is_string() {
        if value["pages"].as_array().is_some_and(|p| !p.is_empty()) {
            if let Some(key) = crypto::key(text(value, "lockedSection")) {
                value["sealedPages"] = crypto::seal_json(&key, &value["pages"])?;
                (value["pages"], value["sectionName"]) = (json!([]), json!(""));
            }
        }
        return Ok(());
    }
    if value["locked"].is_object() {
        if let Some(key) = crypto::key(text(value, "id")) {
            value["sealed"] = crypto::seal_json(&key, &value["pages"])?;
            value["pageIds"] = value["pages"].as_array().into_iter().flatten().map(|p| p["id"].clone()).collect();
        }
        value["pages"] = json!([]);
        return Ok(());
    }
    match value {
        Value::Array(list) => list.iter_mut().try_for_each(seal_lists),
        Value::Object(map) => map.values_mut().filter(|v| v.is_array() || v.is_object()).try_for_each(seal_lists),
        _ => Ok(()),
    }
}

fn page_file(id: &str) -> String {
    format!("pages/{id}.json")
}

impl Notes {
    fn save_trash(&self) -> io::Result<()> {
        let mut trash = Value::Array(self.trash.clone());
        seal_lists(&mut trash)?;
        write_json(&self.files, "trash.json", &trash)
    }

    fn save_order(&self) -> io::Result<()> {
        let mut library = read_json(&self.files, "library.json")?.unwrap_or_else(|| json!({}));
        library["notebooks"] = self.notebooks.iter().map(|n| n["id"].clone()).collect();
        write_json(&self.files, "library.json", &library)
    }

    /// The notebook a section, a group or a page is in.
    fn home(&mut self, id: &str) -> Option<usize> {
        (0..self.notebooks.len()).find(|i| crate::notes::find(&mut self.notebooks[*i]["sections"], id).is_some())
    }

    fn node(&mut self, id: &str) -> Option<&mut Value> {
        let home = self.home(id)?;
        crate::notes::find(&mut self.notebooks[home]["sections"], id)
    }

    /// The section a page is in, and its place there.
    fn section_of(&mut self, page: &str) -> Option<(&mut Value, usize)> {
        let home = self.home(page)?;
        let mut all = Vec::new();
        sections(&self.notebooks[home]["sections"], &mut all);
        let (id, at) = all.iter().find_map(|s| Some((text(s, "id").to_owned(), s["pages"].as_array()?.iter().position(|p| p["id"] == page)?)))?;
        Some((self.node(&id)?, at))
    }

    /// Puts a section or a group in a notebook, or in a group of it.
    fn put(&mut self, notebook: usize, parent: Option<&str>, at: Option<usize>, node: Value) -> io::Result<()> {
        let list = match parent {
            Some(parent) => crate::notes::find(&mut self.notebooks[notebook]["sections"], parent).and_then(|g| g["children"].as_array_mut()),
            None => self.notebooks[notebook]["sections"].as_array_mut(),
        };
        let list = list.ok_or_else(gone)?;
        list.insert(at.unwrap_or(list.len()).min(list.len()), node);
        self.touch(notebook)
    }

    // ------------------------------------------------------------ notebooks

    pub fn color_notebook(&mut self, notebook: usize, color: &str) -> io::Result<()> {
        self.notebooks[notebook]["color"] = json!(color);
        self.touch(notebook)
    }

    pub fn move_notebook(&mut self, from: usize, to: usize) -> io::Result<()> {
        let notebook = self.notebooks.remove(from);
        self.notebooks.insert(to.min(self.notebooks.len()), notebook);
        self.index();
        self.save_order()
    }

    pub fn delete_notebook(&mut self, notebook: usize) -> io::Result<()> {
        let entry = json!({ "id": new_id('t'), "kind": "notebook", "deletedAt": now(), "notebook": self.notebooks[notebook], "index": notebook });
        // It is in Deleted Notes before it is out of the list.
        self.trash.insert(0, entry);
        self.save_trash()?;
        self.notebooks.remove(notebook);
        self.index();
        self.save_order()
    }

    // ------------------------------------------------------------- sections

    pub fn add_group(&mut self, notebook: usize) -> io::Result<String> {
        let id = new_id('g');
        self.put(notebook, None, None, json!({ "type": "group", "id": id, "name": "New Section Group", "collapsed": false, "children": [] }))?;
        Ok(id)
    }

    /// A new section in a group.
    pub fn add_section_in(&mut self, group: &str) -> io::Result<usize> {
        let notebook = self.home(group).ok_or_else(gone)?;
        let added = self.add_section(notebook)?;
        let id = self.sections[added].id.clone();
        self.move_section(&id, notebook, Some(group), None)?;
        Ok(self.sections.iter().position(|s| s.id == id).unwrap_or_default())
    }

    pub fn color_section(&mut self, id: &str, color: &str) -> io::Result<()> {
        self.set(id, "color", |_| json!(color))
    }

    /// Moves a section or a group. False if it can't go there.
    pub fn move_section(&mut self, id: &str, notebook: usize, parent: Option<&str>, at: Option<usize>) -> io::Result<bool> {
        let Some(home) = self.home(id) else { return Ok(false) };
        let inside = parent.is_some_and(|p| p == id || self.node(id).is_some_and(|n| n.get("children").is_some() && crate::notes::find(&mut n["children"], p).is_some()));
        if inside || notebook >= self.notebooks.len() {
            return Ok(false);
        }
        let Some(list) = self.notebooks[home]["sections"].as_array_mut() else { return Ok(false) };
        let Some((node, was, from)) = take(list, id, None) else { return Ok(false) };
        let same = home == notebook && from.as_deref() == parent;
        let at = at.map(|at| if same && was < at { at - 1 } else { at });
        self.put(notebook, parent, at, node)?;
        if home != notebook {
            self.touch(home)?;
        }
        Ok(true)
    }

    /// Copies a section with its pages and their files. Its id.
    pub fn copy_section(&mut self, id: &str, notebook: usize) -> io::Result<String> {
        let home = self.home(id).ok_or_else(gone)?;
        let mut copy = self.node(id).ok_or_else(gone)?.clone();
        let key = crypto::key(id);
        if copy["locked"].is_object() && key.is_none() {
            return Err(denied("the section is locked"));
        }
        let (new, now) = (new_id('s'), now());
        let keep = copy["locked"].is_object().then(|| new.clone());
        if let Some(key) = key.filter(|_| keep.is_some()) {
            crypto::keep(&new, key);
        }
        if home == notebook {
            copy["name"] = json!(format!("{} (copy)", text(&copy, "name")));
        }
        (copy["id"], copy["created"], copy["modified"]) = (json!(new), json!(now), json!(now));
        let mut made = Vec::new();
        let done = (|| {
            for meta in copy["pages"].as_array_mut().into_iter().flatten() {
                let mut page = self.page(text(meta, "id"))?;
                let fresh = new_id('p');
                (page["id"], meta["id"]) = (json!(fresh), json!(fresh));
                self.copied(&mut page, keep.as_deref(), &mut made)?;
                made.push(page_file(&fresh));
                self.write_page(&page, keep.as_deref())?;
            }
            Ok(())
        })();
        if let Err(err) = done {
            self.drop_files(&made);
            return Err(err);
        }
        self.put(notebook, None, None, copy)?;
        Ok(new)
    }

    pub fn delete_section(&mut self, id: &str) -> io::Result<()> {
        let home = self.home(id).ok_or_else(gone)?;
        let taken = self.notebooks[home]["sections"].as_array_mut().and_then(|l| take(l, id, None));
        let (node, at, parent) = taken.ok_or_else(gone)?;
        let kind = if node["type"] == "group" { "group" } else { "section" };
        self.trash.insert(0, json!({ "id": new_id('t'), "kind": kind, "deletedAt": now(), "notebookId": self.notebooks[home]["id"], "parentId": parent, "index": at, "node": node }));
        self.save_trash()?;
        self.touch(home)
    }

    // ---------------------------------------------------------------- pages

    /// Makes a page a subpage of the one above, or takes it out. False if it
    /// can't.
    pub fn move_level(&mut self, page: &str, deeper: bool) -> io::Result<bool> {
        let Some((section, at)) = self.section_of(page) else { return Ok(false) };
        let Some(pages) = section["pages"].as_array_mut() else { return Ok(false) };
        let was = level(&pages[at]);
        let most = if at == 0 { 0 } else { (level(&pages[at - 1]) + 1).min(DEEPEST) };
        let new = if deeper { (was + 1).min(most) } else { was.saturating_sub(1).min(most) };
        if new == was {
            return Ok(false);
        }
        let end = end_of(pages, at);
        for page in &mut pages[at..end] {
            page["level"] = json!((level(page) + new).saturating_sub(was).min(DEEPEST));
        }
        level_out(pages);
        let home = self.home(page).ok_or_else(gone)?;
        self.touch(home)?;
        Ok(true)
    }

    /// Moves a page with its subpages to a place of a section.
    pub fn move_page(&mut self, page: &str, section: &str, at: Option<usize>, to_level: Option<u64>) -> io::Result<bool> {
        let target = self.node(section).ok_or_else(gone)?;
        let sealed = target["locked"].is_object();
        if target["type"] == "group" || (sealed && crypto::key(section).is_none()) {
            return Ok(false);
        }
        let home = self.home(page).ok_or_else(gone)?;
        let (from, start) = self.section_of(page).ok_or_else(gone)?;
        let (source, was_sealed) = (text(from, "id").to_owned(), from["locked"].is_object());
        let Some(pages) = from["pages"].as_array_mut() else { return Ok(false) };
        let end = end_of(pages, start);
        let mut moving: Vec<Value> = pages.drain(start..end).collect();
        if let (Some(new), Some(was)) = (to_level, moving.first().map(level)) {
            moving.iter_mut().for_each(|page| page["level"] = json!((level(page) + new).saturating_sub(was).min(DEEPEST)));
        }
        level_out(pages);
        let count = moving.len();
        let moved = moving.clone();
        let to = self.node(section).and_then(|s| s["pages"].as_array_mut()).ok_or_else(gone)?;
        let at = at.map_or(to.len(), |at| if source == section && at > start { at - (at - start).min(count) } else { at }).min(to.len());
        to.splice(at..at, moving);
        level_out(to);
        let arrived = self.home(section).ok_or_else(gone)?;
        // First where it goes: it may be in two places for a moment, never in none.
        self.touch(arrived)?;
        if home != arrived {
            self.touch(home)?;
        }
        if source != section && (sealed || was_sealed) {
            for id in moved.iter().map(|m| text(m, "id")) {
                let mut page = self.page(id)?;
                self.rekey(&mut page, sealed.then_some(section), crypto::key(&source))?;
            }
        }
        Ok(true)
    }

    /// Copies a page after itself, or at the end of another section. Its id.
    pub fn copy_page(&mut self, page: &str, section: Option<&str>) -> io::Result<String> {
        let mut copy = self.page(page)?;
        let (from, at) = self.section_of(page).ok_or_else(gone)?;
        let source = text(from, "id").to_owned();
        let pages = from["pages"].as_array().ok_or_else(gone)?;
        let (level, end) = (level(&pages[at]), end_of(pages, at));
        let same = section.is_none_or(|s| s == source);
        let section = section.unwrap_or(&source);
        let target = self.node(section).ok_or_else(gone)?;
        let sealed = target["locked"].is_object();
        if target["type"] == "group" || (sealed && crypto::key(section).is_none()) {
            return Err(denied("the section is locked"));
        }
        let (id, now) = (new_id('p'), now());
        if same && !text(&copy, "title").is_empty() {
            copy["title"] = json!(format!("{} (copy)", text(&copy, "title")));
        }
        (copy["id"], copy["modified"]) = (json!(id), json!(now));
        let mut made = Vec::new();
        let done = self.copied(&mut copy, sealed.then_some(section), &mut made).and_then(|()| self.write_page(&copy, sealed.then_some(section)));
        if let Err(err) = done {
            self.drop_files(&made);
            return Err(err);
        }
        let meta = json!({ "id": id, "title": copy["title"], "level": if same { level } else { 0 }, "created": copy["created"], "modified": now });
        let list = self.node(section).and_then(|s| s["pages"].as_array_mut()).ok_or_else(gone)?;
        list.insert(if same { end } else { list.len() }, meta);
        level_out(list);
        let home = self.home(section).ok_or_else(gone)?;
        self.touch(home)?;
        Ok(id)
    }

    /// Deletes a page. If its subpages are folded they go with it.
    pub fn delete_page(&mut self, page: &str) -> io::Result<()> {
        let home = self.home(page).ok_or_else(gone)?;
        let notebook = self.notebooks[home]["id"].clone();
        let (section, at) = self.section_of(page).ok_or_else(gone)?;
        let (id, name, locked) = (section["id"].clone(), section["name"].clone(), section["locked"].is_object());
        let pages = section["pages"].as_array_mut().ok_or_else(gone)?;
        let end = if pages[at]["collapsed"] == true { end_of(pages, at) } else { at + 1 };
        let removed: Vec<Value> = pages.drain(at..end).collect();
        level_out(pages);
        let mut entry = json!({ "id": new_id('t'), "kind": "page", "deletedAt": now(), "notebookId": notebook, "sectionId": id, "sectionName": name, "index": at, "pages": removed });
        if locked {
            entry["pageIds"] = removed.iter().map(|p| p["id"].clone()).collect();
            entry["lockedSection"] = id;
        }
        self.trash.insert(0, entry);
        self.save_trash()?;
        self.touch(home)
    }

    /// A new page beside another one: after it and its subpages, or the first
    /// of these. At the end if that page is not in the section.
    pub fn add_page_by(&mut self, section: usize, page: Option<&str>, sub: bool) -> io::Result<String> {
        let id = self.sections[section].id.clone();
        let added = self.add_page(section)?;
        let Some(page) = page else { return Ok(added) };
        let list = self.node(&id).and_then(|s| s["pages"].as_array_mut()).ok_or_else(gone)?;
        let Some(at) = list.iter().position(|p| p["id"] == page) else { return Ok(added) };
        let mut meta = list.pop().ok_or_else(gone)?;
        meta["level"] = json!(if sub { (level(&list[at]) + 1).min(DEEPEST) } else { level(&list[at]) });
        list.insert(if sub { at + 1 } else { end_of(list, at) }, meta);
        level_out(list);
        let home = self.home(&id).ok_or_else(gone)?;
        self.touch(home)?;
        Ok(added)
    }

    /// Where a page would go, moved up or down past the one beside it.
    pub fn beside(&mut self, page: &str, down: bool) -> Option<usize> {
        let (section, at) = self.section_of(page)?;
        let pages = section["pages"].as_array()?;
        if down {
            let end = end_of(pages, at);
            return (end < pages.len()).then(|| end_of(pages, end));
        }
        let own = level(&pages[at]);
        (0..at).rev().find(|i| level(&pages[*i]) <= own)
    }

    /// The notebook, the group and the place a section is in.
    pub fn place(&mut self, id: &str) -> Option<(usize, Option<String>, usize)> {
        fn look(nodes: &Value, id: &str, parent: Option<&str>) -> Option<(Option<String>, usize)> {
            let list = nodes.as_array()?;
            if let Some(at) = list.iter().position(|n| n["id"] == id) {
                return Some((parent.map(Into::into), at));
            }
            list.iter().find_map(|n| look(&n["children"], id, n["id"].as_str()))
        }
        let home = self.home(id)?;
        let (parent, at) = look(&self.notebooks[home]["sections"], id, None)?;
        Some((home, parent, at))
    }

    // ---------------------------------------------------------------- trash

    pub fn deleted(&self) -> Vec<Deleted> {
        let pages = |n: usize| if n == 1 { "1 page".to_owned() } else { format!("{n} pages") };
        let one = |t: &Value| {
            let locked = t["lockedSection"].as_str().is_some_and(|s| crypto::key(s).is_none());
            let (name, from) = match text(t, "kind") {
                "notebook" => (text(&t["notebook"], "name").to_owned(), "Notebook".into()),
                "group" => (text(&t["node"], "name").to_owned(), "Section group".into()),
                "section" => (text(&t["node"], "name").to_owned(), format!("Section with {}", pages(t["node"]["pages"].as_array().map_or(0, Vec::len)))),
                _ => {
                    let title = text(&t["pages"][0], "title").trim();
                    let name = if locked { "Page in a protected section" } else if title.is_empty() { "Untitled Page" } else { title };
                    let more = match t["pages"].as_array().map_or(0, Vec::len) {
                        0 | 1 => String::new(),
                        2 => " and 1 subpage".into(),
                        n => format!(" and {} subpages", n - 1),
                    };
                    let section = text(t, "sectionName");
                    (name.to_owned(), format!("Page{more} from {}", if section.is_empty() { "a section" } else { section }))
                }
            };
            let days = age(text(t, "deletedAt")).map_or(0, |a| a.num_days());
            Deleted { id: text(t, "id").into(), kind: text(t, "kind").into(), name, from, at: text(t, "deletedAt").into(), days: (TRASH_DAYS - days).clamp(0, TRASH_DAYS) as usize, locked }
        };
        self.trash.iter().map(one).collect()
    }

    /// Brings something back. The page or the section to show, if there is one.
    pub fn restore(&mut self, id: &str) -> io::Result<Option<String>> {
        let at = self.trash.iter().position(|t| t["id"] == id).ok_or_else(gone)?;
        let mut entry = self.trash[at].clone();
        let place = entry["index"].as_u64().unwrap_or_default() as usize;
        if let Some(section) = entry["lockedSection"].as_str().map(str::to_owned) {
            let key = crypto::key(&section).ok_or_else(|| denied("unlock its section first"))?;
            open_entry(&mut entry, &key)?;
        }
        let mut show = None;
        match text(&entry, "kind") {
            "notebook" => {
                let notebook = entry["notebook"].take();
                if !self.notebooks.iter().any(|n| n["id"] == notebook["id"]) {
                    let place = place.min(self.notebooks.len());
                    self.notebooks.insert(place, notebook);
                    self.touch(place)?;
                    self.save_order()?;
                }
            }
            "page" => {
                let mut section = text(&entry, "sectionId").to_owned();
                if self.node(&section).is_none() {
                    let notebook = self.notebooks.iter().position(|n| n["id"] == entry["notebookId"]).unwrap_or(0);
                    let first = self.sections.iter().find(|s| s.notebook == notebook && s.group.is_none()).map(|s| s.id.clone());
                    section = match first {
                        Some(first) => first,
                        None => {
                            let added = self.add_section(notebook)?;
                            self.sections[added].id.clone()
                        }
                    };
                }
                let target = self.node(&section).ok_or_else(gone)?;
                let sealed = target["locked"].is_object();
                if sealed && crypto::key(&section).is_none() {
                    return Err(denied("unlock its section first"));
                }
                let pages = target["pages"].as_array_mut().ok_or_else(gone)?;
                let back: Vec<Value> = entry["pages"].as_array().into_iter().flatten().filter(|p| !pages.iter().any(|q| q["id"] == p["id"])).cloned().collect();
                show = entry["pages"][0]["id"].as_str().map(Into::into);
                let place = place.min(pages.len());
                let ids: Vec<String> = back.iter().map(|p| text(p, "id").into()).collect();
                pages.splice(place..place, back);
                level_out(pages);
                let was = entry["lockedSection"].as_str();
                if was != sealed.then_some(section.as_str()) {
                    let old = was.and_then(crypto::key);
                    for id in &ids {
                        let mut page = self.page(id)?;
                        self.rekey(&mut page, sealed.then_some(&section), old)?;
                    }
                }
                let home = self.home(&section).ok_or_else(gone)?;
                self.touch(home)?;
            }
            _ => {
                let node = entry["node"].take();
                let own = text(&node, "id").to_owned();
                if self.node(&own).is_none() {
                    let notebook = self.notebooks.iter().position(|n| n["id"] == entry["notebookId"]).unwrap_or(0);
                    let parent = entry["parentId"].as_str().filter(|p| self.node(p).is_some()).map(str::to_owned);
                    let notebook = parent.as_ref().and_then(|p| self.home(p)).unwrap_or(notebook);
                    self.put(notebook, parent.as_deref(), Some(place), node)?;
                }
                show = Some(own);
            }
        }
        self.trash.remove(at);
        self.save_trash()?;
        Ok(show)
    }

    /// Deletes something for good, with its files.
    pub fn purge(&mut self, id: &str) -> io::Result<()> {
        let at = self.trash.iter().position(|t| t["id"] == id).ok_or_else(gone)?;
        let entry = self.trash[at].clone();
        for page in deleted_pages(&entry) {
            // One that is back somewhere stays.
            if self.home(&page).is_some() {
                continue;
            }
            for folder in ["pages", "versions", "published"] {
                self.files.remove(&format!("{folder}/{page}.json"))?;
            }
        }
        if entry["kind"] == "notebook" {
            let id = text(&entry["notebook"], "id");
            if !self.notebooks.iter().any(|n| n["id"] == id) {
                self.files.remove(&format!("notebooks/{id}.json"))?;
            }
        }
        self.trash.remove(at);
        self.save_trash()
    }

    pub fn empty_trash(&mut self) -> io::Result<()> {
        while let Some(id) = self.trash.first().map(|t| text(t, "id").to_owned()) {
            self.purge(&id)?;
        }
        Ok(())
    }

    /// Deletes for good what has been deleted for long.
    pub fn purge_old(&mut self) -> io::Result<()> {
        let old: Vec<String> = self.trash.iter().filter(|t| age(text(t, "deletedAt")).is_some_and(|a| a.num_days() >= TRASH_DAYS)).map(|t| text(t, "id").into()).collect();
        old.iter().try_for_each(|id| self.purge(id))
    }

    // ------------------------------------------------------------- versions

    /// When each version of a page is from, the newest first.
    pub fn versions(&self, page: &str) -> Vec<(String, Value)> {
        let list = read_json(&self.files, &format!("versions/{page}.json")).ok().flatten().unwrap_or_default();
        list.as_array().into_iter().flatten().map(|v| (text(v, "at").into(), v["page"].clone())).collect()
    }

    fn add_version(&self, page: &str, was: Value) -> io::Result<()> {
        let path = format!("versions/{page}.json");
        // A damaged list is not worth keeping a page from being saved.
        let mut list = read_json(&self.files, &path).ok().flatten().and_then(|v| if let Value::Array(l) = v { Some(l) } else { None }).unwrap_or_default();
        list.insert(0, json!({ "at": now(), "page": was }));
        list.truncate(MOST_VERSIONS);
        write_json(&self.files, &path, &Value::Array(list))
    }

    /// Keeps how a page was before it began to be changed.
    pub(crate) fn keep_version(&mut self, page: &Value) -> io::Result<()> {
        let id = text(page, "id").to_owned();
        let recent = self.kept.as_ref().is_some_and(|(kept, at)| *kept == id && at.elapsed().as_secs() < VERSION_MINUTES as u64 * 60);
        if recent || self.protection(&id).is_some() {
            return Ok(());
        }
        self.kept = Some((id.clone(), std::time::Instant::now()));
        let Some(was) = read_json(&self.files, &page_file(&id))? else { return Ok(()) };
        let newest = self.versions(&id).into_iter().next();
        let due = newest.as_ref().is_none_or(|(at, kept)| age(at).is_none_or(|a| a.num_minutes() >= VERSION_MINUTES) && kept["modified"] != was["modified"]);
        if due && was["sealed"].is_null() {
            self.add_version(&id, was)?;
        }
        Ok(())
    }

    pub fn restore_version(&mut self, page: &str, at: &str) -> io::Result<()> {
        let (_, mut old) = self.versions(page).into_iter().find(|(when, _)| when == at).ok_or_else(gone)?;
        let now = self.page(page)?;
        self.add_version(page, now.clone())?;
        old["id"] = json!(page);
        // A link to read it goes on being of the page.
        for (key, value) in now.as_object().into_iter().flatten() {
            if old.get(key).is_none() {
                old[key] = value.clone();
            }
        }
        self.save(&mut old)
    }

    // ------------------------------------------------------------ passwords

    /// The protected section a page is of, also when it was deleted.
    pub fn protection(&self, page: &str) -> Option<String> {
        let names = |s: &Value| {
            let in_list = s["pages"].as_array().is_some_and(|l| l.iter().any(|p| p["id"] == page));
            in_list || s["pageIds"].as_array().is_some_and(|l| l.iter().any(|p| p == page))
        };
        let mut all = Vec::new();
        self.notebooks.iter().for_each(|n| sections(&n["sections"], &mut all));
        if let Some(live) = all.iter().find(|s| s["pages"].as_array().is_some_and(|l| l.iter().any(|p| p["id"] == page))) {
            return live["locked"].is_object().then(|| text(live, "id").into());
        }
        if let Some(locked) = all.iter().find(|s| s["locked"].is_object() && names(s)) {
            return Some(text(locked, "id").into());
        }
        for entry in &self.trash {
            if let Some(section) = entry["lockedSection"].as_str().filter(|_| names(entry)) {
                return Some(section.into());
            }
            let one = json!([entry["node"]]);
            let mut all = Vec::new();
            sections(&entry["notebook"]["sections"], &mut all);
            sections(&one, &mut all);
            if let Some(found) = all.iter().find(|s| s["locked"].is_object() && names(s)) {
                return Some(text(found, "id").into());
            }
        }
        None
    }

    /// Writes a page, encrypted if its section is protected.
    pub(crate) fn write_page(&self, page: &Value, section: Option<&str>) -> io::Result<()> {
        let id = text(page, "id");
        let Some(section) = section else { return write_json(&self.files, &page_file(id), page) };
        // Nothing of a protected section is ever written as it is.
        let key = crypto::key(section).ok_or_else(|| denied("the section is locked"))?;
        write_json(&self.files, &page_file(id), &json!({ "id": id, "sealed": crypto::seal_json(&key, page)? }))
    }

    /// Gives a page its own copies of its files, for a section. Adds to `made`
    /// the files written.
    fn own_files(&self, page: &mut Value, section: Option<&str>, old: Option<crypto::Key>, made: &mut Vec<String>) -> io::Result<Vec<String>> {
        let mut left = Vec::new();
        let root = self.files.root();
        let mut known: Vec<(String, String)> = Vec::new();
        for outline in page["outlines"].as_array_mut().into_iter().flatten() {
            let mut html = text(outline, "html").to_owned();
            let ids: HashSet<String> = html.split("data-asset=\"").skip(1).filter_map(|rest| Some(rest.split_once('"')?.0.to_owned())).collect();
            for id in ids {
                let new = if let Some((_, new)) = known.iter().find(|(was, _)| *was == id) {
                    new.clone()
                } else {
                    // One that isn't there was broken before.
                    let Some(bytes) = assets::bytes_with(root, &id, old)? else { continue };
                    let new = assets::write(root, &assets::extension_of(&id), section, &bytes)?;
                    made.push(format!("assets/{new}"));
                    left.push(format!("assets/{id}"));
                    known.push((id.clone(), new.clone()));
                    new
                };
                html = html.replace(&format!("data-asset=\"{id}\""), &format!("data-asset=\"{new}\""));
            }
            outline["html"] = json!(html);
        }
        Ok(left)
    }

    fn copied(&self, page: &mut Value, section: Option<&str>, made: &mut Vec<String>) -> io::Result<()> {
        // The link to read it is of the page that was shared.
        if let Some(page) = page.as_object_mut() {
            page.shift_remove("published");
        }
        self.own_files(page, section, None, made).map(drop)
    }

    fn drop_files(&self, files: &[String]) {
        for file in files {
            let _ = self.files.remove(file);
        }
    }

    /// Writes a page again for the section it is in now, with its files.
    fn rekey(&mut self, page: &mut Value, section: Option<&str>, old: Option<crypto::Key>) -> io::Result<()> {
        let id = text(page, "id").to_owned();
        let mut made = Vec::new();
        let done = self.own_files(page, section, old, &mut made);
        if section.is_some() {
            if let Some(page) = page.as_object_mut() {
                page.shift_remove("published");
            }
        }
        let left = match done.and_then(|left| self.write_page(page, section).map(|()| left)) {
            Ok(left) => left,
            Err(err) => {
                self.drop_files(&made);
                return Err(err);
            }
        };
        if section.is_some() {
            self.files.remove(&format!("versions/{id}.json"))?;
            self.files.remove(&format!("published/{id}.json"))?;
        }
        self.drop_files(&left);
        Ok(())
    }

    /// Opens a protected section. False if the password is not right.
    pub fn unlock(&mut self, id: &str, password: &str) -> io::Result<bool> {
        let home = self.home(id).ok_or_else(gone)?;
        let node = self.node(id).ok_or_else(gone)?;
        let Some(key) = crypto::unlock(&node["locked"], password) else { return Ok(false) };
        if node["sealed"].is_string() {
            let pages = crypto::open_json(&key, &node["sealed"]).filter(Value::is_array);
            node["pages"] = pages.ok_or_else(|| io::Error::other("This section's page list is damaged and can't be opened."))?;
        }
        crypto::keep(id, key);
        let _ = home;
        self.index();
        Ok(true)
    }

    /// Locks a section again. What was written has to be saved before.
    pub fn lock(&mut self, id: &str) -> io::Result<()> {
        let Some(home) = self.home(id).filter(|_| crypto::key(id).is_some()) else { return Ok(()) };
        // The list as it is goes to the disk while it can be encrypted.
        self.touch(home)?;
        let mut node = self.node(id).ok_or_else(gone)?.clone();
        seal_lists(&mut node)?;
        *self.node(id).ok_or_else(gone)? = node;
        let mut trash = Value::Array(std::mem::take(&mut self.trash));
        for entry in trash.as_array_mut().into_iter().flatten().filter(|t| t["lockedSection"] == id) {
            seal_lists(entry)?;
        }
        if let Value::Array(trash) = trash {
            self.trash = trash;
        }
        crypto::forget(id);
        self.index();
        Ok(())
    }

    pub fn lock_all(&mut self) -> io::Result<()> {
        let open: Vec<String> = self.sections.iter().filter(|s| s.protected && !s.locked).map(|s| s.id.clone()).collect();
        open.iter().try_for_each(|id| self.lock(id))
    }

    /// The pages of a section, live and deleted, as they are.
    fn all_pages(&mut self, id: &str) -> io::Result<Vec<Value>> {
        let live = self.node(id).ok_or_else(gone)?["pages"].as_array().into_iter().flatten().map(|p| text(p, "id").to_owned()).collect::<Vec<_>>();
        let deleted = self.trash.iter().filter(|t| t["lockedSection"] == id).flat_map(deleted_pages).collect::<Vec<_>>();
        live.iter().chain(&deleted).map(|p| self.page(p)).collect()
    }

    /// Gives a section a password, or another one. Everything in it is
    /// encrypted, or nothing if something fails.
    pub fn protect(&mut self, id: &str, password: &str) -> io::Result<()> {
        let home = self.home(id).ok_or_else(gone)?;
        let old = crypto::key(id);
        let was = self.node(id).ok_or_else(gone)?["locked"].clone();
        if was.is_object() && old.is_none() {
            return Err(denied("the section is locked"));
        }
        let pages = self.all_pages(id)?;
        for entry in self.trash.iter_mut().filter(|t| t["lockedSection"] == id && t["sealedPages"].is_string()) {
            if let Some(key) = old {
                open_entry(entry, &key)?;
            }
        }
        let (lock, key) = crypto::lock(password)?;
        // The files first: until the pages name them nothing has changed.
        crypto::keep(id, key);
        let (mut made, mut left, mut new) = (Vec::new(), Vec::new(), pages.clone());
        let mut done = new.iter_mut().try_for_each(|page| {
            if let Some(page) = page.as_object_mut() {
                page.shift_remove("published");
            }
            left.extend(self.own_files(page, Some(id), old, &mut made)?);
            Ok(())
        });
        if done.is_ok() {
            // A section that says it is protected may have pages that are not
            // yet, but not the other way round: those could not be opened.
            self.node(id).ok_or_else(gone)?["locked"] = lock;
            done = self.touch(home).and_then(|()| new.iter().try_for_each(|page| self.write_page(page, Some(id)))).and_then(|()| self.save_trash());
        }
        if let Err(err) = done {
            match old {
                Some(old) => crypto::keep(id, old),
                None => crypto::forget(id),
            }
            if let Some(node) = self.node(id).and_then(Value::as_object_mut) {
                if was.is_object() {
                    node.insert("locked".into(), was);
                } else {
                    node.shift_remove("locked");
                }
            }
            let section = old.is_some().then_some(id);
            for page in &pages {
                let _ = self.write_page(page, section);
            }
            let _ = self.touch(home);
            self.drop_files(&made);
            return Err(err);
        }
        for page in new.iter().map(|p| text(p, "id")) {
            let _ = self.files.remove(&format!("versions/{page}.json"));
            let _ = self.files.remove(&format!("published/{page}.json"));
        }
        self.drop_files(&left);
        Ok(())
    }

    /// Takes away the password of a section that is open.
    pub fn unprotect(&mut self, id: &str) -> io::Result<()> {
        let home = self.home(id).ok_or_else(gone)?;
        let key = crypto::key(id).ok_or_else(|| denied("the section is locked"))?;
        let mut pages = self.all_pages(id)?;
        let (mut made, mut left) = (Vec::new(), Vec::new());
        let done = pages.iter_mut().try_for_each(|page| {
            left.extend(self.own_files(page, None, Some(key), &mut made)?);
            Ok(())
        });
        if let Err(err) = done {
            self.drop_files(&made);
            return Err(err);
        }
        pages.iter().try_for_each(|page| self.write_page(page, None))?;
        let node = self.node(id).and_then(Value::as_object_mut).ok_or_else(gone)?;
        let name = node["name"].clone();
        for field in ["locked", "sealed", "pageIds"] {
            node.shift_remove(field);
        }
        for entry in self.trash.iter_mut().filter(|t| t["lockedSection"] == id) {
            open_entry(entry, &key)?;
            if text(entry, "sectionName").is_empty() {
                entry["sectionName"] = name.clone();
            }
            if let Some(entry) = entry.as_object_mut() {
                for field in ["lockedSection", "sealedPages", "pageIds"] {
                    entry.shift_remove(field);
                }
            }
        }
        self.touch(home)?;
        self.save_trash()?;
        crypto::forget(id);
        self.drop_files(&left);
        Ok(())
    }

    /// Opens a page that may be encrypted.
    pub(crate) fn open_page(&self, id: &str, raw: Option<Value>) -> io::Result<Value> {
        let Some(raw) = raw else { return Ok(empty_page(id, &now())) };
        if !raw["sealed"].is_string() {
            return Ok(raw);
        }
        // It may have just been moved: its section's key is the first guess.
        let first = self.protection(id).and_then(|s| crypto::key(&s));
        let keys = first.into_iter().chain(crypto::all_keys());
        keys.into_iter().find_map(|key| crypto::open_json(&key, &raw["sealed"])).ok_or_else(|| denied("This page is in a locked section."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Storage;

    fn start(name: &str) -> (Notes, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("notas-{name}-{}", new_id('t')));
        let files = Storage::open(&root).unwrap();
        let (a, b, g) = (new_id('s'), new_id('s'), new_id('g'));
        let page = |id: &str, level: u8| json!({ "id": id, "title": id.to_uppercase(), "level": level });
        let list = json!([page("p1", 0), page("p2", 1), page("p3", 2), page("p4", 0)]);
        write_json(&files, "notebooks/n1.json", &json!({ "id": "n1", "name": "N", "sections": [{ "type": "section", "id": a, "name": "A", "pages": list }, { "type": "group", "id": g, "name": "G", "children": [{ "type": "section", "id": b, "name": "B", "pages": [] }] }] })).unwrap();
        for id in ["p1", "p2", "p3", "p4"] {
            write_json(&files, &page_file(id), &json!({ "id": id, "title": id.to_uppercase(), "modified": id, "outlines": [{ "html": "<p>secreto</p>" }], "ink": [] })).unwrap();
        }
        (Notes::open(&root).unwrap(), root)
    }

    fn pages(notes: &Notes, section: usize) -> String {
        notes.sections[section].pages.iter().map(|p| format!("{}{} ", p.id, p.level)).collect()
    }

    #[test]
    fn moves_copies_deletes_and_restores() {
        let (mut n, root) = start("mover");
        let (a, g, b) = (n.sections[0].id.clone(), n.sections[1].id.clone(), n.sections[2].id.clone());
        assert!(!n.move_level("p1", true).unwrap());
        assert!(n.move_level("p4", true).unwrap());
        assert!(n.move_level("p2", false).unwrap());
        assert_eq!(pages(&n, 0), "p10 p20 p31 p41 ");
        assert!(n.move_page("p2", &b, None, Some(0)).unwrap());
        assert_eq!((pages(&n, 0), pages(&n, 2)), ("p10 ".into(), "p20 p31 p41 ".into()));
        assert_eq!((n.beside("p4", false), n.beside("p2", false), n.beside("p3", true)), (Some(1), None, Some(3)));
        let copy = n.copy_page("p3", None).unwrap();
        assert_eq!(n.page(&copy).unwrap()["title"], "P3 (copy)");
        n.fold("p2").unwrap();
        n.delete_page("p2").unwrap();
        assert_eq!((pages(&n, 2).as_str(), n.deleted()[0].name.as_str(), n.deleted()[0].from.as_str()), ("", "P2", "Page and 3 subpages from B"));
        n.delete_section(&g).unwrap();
        assert_eq!(n.sections.len(), 1);
        // Both come back, also after starting again.
        let mut n = Notes::open(&root).unwrap();
        let ids: Vec<String> = n.deleted().into_iter().map(|d| d.id).collect();
        assert_eq!(n.restore(&ids[0]).unwrap(), Some(g.clone()));
        assert_eq!(n.restore(&ids[1]).unwrap().as_deref(), Some("p2"));
        assert_eq!(n.sections[2].pages.len(), 4);
        assert!(!n.move_section(&g, 0, Some(&g), None).unwrap());
        n.move_section(&b, 0, None, Some(0)).unwrap();
        assert_eq!((n.sections[0].id == b, n.sections[1].id == a), (true, true));
        let two = n.copy_section(&b, 0).unwrap();
        assert_eq!(n.sections.iter().find(|s| s.id == two).unwrap().name, "B (copy)");
        n.delete_page("p1").unwrap();
        let id = n.deleted()[0].id.clone();
        n.purge(&id).unwrap();
        assert!(!n.files.exists("pages/p1.json").unwrap() && n.deleted().is_empty());
        let sub = n.add_page_by(0, Some("p2"), true).unwrap();
        assert_eq!((n.sections[0].pages[1].id == sub, n.sections[0].pages[1].level), (true, 1));
        assert_eq!(n.place(&b), Some((0, None, 0)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keeps_versions() {
        let (mut n, root) = start("versiones");
        let mut page = n.page("p1").unwrap();
        page["title"] = json!("nuevo");
        n.save(&mut page).unwrap();
        n.save(&mut page).unwrap();
        let list = n.versions("p1");
        assert_eq!((list.len(), list[0].1["title"].as_str()), (1, Some("P1")));
        n.restore_version("p1", &list[0].0).unwrap();
        assert_eq!((n.page("p1").unwrap()["title"].as_str(), n.versions("p1").len()), (Some("P1"), 2));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn nothing_of_a_protected_section_can_be_read() {
        let (mut n, root) = start("clave");
        let a = n.sections[0].id.clone();
        let asset = assets::write(&root, "txt", None, b"secreto").unwrap();
        let mut page = n.page("p1").unwrap();
        page["outlines"][0]["html"] = json!(format!("<p><span data-asset=\"{asset}\"></span>secreto</p>"));
        n.save(&mut page).unwrap();
        n.delete_page("p4").unwrap();
        n.protect(&a, "uno").unwrap();
        n.delete_page("p2").unwrap();
        let read = |root: &std::path::Path| {
            let mut all = String::new();
            for folder in ["pages", "notebooks", "assets", "versions", "."] {
                for file in std::fs::read_dir(root.join(folder)).into_iter().flatten().flatten().filter(|f| f.path().is_file() && f.file_name() != "p4.json") {
                    all += &String::from_utf8_lossy(&std::fs::read(file.path()).unwrap());
                }
            }
            all
        };
        for word in ["secreto", "\"P1\"", "\"P2\"", "\"P3\""] {
            assert!(!read(&root).contains(word), "{word}");
        }
        n.lock(&a).unwrap();
        assert!(n.sections[0].locked && n.sections[0].pages.is_empty());
        assert!(n.page("p1").is_err() && n.save(&mut page).is_err());
        let mut n = Notes::open(&root).unwrap();
        assert!(!n.unlock(&a, "dos").unwrap());
        assert!(n.unlock(&a, "uno").unwrap());
        assert_eq!(pages(&n, 0), "p10 p31 ");
        let html = n.page("p1").unwrap()["outlines"][0]["html"].as_str().unwrap().to_owned();
        let id = html.split('"').nth(1).unwrap();
        assert!(id.ends_with(".txt.sealed"));
        assert_eq!(assets::bytes(&root, id).unwrap(), b"secreto");
        // Another password, a page out of it and the one deleted back.
        n.protect(&a, "dos").unwrap();
        let b = n.sections[2].id.clone();
        n.move_page("p1", &b, None, None).unwrap();
        assert!(read(&root).contains("secreto") && n.page("p1").unwrap()["title"] == "P1");
        let deleted = n.deleted()[0].id.clone();
        n.restore(&deleted).unwrap();
        assert_eq!((pages(&n, 0), pages(&n, 2)), ("p20 ".into(), "p10 p31 ".into()));
        n.unprotect(&a).unwrap();
        assert_eq!(read_json(&n.files, "pages/p2.json").unwrap().unwrap()["title"], "P2");
        assert!(!n.sections[0].protected);
        std::fs::remove_dir_all(root).unwrap();
    }
}
