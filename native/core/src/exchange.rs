//! Pages in and out of the notes: web pages, Markdown, text and backups of
//! whole notebooks, as the original writes and reads them.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use base64::Engine;
use serde_json::{json, Map, Value};

use crate::html::{self, Element, Node};
use crate::notes::{new_id, now, text, Notes};
use crate::rich::escape;
use crate::{assets, crypto, dates, markdown, math, parts};

const LARGEST_PICTURE: usize = 8 * 1024 * 1024;
/// Mail apps drop or refuse addresses much longer than this.
const LONGEST_MAIL: usize = 2000;
/// What can be imported.
pub const IMPORTED: [&str; 6] = ["md", "markdown", "txt", "html", "htm", "json"];

const CSS: &str = "body{font:11pt/1.4 -apple-system,\"Segoe UI\",system-ui,sans-serif;color:#1b1b1b;max-width:820px;margin:40px auto;padding:0 24px}h1.page-title{font-weight:300;font-size:22pt;border-bottom:1px solid #aaa;padding-bottom:4px;margin-bottom:4px}.meta{color:#666;font-size:9.5pt;margin-bottom:24px}.outline{margin:0 0 18px}table{border-collapse:collapse}td,th{border:1px solid #aaa;padding:2px 6px;vertical-align:top}img{max-width:100%;height:auto}blockquote{border-left:3px solid #bbb;margin:0;padding-left:10px;color:#555;font-style:italic}pre{background:#f4f4f4;padding:4px 6px;white-space:pre-wrap}hr.page-break{border:0;border-top:2px solid #ddd;margin:40px 0}";

/// A name a file can have.
pub fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    let clean: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    // Windows drops a last dot, and the name would be another.
    match clean.trim().trim_end_matches('.') {
        "" => "Untitled Page".into(),
        name => name.into(),
    }
}

fn title(page: &Value) -> &str {
    Some(text(page, "title")).filter(|t| !t.is_empty()).unwrap_or("Untitled Page")
}

/// The notes of a page from top to bottom.
pub fn notes_in_order(page: &Value) -> Vec<&Value> {
    let mut all: Vec<&Value> = page["outlines"].as_array().into_iter().flatten().collect();
    let at = |o: &Value, key: &str| o[key].as_f64().unwrap_or_default();
    all.sort_by(|a, b| at(a, "y").total_cmp(&at(b, "y")).then(at(a, "x").total_cmp(&at(b, "x"))));
    all
}

pub fn to_markdown(page: &Value) -> String {
    let notes = notes_in_order(page).into_iter().map(|o| markdown::from_html(text(o, "html"))).filter(|m| !m.trim().is_empty());
    std::iter::once(format!("# {}", title(page))).chain(notes).collect::<Vec<_>>().join("\n\n") + "\n"
}

fn data_url(root: &Path, asset: &str, most: usize) -> Option<String> {
    let bytes = assets::bytes(root, asset).ok().filter(|b| b.len() <= most)?;
    Some(format!("data:{};base64,{}", assets::kind(&assets::extension_of(asset)), base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Pictures go in the file itself, and what only this app draws as text.
fn alone(root: &Path, nodes: Vec<Node>) -> Vec<Node> {
    nodes
        .into_iter()
        .map(|node| {
            let Node::Element(mut e) = node else { return node };
            if e.has_class("nt-file") {
                return Node::Text(format!("[{}]", e.attr("data-name").unwrap_or("attachment")));
            }
            if e.has_class("nt-tag") {
                return Node::Text(match e.attr("data-done") { Some("true") => "[x] ", Some(_) => "[ ] ", None => "" }.into());
            }
            if let Some(tex) = e.attr("data-tex").filter(|_| e.has_class("nt-math")).map(str::to_owned) {
                e.children = html::parse(&math::mathml(&tex));
                return Node::Element(e);
            }
            if let Some(asset) = e.attr("data-asset").filter(|_| e.name == "img").map(str::to_owned) {
                e.attrs.retain(|a| a.0 != "data-asset" && a.0 != "src");
                e.attrs.extend(data_url(root, &asset, LARGEST_PICTURE).map(|url| ("src".into(), url)));
            }
            e.children = alone(root, e.children);
            Node::Element(e)
        })
        .collect()
}

/// A web page with these pages, which needs no other file.
pub fn to_html(root: &Path, pages: &[Value]) -> String {
    let article = |page: &Value| {
        let notes: Vec<String> = notes_in_order(page).iter().map(|o| format!("<div class=\"outline\">{}</div>", html::write(&alone(root, html::clean(html::parse(text(o, "html"))))))).collect();
        format!("<article><h1 class=\"page-title\">{}</h1><div class=\"meta\">{}</div>{}</article>", escape(title(page)), escape(&dates::stamp(text(page, "created"))), notes.join("\n"))
    };
    let name = if let [page] = pages { title(page) } else { "Notes export" };
    let all: Vec<String> = pages.iter().map(article).collect();
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title><style>{CSS}</style></head><body>{}</body></html>",
        escape(name),
        all.join("<hr class=\"page-break\">")
    )
}

/// As `encodeURIComponent` writes it.
pub fn encoded(text: &str) -> String {
    let keep = |b: u8| b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b);
    text.bytes().map(|b| if keep(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A message with a page in it, and whether the page had to be cut.
pub fn mail(page: &Value) -> (String, bool) {
    let name = text(page, "title");
    let subject: String = if name.is_empty() { "Notes page" } else { name }.chars().take(200).collect();
    let head = format!("mailto:?subject={}&body=", encoded(&subject));
    let body = parts::page_text(page).replacen(name, "", 1);
    let body = body.trim();
    let whole = encoded(body);
    if head.len() + whole.len() <= LONGEST_MAIL {
        return (head + &whole, false);
    }
    let cut: Vec<char> = body.chars().collect();
    let with = |n: usize| head.clone() + &encoded(&format!("{}…", cut[..n].iter().collect::<String>().trim_end()));
    let most = (0..=cut.len().min(LONGEST_MAIL)).collect::<Vec<_>>().partition_point(|n| with(*n).len() <= LONGEST_MAIL);
    (with(most.saturating_sub(1)), true)
}

/// The assets written in a note.
fn assets_in(html: &str) -> impl Iterator<Item = &str> {
    html.split("data-asset=\"").skip(1).filter_map(|rest| Some(rest.split_once('"')?.0))
}

/// Text as paragraphs, with its addresses as links.
pub fn from_text(text: &str) -> String {
    let esc = |s: &str| escape(s).replace('"', "&quot;");
    let linked = |line: &str| {
        let (mut out, mut rest) = (String::new(), line);
        while let Some(at) = ["http://", "https://"].iter().filter_map(|s| rest.find(s)).min() {
            let own = &rest[at..];
            let end = own.find(|c: char| c.is_whitespace() || "<>\"".contains(c)).unwrap_or(own.len());
            let url = own[..end].trim_end_matches(|c: char| ".,;:!?)]'".contains(c));
            let word = rest[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
            out += &esc(&rest[..at]);
            if word || url.ends_with("//") {
                out += &esc(&own[..7]);
                rest = &own[7..];
            } else {
                out += &format!("<a href=\"{0}\">{0}</a>", esc(url));
                rest = &own[url.len()..];
            }
        }
        out + &esc(rest)
    };
    let line = |line: &str| {
        // A note makes one space of many: what was lined up stays so.
        let wide = linked(line).replace('\t', "&emsp;");
        let (mut out, mut run) = (String::new(), 0);
        let mut first = true;
        let spaces = |n: usize, first: bool| if first { "&nbsp;".repeat(n) } else if n > 1 { "&nbsp;".repeat(n - 1) + " " } else { " ".repeat(n) };
        for c in wide.chars() {
            if c == ' ' {
                run += 1;
                continue;
            }
            out += &spaces(run, first);
            (run, first) = (0, false);
            out.push(c);
        }
        out + &spaces(run, first)
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if !text.contains('\n') {
        return line(&text);
    }
    text.split('\n').map(|l| if l.is_empty() { "<p><br></p>".into() } else { format!("<p>{}</p>", line(l)) }).collect()
}

/// What a file says it is called, and its note.
fn read_file(name: &str, content: &str) -> (String, Vec<Node>) {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    match ext.to_ascii_lowercase().as_str() {
        "html" | "htm" => {
            let all = html::parse(content);
            let named = |tag: &str| html::find(&all, tag).map(|e| e.text().split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
            let title = named("title").or_else(|| named("h1")).unwrap_or_else(|| stem.into());
            (title, html::clean(html::find(&all, "body").map(|b| b.children.clone()).unwrap_or(all)))
        }
        "md" | "markdown" => {
            let (heading, body) = markdown::title(content);
            (heading.unwrap_or_else(|| stem.into()), html::parse(&markdown::to_html(body)))
        }
        _ => (stem.into(), html::clean(html::parse(&from_text(content)))),
    }
}

pub enum Imported {
    /// A page of the section, by its id.
    Page(String),
    /// A notebook, by its place, and how many of its files couldn't be kept.
    Notebook(usize, usize),
}

impl Notes {
    /// The pages of a section, to be read.
    pub fn section_pages(&self, id: &str) -> io::Result<(String, Vec<Value>)> {
        let section = self.sections.iter().find(|s| s.id == id).ok_or(io::ErrorKind::NotFound)?;
        if section.locked {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok((section.name.clone(), section.pages.iter().map(|p| self.page(&p.id)).collect::<io::Result<_>>()?))
    }

    /// The names of the protected sections of a notebook: those locked, and
    /// those open, which a backup has without encryption.
    pub fn protected_in(&self, notebook: usize) -> (Vec<String>, Vec<String>) {
        let all = self.sections.iter().filter(|s| s.notebook == notebook && s.protected);
        let (locked, open): (Vec<_>, Vec<_>) = all.partition(|s| s.locked);
        let names = |list: Vec<&crate::notes::Section>| list.into_iter().map(|s| s.name.clone()).collect();
        (names(locked), names(open))
    }

    /// A notebook in one file, with its pages and its files. What is locked is left out.
    pub fn backup(&self, notebook: usize) -> io::Result<Value> {
        fn plain(nodes: &Value) -> Value {
            let all = nodes.as_array().into_iter().flatten();
            let open = all.filter(|n| !n["locked"].is_object() || crypto::key(text(n, "id")).is_some());
            open.map(|n| {
                let mut n = n.clone();
                if n["type"] == "group" {
                    n["children"] = plain(&n["children"]);
                }
                for key in ["locked", "sealed", "pageIds"] {
                    n.as_object_mut().map(|n| n.shift_remove(key));
                }
                n
            })
            .collect()
        }
        let (mut pages, mut files) = (Map::new(), Map::new());
        for meta in self.sections.iter().filter(|s| s.notebook == notebook && !s.locked).flat_map(|s| &s.pages) {
            let page = self.page(&meta.id)?;
            for outline in page["outlines"].as_array().into_iter().flatten() {
                for asset in assets_in(text(outline, "html")) {
                    if !files.contains_key(asset) {
                        files.extend(data_url(self.files.root(), asset, usize::MAX).map(|url| (asset.to_owned(), json!(url))));
                    }
                }
            }
            pages.insert(meta.id.clone(), page);
        }
        let mut own = self.notebooks[notebook].clone();
        own["sections"] = plain(&own["sections"]);
        Ok(json!({ "format": "notes-backup", "v": 1, "exported": now(), "notebook": own, "pages": pages, "assets": files }))
    }

    /// Makes a file a page at the end of a section, or a notebook if it is a backup.
    pub fn import(&mut self, section: usize, name: &str, content: &[u8]) -> io::Result<Imported> {
        let content = String::from_utf8_lossy(content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content));
        if name.to_ascii_lowercase().ends_with(".json") {
            let backup = serde_json::from_str::<Value>(&content).ok().filter(|b| b["format"] == "notes-backup" && b["notebook"].is_object());
            let backup = backup.ok_or_else(|| io::Error::other(format!("{name} is not a notebook backup")))?;
            return self.import_backup(&backup).map(|(at, failed)| Imported::Notebook(at, failed));
        }
        let (title, mut nodes) = read_file(name, &content);
        let sealed = self.sections[section].protected.then(|| self.sections[section].id.clone());
        self.keep_pictures(&mut nodes, sealed.as_deref())?;
        let html = html::write(&nodes);
        self.add_written(section, &title, json!([{ "id": new_id('o'), "x": 48, "y": 140, "w": 720, "html": html }])).map(Imported::Page)
    }

    /// Adds a page with something in it.
    pub fn add_written(&mut self, section: usize, title: &str, outlines: Value) -> io::Result<String> {
        let id = self.add_page(section)?;
        let mut page = self.page(&id)?;
        (page["title"], page["outlines"]) = (json!(title), outlines);
        self.save(&mut page)?;
        Ok(id)
    }

    /// Pictures written in the HTML itself are kept as the others are.
    fn keep_pictures(&self, nodes: &mut [Node], section: Option<&str>) -> io::Result<()> {
        for node in nodes {
            let Node::Element(e) = node else { continue };
            if let Some((bytes, ext)) = e.attr("src").filter(|_| e.name == "img").and_then(html::data_picture) {
                let asset = assets::write(self.files.root(), &ext, section, &bytes)?;
                e.attrs.retain(|a| a.0 != "src");
                e.attrs.insert(0, ("data-asset".into(), asset));
            }
            self.keep_pictures(&mut e.children, section)?;
        }
        Ok(())
    }

    fn import_backup(&mut self, backup: &Value) -> io::Result<(usize, usize)> {
        let mut ids: HashMap<String, String> = HashMap::new();
        // Its structure first: one that is wrong leaves nothing behind.
        fn renew(nodes: &Value, ids: &mut HashMap<String, String>) -> Value {
            let mut fresh = |node: &Value, kind: char| json!(ids.entry(text(node, "id").into()).or_insert_with(|| new_id(kind)));
            let mut out = Vec::new();
            for node in nodes.as_array().into_iter().flatten().filter(|n| n.is_object()) {
                let mut node = node.clone();
                let group = node["type"] == "group";
                node["id"] = fresh(&node, if group { 'g' } else { 's' });
                if !group {
                    for page in node["pages"].as_array_mut().into_iter().flatten().filter(|p| p.is_object()) {
                        page["id"] = fresh(page, 'p');
                    }
                    if !node["pages"].is_array() {
                        node["pages"] = json!([]);
                    }
                    for key in ["locked", "sealed", "pageIds"] {
                        node.as_object_mut().map(|n| n.shift_remove(key));
                    }
                }
                out.push(node);
            }
            for node in out.iter_mut().filter(|n| n["type"] == "group") {
                node["children"] = renew(&node["children"], ids);
            }
            Value::Array(out)
        }
        let sections = renew(&backup["notebook"]["sections"], &mut ids);
        let (mut files, mut failed) = (HashMap::new(), 0);
        for (old, url) in backup["assets"].as_object().into_iter().flatten() {
            let data = url.as_str().and_then(|u| u.split_once(";base64,")).and_then(|(_, data)| base64::engine::general_purpose::STANDARD.decode(data).ok());
            let Some(bytes) = data else { continue };
            let ext = assets::extension_of(old);
            let ext = if (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()) { &ext } else { "bin" };
            match assets::write(self.files.root(), ext, None, &bytes) {
                Ok(new) => _ = files.insert(old.clone(), new),
                Err(_) => failed += 1,
            }
        }
        for (old, page) in backup["pages"].as_object().into_iter().flatten().filter(|p| p.1.is_object()) {
            let id = ids.entry(old.clone()).or_insert_with(|| new_id('p')).clone();
            let mut page = page.clone();
            page["id"] = json!(id);
            // The address it was shared at is of the page it comes from.
            page.as_object_mut().map(|p| p.shift_remove("published"));
            if !page["outlines"].is_array() {
                page["outlines"] = json!([]);
            }
            for outline in page["outlines"].as_array_mut().into_iter().flatten().filter(|o| o.is_object()) {
                let mut nodes = html::parse(text(outline, "html"));
                renamed(&mut nodes, &files, &ids);
                outline["html"] = json!(html::write(&html::clean(nodes)));
            }
            self.write_page(&page, None)?;
        }
        let taken: HashSet<&str> = self.notebooks.iter().map(|n| text(n, "name")).collect();
        let name = Some(text(&backup["notebook"], "name")).filter(|n| !n.is_empty()).unwrap_or("New Notebook");
        let name = if taken.contains(name) { format!("{name} (imported)") } else { name.to_owned() };
        let first = self.add_notebook()?;
        let at = self.sections[first].notebook;
        let notebook = &mut self.notebooks[at];
        (notebook["name"], notebook["sections"]) = (json!(name), sections);
        if backup["notebook"]["color"].is_string() {
            notebook["color"] = backup["notebook"]["color"].clone();
        }
        self.touch(at)?;
        Ok((at, failed))
    }
}

/// Points files and links at the copies.
fn renamed(nodes: &mut [Node], files: &HashMap<String, String>, ids: &HashMap<String, String>) {
    for node in nodes {
        let Node::Element(Element { attrs, children, .. }) = node else { continue };
        for (name, value) in attrs {
            if name == "data-asset" {
                if let Some(new) = files.get(value) {
                    value.clone_from(new);
                }
            } else if name == "href" {
                for kind in ["#page=", "#section="] {
                    if let Some(new) = value.strip_prefix(kind).and_then(|id| ids.get(id)) {
                        *value = format!("{kind}{new}");
                    }
                }
            }
        }
        renamed(children, files, ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notebook_goes_out_and_comes_back() {
        let root = std::env::temp_dir().join(format!("notas-{}", new_id('t')));
        let mut notes = Notes::open(&root).unwrap();
        let picture = assets::write(&root, "png", None, b"foto").unwrap();
        let first = notes.sections[0].pages[0].id.clone();
        let section = notes.sections[0].id.clone();
        let html = format!("<p><img data-asset=\"{picture}\"><a href=\"#page={first}\">x</a><a href=\"#section={section}\">y</a></p>");
        let page = notes.add_written(0, "Uno", json!([{ "id": "o", "x": 1, "y": 2, "w": 3, "html": html }])).unwrap();
        notes.protect(&notes.sections[1].id.clone(), "clave").unwrap();
        notes.lock_all().unwrap();
        let backup = notes.backup(0).unwrap();
        assert_eq!(notes.protected_in(0), (vec!["New Section 1".into()], vec![]));
        assert!(backup["pages"][&page]["outlines"][0]["html"] == json!(html) && backup["assets"][&picture].as_str().unwrap().starts_with("data:image/png;base64,"));
        assert_eq!(backup["notebook"]["sections"].as_array().unwrap().len(), 1);

        let Imported::Notebook(at, 0) = notes.import(0, "a.json", backup.to_string().as_bytes()).unwrap() else { panic!("a notebook") };
        assert_eq!(notes.notebooks()[at].name, "My Notebook (imported)");
        let copy = notes.sections.iter().find(|s| s.notebook == at).unwrap();
        assert!(copy.id != section && copy.pages[1].id != page && copy.pages[1].title == "Uno");
        let body = notes.page(&copy.pages[1].id).unwrap()["outlines"][0]["html"].as_str().unwrap().to_owned();
        assert!(body.contains(&format!("#page={}", copy.pages[0].id)) && body.contains(&format!("#section={}", copy.id)));
        let asset = assets_in(&body).next().unwrap();
        assert!(asset != picture && assets::bytes(&root, asset).unwrap() == b"foto");
        assert!(notes.import(0, "b.json", b"{}").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn files_become_pages() {
        let root = std::env::temp_dir().join(format!("notas-{}", new_id('t')));
        let mut notes = Notes::open(&root).unwrap();
        let mut read = |name: &str, content: &str| {
            let Imported::Page(id) = notes.import(0, name, content.as_bytes()).unwrap() else { panic!("a page") };
            let page = notes.page(&id).unwrap();
            (text(&page, "title").to_owned(), text(&page["outlines"][0], "html").to_owned())
        };
        assert_eq!(read("a.b.md", "# Uno\n\ndos"), ("Uno".into(), "<p>dos</p>".into()));
        assert_eq!(read("x.TXT", "a  b\n\n  c https://x.y/z."), ("x".into(), "<p>a&nbsp; b</p><p><br></p><p>&nbsp;&nbsp;c <a href=\"https://x.y/z\" target=\"_blank\" rel=\"noopener noreferrer\">https://x.y/z</a>.</p>".into()));
        let (title, html) = read("w.html", "<title> Web </title><body><h1>H</h1><img src='data:image/png;base64,AAAA'><script>1</script>");
        assert_eq!(title, "Web");
        assert!(html.starts_with("<h1>H</h1><img data-asset=\"a"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pages_go_out() {
        let page = json!({ "title": "A & B", "created": "2027-01-01T10:00:00.000Z", "outlines": [{ "x": 0, "y": 9, "html": "<p>dos</p>" }, { "x": 0, "y": 1, "html": "<p><span class=\"nt-tag\" data-tag=\"todo\" data-done=\"true\"></span>uno <span class=\"nt-math\" data-tex=\"x^2\"></span></p>" }] });
        assert_eq!(to_markdown(&page), "# A & B\n\n- [x] uno $x^2$\n\ndos\n");
        let html = to_html(Path::new("."), std::slice::from_ref(&page));
        assert!(html.contains("<title>A &amp; B</title>") && html.contains("[x] uno <span class=\"nt-math\" data-tex=\"x^2\"><") && html.find("uno") < html.find("dos"));
        let (url, cut) = mail(&page);
        assert!(!cut && url.starts_with("mailto:?subject=A%20%26%20B&body="));
        let long = json!({ "title": "t", "outlines": [{ "html": format!("<p>{}</p>", "ñ".repeat(3000)) }] });
        let (url, cut) = mail(&long);
        assert!(cut && url.len() <= 2000 && url.len() > 1980 && url.ends_with("%E2%80%A6"));
        assert_eq!(file_name(" a/b:  c. "), "a b c");
        assert_eq!(file_name("//"), "Untitled Page");
    }
}
