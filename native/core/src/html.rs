//! HTML from elsewhere as a tree, and only what a note may hold of it: the
//! same elements, styles and addresses the original lets in.

use crate::rich::{decode, escape, is_void};

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Text(String),
    Element(Element),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

const BLOCK: [&str; 24] = ["p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "blockquote", "pre", "table", "thead", "tbody", "tr", "td", "th", "colgroup", "col", "hr", "figure", "figcaption"];
const INLINE: [&str; 24] = ["span", "a", "b", "strong", "i", "em", "u", "s", "strike", "del", "ins", "sub", "sup", "code", "mark", "br", "img", "font", "small", "kbd", "cite", "q", "abbr", "tfoot"];
/// Dropped with all they hold.
const DROP: [&str; 25] = [
    "script", "style", "noscript", "template", "iframe", "object", "embed", "frame", "frameset", "svg", "math", "head", "title", "meta", "link", "button", "select", "textarea", "input", "form", "video", "audio", "canvas", "applet", "base",
];
const STYLES: [&str; 17] = [
    "color", "background-color", "font-family", "font-size", "font-weight", "font-style", "text-decoration", "text-decoration-line", "text-align", "vertical-align", "margin-left", "padding-left", "width", "height", "border", "border-color", "text-indent",
];
const DATA: [&str; 10] = ["data-tag", "data-done", "data-asset", "data-name", "data-size", "data-type", "data-tex", "data-kind", "data-duration", "data-tags"];

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.attr("class").is_some_and(|c| c.split_whitespace().any(|c| c == class))
    }

    pub fn text(&self) -> String {
        text(&self.children)
    }

    /// The first element with this name in it.
    pub fn find(&self, name: &str) -> Option<&Self> {
        find(&self.children, name)
    }
}

pub fn text(nodes: &[Node]) -> String {
    nodes.iter().map(|n| match n { Node::Text(t) => t.clone(), Node::Element(e) => e.text() }).collect()
}

pub fn find<'a>(nodes: &'a [Node], name: &str) -> Option<&'a Element> {
    nodes.iter().find_map(|n| match n {
        Node::Element(e) if e.name == name => Some(e),
        Node::Element(e) => e.find(name),
        Node::Text(_) => None,
    })
}

/// Its name, its attributes and where it ends.
fn open_tag(html: &str) -> (Element, usize) {
    let bytes = html.as_bytes();
    let stop = |from: usize, ends: &[u8]| bytes[from..].iter().position(|b| ends.contains(b) || b.is_ascii_whitespace()).map_or(bytes.len(), |i| from + i);
    let mut at = stop(0, b"/>");
    let mut tag = Element { name: html[..at].to_ascii_lowercase(), ..Element::default() };
    while at < bytes.len() {
        match bytes[at] {
            b'>' => return (tag, at + 1),
            b if b.is_ascii_whitespace() || b == b'/' => at += 1,
            _ => {
                // An attribute may start with `=`, which is then part of its name.
                let end = stop(at + 1, b"=/>").max(at + 1);
                let name = html.get(at..end).unwrap_or_default().to_ascii_lowercase();
                at = end;
                let value = at + bytes[at..].iter().take_while(|b| b.is_ascii_whitespace()).count();
                let mut text = "";
                if bytes.get(value) == Some(&b'=') {
                    at = value + 1;
                    at += bytes[at..].iter().take_while(|b| b.is_ascii_whitespace()).count();
                    if let Some(quote @ (b'"' | b'\'')) = bytes.get(at) {
                        let end = bytes[at + 1..].iter().position(|b| b == quote).map_or(bytes.len(), |i| at + 1 + i);
                        text = &html[at + 1..end];
                        at = (end + 1).min(bytes.len());
                    } else {
                        let end = stop(at, b">");
                        text = &html[at..end];
                        at = end;
                    }
                }
                if !tag.attrs.iter().any(|a| a.0 == name) {
                    tag.attrs.push((name, decode(text)));
                }
            }
        }
    }
    (tag, at)
}

/// Reads HTML as forgivingly as a browser does, more or less.
pub fn parse(html: &str) -> Vec<Node> {
    let mut stack = vec![Element::default()];
    fn close(stack: &mut Vec<Element>) {
        if let Some(done) = stack.pop() {
            match stack.last_mut() {
                Some(top) => top.children.push(Node::Element(done)),
                None => stack.push(done),
            }
        }
    }
    /// Closes up to an element, unless another of those is in the way.
    fn close_to(stack: &mut Vec<Element>, names: &[&str], until: &[&str]) {
        let found = stack.iter().rposition(|e| names.contains(&e.name.as_str()) || until.contains(&e.name.as_str()));
        if let Some(at) = found.filter(|at| *at > 0 && names.contains(&stack[*at].name.as_str())) {
            while stack.len() > at {
                close(stack);
            }
        }
    }
    let mut rest = html;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            push_text(&mut stack, rest);
            break;
        };
        push_text(&mut stack, &rest[..at]);
        let body = &rest[at + 1..];
        if let Some(comment) = body.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |i| &comment[i + 3..]);
        } else if body.starts_with(['!', '?']) {
            rest = body.find('>').map_or("", |i| &body[i + 1..]);
        } else if let Some(name) = body.strip_prefix('/') {
            let end = name.find('>').unwrap_or(name.len());
            let closed = name[..end].trim().to_ascii_lowercase();
            if let Some(at) = stack.iter().rposition(|e| e.name == closed).filter(|at| *at > 0) {
                // What closes an inline element doesn't close the block it is not in.
                if !INLINE.contains(&closed.as_str()) || !stack[at..].iter().any(|e| BLOCK.contains(&e.name.as_str())) {
                    while stack.len() > at {
                        close(&mut stack);
                    }
                }
            }
            rest = name.get(end + 1..).unwrap_or_default();
        } else if body.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let (tag, used) = open_tag(body);
            rest = &body[used..];
            match tag.name.as_str() {
                "li" => close_to(&mut stack, &["li"], &["ul", "ol"]),
                "td" | "th" => close_to(&mut stack, &["td", "th"], &["tr", "table"]),
                "tr" => close_to(&mut stack, &["tr"], &["table"]),
                "tbody" | "thead" | "tfoot" => close_to(&mut stack, &["tbody", "thead", "tfoot"], &["table"]),
                name if BLOCK.contains(&name) => close_to(&mut stack, &["p"], &["li", "td", "th", "blockquote", "div", "table"]),
                _ => {}
            }
            let name = tag.name.clone();
            if is_void(&name) || matches!(name.as_str(), "meta" | "link" | "input" | "base" | "embed" | "source" | "wbr" | "frame") {
                stack.last_mut().expect("the root stays").children.push(Node::Element(tag));
            } else if matches!(name.as_str(), "script" | "style" | "textarea" | "title") {
                let end = format!("</{name}");
                let lower = rest.to_ascii_lowercase();
                let at = lower.find(&end).unwrap_or(rest.len());
                let inside = Node::Text(if name == "title" || name == "textarea" { decode(&rest[..at]) } else { rest[..at].into() });
                stack.last_mut().expect("the root stays").children.push(Node::Element(Element { children: vec![inside], ..tag }));
                rest = rest[at..].find('>').map_or("", |i| &rest[at + i + 1..]);
            } else {
                stack.push(tag);
            }
        } else {
            push_text(&mut stack, "<");
            rest = body;
        }
    }
    while stack.len() > 1 {
        close(&mut stack);
    }
    stack.pop().map(|root| root.children).unwrap_or_default()
}

fn push_text(stack: &mut [Element], text: &str) {
    let Some(top) = stack.last_mut().filter(|_| !text.is_empty()) else { return };
    match top.children.last_mut() {
        Some(Node::Text(last)) => *last += &decode(text),
        _ => top.children.push(Node::Text(decode(text))),
    }
}

fn quoted(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;").replace('\u{a0}', "&nbsp;")
}

pub fn write(nodes: &[Node]) -> String {
    let mut out = String::new();
    write_to(nodes, &mut out);
    out
}

fn write_to(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(text) => *out += &escape(text),
            Node::Element(e) => {
                out.push('<');
                *out += &e.name;
                for (name, value) in &e.attrs {
                    *out += &format!(" {name}=\"{}\"", quoted(value));
                }
                out.push('>');
                if !is_void(&e.name) {
                    write_to(&e.children, out);
                    *out += &format!("</{}>", e.name);
                }
            }
        }
    }
}

/// An address a note may have a link to.
pub fn safe_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    if let Some(place) = url.strip_prefix('#') {
        return place.bytes().all(|b| b.is_ascii_alphanumeric() || b":/_-=".contains(&b)).then(|| url.into());
    }
    // What a browser would skip before it reads the scheme.
    let probe: String = url.chars().filter(|c| !c.is_control() && *c != ' ').collect::<String>().to_lowercase();
    if ["http:", "https:", "mailto:", "tel:"].iter().any(|s| probe.starts_with(s)) {
        return Some(url.into());
    }
    let scheme = probe.split_once(':').is_some_and(|(s, _)| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
    (!scheme && !probe.starts_with("//")).then(|| url.into())
}

/// The bytes and the type of a `data:` picture.
pub fn data_picture(url: &str) -> Option<(Vec<u8>, String)> {
    use base64::Engine;
    let (kind, data) = url.trim().strip_prefix("data:image/")?.split_once(";base64,")?;
    let ext = kind.to_ascii_lowercase();
    let data: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp").then_some((bytes, ext))
}

fn clean_style(style: &str) -> String {
    let keep = style.split(';').filter_map(|d| {
        let (name, value) = d.split_once(':')?;
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        let low = value.to_ascii_lowercase().replace(' ', "");
        let bad = ["url(", "expression(", "javascript:", "<", ">", "\\"].iter().any(|b| low.contains(b));
        (!value.is_empty() && !bad && value.len() <= 200 && (STYLES.contains(&name.as_str()) || name == "list-style-type")).then(|| format!("{name}: {value}"))
    });
    keep.collect::<Vec<_>>().join("; ")
}

fn allowed(tag: &str, attr: &str) -> bool {
    matches!(
        (tag, attr),
        ("a", "href" | "title")
            | ("img", "src" | "alt" | "width" | "height" | "title")
            | ("td" | "th", "colspan" | "rowspan")
            | ("th", "scope")
            | ("col", "span" | "width")
            | ("ol", "start" | "type")
            | ("font", "color" | "face")
            | ("abbr", "title")
            | ("span", "contenteditable")
    )
}

fn is_asset(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    (2..=4).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn clean_element(e: Element) -> Element {
    let mut out = Element { name: e.name, attrs: Vec::new(), children: clean(e.children) };
    for (name, value) in e.attrs {
        let value = match name.as_str() {
            "style" => Some(clean_style(&value)).filter(|s| !s.is_empty()),
            "class" => Some(value.split_whitespace().filter(|c| c.strip_prefix("nt-").is_some_and(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))).collect::<Vec<_>>().join(" ")).filter(|c| !c.is_empty()),
            "data-asset" => Some(value).filter(|v| is_asset(v)),
            n if DATA.contains(&n) => Some(value).filter(|v| v.len() <= 20_000),
            n if !allowed(&out.name, n) => None,
            "href" => safe_url(&value),
            "src" => Some(value.trim().to_owned()).filter(|v| data_picture(v).is_some() || ["http://", "https://"].iter().any(|s| v.to_ascii_lowercase().starts_with(s))),
            "contenteditable" => Some(value).filter(|v| v == "false"),
            _ => Some(value),
        };
        if let Some(value) = value {
            out.attrs.push((name, value));
        }
    }
    if out.name == "a" && out.attr("href").is_some_and(|h| !h.starts_with('#')) {
        out.attrs.push(("target".into(), "_blank".into()));
        out.attrs.push(("rel".into(), "noopener noreferrer".into()));
    }
    if out.name == "font" {
        let style: Vec<String> = out.attrs.iter().filter_map(|(n, v)| Some(format!("{}: {v}", match n.as_str() { "color" => "color", "face" => "font-family", _ => return None }))).collect();
        let style = clean_style(&style.join(";"));
        out.name = "span".into();
        out.attrs = if style.is_empty() { Vec::new() } else { vec![("style".into(), style)] };
    }
    out
}

/// Leaves only what a note may hold.
pub fn clean(nodes: Vec<Node>) -> Vec<Node> {
    let mut out = Vec::new();
    for node in nodes {
        match node {
            Node::Text(_) => out.push(node),
            Node::Element(e) if DROP.contains(&e.name.as_str()) => {}
            Node::Element(e) if BLOCK.contains(&e.name.as_str()) || INLINE[..23].contains(&e.name.as_str()) => out.push(Node::Element(clean_element(e))),
            // A wrapper this app doesn't know: what is in it stays.
            Node::Element(e) => out.extend(clean(e.children)),
        }
    }
    out
}

pub fn sanitize(html: &str) -> String {
    write(&clean(parse(html)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_loose_html() {
        let same = |from: &str, to: &str| assert_eq!(write(&parse(from)), to);
        same("<P Class=a data-x='1 > 2'>Uno<p>Dos &eacute; &nbsp;&lt;", "<p class=\"a\" data-x=\"1 > 2\">Uno</p><p>Dos é &nbsp;&lt;</p>");
        same("<ul><li>a<ul><li>b</ul><li>c</ul>", "<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>");
        same("<table><tr><td>1<td>2<tr><td>3</table>x", "<table><tr><td>1</td><td>2</td></tr><tr><td>3</td></tr></table>x");
        same("a <!-- <b> --> b < c<br/>", "a  b &lt; c<br>");
        assert_eq!(find(&parse("<html><head><title>Uno &amp; dos</title></head>"), "title").unwrap().text(), "Uno & dos");
    }

    #[test]
    fn keeps_only_what_a_note_may_hold() {
        let same = |from: &str, to: &str| assert_eq!(sanitize(from), to);
        same("<section onclick=\"x()\"><p style=\"color: red; position: fixed\" id=\"p\" class=\"nt-x y\">a</p></section><script>alert(1)</script>", "<p style=\"color: red\" class=\"nt-x\">a</p>");
        same("<a href=\"java\tscript:x\">a</a><a href=\"https://x.y\">b</a><a href=\"#page=p1\">c</a>", "<a>a</a><a href=\"https://x.y\" target=\"_blank\" rel=\"noopener noreferrer\">b</a><a href=\"#page=p1\">c</a>");
        same("<font color=\"red\">a</font><img src=\"file:///c\"><img data-asset=\"../x.png\">", "<span style=\"color: red\">a</span><img><img>");
        same("<iframe src=x>a</iframe><p style=\"background-color: url(x)\">b", "<p>b</p>");
        assert_eq!(data_picture("data:image/png;base64,AAAA").unwrap().0, [0, 0, 0]);
    }
}
