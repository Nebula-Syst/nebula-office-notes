//! A note split into what can be edited and what is only shown. What is only
//! shown keeps its HTML as it was.

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::grid::Grid;
use crate::notes::text;
use crate::rich::{attr, decode, is_void, tokens, Rich, Token};

pub enum Part {
    Text(Rich),
    Table(Grid),
    Other { html: String, text: String },
}

impl Part {
    pub fn html(&self) -> String {
        match self {
            Self::Text(rich) => rich.html(),
            Self::Table(grid) => grid.html(),
            Self::Other { html, .. } => html.clone(),
        }
    }
}

/// The pieces a tag or a run of text is written in, with each as written.
pub(crate) fn pieces(html: &str) -> Vec<(Token<'_>, &str)> {
    let mut at = 0;
    tokens(html)
        .into_iter()
        .map(|token| {
            let rest = &html[at..];
            let used = match &token {
                Token::Text(_) => rest.find('<').unwrap_or(rest.len()),
                Token::Open(_, raw) => rest.find(raw).map_or(rest.len(), |i| i + raw.len()),
                Token::Close(_) => rest.find("</").and_then(|i| Some(i + rest[i..].find('>')? + 1)).unwrap_or(rest.len()),
            };
            at += used;
            (token, &rest[..used])
        })
        .collect()
}

/// The top-level elements of a note, each as written.
fn top_level(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start, mut at) = (0_usize, 0, 0);
    for (token, raw) in pieces(html) {
        match token {
            Token::Open(name, _) if !is_void(name) => depth += 1,
            Token::Close(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        at += raw.len();
        if depth == 0 {
            out.push(&html[start..at]);
            start = at;
        }
    }
    if start < html.len() {
        out.push(&html[start..]);
    }
    out
}

pub fn plain(html: &str) -> String {
    let mut out = String::new();
    for token in tokens(html) {
        match token {
            Token::Text(t) => out.push_str(&t),
            Token::Open("br", _) => out.push('\n'),
            Token::Open(_, raw) => {
                if let Some(t) = attr(raw, "data-tex").or_else(|| attr(raw, "data-name")) {
                    out.push_str(&t);
                }
            }
            Token::Close("p" | "div" | "li" | "tr") => out.push('\n'),
            Token::Close(_) => {}
        }
    }
    out.trim().into()
}

pub fn css(tag: &str, property: &str) -> Option<String> {
    attr(tag, "style")?.split(';').find_map(|d| d.split_once(':').filter(|(k, _)| k.trim() == property).map(|(_, v)| v.trim().to_owned()))
}

fn part(html: &str) -> Part {
    if let Some(rich) = Rich::parse(html) {
        return Part::Text(rich);
    }
    match Grid::parse(html) {
        Some(grid) => Part::Table(grid),
        None => Part::Other { html: html.into(), text: plain(html) },
    }
}

pub fn parts(html: &str) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    let mut run = String::new();
    for element in top_level(html) {
        if Rich::parse(element).is_some() {
            run.push_str(element);
            continue;
        }
        if !run.trim().is_empty() {
            out.push(part(&run));
        }
        run.clear();
        out.push(part(element));
    }
    if !run.trim().is_empty() || out.is_empty() {
        out.push(part(&run));
    }
    out
}

/// Text as the search compares it: without accents or capitals.
pub fn fold(text: &str) -> String {
    text.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(char::to_lowercase).collect()
}

/// The text around the first of some folded words, and where they are in it.
pub fn snippet(text: &str, words: &[String]) -> (String, Vec<std::ops::Range<usize>>) {
    const AROUND: usize = 60;
    let flat: Vec<char> = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    // Each folded letter and the one it comes from.
    let mut folded: Vec<(char, usize)> = Vec::with_capacity(flat.len());
    for (i, c) in flat.iter().enumerate() {
        // Most letters need no table.
        if c.is_ascii() {
            folded.push((c.to_ascii_lowercase(), i));
        } else {
            folded.extend(fold(c.encode_utf8(&mut [0; 4])).chars().map(|f| (f, i)));
        }
    }
    let find = |word: &str, from: usize| {
        let word: Vec<char> = word.chars().collect();
        folded[from..].windows(word.len().max(1)).position(|w| w.iter().map(|p| p.0).eq(word.iter().copied())).map(|i| (from + i, from + i + word.len()))
    };
    let first = words.iter().filter_map(|w| find(w, 0)).map(|(a, _)| folded[a].1).min().unwrap_or(0);
    let (start, end) = (first.saturating_sub(AROUND), flat.len().min(first + AROUND));
    let mut out = String::from(if start > 0 { "…" } else { "" });
    let mut at = Vec::with_capacity(end - start + 1);
    for c in &flat[start..end] {
        at.push(out.len());
        out.push(*c);
    }
    at.push(out.len());
    if end < flat.len() {
        out.push('…');
    }
    let mut marks = Vec::new();
    for word in words {
        let mut from = 0;
        while let Some((a, b)) = find(word, from) {
            let (a, last) = (folded[a].1, folded[b - 1].1 + 1);
            from = b;
            if a >= end {
                break;
            }
            if a >= start && last <= end {
                marks.push(at[a - start]..at[last - start]);
            }
        }
    }
    marks.sort_by_key(|m| m.start);
    marks.dedup_by(|b, a| b.start < a.end);
    (out, marks)
}

/// The text of a stored page, for the search.
pub fn page_text(page: &Value) -> String {
    let notes = page["outlines"].as_array().into_iter().flatten().map(|o| plain(text(o, "html")));
    std::iter::once(decode(text(page, "title"))).chain(notes).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn splits_a_note_and_puts_it_back() {
        let html = "<p>a</p><p>b</p><table><tbody><tr><td>x</td><td>y</td></tr></tbody></table><p><img data-asset=\"a1.jpg\" style=\"width: 320px\"></p><ul><li>c</li></ul><pre>k</pre>";
        let parts = parts(html);
        let kinds: Vec<_> = parts.iter().map(|p| match p { Part::Text(_) => 't', Part::Table(_) => 'g', Part::Other { .. } => 'o' }).collect();
        assert_eq!(kinds, ['t', 'g', 't', 'o']);
        let back: String = parts.iter().map(Part::html).collect();
        assert_eq!(back, html);
        assert_eq!(page_text(&json!({ "title": "t", "outlines": [{ "html": html }] })), "t\na\nb\nxy\n\nc\nk");
    }

    #[test]
    fn search_ignores_accents_and_capitals() {
        assert_eq!(fold("LÍNEA Ñandú"), "linea nandu");
    }

    #[test]
    fn cuts_a_result_around_its_words() {
        let (text, marks) = snippet(&format!("{} La Línea ñ {}", "x ".repeat(80), "y ".repeat(80)), &["linea".into(), "n".into()]);
        assert!(text.starts_with('…') && text.ends_with('…'));
        assert_eq!(marks.iter().map(|m| &text[m.clone()]).collect::<Vec<_>>(), ["Línea", "ñ"]);
        assert_eq!(snippet("", &["a".into()]), (String::new(), Vec::new()));
    }

    /// NOTAS=<folder> cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn time_of_a_search() {
        let files = nebula_storage::Storage::open(std::env::var("NOTAS").unwrap()).unwrap();
        let t = std::time::Instant::now();
        let raw: Vec<_> = files.list("pages").unwrap().into_iter().filter_map(|e| files.read(&format!("pages/{}", e.name)).unwrap()).collect();
        println!("leer {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let json: Vec<Value> = raw.iter().map(|b| serde_json::from_slice(b).unwrap()).collect();
        println!("json {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let texts: Vec<String> = json.iter().map(page_text).collect();
        println!("html {:?}", t.elapsed());
        let t = std::time::Instant::now();
        println!("{} con linea", texts.iter().filter(|t| fold(t).contains("linea")).count());
        println!("plegar y buscar {:?}", t.elapsed());
    }
}
