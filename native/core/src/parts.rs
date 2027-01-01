//! A note split into what can be edited and what is only shown. What is only
//! shown keeps its HTML as it was.

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::notes::text;
use crate::rich::{attr, decode, is_void, tokens, Rich, Token};

pub enum Part {
    Text(Rich),
    Picture { html: String, asset: String, width: f32 },
    Table { html: String, rows: Vec<Vec<Cell>> },
    Other { html: String, text: String },
}

#[derive(Clone, Default)]
pub struct Cell {
    pub text: String,
    pub bold: bool,
}

/// The top-level elements of a note, each as written.
fn top_level(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start, mut at) = (0_usize, 0, 0);
    for token in tokens(html) {
        let rest = &html[at..];
        let used = match token {
            Token::Text(_) => rest.find('<').unwrap_or(rest.len()),
            Token::Open(name, raw) => {
                if !is_void(name) {
                    depth += 1;
                }
                raw.len()
            }
            Token::Close(_) => {
                depth = depth.saturating_sub(1);
                rest.find('>').map_or(rest.len(), |i| i + 1)
            }
        };
        at += used;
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
    let other = || Part::Other { html: html.into(), text: plain(html) };
    let images: Vec<_> = tokens(html).into_iter().filter_map(|t| if let Token::Open("img", raw) = t { Some(raw.to_owned()) } else { None }).collect();
    if let ([image], "") = (&images[..], plain(html).as_str()) {
        if let Some(asset) = attr(image, "data-asset").filter(|a| !a.ends_with(".sealed")) {
            let width = css(image, "width").and_then(|w| w.trim_end_matches("px").parse().ok()).or_else(|| attr(image, "width")?.parse().ok());
            return Part::Picture { html: html.into(), asset, width: width.unwrap_or(0.0) };
        }
    }
    if html.starts_with("<table") && !html.contains("<img") && !html.contains("colspan") && !html.contains("rowspan") && !html[6..].contains("<table") {
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        for token in tokens(html) {
            match token {
                Token::Open("tr", _) => rows.push(Vec::new()),
                Token::Open(kind @ ("td" | "th"), _) => {
                    if let Some(row) = rows.last_mut() {
                        row.push(Cell { text: String::new(), bold: kind == "th" });
                    }
                }
                Token::Text(t) => {
                    if let Some(cell) = rows.last_mut().and_then(|r| r.last_mut()) {
                        cell.text.push_str(&t);
                    }
                }
                Token::Open(kind @ ("b" | "strong" | "p" | "div" | "br"), _) => {
                    if let Some(cell) = rows.last_mut().and_then(|r| r.last_mut()) {
                        cell.bold |= matches!(kind, "b" | "strong");
                        if !matches!(kind, "b" | "strong") && !cell.text.is_empty() {
                            cell.text.push('\n');
                        }
                    }
                }
                _ => {}
            }
        }
        return Part::Table { html: html.into(), rows };
    }
    other()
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
        let kinds: Vec<_> = parts.iter().map(|p| match p { Part::Text(_) => 't', Part::Picture { .. } => 'p', Part::Table { .. } => 'g', Part::Other { .. } => 'o' }).collect();
        assert_eq!(kinds, ['t', 'g', 'p', 't', 'o']);
        let back: String = parts.iter().map(|p| match p {
            Part::Text(rich) => rich.html(),
            Part::Picture { html, .. } | Part::Table { html, .. } | Part::Other { html, .. } => html.clone(),
        }).collect();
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
