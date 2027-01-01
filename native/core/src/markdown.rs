//! Notes to Markdown and back, with what the original covers: headings,
//! formats, links, pictures, lists, tasks, quotes, code, tables and rules.

use crate::html::{clean, parse, sanitize, Element, Node};
use crate::rich::find_tag;

// ------------------------------------------------------------ to Markdown

fn dest(url: &str) -> String {
    if url.contains(|c: char| c.is_whitespace() || "()<>".contains(c)) { format!("<{}>", url.replace('<', "%3C").replace('>', "%3E")) } else { url.into() }
}

fn slashed(text: &str, which: &str) -> String {
    text.chars().flat_map(|c| which.contains(c).then_some('\\').into_iter().chain([c])).collect()
}

fn inline(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        let e = match node {
            Node::Text(text) => {
                out += &slashed(&text.replace('\u{a0}', " "), "\\`*_[]~");
                continue;
            }
            Node::Element(e) => e,
        };
        if e.has_class("nt-tag") {
            continue;
        }
        if e.has_class("nt-math") {
            out += &format!("${}$", e.attr("data-tex").unwrap_or_default());
            continue;
        }
        if e.has_class("nt-file") {
            out += &format!("[{}]", e.attr("data-name").unwrap_or("attachment"));
            continue;
        }
        let inner = inline(&e.children);
        let style: String = e.attr("style").unwrap_or_default().replace(' ', "");
        let heavy = style.split(';').filter_map(|d| d.strip_prefix("font-weight:")).any(|w| w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600));
        let wrap = |with: &str| if inner.trim().is_empty() { inner.clone() } else { format!("{with}{inner}{with}") };
        out += &match e.name.as_str() {
            "br" => "  \n".into(),
            "b" | "strong" => wrap("**"),
            _ if heavy => wrap("**"),
            "i" | "em" => wrap("*"),
            _ if style.contains("font-style:italic") => wrap("*"),
            "s" | "strike" | "del" => wrap("~~"),
            _ if style.contains("line-through") => wrap("~~"),
            "code" | "kbd" => format!("`{}`", e.text()),
            "a" => format!("[{inner}]({})", dest(e.attr("href").unwrap_or_default())),
            "img" => format!("![{}]({})", slashed(e.attr("alt").unwrap_or_default(), "\\[]"), dest(e.attr("src").unwrap_or_default())),
            _ => inner.clone(),
        };
    }
    out
}

/// Keeps a line of text from being read back as a list, a quote or a heading.
fn plain_lines(text: &str) -> String {
    let line = |line: &str| {
        let body = line.trim_start();
        let lead = &line[..line.len() - body.len()];
        let hashes = body.bytes().take_while(|b| *b == b'#').count();
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        let spaced = |rest: &str| rest.starts_with(char::is_whitespace);
        if (1..=6).contains(&hashes) && spaced(&body[hashes..]) || body.starts_with(['-', '+', '>']) {
            format!("{lead}\\{body}")
        } else if digits > 0 && body[digits..].starts_with(['.', ')']) && spaced(&body[digits + 1..]) {
            format!("{lead}{}\\{}", &body[..digits], &body[digits..])
        } else {
            line.into()
        }
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

fn tag_prefix(block: &Element) -> String {
    let tag = block.children.iter().find_map(|n| match n { Node::Element(e) if e.has_class("nt-tag") => Some(e), _ => None });
    let Some((tag, known)) = tag.and_then(|t| Some((t, find_tag(t.attr("data-tag")?)?))) else { return String::new() };
    if known.check { if tag.attr("data-done") == Some("true") { "[x] ".into() } else { "[ ] ".into() } } else { format!("({}) ", known.label) }
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn list(el: &Element, depth: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut n: i64 = el.attr("start").and_then(|s| s.parse().ok()).filter(|n| *n != 0).unwrap_or(1);
    for child in &el.children {
        let Node::Element(li) = child else { continue };
        if matches!(li.name.as_str(), "ul" | "ol") {
            lines.extend(list(li, depth + 1));
            continue;
        }
        if li.name != "li" {
            continue;
        }
        let marker = if el.name == "ol" { format!("{n}.") } else { "-".into() };
        n += 1;
        let (mut text, mut nested) = (Vec::new(), Vec::new());
        for c in &li.children {
            match c {
                Node::Element(e) if matches!(e.name.as_str(), "ul" | "ol") => nested.extend(list(e, depth + 1)),
                Node::Element(e) if matches!(e.name.as_str(), "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => text.push(tag_prefix(e) + inline(&e.children).trim()),
                other => text.push(inline(std::slice::from_ref(other))),
            }
        }
        lines.push(format!("{}{marker} {}{}", "  ".repeat(depth), tag_prefix(li), words(&text.join(" "))));
        lines.extend(nested);
    }
    lines
}

fn rows<'a>(el: &'a Element, out: &mut Vec<&'a Element>) {
    for child in &el.children {
        if let Node::Element(e) = child {
            if e.name == "tr" { out.push(e) } else { rows(e, out) }
        }
    }
}

fn table(el: &Element) -> String {
    let mut all = Vec::new();
    rows(el, &mut all);
    let mut all: Vec<Vec<String>> = all.iter().map(|tr| tr.children.iter().filter_map(|c| match c { Node::Element(c) => Some(inline(&c.children).replace('|', "\\|").replace('\n', " ").trim().to_owned()), Node::Text(_) => None }).collect()).collect();
    let width = all.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return String::new();
    }
    all.iter_mut().for_each(|r| r.resize(width, String::new()));
    let mut out: Vec<String> = all.iter().map(|r| format!("| {} |", r.join(" | "))).collect();
    out.insert(1, format!("| {} |", vec!["---"; width].join(" | ")));
    out.join("\n")
}

fn is_block(node: &Node) -> bool {
    matches!(node, Node::Element(e) if matches!(e.name.as_str(), "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "blockquote" | "pre" | "table" | "hr" | "figure"))
}

fn blocks(nodes: &[Node]) -> String {
    let mut out: Vec<String> = Vec::new();
    for run in nodes.chunk_by(|a, b| !is_block(a) && !is_block(b)) {
        let e = match &run[0] {
            Node::Element(e) if is_block(&run[0]) => e,
            _ => {
                out.push(plain_lines(inline(run).trim()));
                continue;
            }
        };
        out.push(match e.name.as_str() {
            "ul" | "ol" => list(e, 0).join("\n"),
            "blockquote" => blocks(&e.children).split('\n').map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n"),
            "pre" => {
                let code = e.text();
                let code = code.strip_suffix('\n').unwrap_or(&code);
                let longest = code.split('\n').map(|l| l.bytes().take_while(|b| *b == b'`').count() + 1).max().unwrap_or(0);
                let fence = "`".repeat(longest.max(3));
                format!("{fence}\n{code}\n{fence}")
            }
            "table" => table(e),
            "hr" => "---".into(),
            "div" | "figure" if e.children.iter().any(is_block) => blocks(&e.children),
            "p" | "div" | "figure" => {
                let (prefix, text) = (tag_prefix(e), inline(&e.children));
                let text = text.trim();
                if prefix.starts_with('[') { format!("- {prefix}{text}") } else if prefix.is_empty() { plain_lines(text) } else { prefix + text }
            }
            heading => format!("{} {}{}", "#".repeat(heading[1..].parse().unwrap_or(1)), tag_prefix(e), inline(&e.children).trim()),
        });
    }
    out.retain(|b| !b.is_empty());
    out.join("\n\n")
}

pub fn from_html(html: &str) -> String {
    let mut out = blocks(&clean(parse(html)));
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out.trim().into()
}

// ------------------------------------------------------------ from Markdown

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// What is between parentheses, which may be in angle brackets or have
/// parentheses of its own, and what goes after.
fn address(rest: &str) -> Option<(&str, &str)> {
    if let Some(inner) = rest.strip_prefix("(<") {
        let end = inner.find(">)")?;
        return Some((&inner[..end], &inner[end + 2..]));
    }
    let inner = rest.strip_prefix('(')?;
    let mut depth = 0;
    for (i, c) in inner.char_indices() {
        match c {
            '(' if depth == 0 => depth = 1,
            ')' if depth == 1 => depth = 0,
            ')' => return (i > 0).then(|| (&inner[..i], &inner[i + 1..])),
            '(' => return None,
            c if c.is_whitespace() => return None,
            _ => {}
        }
    }
    None
}

/// Text between two marks, if it can be emphasized.
fn between<'a>(rest: &'a str, mark: &str) -> Option<(&'a str, &'a str)> {
    let inner = rest.strip_prefix(mark)?;
    let mut from = 0;
    loop {
        let end = from + inner[from..].find(mark)?;
        let (text, after) = (&inner[..end], &inner[end + mark.len()..]);
        // One star doesn't end at two, which are another thing.
        let single = mark.len() == 1;
        if end == 0 || (single && (text.starts_with(char::is_whitespace) || text.contains('\n'))) {
            return None;
        }
        if single && after.starts_with(mark) {
            from = end + 2;
            if from >= inner.len() {
                return None;
            }
            continue;
        }
        return Some((text, after));
    }
}

pub fn inline_html(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        let word = before.is_alphanumeric() || before == '_';
        let mut take = |html: String, after: &'_ str| {
            out.push_str(&html);
            after.len()
        };
        let left = match c {
            '\\' if rest[1..].starts_with(|c: char| "\\`*_[]~#+-.>)|".contains(c)) => Some(take(esc(&rest[1..2]), &rest[2..])),
            '`' => between(rest, "`").map(|(code, after)| take(format!("<code>{}</code>", esc(code)), after)),
            '!' if rest[1..].starts_with('[') => rest.find("](").and_then(|end| {
                let (src, after) = address(&rest[end + 1..])?;
                Some(take(format!("<img alt=\"{}\" src=\"{}\">", esc(&rest[2..end]), esc(src)), after))
            }),
            '[' => rest.find("](").filter(|end| *end > 1).and_then(|end| {
                let (to, after) = address(&rest[end + 1..])?;
                Some(take(format!("<a href=\"{}\">{}</a>", esc(to), inline_html(&rest[1..end])), after))
            }),
            '*' if rest.starts_with("**") => between(rest, "**").map(|(t, after)| take(format!("<b>{}</b>", inline_html(t)), after)),
            '_' if rest.starts_with("__") => between(rest, "__").map(|(t, after)| take(format!("<b>{}</b>", inline_html(t)), after)),
            '~' if rest.starts_with("~~") => between(rest, "~~").map(|(t, after)| take(format!("<s>{}</s>", inline_html(t)), after)),
            '*' if !word => between(rest, "*").map(|(t, after)| take(format!("<i>{}</i>", inline_html(t)), after)),
            '_' if !word => between(rest, "_").filter(|(_, after)| !after.starts_with(char::is_alphanumeric)).map(|(t, after)| take(format!("<i>{}</i>", inline_html(t)), after)),
            _ => None,
        };
        match left {
            Some(left) => rest = &rest[rest.len() - left..],
            None => {
                // All the same marks, or half of two would be read as one.
                let n = if "*_~`".contains(c) { rest.chars().take_while(|x| *x == c).count() } else { 1 };
                let used = c.len_utf8() * n;
                out.push_str(&esc(&rest[..used]));
                rest = &rest[used..];
            }
        }
        before = if left.is_some() { ')' } else { c };
    }
    out
}

fn task(done: bool) -> String {
    format!("<span class=\"nt-tag\" data-tag=\"todo\" data-done=\"{done}\" contenteditable=\"false\"></span>")
}

/// The spaces before it, whether it is numbered, its number and its text.
fn item(line: &str) -> Option<(usize, Option<u64>, &str)> {
    let body = line.trim_start();
    let lead = line[..line.len() - body.len()].replace('\t', "  ").len();
    let (number, rest) = match body.strip_prefix(['-', '*', '+']) {
        Some(rest) => (None, rest),
        None => {
            let digits = body.bytes().take_while(u8::is_ascii_digit).count();
            let rest = body[digits..].strip_prefix(['.', ')']).filter(|_| digits > 0)?;
            (Some(body[..digits].parse().unwrap_or(1)), rest)
        }
    };
    rest.starts_with(char::is_whitespace).then(|| (lead, number, rest.trim_start()))
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let n = line.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&n) && line[n..].starts_with(char::is_whitespace)).then(|| (n, line[n..].trim()))
}

fn is_row(line: &str) -> bool {
    let line = line.trim();
    line.len() > 1 && line.starts_with('|') && line.ends_with('|')
}

fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    let mut out = vec![String::new()];
    let mut before = ' ';
    for c in line.chars() {
        match c {
            '|' if before == '\\' => _ = out.last_mut().map(|o| { o.pop(); o.push('|'); }),
            '|' => out.push(String::new()),
            _ => out.last_mut().expect("starts with one").push(c),
        }
        before = c;
    }
    out.iter().map(|c| inline_html(c.trim())).collect()
}

pub fn to_html(md: &str) -> String {
    sanitize(&raw_html(md))
}

fn raw_html(md: &str) -> String {
    let md = md.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = md.split('\n').collect();
    let mut out = String::new();
    let mut lists: Vec<&str> = Vec::new();
    fn close(lists: &mut Vec<&str>, depth: usize, out: &mut String) {
        while lists.len() > depth {
            *out += &format!("</li></{}>", lists.pop().expect("longer than depth"));
        }
    }
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let fence = line.bytes().take_while(|b| *b == b'`').count();
        if let Some((depth, number, text)) = item(line).filter(|_| !is_rule(line)) {
            let depth = depth / 2 + 1;
            let tag = if number.is_some() { "ol" } else { "ul" };
            let (prefix, text) = match text.get(..3).filter(|_| text[3..].starts_with(char::is_whitespace)) {
                Some("[ ]") => (task(false), text[3..].trim_start()),
                Some("[x]" | "[X]") => (task(true), text[3..].trim_start()),
                _ => (String::new(), text),
            };
            if !prefix.is_empty() && depth == 1 && lists.is_empty() {
                out += &format!("<p>{prefix}{}</p>", inline_html(text));
                continue;
            }
            let first = match number {
                Some(n) if n > 1 => format!("<ol start=\"{n}\"><li>"),
                _ => format!("<{tag}><li>"),
            };
            if lists.len() < depth {
                while lists.len() < depth {
                    out += &if lists.len() == depth - 1 { first.clone() } else { format!("<{tag}><li>") };
                    lists.push(tag);
                }
            } else {
                close(&mut lists, depth, &mut out);
                if lists[depth - 1] == tag {
                    out += "</li><li>";
                } else {
                    close(&mut lists, depth - 1, &mut out);
                    out += &first;
                    lists.push(tag);
                }
            }
            out += &(prefix + &inline_html(text));
            continue;
        }
        close(&mut lists, 0, &mut out);
        if fence >= 3 {
            let ends = |l: &str| l.bytes().take_while(|b| *b == b'`').count() >= fence && l.trim_end().bytes().all(|b| b == b'`');
            let end = lines[i..].iter().position(|l| ends(l)).map_or(lines.len(), |n| i + n);
            out += &format!("<pre>{}</pre>", esc(&lines[i..end].join("\n")));
            i = end + 1;
        } else if let Some((n, text)) = heading(line) {
            out += &format!("<h{n}>{}</h{n}>", inline_html(text));
        } else if is_rule(line) {
            out += "<hr>";
        } else if is_row(line) && lines.get(i).is_some_and(|l| l.trim().trim_start_matches('|').trim_start().trim_start_matches(':').starts_with("---")) {
            let row = |line: &str, tag: &str| format!("<tr>{}</tr>", cells(line).into_iter().map(|c| format!("<{tag}>{c}</{tag}>")).collect::<String>());
            out += &format!("<table><tbody>{}", row(line, "th"));
            i += 1;
            while i < lines.len() && is_row(lines[i]) {
                out += &row(lines[i], "td");
                i += 1;
            }
            out += "</tbody></table>";
        } else if line.starts_with('>') {
            let end = lines[i..].iter().position(|l| !l.starts_with('>')).map_or(lines.len(), |n| i + n);
            let inside: Vec<&str> = lines[i - 1..end].iter().map(|l| l[1..].strip_prefix(char::is_whitespace).unwrap_or(&l[1..])).collect();
            out += &format!("<blockquote>{}</blockquote>", raw_html(&inside.join("\n")));
            i = end;
        } else if !line.trim().is_empty() {
            let other = |l: &&str| l.trim().is_empty() || heading(l).is_some() || l.starts_with("```") || l.starts_with('>') || item(l).is_some() || l.trim_start().starts_with('|');
            let end = lines[i..].iter().position(other).map_or(lines.len(), |n| i + n);
            out += &format!("<p>{}</p>", lines[i - 1..end].iter().map(|l| inline_html(l.trim_end())).collect::<Vec<_>>().join("<br>"));
            i = end;
        }
    }
    close(&mut lists, 0, &mut out);
    out
}

fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 3 && ["-", "*", "_"].iter().any(|c| line.chars().all(|x| c.starts_with(x)))
}

/// The title of a file that starts with a first level heading, and the rest.
pub fn title(text: &str) -> (Option<String>, &str) {
    let body = text.trim_start();
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    match first.strip_prefix('#').filter(|t| t.starts_with([' ', '\t']) && !t.trim().is_empty()) {
        Some(title) => {
            let mut out = String::new();
            let mut chars = title.trim().chars().peekable();
            while let Some(c) = chars.next() {
                if c != '\\' || !chars.peek().is_some_and(|n| "\\`*_[]~#+-.>)".contains(*n)) {
                    out.push(c);
                }
            }
            (Some(out), rest)
        }
        None => (None, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_as_the_original() {
        // Made by the original's code: see tests/exchange.mjs.
        let all: serde_json::Value = serde_json::from_str(include_str!("../tests/exchange.json")).unwrap();
        for case in all["toMarkdown"].as_array().unwrap() {
            assert_eq!(from_html(case[0].as_str().unwrap()), case[1].as_str().unwrap(), "{}", case[0]);
        }
        for case in all["toHtml"].as_array().unwrap() {
            assert_eq!(to_html(case[0].as_str().unwrap()), case[1].as_str().unwrap(), "{}", case[0]);
        }
        assert_eq!(title("# A \\* b\r\nc"), (Some("A * b".into()), "c"));
        assert_eq!(title("## A"), (None, "## A"));
    }
}
