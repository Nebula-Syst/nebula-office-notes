//! Notebooks on disk, in the format of Nebula Office Notes. Files are kept as
//! JSON values, so fields this app doesn't know are written back as they were.

use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use nebula_storage::Storage;
use serde_json::{json, Value};

pub struct Notes {
    pub files: Storage,
    pub(crate) notebooks: Vec<Value>,
    pub(crate) trash: Vec<Value>,
    /// The page whose last version was kept, and when.
    pub(crate) kept: Option<(String, std::time::Instant)>,
    pub sections: Vec<Section>,
}

/// A section, or a group of them.
pub struct Section {
    pub notebook: usize,
    pub notebook_name: String,
    /// Groups it is in.
    pub depth: u8,
    /// Set in a group: whether it is folded. A group has no pages.
    pub group: Option<bool>,
    /// In a folded group.
    pub hidden: bool,
    pub id: String,
    pub name: String,
    pub color: String,
    /// It has a password, and it was not given.
    pub locked: bool,
    pub protected: bool,
    pub pages: Vec<Meta>,
}

pub struct Meta {
    pub id: String,
    pub title: String,
    pub level: u8,
    /// Its subpages are folded.
    pub collapsed: bool,
    pub created: String,
    pub modified: String,
}

pub struct Notebook {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// How the pages of a section are listed.
#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Manual,
    Created,
    Modified,
    Name,
}

/// A page in the list: its place in the section, its level and whether it
/// has subpages.
pub type Listed = (usize, u8, bool);

pub fn listed(pages: &[Meta], sort: Sort) -> Vec<Listed> {
    let mut out: Vec<Listed> = Vec::with_capacity(pages.len());
    if sort != Sort::Manual {
        out.extend((0..pages.len()).map(|i| (i, 0, false)));
        match sort {
            Sort::Created => out.sort_by(|a, b| pages[b.0].created.cmp(&pages[a.0].created)),
            Sort::Modified => out.sort_by(|a, b| pages[b.0].modified.cmp(&pages[a.0].modified)),
            _ => out.sort_by_cached_key(|p| crate::parts::fold(&pages[p.0].title)),
        }
        return out;
    }
    let mut under = None;
    for (i, page) in pages.iter().enumerate() {
        if under.is_some_and(|level| page.level > level) {
            continue;
        }
        let parent = pages.get(i + 1).is_some_and(|next| next.level > page.level);
        under = (parent && page.collapsed).then_some(page.level);
        out.push((i, page.level, parent));
    }
    out
}

pub fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

pub fn read_json(files: &Storage, path: &str) -> io::Result<Option<Value>> {
    files.read(path)?.map(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::from)).transpose()
}

pub(crate) fn write_json(files: &Storage, path: &str, value: &Value) -> io::Result<()> {
    files.write(path, &serde_json::to_vec(value)?)
}

fn write_notebook(files: &Storage, notebook: &Value) -> io::Result<()> {
    let mut sealed = notebook.clone();
    crate::library::seal_lists(&mut sealed)?;
    write_json(files, &format!("notebooks/{}.json", text(notebook, "id")), &sealed)
}

/// Now, as JavaScript's `toISOString` writes it.
pub fn now() -> String {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000)
}

pub fn new_id(kind: char) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    // The clock may say the same twice.
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let last = LAST.fetch_max(nanos, Ordering::Relaxed);
    let id = if nanos > last { nanos } else { LAST.fetch_add(1, Ordering::Relaxed) + 1 };
    format!("{kind}{id:x}")
}

/// A page as it is in its file, for the search. None if it can't be read.
pub fn read_page(files: &Storage, id: &str) -> Option<Value> {
    let raw = read_json(files, &format!("pages/{id}.json")).ok()??;
    if raw["sealed"].is_string() { crate::crypto::all_keys().iter().find_map(|key| crate::crypto::open_json(key, &raw["sealed"])) } else { Some(raw) }
}

impl Notes {
    pub fn open(root: &Path) -> io::Result<Self> {
        let files = Storage::open(root)?;
        let library = read_json(&files, "library.json")?.unwrap_or_default();
        let trash = read_json(&files, "trash.json")?.unwrap_or_default();
        let gone: Vec<&str> = trash.as_array().into_iter().flatten().filter(|t| t["kind"] == "notebook").map(|t| text(&t["notebook"], "id")).collect();
        let mut ids: Vec<String> = library["notebooks"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(Into::into)).collect();
        for entry in files.list("notebooks")? {
            if let Some(id) = entry.name.strip_suffix(".json") {
                if !ids.iter().any(|i| i == id) && !gone.contains(&id) {
                    ids.push(id.into());
                }
            }
        }
        let mut notebooks: Vec<Value> = ids.iter().filter_map(|id| read_json(&files, &format!("notebooks/{id}.json")).ok().flatten()).collect();
        if notebooks.is_empty() {
            let (now, page) = (now(), new_id('p'));
            let meta = json!({ "id": page, "title": "", "level": 0, "created": now, "modified": now });
            let section = json!({ "id": new_id('s'), "type": "section", "name": "Quick Notes", "color": "yellow", "created": now, "modified": now, "pages": [meta] });
            let second = json!({ "id": new_id('s'), "type": "section", "name": "New Section 1", "color": "green", "created": now, "modified": now, "pages": [] });
            let notebook = json!({ "id": new_id('n'), "v": 1, "name": "My Notebook", "color": "purple", "created": now, "modified": now, "sections": [section, second] });
            write_json(&files, &format!("pages/{page}.json"), &empty_page(&page, &now))?;
            write_json(&files, &format!("notebooks/{}.json", text(&notebook, "id")), &notebook)?;
            notebooks.push(notebook);
        }
        let trash = if let Value::Array(list) = trash { list } else { Vec::new() };
        let mut notes = Self { files, notebooks, trash, kept: None, sections: Vec::new() };
        notes.index();
        // Opened again, they are locked again.
        notes.sections.iter().filter(|s| s.protected).for_each(|s| crate::crypto::forget(&s.id));
        notes.index();
        // What can't be deleted now will be another day.
        let _ = notes.purge_old();
        Ok(notes)
    }

    pub(crate) fn index(&mut self) {
        self.sections.clear();
        for (i, notebook) in self.notebooks.iter().enumerate() {
            collect(&notebook["sections"], i, text(notebook, "name"), (0, false), &mut self.sections);
        }
    }

    pub fn page(&self, id: &str) -> io::Result<Value> {
        self.open_page(id, read_json(&self.files, &format!("pages/{id}.json"))?)
    }

    /// Writes a page, and its title and date in the notebook.
    pub fn save(&mut self, page: &mut Value) -> io::Result<()> {
        let now = now();
        page["modified"] = json!(now);
        let id = text(page, "id").to_owned();
        // Not keeping a version is no reason not to save.
        let _ = self.keep_version(page);
        let section = self.protection(&id);
        self.write_page(page, section.as_deref())?;
        for notebook in &mut self.notebooks {
            if let Some(meta) = find(&mut notebook["sections"], &id) {
                meta["title"] = page["title"].clone();
                meta["modified"] = json!(now);
                notebook["modified"] = json!(now);
                write_notebook(&self.files, notebook)?;
                break;
            }
        }
        self.index();
        Ok(())
    }

    pub fn notebooks(&self) -> Vec<Notebook> {
        self.notebooks.iter().map(|n| Notebook { id: text(n, "id").into(), name: text(n, "name").into(), color: text(n, "color").into() }).collect()
    }

    pub(crate) fn touch(&mut self, notebook: usize) -> io::Result<()> {
        let notebook = &mut self.notebooks[notebook];
        notebook["modified"] = json!(now());
        write_notebook(&self.files, notebook)?;
        self.index();
        Ok(())
    }

    /// Adds an empty section at the end of a notebook. Its place in `sections`.
    pub fn add_section(&mut self, notebook: usize) -> io::Result<usize> {
        let mine: Vec<&Section> = self.sections.iter().filter(|s| s.notebook == notebook).collect();
        let name = (1..).map(|n| format!("New Section {n}")).find(|n| mine.iter().all(|s| &s.name != n)).unwrap_or_default();
        let color = crate::colors::next(mine.iter().filter(|s| s.group.is_none()).map(|s| s.color.as_str()));
        let (now, id) = (now(), new_id('s'));
        if let Some(list) = self.notebooks[notebook]["sections"].as_array_mut() {
            list.push(json!({ "type": "section", "id": id, "name": name, "color": color, "created": now, "modified": now, "pages": [] }));
        }
        self.touch(notebook)?;
        Ok(self.sections.iter().position(|s| s.id == id).unwrap_or_default())
    }

    /// Adds a notebook with an empty section.
    pub fn add_notebook(&mut self) -> io::Result<usize> {
        let (now, id) = (now(), new_id('n'));
        let color = crate::colors::next(self.notebooks.iter().map(|n| text(n, "color")));
        let name = (1..).map(|n| if n == 1 { "New Notebook".into() } else { format!("New Notebook {n}") }).find(|n: &String| self.notebooks.iter().all(|b| text(b, "name") != n)).unwrap_or_default();
        // The list goes first: a notebook it does not name is found anyway.
        let mut library = read_json(&self.files, "library.json")?.unwrap_or_else(|| json!({}));
        if let Some(list) = library["notebooks"].as_array_mut() {
            list.push(json!(id));
            write_json(&self.files, "library.json", &library)?;
        }
        self.notebooks.push(json!({ "id": id, "v": 1, "name": name, "color": color, "created": now, "modified": now, "sections": [] }));
        self.add_section(self.notebooks.len() - 1)
    }

    /// Changes a field of a section, a group or a page in its notebook.
    pub(crate) fn set(&mut self, id: &str, key: &str, change: impl Fn(&Value) -> Value) -> io::Result<()> {
        for i in 0..self.notebooks.len() {
            if let Some(node) = find(&mut self.notebooks[i]["sections"], id) {
                node[key] = change(&node[key]);
                return self.touch(i);
            }
        }
        Ok(())
    }

    pub fn rename_section(&mut self, id: &str, name: &str) -> io::Result<()> {
        self.set(id, "name", |_| json!(name))
    }

    pub fn rename_notebook(&mut self, notebook: usize, name: &str) -> io::Result<()> {
        self.notebooks[notebook]["name"] = json!(name);
        self.touch(notebook)
    }

    /// Folds or unfolds a group, or the subpages of a page.
    pub fn fold(&mut self, id: &str) -> io::Result<()> {
        self.set(id, "collapsed", |now| json!(now != true))
    }

    pub fn add_page(&mut self, section: usize) -> io::Result<String> {
        let (now, id) = (now(), new_id('p'));
        let sealed = self.sections[section].protected.then(|| self.sections[section].id.clone());
        self.write_page(&empty_page(&id, &now), sealed.as_deref())?;
        let Section { notebook, id: section, .. } = &self.sections[section];
        let notebook = &mut self.notebooks[*notebook];
        if let Some(pages) = find(&mut notebook["sections"], section).and_then(|s| s["pages"].as_array_mut()) {
            pages.push(json!({ "id": id, "title": "", "level": 0, "created": now, "modified": now }));
        }
        notebook["modified"] = json!(now);
        write_notebook(&self.files, notebook)?;
        self.index();
        Ok(id)
    }
}

pub(crate) fn empty_page(id: &str, now: &str) -> Value {
    json!({ "id": id, "v": 1, "title": "", "created": now, "modified": now, "color": null, "rules": null, "ruleColor": null, "outlines": [], "ink": [] })
}

fn collect(nodes: &Value, notebook: usize, notebook_name: &str, (depth, hidden): (u8, bool), out: &mut Vec<Section>) {
    for node in nodes.as_array().into_iter().flatten() {
        let group = (node["type"] == "group").then(|| node["collapsed"] == true);
        let pages = node["pages"].as_array().into_iter().flatten();
        out.push(Section {
            notebook,
            notebook_name: notebook_name.into(),
            depth,
            group,
            hidden,
            id: text(node, "id").into(),
            name: text(node, "name").into(),
            color: text(node, "color").into(),
            locked: node["locked"].is_object() && crate::crypto::key(text(node, "id")).is_none(),
            protected: node["locked"].is_object(),
            pages: pages.map(|p| Meta { id: text(p, "id").into(), title: text(p, "title").into(), level: p["level"].as_f64().unwrap_or_default() as u8, collapsed: p["collapsed"] == true, created: text(p, "created").into(), modified: text(p, "modified").into() }).collect(),
        });
        if let Some(folded) = group {
            collect(&node["children"], notebook, notebook_name, (depth + 1, hidden || folded), out);
        }
    }
}

/// The section or page with this id.
pub(crate) fn find<'a>(nodes: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    for node in nodes.as_array_mut()? {
        if node["id"] == id {
            return Some(node);
        }
        let inner = if node["type"] == "group" { "children" } else { "pages" };
        if node.get(inner).is_some() {
            if let Some(found) = find(&mut node[inner], id) {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_without_losing_fields() {
        let root = std::env::temp_dir().join(format!("notas-{}", new_id('t')));
        let files = Storage::open(&root).unwrap();
        write_json(&files, "notebooks/n1.json", &json!({ "id": "n1", "name": "N", "extra": 1, "sections": [{ "type": "group", "id": "g", "children": [{ "id": "s1", "name": "S", "pages": [{ "id": "p1", "title": "a", "level": 1 }] }] }] })).unwrap();
        write_json(&files, "pages/p1.json", &json!({ "id": "p1", "title": "a", "published": { "at": "x" }, "outlines": [], "ink": [{ "id": "i" }] })).unwrap();
        let mut notes = Notes::open(&root).unwrap();
        assert_eq!(notes.sections[1].pages[0].title, "a");
        let mut page = notes.page("p1").unwrap();
        page["title"] = json!("b");
        notes.save(&mut page).unwrap();
        let added = notes.add_page(1).unwrap();
        assert_eq!((notes.sections[0].group, notes.sections[1].depth), (Some(false), 1));
        notes.fold("g").unwrap();
        assert!(notes.sections[1].hidden);
        let new = notes.add_section(0).unwrap();
        assert_eq!((notes.sections[new].name.as_str(), notes.sections[new].depth), ("New Section 1", 0));
        let other = notes.add_notebook().unwrap();
        assert_eq!((notes.sections[other].notebook, notes.notebooks().len()), (1, 2));
        notes.rename_section("s1", "Z").unwrap();
        let again = Notes::open(&root).unwrap();
        assert_eq!(again.sections[1].pages.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["b", ""]);
        assert_eq!(again.sections[1].pages[1].id, added);
        assert_eq!(again.sections[1].name, "Z");
        assert_eq!(again.notebooks.iter().find(|n| n["id"] == "n1").unwrap()["extra"], 1);
        assert_eq!(again.page("p1").unwrap()["published"]["at"], "x");
        assert_eq!(again.page("p1").unwrap()["ink"][0]["id"], "i");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folds_and_sorts_pages() {
        let page = |title: &str, level, collapsed| Meta { id: title.into(), title: title.into(), level, collapsed, created: title.into(), modified: String::new() };
        let pages = [page("b", 0, true), page("x", 1, false), page("y", 2, false), page("Á", 0, false), page("c", 1, false)];
        assert_eq!(listed(&pages, Sort::Manual), [(0, 0, true), (3, 0, true), (4, 1, false)]);
        assert_eq!(listed(&pages, Sort::Name).iter().map(|p| p.0).collect::<Vec<_>>(), [3, 0, 4, 1, 2]);
    }

    #[test]
    fn dates_look_like_javascript() {
        let now = now();
        assert_eq!(now.len(), 24);
        assert!(now.starts_with("20") && now.ends_with('Z'));
    }
}
