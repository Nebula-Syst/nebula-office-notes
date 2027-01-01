//! Note text as the editor needs it: one string, the inline tags each character
//! sits in, and the block each paragraph belongs to. Tags are kept as written,
//! so what this editor doesn't know survives a round trip.

use std::ops::Range;
use std::rc::Rc;

type Tag = Rc<str>;

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub(crate) id: u32,
    pub tag: Tag,
}

impl Block {
    pub fn id(&self) -> u32 {
        self.id
    }
}

/// A line of text. Two lines in the same blocks are parted by a `<br>`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Para {
    pub blocks: Vec<Block>,
    /// Ends in the `<br>` a browser leaves to give an empty paragraph height.
    pub(crate) filler: bool,
}

/// The character that stands for a picture or an attached file.
pub const OBJECT: char = '\u{fffc}';

/// The element of an equation.
pub fn equation(tex: &str) -> String {
    let tex = escape(tex).replace('"', "&quot;");
    format!("<span class=\"nt-math\" data-tex=\"{tex}\" contenteditable=\"false\">")
}

/// What an [`OBJECT`] stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    /// Without a width, it is shown as wide as it is.
    Picture { asset: String, width: Option<f32> },
    File { asset: String, name: String, size: u64, kind: String },
    Equation { tex: String },
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mark {
    pub tags: Vec<Tag>,
    /// The character stands for this whole element (a note tag, a picture or a file).
    pub atom: Option<Tag>,
}

#[derive(Clone, Default)]
pub struct Rich {
    pub text: String,
    /// Runs of characters with the same mark, in order: `(characters, mark)`.
    pub runs: Vec<(usize, Rc<Mark>)>,
    pub paras: Vec<Para>,
    pub(crate) next_id: u32,
}

pub enum Token<'a> {
    Open(&'a str, &'a str),
    Close(&'a str),
    Text(String),
}

/// Splits stored HTML, which a browser wrote and is well formed.
pub fn tokens(html: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(body) = rest.strip_prefix('<') {
            let Some(end) = tag_end(body) else { break };
            let inner = &body[..end];
            if let Some(name) = inner.strip_prefix('/') {
                out.push(Token::Close(name.trim()));
            } else if !inner.starts_with('!') {
                let name = inner.split([' ', '/', '\n', '\t']).next().unwrap_or_default();
                out.push(Token::Open(name, &rest[..end + 2]));
            }
            rest = &body[end + 1..];
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            out.push(Token::Text(decode(&rest[..end])));
            rest = &rest[end..];
        }
    }
    out
}

/// Where a tag closes, skipping any `>` inside a quoted attribute.
fn tag_end(body: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in body.bytes().enumerate() {
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (None, b'"' | b'\'') => quote = Some(c),
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

pub fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest.find(';').filter(|end| *end < 12).and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                _ if !name.starts_with('#') => named(name)?,
                _ => {
                    let n = name.strip_prefix('#')?;
                    let code = n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?;
                    char::from_u32(code)?
                }
            };
            Some((c, end + 1))
        });
        let (c, used) = known.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[used..];
    }
    out.push_str(rest);
    out
}

/// The letters HTML names, as pages from elsewhere have them.
fn named(name: &str) -> Option<char> {
    const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
    const MORE: [(&str, char); 22] = [
        ("ensp", '\u{2002}'), ("emsp", '\u{2003}'), ("thinsp", '\u{2009}'), ("zwnj", '\u{200c}'), ("zwj", '\u{200d}'), ("ndash", '–'), ("mdash", '—'), ("lsquo", '‘'), ("rsquo", '’'), ("sbquo", '‚'), ("ldquo", '“'),
        ("rdquo", '”'), ("bdquo", '„'), ("bull", '•'), ("hellip", '…'), ("lsaquo", '‹'), ("rsaquo", '›'), ("euro", '€'), ("trade", '™'), ("larr", '←'), ("rarr", '→'), ("minus", '−'),
    ];
    let latin = LATIN.split(' ').position(|n| n == name).and_then(|i| char::from_u32(160 + i as u32));
    latin.or_else(|| MORE.iter().find(|m| m.0 == name).map(|m| m.1))
}

fn encode(c: char, out: &mut String) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '\u{a0}' => out.push_str("&nbsp;"),
        _ => out.push(c),
    }
}

/// Text as it goes in a page.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    text.chars().for_each(|c| encode(c, &mut out));
    out
}

/// The value of an attribute in a tag as written.
pub fn attr(tag: &str, name: &str) -> Option<String> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(decode(&tag[at..at + tag[at..].find('"')?]))
}

pub fn name(tag: &str) -> &str {
    tag.trim_start_matches('<').split([' ', '>', '/']).next().unwrap_or_default()
}

pub fn is_void(name: &str) -> bool {
    matches!(name, "br" | "img" | "hr" | "col")
}

fn is_block(name: &str) -> bool {
    is_cell(name) || matches!(name, "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "li" | "blockquote")
}

/// The text of a table's cell, with the cell itself as its outer block.
fn is_cell(name: &str) -> bool {
    matches!(name, "td" | "th")
}

fn is_inline(name: &str) -> bool {
    matches!(name, "span" | "a" | "b" | "strong" | "i" | "em" | "u" | "s" | "strike" | "del" | "ins" | "sub" | "sup" | "code" | "mark" | "font" | "small" | "kbd" | "cite" | "q" | "abbr")
}

/// A mark for a whole paragraph.
pub struct NoteTag {
    pub id: &'static str,
    pub label: &'static str,
    /// The line icon drawn in the note.
    pub icon: &'static str,
    /// It can be ticked.
    pub check: bool,
    pub color: &'static str,
}

const fn note_tag(id: &'static str, label: &'static str, icon: &'static str, check: bool, color: &'static str) -> NoteTag {
    NoteTag { id, label, icon, check, color }
}

pub const NOTE_TAGS: [NoteTag; 26] = [
    note_tag("todo", "To Do", "todo", true, "#2f6fd0"),
    note_tag("important", "Important", "star", false, "#d4a106"),
    note_tag("question", "Question", "question", false, "#7e2fa8"),
    note_tag("remember", "Remember for later", "highlight", false, "#a07a00"),
    note_tag("definition", "Definition", "highlight", false, "#2b8a3e"),
    note_tag("highlight", "Highlight", "highlight", false, "#b8860b"),
    note_tag("contact", "Contact", "user", false, "#2f6fd0"),
    note_tag("address", "Address", "house", false, "#2f6fd0"),
    note_tag("phone", "Phone number", "phone", false, "#2f6fd0"),
    note_tag("website", "Website to visit", "globe", false, "#2f6fd0"),
    note_tag("idea", "Idea", "tellMe", false, "#d4a106"),
    note_tag("password", "Password", "key", false, "#6b6b6b"),
    note_tag("critical", "Critical", "critical", false, "#c42b1c"),
    note_tag("projectA", "Project A", "flag", false, "#c42b1c"),
    note_tag("projectB", "Project B", "flag", false, "#d4a106"),
    note_tag("movie", "Movie to see", "film", false, "#6b6b6b"),
    note_tag("book", "Book to read", "book", false, "#6b6b6b"),
    note_tag("music", "Music to listen to", "music", false, "#6b6b6b"),
    note_tag("source", "Source for article", "fileText", false, "#2f6fd0"),
    note_tag("discuss", "Discuss with manager", "users", false, "#2b8a3e"),
    note_tag("email", "Send in email", "mail", false, "#2f6fd0"),
    note_tag("meeting", "Schedule meeting", "date", true, "#2f6fd0"),
    note_tag("callback", "Call back", "phoneCall", true, "#2f6fd0"),
    note_tag("priority1", "To Do priority 1", "todo", true, "#c42b1c"),
    note_tag("priority2", "To Do priority 2", "todo", true, "#d4a106"),
    note_tag("client", "Client request", "briefcase", true, "#2f6fd0"),
];

pub fn find_tag(id: &str) -> Option<&'static NoteTag> {
    NOTE_TAGS.iter().find(|t| t.id == id)
}

/// The line icon and color of a note tag, as written in the note.
pub fn tag_icon(raw: &str) -> (&'static str, &'static str) {
    let Some(tag) = attr(raw, "data-tag").and_then(|id| find_tag(&id)) else { return ("flag", "#6b6b6b") };
    let done = tag.check && attr(raw, "data-done").as_deref() == Some("true");
    (if done { "todoDone" } else { tag.icon }, tag.color)
}

/// A tag as written, with one of its styles set or taken out.
pub(crate) fn with_css(tag: &str, property: &str, value: Option<&str>) -> Tag {
    let old = attr(tag, "style").unwrap_or_default();
    let mut all: Vec<String> = old.split(';').map(str::trim).filter(|d| !d.is_empty() && d.split(':').next().is_some_and(|k| k.trim() != property)).map(Into::into).collect();
    all.extend(value.map(|v| format!("{property}: {v}")));
    let style = all.join("; ").replace('&', "&amp;").replace('"', "&quot;");
    let bare = match tag.find(" style=\"") {
        Some(at) => {
            let end = tag[at + 8..].find('"').map_or(tag.len() - 1, |i| at + 9 + i);
            format!("{}{}", &tag[..at], &tag[end..])
        }
        None => tag.to_owned(),
    };
    if style.is_empty() { bare.into() } else { format!("{} style=\"{style}\">", bare.trim_end_matches('>')).into() }
}

/// The character shown for a note tag.
fn tag_glyph(tag: &str) -> char {
    match attr(tag, "data-tag").and_then(|id| find_tag(&id)) {
        Some(known) if known.check => {
            if attr(tag, "data-done").as_deref() == Some("true") { '☑' } else { '☐' }
        }
        _ => '⚑',
    }
}

impl Rich {
    /// `None` when the HTML has something this editor can't edit.
    pub fn parse(html: &str) -> Option<Self> {
        let mut rich = Self::default();
        let mut blocks: Vec<Block> = Vec::new();
        let mut inline: Vec<Tag> = Vec::new();
        // Whether the open paragraph already has the current blocks.
        let mut placed = false;
        let mut in_tag = false;
        for token in tokens(html) {
            match token {
                Token::Open("br", _) => {
                    rich.place(&blocks, &mut placed);
                    rich.append('\n', &inline, None);
                    rich.paras.push(Para { blocks: blocks.clone(), filler: false });
                }
                Token::Open("span", raw) if raw.contains("\"nt-tag\"") => {
                    rich.place(&blocks, &mut placed);
                    rich.append(tag_glyph(raw), &inline, Some(raw.into()));
                    in_tag = true;
                }
                Token::Open("img", raw) if attr(raw, "data-asset").is_some() => {
                    rich.place(&blocks, &mut placed);
                    rich.append(OBJECT, &inline, Some(raw.into()));
                }
                Token::Open("span", raw) if raw.contains("\"nt-file\"") || raw.contains("\"nt-math\"") => {
                    rich.place(&blocks, &mut placed);
                    rich.append(OBJECT, &inline, Some(raw.into()));
                    in_tag = true;
                }
                Token::Open(name, raw) if is_block(name) => {
                    if !inline.is_empty() {
                        return None;
                    }
                    rich.next_id += 1;
                    blocks.push(Block { id: rich.next_id, tag: raw.into() });
                    placed = false;
                    if !matches!(name, "ul" | "ol") {
                        rich.place(&blocks, &mut placed);
                    }
                }
                Token::Open(name, raw) if is_inline(name) && !raw.contains("\"nt-") => inline.push(raw.into()),
                Token::Open(..) => return None,
                Token::Close(name) if is_block(name) => {
                    blocks.pop()?;
                    rich.drop_filler();
                    placed = false;
                }
                Token::Close(_) if in_tag => in_tag = false,
                Token::Close(_) => {
                    inline.pop()?;
                }
                Token::Text(text) => {
                    if in_tag || (!placed && text.trim_matches([' ', '\n', '\t']).is_empty()) {
                        continue;
                    }
                    rich.place(&blocks, &mut placed);
                    for c in text.chars() {
                        rich.append(if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c }, &inline, None);
                    }
                }
            }
        }
        if rich.paras.is_empty() {
            rich.next_id += 1;
            rich.paras.push(Para { blocks: vec![Block { id: rich.next_id, tag: "<p>".into() }], filler: false });
        }
        Some(rich)
    }

    /// Starts a paragraph in the open blocks, unless one is open.
    fn place(&mut self, blocks: &[Block], placed: &mut bool) {
        if *placed {
            return;
        }
        *placed = true;
        // `<li><p>`: the inner block takes over the line its parent opened.
        if let Some(last) = self.paras.last_mut() {
            let empty = self.text.is_empty() || self.text.ends_with('\n');
            if empty && !last.filler && last.blocks.len() < blocks.len() && blocks.starts_with(&last.blocks) {
                last.blocks = blocks.to_vec();
                return;
            }
            self.append('\n', &[], None);
        }
        self.paras.push(Para { blocks: blocks.to_vec(), filler: false });
    }

    /// The last `<br>` of a block shows no line of its own.
    fn drop_filler(&mut self) {
        let n = self.paras.len();
        if n >= 2 && self.text.ends_with('\n') && !self.paras[n - 1].filler && self.paras[n - 1].blocks == self.paras[n - 2].blocks {
            self.paras.pop();
            self.paras[n - 2].filler = true;
            let end = self.len();
            self.cut(end - 1..end);
        }
    }

    fn append(&mut self, c: char, tags: &[Tag], atom: Option<Tag>) {
        self.text.push(c);
        match self.runs.last_mut() {
            Some((n, mark)) if atom.is_none() && mark.atom.is_none() && mark.tags == tags => *n += 1,
            _ => self.runs.push((1, Rc::new(Mark { tags: tags.to_vec(), atom }))),
        }
    }

    pub fn len(&self) -> usize {
        self.runs.iter().map(|r| r.0).sum()
    }

    pub fn html(&self) -> String {
        let mut out = String::with_capacity(self.text.len() * 2);
        let mut open: Vec<Tag> = Vec::new();
        let mut chars = self.text.chars();
        let mut line = 0;
        let close = |tags: &mut Vec<Tag>, keep: usize, out: &mut String| {
            while tags.len() > keep {
                let tag = tags.pop().expect("longer than keep");
                out.push_str(&format!("</{}>", name(&tag)));
            }
        };
        let enter = |from: &[Block], to: &[Block], out: &mut String| {
            let same = from.iter().zip(to).take_while(|(a, b)| a.id == b.id).count();
            for block in from[same..].iter().rev() {
                out.push_str(&format!("</{}>", name(&block.tag)));
            }
            for block in &to[same..] {
                out.push_str(&block.tag);
            }
        };
        enter(&[], &self.paras[0].blocks, &mut out);
        for (n, mark) in &self.runs {
            for c in chars.by_ref().take(*n) {
                if c == '\n' {
                    let (now, next) = (&self.paras[line], &self.paras[line + 1]);
                    line += 1;
                    if now.blocks == next.blocks {
                        let same = open.iter().zip(&mark.tags).take_while(|(a, b)| a == b).count();
                        close(&mut open, same, &mut out);
                        out.push_str("<br>");
                        continue;
                    }
                    close(&mut open, 0, &mut out);
                    if now.filler {
                        out.push_str("<br>");
                    }
                    enter(&now.blocks, &next.blocks, &mut out);
                    continue;
                }
                let same = open.iter().zip(&mark.tags).take_while(|(a, b)| a == b).count();
                close(&mut open, same, &mut out);
                for tag in &mark.tags[same..] {
                    out.push_str(tag);
                    open.push(tag.clone());
                }
                match &mark.atom {
                    Some(raw) => {
                        out.push_str(raw);
                        if !is_void(name(raw)) {
                            out.push_str("</span>");
                        }
                    }
                    None => encode(c, &mut out),
                }
            }
        }
        close(&mut open, 0, &mut out);
        let last = &self.paras[line];
        if last.filler {
            out.push_str("<br>");
        }
        enter(&last.blocks, &[], &mut out);
        out
    }

    /// The character a byte belongs to.
    pub fn chars(&self, byte: usize) -> usize {
        self.text[..byte].chars().count()
    }

    /// Changes the text of a range, touching only what is different, so the
    /// rest keeps its format. For boxes that only say what they hold now.
    pub fn rewrite(&mut self, range: Range<usize>, new: &str) {
        let old: Vec<char> = self.text.chars().skip(range.start).take(range.len()).collect();
        let new: Vec<char> = new.chars().collect();
        let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
        let at = range.start + head;
        if old.len() > head + tail {
            self.remove(at..range.start + old.len() - tail);
        }
        if new.len() > head + tail {
            self.insert(&new[head..new.len() - tail].iter().collect::<String>(), at);
        }
    }

    /// Which paragraph a character is in.
    pub fn para_at(&self, at: usize) -> usize {
        self.text.chars().take(at).filter(|c| *c == '\n').count()
    }

    pub fn mark_at(&self, at: usize) -> Option<&Rc<Mark>> {
        let mut start = 0;
        self.runs.iter().find_map(|(n, mark)| {
            start += n;
            (at < start).then_some(mark)
        })
    }

    pub fn bytes(&self, at: usize) -> usize {
        self.text.char_indices().nth(at).map_or(self.text.len(), |(i, _)| i)
    }

    /// The run that starts at a character, splitting one if needed.
    pub(crate) fn split(&mut self, at: usize) -> usize {
        let mut start = 0;
        for i in 0..self.runs.len() {
            if start == at {
                return i;
            }
            let (n, mark) = self.runs[i].clone();
            if at < start + n {
                self.runs[i].0 = at - start;
                self.runs.insert(i + 1, (start + n - at, mark));
                return i + 1;
            }
            start += n;
        }
        self.runs.len()
    }

    /// Joins neighbours that look the same again.
    pub(crate) fn join(&mut self) {
        self.runs.dedup_by(|b, a| {
            let same = a.1.atom.is_none() && a.1 == b.1;
            if same {
                a.0 += b.0;
            }
            same
        });
    }

    pub(crate) fn cut(&mut self, range: Range<usize>) {
        let (from, to) = (self.split(range.start), self.split(range.end));
        self.runs.drain(from..to);
        let bytes = self.bytes(range.start)..self.bytes(range.end);
        self.text.drain(bytes);
        self.join();
    }

    pub fn remove(&mut self, range: Range<usize>) {
        let (first, last) = (self.para_at(range.start), self.para_at(range.end));
        self.paras.drain(first + 1..last + 1);
        self.cut(range);
    }

    pub fn insert(&mut self, text: &str, at: usize) -> usize {
        let text: String = text.chars().filter(|c| !matches!(*c, '\r' | OBJECT)).collect();
        self.put(&text, at)
    }

    fn put(&mut self, text: &str, at: usize) -> usize {
        let count = text.chars().count();
        if count == 0 {
            return 0;
        }
        // New text looks like the text before it.
        let before = at.checked_sub(1).and_then(|i| self.mark_at(i)).or_else(|| self.mark_at(at));
        let tags = before.map(|m| m.tags.clone()).unwrap_or_default();
        let line = self.para_at(at);
        let added = text.matches('\n').count();
        for i in 0..added {
            let mut para = self.paras[line].clone();
            // Lines of a cell are parted by a `<br>`.
            if let Some(leaf) = para.blocks.last_mut().filter(|b| !is_cell(name(&b.tag))) {
                self.next_id += 1;
                leaf.id = self.next_id;
                // Enter after a heading goes on as plain text.
                if name(&leaf.tag).starts_with('h') {
                    leaf.tag = "<p>".into();
                }
            }
            self.paras.insert(line + 1 + i, para);
        }
        let run = self.split(at);
        self.runs.insert(run, (count, Rc::new(Mark { tags, atom: None })));
        let byte = self.bytes(at);
        self.text.insert_str(byte, text);
        self.join();
        // A browser gives an empty paragraph no height without its `<br>`.
        for (para, text) in self.paras.iter_mut().zip(self.text.split('\n')).skip(line).take(added + 1) {
            para.filler = text.is_empty();
        }
        count
    }

    /// Puts an element in the text, such as a picture or a file.
    pub fn insert_object(&mut self, raw: &str, at: usize) {
        self.put(OBJECT.encode_utf8(&mut [0; 4]), at);
        let run = self.split(at);
        self.split(at + 1);
        self.runs[run].1 = Rc::new(Mark { tags: Vec::new(), atom: Some(raw.into()) });
    }

    /// The element of a picture, a file or an equation, as written.
    pub fn raw_at(&self, at: usize) -> Option<&str> {
        self.mark_at(at)?.atom.as_deref()
    }

    /// Writes the element at a character another way.
    pub fn set_raw(&mut self, at: usize, raw: &str) {
        if self.raw_at(at).is_some() {
            let run = self.split(at);
            self.split(at + 1);
            let tags = self.runs[run].1.tags.clone();
            self.runs[run].1 = Rc::new(Mark { tags, atom: Some(raw.into()) });
        }
    }

    /// The link a character is in: its characters and its address.
    pub fn link_at(&self, at: usize) -> Option<(Range<usize>, String)> {
        let link = |mark: &Mark| mark.tags.iter().find(|t| name(t) == "a").cloned();
        let tag = self.mark_at(at).and_then(|m| link(m)).filter(|t| attr(t, "href").is_some())?;
        let same = |i: usize| self.mark_at(i).and_then(|m| link(m)).as_ref() == Some(&tag);
        let start = (0..at).rev().take_while(|i| same(*i)).last().unwrap_or(at);
        let end = (at..self.len()).take_while(|i| same(*i)).last().unwrap_or(at) + 1;
        Some((start..end, attr(&tag, "href")?))
    }

    /// Makes characters a link, or no longer one.
    pub fn set_link(&mut self, range: Range<usize>, href: Option<&str>) {
        let open = href.map(|href| -> Tag {
            let href = escape(href).replace('"', "&quot;");
            let out = if href.starts_with('#') { "" } else { " target=\"_blank\" rel=\"noopener noreferrer\"" };
            format!("<a href=\"{href}\"{out}>").into()
        });
        let from = self.split(range.start);
        let to = self.split(range.end);
        for (_, mark) in &mut self.runs[from..to] {
            let mut new = (**mark).clone();
            new.tags.retain(|t| name(t) != "a");
            if let Some(open) = &open {
                new.tags.insert(0, open.clone());
            }
            *mark = Rc::new(new);
        }
        self.join();
    }

    /// The picture or file at a character.
    pub fn object_at(&self, at: usize) -> Option<Object> {
        let raw = self.mark_at(at)?.atom.as_deref()?;
        if name(raw) == "span" {
            if let Some(tex) = attr(raw, "data-tex") {
                return Some(Object::Equation { tex });
            }
        }
        let asset = attr(raw, "data-asset")?;
        if name(raw) == "img" {
            let width = crate::parts::css(raw, "width").and_then(|w| w.trim_end_matches("px").parse().ok()).or_else(|| attr(raw, "width")?.parse().ok());
            return Some(Object::Picture { asset, width });
        }
        let text = |key: &str| attr(raw, key).unwrap_or_default();
        Some(Object::File { asset, name: text("data-name"), size: text("data-size").parse().unwrap_or(0), kind: text("data-type") })
    }

    /// Its pictures and files, and where each is.
    pub fn objects(&self) -> Vec<(usize, Object)> {
        if !self.text.contains(OBJECT) {
            return Vec::new();
        }
        self.text.chars().enumerate().filter(|(_, c)| *c == OBJECT).filter_map(|(i, _)| Some((i, self.object_at(i)?))).collect()
    }

    /// Makes a picture this wide.
    pub fn resize(&mut self, at: usize, width: f32) {
        let Some(raw) = self.mark_at(at).and_then(|m| m.atom.clone()) else { return };
        let run = self.split(at);
        self.split(at + 1);
        let mut mark = (*self.runs[run].1).clone();
        let sized = with_css(&raw, "width", Some(&format!("{}px", width.round())));
        mark.atom = Some(with_css(&sized, "height", Some("auto")));
        self.runs[run].1 = Rc::new(mark);
    }

    /// The text before a character and after it, each a note of its own.
    /// None where there is nothing.
    pub fn parted(&self, at: usize) -> (Option<Self>, Option<Self>) {
        let (mut before, mut after) = (self.clone(), self.clone());
        before.remove(at..self.len());
        after.paras.drain(..self.para_at(at));
        after.cut(0..at);
        // The caret at an edge of a paragraph leaves an empty one there.
        let last = before.paras.len() - 1;
        if last > 0 && before.text.ends_with('\n') {
            before.cut(before.len() - 1..before.len());
            before.paras.pop();
        }
        if after.paras.len() > 1 && after.text.starts_with('\n') {
            after.cut(0..1);
            after.paras.remove(0);
        }
        let some = |r: Self| (r.paras.len() > 1 || !r.text.is_empty()).then_some(r);
        (some(before), some(after))
    }

    /// The cell this is the text of, as written.
    pub fn cell(&self) -> Option<&str> {
        self.paras[0].blocks.first().map(|b| &*b.tag).filter(|t| is_cell(name(t)))
    }

    /// Writes the cell another way.
    pub(crate) fn set_cell(&mut self, tag: &str) {
        for para in &mut self.paras {
            if let Some(cell) = para.blocks.first_mut().filter(|b| is_cell(name(&b.tag))) {
                cell.tag = tag.into();
            }
        }
    }

    /// Whether every character of a range is inside one of these tags.
    pub fn has(&self, range: Range<usize>, names: &[&str]) -> bool {
        let mut start = 0;
        let mut any = false;
        self.runs.iter().all(|(n, mark)| {
            let touches = start < range.end && start + n > range.start;
            start += n;
            any |= touches;
            !touches || mark.tags.iter().any(|t| names.contains(&name(t)))
        }) && any
    }

    /// Puts a range inside the first of these tags, or takes it out of all.
    pub fn toggle(&mut self, range: Range<usize>, names: &[&str]) {
        if range.is_empty() {
            return;
        }
        let on = !self.has(range.clone(), names);
        let (from, to) = (self.split(range.start), self.split(range.end));
        for (_, mark) in &mut self.runs[from..to] {
            let mut next = (**mark).clone();
            next.tags.retain(|t| !names.contains(&name(t)));
            if on {
                next.tags.push(format!("<{}>", names[0]).into());
            }
            *mark = Rc::new(next);
        }
        self.join();
    }

    /// Makes the paragraphs of a range this kind, or plain when they are.
    pub fn set_block(&mut self, range: Range<usize>, kind: &str) {
        let lines = self.para_at(range.start)..self.para_at(range.end) + 1;
        let is = |p: &Para| p.blocks.last().is_some_and(|b| name(&b.tag) == kind || b.tag.strip_prefix('<').and_then(|t| t.strip_suffix('>')) == Some(kind));
        let tag = if self.paras[lines.clone()].iter().all(is) { "p" } else { kind };
        for para in &mut self.paras[lines] {
            self.next_id += 1;
            let block = Block { id: self.next_id, tag: format!("<{tag}>").into() };
            match para.blocks.last_mut() {
                // A heading inside a list item or a cell, not in its place.
                Some(leaf) if name(&leaf.tag) != "li" && !is_cell(name(&leaf.tag)) => *leaf = block,
                _ => para.blocks.push(block),
            }
        }
    }

    /// Turns the paragraphs of a range into a list (`ul` or `ol`), or back.
    pub fn toggle_list(&mut self, range: Range<usize>, kind: &str) {
        let lines = self.para_at(range.start)..self.para_at(range.end) + 1;
        let listed = |p: &Para| p.blocks.iter().rev().find(|b| matches!(name(&b.tag), "ul" | "ol")).is_some_and(|b| name(&b.tag) == kind);
        let off = self.paras[lines.clone()].iter().all(listed);
        self.next_id += 1;
        let list = Block { id: self.next_id, tag: format!("<{kind}>").into() };
        for para in &mut self.paras[lines] {
            self.next_id += 1;
            let cell = para.blocks.first().filter(|b| is_cell(name(&b.tag))).cloned();
            let list = (!off).then(|| list.clone());
            let item = Block { id: self.next_id, tag: if off { "<p>" } else { "<li>" }.into() };
            para.blocks = cell.into_iter().chain(list).chain([item]).collect();
        }
        self.split_lists();
    }

    /// The marks of the lists of a range, made lists if they weren't.
    pub fn set_list_style(&mut self, range: Range<usize>, kind: &str, style: &str) {
        let lines = self.para_at(range.start)..self.para_at(range.end) + 1;
        let listed = |p: &Para| p.blocks.iter().rev().find(|b| matches!(name(&b.tag), "ul" | "ol")).is_some_and(|b| name(&b.tag) == kind);
        if !self.paras[lines.clone()].iter().all(listed) {
            self.toggle_list(range, kind);
        }
        let ids: Vec<u32> = self.paras[lines].iter().filter_map(|p| Some(p.blocks.iter().rev().find(|b| name(&b.tag) == kind)?.id)).collect();
        for block in self.paras.iter_mut().flat_map(|p| &mut p.blocks).filter(|b| ids.contains(&b.id)) {
            block.tag = with_css(&block.tag, "list-style-type", Some(style)).into();
        }
    }

    /// A list interrupted by other paragraphs goes on as another list.
    pub(crate) fn split_lists(&mut self) {
        let mut seen: Vec<(u32, usize)> = Vec::new();
        let mut renamed: Vec<(u32, u32)> = Vec::new();
        for i in 0..self.paras.len() {
            for b in 0..self.paras[i].blocks.len() {
                let id = self.paras[i].blocks[b].id;
                let current = renamed.iter().rev().find(|r| r.0 == id).map_or(id, |r| r.1);
                let now = match seen.iter_mut().find(|s| s.0 == current) {
                    Some(s) if s.1 + 1 >= i => {
                        s.1 = i;
                        current
                    }
                    Some(_) => {
                        self.next_id += 1;
                        renamed.push((id, self.next_id));
                        seen.push((self.next_id, i));
                        self.next_id
                    }
                    None => {
                        seen.push((current, i));
                        current
                    }
                };
                self.paras[i].blocks[b].id = now;
            }
        }
    }

    /// The character a paragraph starts at.
    pub(crate) fn start_of(&self, line: usize) -> usize {
        self.text.split('\n').take(line).map(|l| l.chars().count() + 1).sum()
    }

    /// The note tags a paragraph starts with.
    pub fn tags_at(&self, at: usize) -> Vec<String> {
        let start = self.start_of(self.para_at(at));
        (start..self.len()).map_while(|i| attr(self.mark_at(i)?.atom.as_ref()?, "data-tag")).collect()
    }

    /// Adds a to-do box to the paragraph, ticks it, or takes the ticked one out.
    pub fn toggle_todo(&mut self, at: usize) {
        self.toggle_tag(at, "todo");
    }

    /// Adds a tag to the paragraph or takes it out. A to-do is ticked first.
    pub fn toggle_tag(&mut self, at: usize, id: &str) {
        let start = self.start_of(self.para_at(at));
        let tags = self.tags_at(at);
        if let Some(i) = tags.iter().position(|t| t == id) {
            let at = start + i;
            if id != "todo" || self.text.chars().nth(at) == Some('☑') || !self.tick(at) {
                self.cut(at..at + 1);
            }
            return;
        }
        let at = start + tags.len();
        let done = if find_tag(id).is_some_and(|t| t.check) { " data-done=\"false\"" } else { "" };
        let raw = format!("<span class=\"nt-tag\" data-tag=\"{id}\"{done} contenteditable=\"false\">");
        let glyph = tag_glyph(&raw).to_string();
        self.put(&glyph, at);
        let run = self.split(at);
        self.split(at + 1);
        self.runs[run].1 = Rc::new(Mark { tags: Vec::new(), atom: Some(raw.into()) });
    }

    pub fn remove_tags(&mut self, at: usize) {
        let start = self.start_of(self.para_at(at));
        let count = self.tags_at(at).len();
        if count > 0 {
            self.cut(start..start + count);
        }
    }

    /// Sets a style on the letters of a range, or takes it out.
    pub fn set_style(&mut self, range: Range<usize>, property: &str, value: Option<&str>) {
        if range.is_empty() {
            return;
        }
        let (from, to) = (self.split(range.start), self.split(range.end));
        for (_, mark) in &mut self.runs[from..to] {
            let mut next = (**mark).clone();
            next.tags = next.tags.iter().map(|t| if t.contains(property) { with_css(t, property, None) } else { t.clone() }).filter(|t| &**t != "<span>").collect();
            if let Some(value) = value {
                match next.tags.last_mut().filter(|t| name(t) == "span") {
                    Some(last) => *last = with_css(last, property, Some(value)),
                    None => next.tags.push(with_css("<span>", property, Some(value))),
                }
            }
            *mark = Rc::new(next);
        }
        self.join();
    }

    /// Sets a style on whole paragraphs, or takes it out.
    pub fn set_para_style(&mut self, range: Range<usize>, property: &str, value: Option<&str>) {
        let lines = self.para_at(range.start)..self.para_at(range.end) + 1;
        for para in &mut self.paras[lines] {
            match para.blocks.last_mut() {
                // A cell has no margin of its own.
                Some(leaf) if property != "margin-left" || !is_cell(name(&leaf.tag)) => leaf.tag = with_css(&leaf.tag, property, value),
                _ => {
                    self.next_id += 1;
                    para.blocks.push(Block { id: self.next_id, tag: with_css("<p>", property, value) });
                }
            }
        }
        self.match_blocks();
    }

    /// Paragraphs that share a block must say the same about it.
    fn match_blocks(&mut self) {
        for i in 1..self.paras.len() {
            let (before, now) = self.paras.split_at_mut(i);
            for (b, block) in now[0].blocks.iter_mut().enumerate() {
                if let Some(same) = before[i - 1].blocks.get(b).filter(|a| a.id == block.id) {
                    block.tag = same.tag.clone();
                }
            }
        }
    }

    /// Plain letters in plain paragraphs. Lists and tags stay.
    pub fn clear_format(&mut self, range: Range<usize>) {
        let (from, to) = (self.split(range.start), self.split(range.end));
        for (_, mark) in &mut self.runs[from..to] {
            *mark = Rc::new(Mark { tags: Vec::new(), atom: mark.atom.clone() });
        }
        self.join();
        let lines = self.para_at(range.start)..self.para_at(range.end) + 1;
        for para in &mut self.paras[lines] {
            if let Some(leaf) = para.blocks.last_mut().filter(|b| name(&b.tag) != "li" && !is_cell(name(&b.tag)) && &*b.tag != "<p>") {
                self.next_id += 1;
                *leaf = Block { id: self.next_id, tag: "<p>".into() };
            }
        }
    }

    /// Moves paragraphs in or out a step: list items by level, others by margin.
    pub fn indent(&mut self, range: Range<usize>, deeper: bool) {
        for line in self.para_at(range.start)..self.para_at(range.end) + 1 {
            let blocks = &self.paras[line].blocks;
            let Some(item) = blocks.iter().rposition(|b| name(&b.tag) == "li").filter(|i| *i > 0) else {
                let margin = blocks.last().and_then(|b| crate::parts::css(&b.tag, "margin-left")).and_then(|m| m.trim_end_matches("px").parse::<f32>().ok()).unwrap_or_default();
                let next = (margin + if deeper { 30.0 } else { -30.0 }).max(0.0);
                let start = self.start_of(line);
                self.set_para_style(start..start, "margin-left", (next > 0.0).then(|| format!("{next}px")).as_deref());
                continue;
            };
            let mut next = blocks.clone();
            if deeper {
                let tag = next[item - 1].tag.clone();
                let above = line.checked_sub(1).map(|l| &self.paras[l].blocks);
                // Goes on with the list of the item above when that is as deep.
                let list = above.filter(|a| a.len() > item + 1 && a[..item] == next[..item]).map(|a| a[item].clone()).filter(|b| matches!(name(&b.tag), "ul" | "ol"));
                let list = list.unwrap_or_else(|| {
                    self.next_id += 1;
                    Block { id: self.next_id, tag: format!("<{}>", name(&tag)).into() }
                });
                next.insert(item, list);
            } else {
                next.remove(item - 1);
                // An item of no list is a paragraph.
                if !next[..item - 1].iter().any(|b| matches!(name(&b.tag), "ul" | "ol")) {
                    self.next_id += 1;
                    next.truncate(item - 1);
                    next.push(Block { id: self.next_id, tag: "<p>".into() });
                } else if name(&next[item - 2].tag) == "li" {
                    // `<li>a<ul><li>b`: out of the item it was in too.
                    next.remove(item - 2);
                }
            }
            self.paras[line].blocks = next;
        }
        self.split_lists();
    }

    /// Swaps a paragraph with the one above or below. Where it starts now.
    pub fn move_para(&mut self, at: usize, down: bool) -> Option<usize> {
        let line = self.para_at(at);
        let first = if down { line } else { line.checked_sub(1)? };
        if first + 1 >= self.paras.len() {
            return None;
        }
        let (a, b) = (self.start_of(first), self.start_of(first + 1));
        let end = b + self.text.split('\n').nth(first + 1).map_or(0, |l| l.chars().count());
        let marks: Vec<_> = (a..end).map(|i| self.mark_at(i).cloned()).collect::<Option<_>>()?;
        let chars: Vec<char> = self.text.chars().skip(a).take(end - a).collect();
        let order: Vec<usize> = (b - a..end - a).chain([b - a - 1]).chain(0..b - a - 1).collect();
        let (from, to) = (self.split(a), self.split(end));
        self.runs.splice(from..to, order.iter().map(|i| (1, marks[*i].clone())));
        let bytes = self.bytes(a)..self.bytes(end);
        self.text.replace_range(bytes, &order.iter().map(|i| chars[*i]).collect::<String>());
        self.paras.swap(first, first + 1);
        self.join();
        self.split_lists();
        Some(if down { a + end - b + 1 } else { a })
    }

    /// Ticks or clears the to-do box at a character. False when there is none.
    pub fn tick(&mut self, at: usize) -> bool {
        let Some(raw) = self.mark_at(at).and_then(|m| m.atom.clone()) else { return false };
        let (from, to, glyph) = match self.text.chars().nth(at) {
            Some('☐') => ("false", "true", "☑"),
            Some('☑') => ("true", "false", "☐"),
            _ => return false,
        };
        let run = self.split(at);
        let mut mark = (*self.runs[run].1).clone();
        mark.atom = Some(raw.replace(&format!("data-done=\"{from}\""), &format!("data-done=\"{to}\"")).into());
        self.runs[run].1 = Rc::new(mark);
        let byte = self.bytes(at);
        self.text.replace_range(byte..byte + "☐".len(), glyph);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_only_what_changed() {
        let mut r = Rich::parse("<p>uno</p><p>dos <b>tres</b> ñ</p>").unwrap();
        r.rewrite(4..14, "dos tr🙂es ñ");
        assert_eq!(r.html(), "<p>uno</p><p>dos <b>tr🙂es</b> ñ</p>");
        r.rewrite(4..15, "");
        assert_eq!(r.html(), "<p>uno</p><p></p>");
        r.rewrite(4..4, "a\nb");
        assert_eq!(r.html(), "<p>uno</p><p>a</p><p>b</p>");
    }

    #[test]
    fn decodes_a_loose_ampersand_before_accents() {
        assert_eq!(decode("a & ñññññññ; &amp;ñ &#241; &"), "a & ñññññññ; &ñ ñ &");
    }

    const TODO: &str = "<span class=\"nt-tag\" data-tag=\"todo\" data-done=\"true\" contenteditable=\"false\"></span>";

    fn rich(html: &str) -> Rich {
        Rich::parse(html).expect("editable")
    }

    #[test]
    fn keeps_what_it_reads() {
        for html in [
            "<p>Hola</p>".to_owned(),
            "<p><b>Uno</b> y <i>dos</i></p><p>a &lt; b &amp; c&nbsp;d</p>".into(),
            format!("<p>{TODO}Reservar</p>"),
            "<ul><li>a</li><li>b<ul><li>c</li></ul></li><li>d</li></ul><p>fin</p>".into(),
            "<p>uno<br>dos</p><p><br></p><p></p>".into(),
            "<h1 style=\"text-align: center\">T</h1><p><span style=\"color: rgb(1, 2, 3)\">x<b>y</b></span></p>".into(),
            "<ol start=\"3\"><li><p>a</p></li></ol>".into(),
            "<p><a href=\"https://x.y/?a=1&amp;b=2\" title=\"a > b\">x</a></p>".into(),
            "suelto".into(),
            "<div>a<div>b</div></div>".into(),
            "<p>a<img data-asset=\"a.png\" alt=\"\" style=\"width: 40px\">b</p>".into(),
            "<p><span class=\"nt-file\" data-asset=\"b.pdf\" data-name=\"B &amp; C.pdf\" data-size=\"12\" contenteditable=\"false\"></span></p>".into(),
            "<td style=\"text-align: center\"><b>a</b><br>b</td>".into(),
            "<th><p>a</p><ul><li>b</li></ul></th>".into(),
            "<td><br></td>".into(),
        ] {
            assert_eq!(rich(&html).html(), html);
        }
    }

    #[test]
    fn leaves_what_it_cannot_edit() {
        for html in ["<table><tbody><tr><td>a</td></tr></tbody></table>", "<p><img src=\"https://x.y/a.png\"></p>", "<pre>a\nb</pre>"] {
            assert!(Rich::parse(html).is_none(), "{html}");
        }
    }

    #[test]
    fn equations_and_links_are_found() {
        let html = "<p>a<span class=\"nt-math\" data-tex=\"a &lt; b\" contenteditable=\"false\"></span><a href=\"#page=p1\">bc</a>d</p>";
        let mut r = rich(html);
        assert_eq!((r.text.as_str(), r.html().as_str()), ("a\u{fffc}bcd", html));
        assert_eq!(r.object_at(1), Some(Object::Equation { tex: "a < b".into() }));
        assert_eq!((r.link_at(1), r.link_at(2)), (None, Some((2..4, "#page=p1".into()))));
        r.set_raw(1, &equation("\"x\""));
        assert_eq!(r.object_at(1), Some(Object::Equation { tex: "\"x\"".into() }));
        r.set_link(2..4, None);
        r.set_link(0..1, Some("https://x.y"));
        assert!(r.html().starts_with("<p><a href=\"https://x.y\" target=\"_blank\" rel=\"noopener noreferrer\">a</a><span") && r.html().ends_with("</span>bcd</p>"));
    }

    #[test]
    fn pictures_and_files_are_letters() {
        let mut r = rich("<p>ab</p>");
        r.insert_object("<img data-asset=\"a.png\" alt=\"\">", 1);
        assert_eq!(r.html(), "<p>a<img data-asset=\"a.png\" alt=\"\">b</p>");
        r.resize(1, 99.6);
        assert_eq!(r.objects(), [(1, Object::Picture { asset: "a.png".into(), width: Some(100.0) })]);
        assert_eq!(r.insert("x\u{fffc}", 2), 1);
        r.remove(1..2);
        assert_eq!(r.html(), "<p>axb</p>");
        r.insert_object("<span class=\"nt-file\" data-asset=\"b.pdf\" data-name=\"B &amp; C\" data-size=\"12\">", 3);
        assert_eq!(r.object_at(3), Some(Object::File { asset: "b.pdf".into(), name: "B & C".into(), size: 12, kind: String::new() }));
        assert!(r.tags_at(3).is_empty());
    }

    #[test]
    fn parts_at_the_caret() {
        let halves = |html: &str, at| {
            let (a, b) = rich(html).parted(at);
            [a, b].map(|r| r.map(|r| r.html()).unwrap_or_default())
        };
        assert_eq!(halves("<p>uno</p><h1>dos</h1>", 1), ["<p>u</p>", "<p>no</p><h1>dos</h1>"]);
        assert_eq!(halves("<p>uno</p><h1>dos</h1>", 3), ["<p>uno</p>", "<h1>dos</h1>"]);
        assert_eq!(halves("<p>uno</p><h1>dos</h1>", 4), ["<p>uno</p>", "<h1>dos</h1>"]);
        assert_eq!(halves("<p></p>", 0), ["", ""]);
    }

    #[test]
    fn a_cell_stays_around_its_text() {
        let mut r = rich("<td><br></td>");
        r.insert("a\nb", 0);
        r.set_para_style(0..3, "text-align", Some("right"));
        r.toggle_list(2..2, "ul");
        r.indent(0..0, true);
        r.set_block(0..0, "h1");
        r.clear_format(0..0);
        assert_eq!(r.html(), "<td style=\"text-align: right\"><p>a</p><ul><li>b</li></ul></td>");
        r.toggle_list(2..2, "ul");
        assert_eq!(r.cell(), Some("<td style=\"text-align: right\">"));
    }

    #[test]
    fn edits_keep_format() {
        let mut r = rich("<p><b>Uno</b> dos</p>");
        r.insert("X", 3);
        assert_eq!(r.html(), "<p><b>UnoX</b> dos</p>");
        r.insert("\n", 4);
        assert_eq!(r.html(), "<p><b>UnoX</b></p><p> dos</p>");
        r.remove(3..5);
        assert_eq!(r.html(), "<p><b>Uno</b> dos</p>");
        r.insert(" tres", 7);
        assert_eq!(r.html(), "<p><b>Uno</b> dos tres</p>");
        r.toggle(4..7, &["i", "em"]);
        assert_eq!(r.html(), "<p><b>Uno</b> <i>dos</i> tres</p>");
        r.toggle(4..7, &["i", "em"]);
        assert_eq!(r.html(), "<p><b>Uno</b> dos tres</p>");
    }

    #[test]
    fn blocks() {
        let mut r = rich("<p>a</p><p>b</p><p>c</p>");
        r.toggle_list(0..5, "ul");
        assert_eq!(r.html(), "<ul><li>a</li><li>b</li><li>c</li></ul>");
        r.toggle_list(2..2, "ul");
        assert_eq!(r.html(), "<ul><li>a</li></ul><p>b</p><ul><li>c</li></ul>");
        r.set_block(2..2, "h1");
        assert_eq!(r.html(), "<ul><li>a</li></ul><h1>b</h1><ul><li>c</li></ul>");
        r.toggle_todo(2);
        assert!(r.html().contains("data-done=\"false\" contenteditable=\"false\"></span>b"));
        r.toggle_todo(2);
        assert!(r.html().contains("data-done=\"true\" contenteditable=\"false\"></span>b"));
        r.toggle_todo(2);
        assert_eq!(r.html(), "<ul><li>a</li></ul><h1>b</h1><ul><li>c</li></ul>");
        r.toggle_tag(2, "idea");
        assert_eq!(r.tags_at(3), ["idea"]);
        r.remove_tags(3);
        assert!(r.tags_at(2).is_empty());
    }

    #[test]
    fn styles_letters_and_paragraphs() {
        let mut r = rich("<p>uno <span style=\"color: red; font-size: 9pt\">dos</span></p><p>tres</p>");
        r.set_style(0..7, "color", Some("#ff0000"));
        assert_eq!(r.html(), "<p><span style=\"color: #ff0000\">uno </span><span style=\"font-size: 9pt; color: #ff0000\">dos</span></p><p>tres</p>");
        r.set_style(0..7, "color", None);
        r.set_style(0..7, "font-size", None);
        assert_eq!(r.html(), "<p>uno dos</p><p>tres</p>");
        r.set_para_style(0..8, "text-align", Some("center"));
        r.indent(8..8, true);
        assert_eq!(r.html(), "<p style=\"text-align: center\">uno dos</p><p style=\"text-align: center; margin-left: 30px\">tres</p>");
        r.toggle(0..3, &["b"]);
        r.clear_format(0..12);
        assert_eq!(r.html(), "<p>uno dos</p><p>tres</p>");
    }

    #[test]
    fn nests_and_moves_list_items() {
        let mut r = rich("<ul><li>a</li><li>b</li><li>c</li></ul><p>d</p>");
        r.indent(2..4, true);
        assert_eq!(r.html(), "<ul><li>a</li><ul><li>b</li><li>c</li></ul></ul><p>d</p>");
        r.indent(4..4, false);
        assert_eq!(r.html(), "<ul><li>a</li><ul><li>b</li></ul><li>c</li></ul><p>d</p>");
        r.indent(4..4, false);
        assert_eq!(r.html(), "<ul><li>a</li><ul><li>b</li></ul></ul><p>c</p><p>d</p>");
        assert_eq!(r.move_para(6, false), Some(4));
        assert_eq!(r.text, "a\nb\nd\nc");
        assert_eq!(r.move_para(4, true), Some(6));
        assert_eq!(r.move_para(6, true), None);
        let mut r = rich("<ol><li>a</li><li>b</li></ol>");
        r.toggle_list(0..3, "ul");
        assert_eq!(r.html(), "<ul><li>a</li><li>b</li></ul>");
    }

    #[test]
    fn any_edit_leaves_text_and_marks_in_step() {
        let mut r = rich(&format!("<h2>Título ñ</h2><ul><li>{TODO}uno 💡</li><li><b>dos</b></li></ul><p>fin<br>ya</p>"));
        let mut seed = 7_usize;
        for _ in 0..3000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            let n = r.len();
            let (a, b) = (seed % (n + 1), (seed / 97) % (n + 1));
            let (a, b) = (a.min(b), a.max(b));
            match seed / 7 % 12 {
                0 | 1 => { r.insert(["é", "a\nb", "\n", "x y"][seed % 4], a); }
                2 => r.remove(a..b.min(a + 4)),
                3 => r.toggle(a..b, &["b", "strong"]),
                4 => r.toggle_list(a..b, ["ul", "ol"][seed % 2]),
                5 => r.toggle_todo(a),
                6 => r.indent(a..b, seed % 3 > 0),
                7 => { r.move_para(a, seed % 2 == 0); }
                8 => r.set_style(a..b, "color", [Some("#112233"), None][seed % 2]),
                9 => r.clear_format(a..b),
                10 => r.toggle_tag(a, "idea"),
                _ => r.set_block(a..b, "h2"),
            }
            assert_eq!(r.len(), r.text.chars().count());
            assert_eq!(r.paras.len(), r.text.matches('\n').count() + 1);
            let html = r.html();
            let again = rich(&html);
            assert_eq!(again.text.replace('\n', ""), r.text.replace('\n', ""), "{html}");
        }
    }
}
