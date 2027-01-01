//! The note tags of pages, for the summary of tags.

use serde_json::{json, Value};

use crate::notes::{read_page, text, Meta, Notes, Section};
use crate::rich::{escape, find_tag, attr, name, tokens, Token};

pub struct Tagged {
    pub tag: String,
    pub done: bool,
    /// The text of its paragraph.
    pub text: String,
    /// The note it is in, and its place among the tags of that note.
    pub outline: String,
    pub index: usize,
}

fn is_block(name: &str) -> bool {
    matches!(name, "p" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "div" | "td" | "th" | "blockquote" | "pre")
}

fn is_tag(raw: &str) -> bool {
    name(raw) == "span" && attr(raw, "class").is_some_and(|c| c.split_whitespace().any(|c| c == "nt-tag"))
}

/// The tags of a page, in the order they are read.
pub fn tags(page: &Value) -> Vec<Tagged> {
    let mut out: Vec<Tagged> = Vec::new();
    for outline in page["outlines"].as_array().into_iter().flatten() {
        let from = out.len();
        // Blocks that are open: their name, their text and their tags. A list
        // has a text of its own, which is not of the block it is in.
        let mut open: Vec<(&str, String, Vec<usize>)> = vec![("", String::new(), Vec::new())];
        let close = |block: (&str, String, Vec<usize>), out: &mut Vec<Tagged>| {
            for tag in block.2 {
                out[tag].text = block.1.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        };
        let html = text(outline, "html");
        for token in tokens(html) {
            match token {
                Token::Open(_, raw) if is_tag(raw) => {
                    let block = open.iter_mut().rev().find(|b| !matches!(b.0, "ul" | "ol"));
                    if let Some(block) = block {
                        block.2.push(out.len());
                    }
                    out.push(Tagged { tag: attr(raw, "data-tag").unwrap_or_default(), done: attr(raw, "data-done").as_deref() == Some("true"), text: String::new(), outline: text(outline, "id").into(), index: out.len() - from });
                }
                Token::Open(name, _) if is_block(name) || matches!(name, "ul" | "ol") => open.push((name, String::new(), Vec::new())),
                Token::Close(name) => {
                    if let Some(at) = open.iter().rposition(|b| b.0 == name).filter(|at| *at > 0) {
                        open.drain(at..).for_each(|b| close(b, &mut out));
                    }
                }
                Token::Text(piece) => {
                    for block in open.iter_mut().rev() {
                        if matches!(block.0, "ul" | "ol") {
                            break;
                        }
                        block.1 += &piece;
                    }
                }
                Token::Open(..) => {}
            }
        }
        open.into_iter().for_each(|b| close(b, &mut out));
    }
    out
}

/// Ticks a tag, or takes the tick out. False if the note changed since.
pub fn set_done(page: &mut Value, which: &Tagged, done: bool) -> bool {
    let same = |t: &Tagged| t.outline == which.outline && t.tag == which.tag && t.text == which.text;
    let now = tags(page);
    let Some(index) = now.iter().find(|t| same(t) && t.index == which.index).or_else(|| now.iter().find(|t| same(t))).map(|t| t.index) else { return false };
    let Some(outline) = page["outlines"].as_array_mut().into_iter().flatten().find(|o| o["id"] == which.outline) else { return false };
    let html = text(outline, "html").to_owned();
    let mut spans = html.match_indices("<span").filter_map(|(at, _)| Some((at, &html[at..at + html[at..].find('>')? + 1]))).filter(|(_, raw)| is_tag(raw));
    let Some((at, raw)) = spans.nth(index) else { return false };
    let new = match attr(raw, "data-done") {
        Some(old) => raw.replacen(&format!("data-done=\"{old}\""), &format!("data-done=\"{done}\""), 1),
        None => raw.replacen("<span", &format!("<span data-done=\"{done}\""), 1),
    };
    outline["html"] = json!([&html[..at], &new, &html[at + raw.len()..]].concat());
    true
}

pub const GROUPS: [&str; 5] = ["Tag name", "Section", "Page title", "Date", "Note text"];
pub const SCOPES: [&str; 4] = ["This page", "This section", "This notebook", "All notebooks"];

/// A tag, and the page it is in.
pub struct Found {
    pub tag: Tagged,
    pub page: String,
    pub title: String,
    pub section: String,
    pub modified: String,
}

impl Found {
    pub fn check(&self) -> bool {
        find_tag(&self.tag.tag).is_some_and(|k| k.check)
    }
}

/// What the summary shows: how it is grouped, where it looks, and whether
/// only what is not done.
#[derive(Clone, Copy)]
pub struct Options {
    pub group: usize,
    pub scope: usize,
    pub open: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { group: 0, scope: 2, open: false }
    }
}

/// The pages to look in: their id, title, section and when they changed.
pub fn scope(notes: &Notes, scope: usize, section: usize, page: Option<&str>) -> Vec<[String; 4]> {
    let notebook = notes.sections.get(section).map(|s| s.notebook);
    let of = |(i, s): (usize, &Section)| -> Vec<[String; 4]> {
        let inside = |p: &&Meta| match scope {
            0 => Some(p.id.as_str()) == page,
            1 => i == section,
            2 => Some(s.notebook) == notebook,
            _ => true,
        };
        s.pages.iter().filter(inside).map(|p| [p.id.clone(), if p.title.trim().is_empty() { "Untitled Page".into() } else { p.title.clone() }, s.name.clone(), p.modified.clone()]).collect()
    };
    notes.sections.iter().enumerate().filter(|(_, s)| !s.locked).flat_map(of).collect()
}

/// Reads the tags of those pages, one page in memory at a time.
pub fn find(root: std::path::PathBuf, pages: Vec<[String; 4]>) -> Vec<Found> {
    let Ok(files) = crate::Storage::open(root) else { return Vec::new() };
    let mut all = Vec::new();
    for [page, title, section, modified] in pages {
        let Some(value) = read_page(&files, &page) else { continue };
        all.extend(tags(&value).into_iter().map(|tag| Found { tag, page: page.clone(), title: title.clone(), section: section.clone(), modified: modified.clone() }));
    }
    all
}

/// The groups there are, and the places of their tags in the list.
pub fn grouped(found: &[Found], options: Options) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, f) in found.iter().enumerate() {
        if options.open && (f.tag.done || !f.check()) {
            continue;
        }
        let key = match options.group {
            0 => find_tag(&f.tag.tag).map_or_else(|| f.tag.tag.clone(), |k| k.label.into()),
            1 => f.section.clone(),
            2 => f.title.clone(),
            3 => crate::dates::short(&f.modified),
            _ => f.tag.text.chars().next().map_or_else(|| "#".into(), |c| c.to_uppercase().collect()),
        };
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(group) => group.1.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    if options.group == 3 {
        groups.sort_by_cached_key(|g| std::cmp::Reverse(g.1.iter().map(|i| found[*i].modified.clone()).max()));
    } else {
        groups.sort_by_cached_key(|g| crate::parts::fold(&g.0));
    }
    groups
}

/// The notes of a page with all of them.
pub fn summary(found: &[Found], open: bool) -> Option<Value> {
    let html: String = grouped(found, Options { group: 0, scope: 0, open })
        .into_iter()
        .map(|(name, items)| {
            let rows = items.into_iter().map(|i| {
                let f = &found[i];
                let done = if f.check() { format!(" data-done=\"{}\"", f.tag.done) } else { String::new() };
                format!("<p><span class=\"nt-tag\" data-tag=\"{}\"{done} contenteditable=\"false\"></span>{} (<a href=\"#page={}\">{}</a>)</p>", f.tag.tag, escape(&f.tag.text), f.page, escape(&f.title))
            });
            format!("<h2>{}</h2>{}", escape(&name), rows.collect::<String>())
        })
        .collect();
    (!html.is_empty()).then(|| json!([{ "id": "o-summary", "x": 48, "y": 140, "w": 640, "html": html }]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_tags_and_ticks_them() {
        let tag = |id: &str| format!("<span class=\"nt-tag\" data-tag=\"{id}\" data-done=\"false\" contenteditable=\"false\"></span>");
        let html = format!("<p>{}uno <b>dos</b></p><ul><li>{}tres<ul><li>{}cuatro</li></ul></li></ul><table><tbody><tr><td>{}cinco</td><td>no</td></tr></tbody></table>", tag("todo"), tag("idea"), tag("todo"), tag("todo"));
        let mut page = json!({ "outlines": [{ "id": "a", "html": "<p>nada</p>" }, { "id": "b", "html": html }] });
        let all = tags(&page);
        assert_eq!(all.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["uno dos", "tres", "cuatro", "cinco"]);
        assert!(set_done(&mut page, &all[2], true));
        assert_eq!(tags(&page).iter().map(|t| t.done).collect::<Vec<_>>(), [false, false, true, false]);
        page["outlines"][1]["html"] = json!("<p>otra</p>");
        assert!(!set_done(&mut page, &all[2], false));
    }
}
