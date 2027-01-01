//! Text with its format, taken out of a note and put in another, and what
//! typing makes on its own: links and lists.

use std::ops::Range;
use std::rc::Rc;

use crate::html::{clean, parse, write, Element, Node};
use crate::rich::{attr, name, Block, Mark, Para, Rich};

fn is_cell(block: &Block) -> bool {
    matches!(name(&block.tag), "td" | "th")
}

const BLOCKS: [&str; 20] = ["p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "blockquote", "pre", "table", "tbody", "thead", "tr", "td", "th", "hr"];
/// Whose loose spaces are only how the file was written.
const HOLDERS: [&str; 10] = ["ul", "ol", "table", "tbody", "thead", "tr", "td", "th", "blockquote", "div"];

fn is_block(node: Option<&Node>) -> bool {
    matches!(node, Some(Node::Element(e)) if BLOCKS.contains(&e.name.as_str()))
}

/// Word writes a list as paragraphs that only look like one.
fn word_lists(nodes: Vec<Node>) -> Vec<Node> {
    fn level(node: &Node) -> Option<usize> {
        let Node::Element(e) = node else { return None };
        let style = e.attr("style").filter(|_| e.name == "p" || e.name.starts_with('h'))?.to_ascii_lowercase();
        let list = style.split(';').find_map(|d| d.trim().strip_prefix("mso-list:"))?;
        list.split_whitespace().find_map(|w| w.strip_prefix("level")?.parse().ok())
    }
    /// Takes the number or the bullet out of the text. What it was.
    fn marker(nodes: &mut Vec<Node>) -> Option<String> {
        for i in 0..nodes.len() {
            let Node::Element(e) = &mut nodes[i] else { continue };
            let own = e.attr("style").is_some_and(|s| s.to_ascii_lowercase().replace(' ', "").contains("mso-list:ignore"));
            if own {
                let Node::Element(e) = nodes.remove(i) else { return None };
                return Some(e.text().split_whitespace().collect());
            }
            if let Some(found) = marker(&mut e.children) {
                if e.text().trim().is_empty() {
                    nodes.remove(i);
                }
                return Some(found);
            }
        }
        None
    }
    /// The items of a level and under it, as a list.
    fn list(items: &mut std::iter::Peekable<impl Iterator<Item = (usize, bool, Vec<Node>)>>) -> Option<Node> {
        let (own, ordered) = items.peek().map(|i| (i.0, i.1))?;
        let mut children: Vec<Node> = Vec::new();
        while let Some((level, ..)) = items.peek() {
            if *level < own {
                break;
            }
            if *level > own {
                let inner = list(items);
                if let Some(Node::Element(li)) = children.last_mut() {
                    li.children.extend(inner);
                }
                continue;
            }
            children.extend(items.next().map(|i| Node::Element(Element { name: "li".into(), attrs: Vec::new(), children: i.2 })));
        }
        Some(Node::Element(Element { name: if ordered { "ol" } else { "ul" }.into(), attrs: Vec::new(), children }))
    }
    let mut out = Vec::new();
    let mut items = Vec::new();
    let flush = |items: &mut Vec<_>, out: &mut Vec<Node>| {
        let mut all = std::mem::take(items).into_iter().peekable();
        while all.peek().is_some() {
            out.extend(list(&mut all));
        }
    };
    for node in nodes {
        let blank = matches!(&node, Node::Text(t) if t.trim().is_empty());
        match (level(&node), node) {
            (Some(level), Node::Element(mut e)) => {
                let marker = marker(&mut e.children).unwrap_or_default();
                let ordered = marker.strip_suffix(['.', ')']).is_some_and(|m| (1..=5).contains(&m.len()) && m.bytes().all(|b| b.is_ascii_alphanumeric()));
                items.push((level, ordered, e.children));
            }
            (_, _) if blank && !items.is_empty() => {}
            (_, node) => {
                flush(&mut items, &mut out);
                out.push(match node {
                    Node::Element(mut e) => {
                        e.children = word_lists(e.children);
                        Node::Element(e)
                    }
                    text => text,
                });
            }
        }
    }
    flush(&mut items, &mut out);
    out
}

fn tidy(nodes: Vec<Node>, holder: bool) -> Vec<Node> {
    let loose = |i: usize| matches!(&nodes[i], Node::Text(t) if t.trim_matches([' ', '\n', '\r', '\t']).is_empty()) && (is_block(i.checked_sub(1).and_then(|i| nodes.get(i))) || is_block(nodes.get(i + 1)));
    let keep: Vec<bool> = (0..nodes.len()).map(|i| !(holder && loose(i))).collect();
    let kept = nodes.into_iter().zip(keep).filter(|(_, keep)| *keep);
    kept.map(|(node, _)| match node {
        Node::Element(e) => {
            let holder = HOLDERS.contains(&e.name.as_str());
            Node::Element(Element { children: tidy(e.children, holder), ..e })
        }
        text => text,
    })
    .collect()
}

/// What was copied in another program, as a note may hold it. None if it has
/// no text, such as a picture with its address.
pub fn pasted(html: &str) -> Option<String> {
    // Windows writes where the copied part starts and ends.
    let from = html.find("<!--StartFragment-->").map_or(0, |i| i + 20);
    let to = html[from..].find("<!--EndFragment-->").map_or(html.len(), |i| from + i);
    let nodes = clean(word_lists(parse(&html[from..to])));
    let some = crate::html::text(&nodes).chars().any(|c| !c.is_whitespace()) || html[from..to].contains("class=\"nt-");
    some.then(|| write(&tidy(nodes, true)))
}

impl Rich {
    /// A range as a text of its own.
    pub fn slice(&self, range: Range<usize>) -> Self {
        let mut out = self.clone();
        out.remove(range.end..self.len());
        let first = out.para_at(range.start);
        out.paras.drain(..first);
        out.cut(0..range.start);
        for para in &mut out.paras {
            para.blocks.retain(|b| !is_cell(b));
        }
        // Words of one paragraph go as words.
        if out.paras.len() == 1 && range != (0..self.len()) {
            out.paras[0].blocks.clear();
        }
        out
    }

    /// Puts a text with its format in this one. Where it ends.
    pub fn insert_rich(&mut self, other: &Self, at: usize) -> usize {
        let (count, line) = (other.len(), self.para_at(at));
        let start = self.start_of(line);
        let end = start + self.text.split('\n').nth(line).map_or(0, |t| t.chars().count());
        let plain = |p: &Para| p.blocks.iter().all(|b| matches!(name(&b.tag), "p" | "div"));
        if other.paras.len() == 1 && (plain(&other.paras[0]) || start < at || at < end) {
            self.splice(other, at);
            self.paras[line].filler = false;
            return at + count;
        }
        // In a paragraph of its own each, but for the edges that go on.
        let cell: Vec<Block> = self.paras[line].blocks.iter().filter(|b| is_cell(b)).cloned().collect();
        let base = self.next_id;
        self.next_id += other.next_id + 1;
        let mut new: Vec<Para> = other.paras.clone();
        for para in &mut new {
            for block in &mut para.blocks {
                block.id += base;
            }
            para.blocks = cell.iter().cloned().chain(std::mem::take(&mut para.blocks)).collect();
        }
        let (head, tail) = (at > start, at < end);
        let own = self.paras[line].clone();
        let last = new.len() - 1;
        if tail && !plain(&other.paras[last]) {
            self.insert("\n", at);
            self.paras[line] = own.clone();
        }
        let after = (tail && !plain(&other.paras[last])).then(|| self.paras.remove(line + 1));
        if tail && after.is_none() {
            new[last] = Para { blocks: own.blocks.clone(), filler: false };
            if let Some(leaf) = new[last].blocks.last_mut().filter(|b| !is_cell(b)) {
                self.next_id += 1;
                leaf.id = self.next_id;
            }
        }
        if head {
            new[0] = Para { filler: false, ..own };
        }
        self.splice(other, at);
        self.paras.splice(line..=line, new.into_iter().chain(after));
        for (para, text) in self.paras.iter_mut().zip(self.text.split('\n')) {
            para.filler = if text.is_empty() { true } else { para.filler };
        }
        self.split_lists();
        at + count
    }

    /// Only the letters and their marks.
    fn splice(&mut self, other: &Self, at: usize) {
        let run = self.split(at);
        let byte = self.bytes(at);
        self.runs.splice(run..run, other.runs.iter().cloned());
        self.text.insert_str(byte, &other.text);
        self.join();
    }

    fn line_before(&self, at: usize) -> (usize, String) {
        let start = self.start_of(self.para_at(at));
        (start, self.text[self.bytes(start)..self.bytes(at)].replace('\u{a0}', " "))
    }

    /// After a space or Enter: an address becomes a link, and a mark at the
    /// start of a line a list. Where the caret goes, if anything changed.
    pub fn typed(&mut self, at: usize) -> Option<usize> {
        let end = at.checked_sub(1)?;
        let (start, line) = self.line_before(end);
        if let Some(url) = address_at_end(&line) {
            let from = end - url.chars().count();
            let code = |m: &Rc<Mark>| m.tags.iter().any(|t| matches!(name(t), "code" | "a"));
            if (from..end).any(|i| self.mark_at(i).is_some_and(code)) {
                return None;
            }
            let href = if url.to_ascii_lowercase().starts_with("www.") { format!("https://{url}") } else { url.to_owned() };
            self.set_link(from..end, Some(&href));
            return Some(at);
        }
        if self.text[self.bytes(end)..].starts_with('\n') || self.paras[self.para_at(at)].blocks.iter().any(|b| is_cell(b) || name(&b.tag) == "li") {
            return None;
        }
        let alone = self.text[self.bytes(at)..].chars().next().is_none_or(|c| c == '\n');
        let kind = match line.as_str() {
            "*" | "-" => "ul",
            "1." | "1)" | "a." | "a)" => "ol",
            _ => return None,
        };
        if !alone {
            return None;
        }
        self.remove(start..at);
        let here = self.para_at(start);
        self.paras[here].filler = true;
        self.toggle_list(start..start, kind);
        if line.starts_with('a') {
            if let Some(list) = self.paras[here].blocks.iter_mut().find(|b| name(&b.tag) == "ol") {
                list.tag = "<ol style=\"list-style-type: lower-alpha\">".into();
            }
        }
        Some(start)
    }

    /// The links of the text, or none.
    pub fn links(&self) -> Vec<(Range<usize>, String)> {
        let (mut out, mut at): (Vec<(Range<usize>, String)>, usize) = (Vec::new(), 0);
        for (n, mark) in &self.runs {
            if let Some(href) = mark.tags.iter().find(|t| name(t) == "a").and_then(|t| attr(t, "href")) {
                match out.last_mut() {
                    Some((range, last)) if range.end == at && *last == href => range.end += n,
                    _ => out.push((at..at + n, href)),
                }
            }
            at += n;
        }
        out
    }
}

/// The address a text ends with, if it can be one.
fn address_at_end(text: &str) -> Option<&str> {
    let word = &text[text.rfind(char::is_whitespace).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8))..];
    let low = word.to_ascii_lowercase();
    let rest = ["http://", "https://", "www."].iter().find_map(|s| low.strip_prefix(s))?;
    let ends = |c: char| !".,;:!?)]'".contains(c);
    (rest.chars().count() > 1 && !word.contains(['<', '>', '"']) && word.ends_with(ends)).then_some(word)
}

/// What is written in the address box, as an address. As the original does it.
pub fn complete_address(text: &str) -> String {
    let text = text.trim();
    let scheme = text.split_once(':').filter(|(s, _)| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
    let port = scheme.is_some_and(|(_, rest)| rest.split(['/', '?', '#']).next().is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())));
    if text.is_empty() || text.starts_with('#') || (scheme.is_some() && !port) {
        return text.into();
    }
    let mail = text.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !text.contains(['/', ' ']) && !b.contains('@'));
    if mail { format!("mailto:{text}") } else { format!("https://{text}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rich(html: &str) -> Rich {
        Rich::parse(html).unwrap()
    }

    #[test]
    fn text_goes_with_its_format() {
        let from = rich("<p>a<b>bc</b></p><h1>d</h1><ul><li>e</li><li>f</li></ul>");
        assert_eq!(from.slice(1..3).html(), "<b>bc</b>");
        assert_eq!(from.slice(2..5).html(), "<p><b>c</b></p><h1>d</h1>");
        let put = |into: &str, other: &Rich, at: usize| {
            let mut r = rich(into);
            let end = r.insert_rich(other, at);
            assert!(Rich::parse(&r.html()).is_some_and(|again| again.html() == r.html()), "{}", r.html());
            (r.html(), end)
        };
        assert_eq!(put("<p>xy</p>", &from.slice(1..3), 1), ("<p>x<b>bc</b>y</p>".into(), 3));
        assert_eq!(put("<p><br></p>", &from, 0), (from.html(), 9));
        assert_eq!(put("<p>xy</p>", &from, 2).0, "<p>xya<b>bc</b></p><h1>d</h1><ul><li>e</li><li>f</li></ul>");
        assert_eq!(put("<p>xy</p>", &rich("<p>1</p><p>2</p>"), 1).0, "<p>x1</p><p>2y</p>");
        assert_eq!(put("<p>xy</p>", &rich("<p>1</p><h1>2</h1>"), 1).0, "<p>x1</p><h1>2</h1><p>y</p>");
        assert_eq!(put("<td>x</td>", &rich("<p>1</p><p>2</p>"), 1).0, "<td>x1<p>2</p></td>");
    }

    #[test]
    fn typing_makes_links_and_lists() {
        let typed = |html: &str| {
            let mut r = rich(html);
            let at = r.len();
            (r.typed(at), r.html())
        };
        assert_eq!(typed("<p>mira www.x.y/a&nbsp;</p>"), (Some(15), "<p>mira <a href=\"https://www.x.y/a\" target=\"_blank\" rel=\"noopener noreferrer\">www.x.y/a</a>&nbsp;</p>".into()));
        assert_eq!(typed("<p>x.y </p>").0, None);
        assert_eq!(typed("<p>https://x.y, </p>").0, None);
        assert_eq!(typed("<p>-&nbsp;</p>"), (Some(0), "<ul><li><br></li></ul>".into()));
        assert_eq!(typed("<p>z</p><p>1)&nbsp;</p>"), (Some(2), "<p>z</p><ol><li><br></li></ol>".into()));
        assert!(typed("<p>a.&nbsp;</p>").1.contains("lower-alpha"));
        assert_eq!(typed("<ul><li>-&nbsp;</li></ul>").0, None);
        let mut r = rich("<ol start=\"3\"><li>a</li><li>b<ul><li>c</li></ul></li></ol>");
        assert_eq!(crate::look::bullets(&r.paras), [Some("3.".into()), Some("4.".into()), Some("◦".into())]);
        r.set_list_style(0..1, "ol", "upper-roman");
        assert_eq!(crate::look::bullets(&r.paras)[..2], [Some("III.".into()), Some("IV.".into())]);
        r.set_list_style(4..5, "ul", "\"→ \"");
        assert_eq!(crate::look::bullets(&rich(&r.html()).paras)[2], Some("→".into()));
        let mut r = rich("<p>https://x.y</p><p><br></p>");
        assert_eq!(r.typed(12), Some(12));
        assert_eq!(r.links(), [(0..11, "https://x.y".into())]);
    }

    #[test]
    fn cleans_what_word_writes() {
        let word = "<html><head><style>p{}</style></head><body><!--StartFragment--><p class=MsoNormal style='mso-list:l0 level1 lfo1'><span style='mso-list:Ignore'>1.<span>  </span></span>uno</p>\n<p style='mso-list:l0 level2 lfo1'><![if !supportLists]><span><span style='mso-list:Ignore'>o </span></span><![endif]>dos</p><p>fin</p><!--EndFragment--></body></html>";
        assert_eq!(pasted(word).unwrap(), "<ol><li>uno<ul><li>dos</li></ul></li></ol><p>fin</p>");
        assert_eq!(pasted("<ul>\n <li>a</li>\n</ul>").unwrap(), "<ul><li>a</li></ul>");
        assert!(pasted("<img src=\"https://x.y/a.png\">").is_none());
    }

    #[test]
    fn completes_addresses() {
        let all = [("x.y/a", "https://x.y/a"), ("localhost:80/a", "https://localhost:80/a"), ("ftp://x", "ftp://x"), ("a@b.c", "mailto:a@b.c"), ("#page=p", "#page=p"), ("mailto:a@b.c", "mailto:a@b.c")];
        for (from, to) in all {
            assert_eq!(complete_address(from), to);
        }
    }
}
