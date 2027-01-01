//! A box of formatted text: caret, selection, undo and keyboard, drawn by GPUI.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    actions, fill, font, point, prelude::*, px, rgb, size, App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    Corners, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla, InspectorElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString,
    StrikethroughStyle, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine,
};
use unicode_segmentation::UnicodeSegmentation;

use notes_core::look::{bullets, hex, Align, Look, Style, BODY};
use notes_core::rich::{name, tag_icon, Rich};
use crate::theme::{Theme, FONT};

actions!(
    editor,
    [
        Backspace, Delete, Left, Right, Up, Down, Home, End, WordLeft, WordRight, SelectLeft, SelectRight, SelectUp, SelectDown, SelectHome, SelectEnd, SelectAll, Enter, Copy, Cut, Paste, Undo, Redo,
        Bold, Italic, Underline, Todo, Escape, Deeper, Shallower
    ]
);

#[cfg(target_os = "macos")]
macro_rules! cmd {
    () => {
        "cmd"
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! cmd {
    () => {
        "ctrl"
    };
}

const UNDO_LIMIT: usize = 200;

pub fn keys() -> Vec<KeyBinding> {
    let on = Some("Editor");
    vec![
        KeyBinding::new("backspace", Backspace, on),
        KeyBinding::new("shift-backspace", Backspace, on),
        KeyBinding::new("delete", Delete, on),
        KeyBinding::new("left", Left, on),
        KeyBinding::new("right", Right, on),
        KeyBinding::new("up", Up, on),
        KeyBinding::new("down", Down, on),
        KeyBinding::new("home", Home, on),
        KeyBinding::new("end", End, on),
        KeyBinding::new(concat!(cmd!(), "-left"), WordLeft, on),
        KeyBinding::new(concat!(cmd!(), "-right"), WordRight, on),
        KeyBinding::new("shift-left", SelectLeft, on),
        KeyBinding::new("shift-right", SelectRight, on),
        KeyBinding::new("shift-up", SelectUp, on),
        KeyBinding::new("shift-down", SelectDown, on),
        KeyBinding::new("shift-home", SelectHome, on),
        KeyBinding::new("shift-end", SelectEnd, on),
        KeyBinding::new("enter", Enter, on),
        KeyBinding::new("escape", Escape, on),
        KeyBinding::new("tab", Deeper, on),
        KeyBinding::new("shift-tab", Shallower, on),
        KeyBinding::new(concat!(cmd!(), "-a"), SelectAll, on),
        KeyBinding::new(concat!(cmd!(), "-c"), Copy, on),
        KeyBinding::new(concat!(cmd!(), "-x"), Cut, on),
        KeyBinding::new(concat!(cmd!(), "-v"), Paste, on),
        KeyBinding::new(concat!(cmd!(), "-z"), Undo, on),
        KeyBinding::new(concat!(cmd!(), "-y"), Redo, on),
        KeyBinding::new(concat!(cmd!(), "-shift-z"), Redo, on),
        KeyBinding::new(concat!(cmd!(), "-b"), Bold, on),
        KeyBinding::new(concat!(cmd!(), "-i"), Italic, on),
        KeyBinding::new(concat!(cmd!(), "-u"), Underline, on),
        KeyBinding::new(concat!(cmd!(), "-1"), Todo, on),
    ]
}

#[derive(Clone, PartialEq)]
pub enum Format {
    Inline(&'static [&'static str]),
    /// A style of letters and its value, or none to take it out.
    Style(&'static str, Option<String>),
    /// Points, for whole paragraphs.
    Size(f32),
    Block(&'static str),
    List(&'static str),
    Tag(&'static str),
    NoTags,
    Align(&'static str),
    Indent(bool),
    Move(bool),
    Clear,
}

pub const BOLD: Format = Format::Inline(&["b", "strong"]);
pub const ITALIC: Format = Format::Inline(&["i", "em"]);
pub const UNDERLINE: Format = Format::Inline(&["u", "ins"]);
pub const STRIKE: Format = Format::Inline(&["s", "strike", "del"]);
pub const SIZES: [f32; 24] = [8.0, 9.0, 10.0, 10.5, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 36.0, 40.0, 44.0, 48.0, 54.0, 60.0, 66.0, 72.0, 80.0, 88.0, 96.0];

pub enum Event {
    Changed,
    Focused,
    Blurred,
    /// In a single line.
    Enter,
    Escape,
}

/// How the text at the caret looks, for the ribbon.
pub struct State {
    /// It is a note, not its title.
    pub body: bool,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub list: Option<String>,
    /// The tag of its paragraph, such as `h1`.
    pub block: String,
    pub font: String,
    pub points: f32,
    pub align: Align,
    pub tags: Vec<String>,
}

/// A paragraph as drawn.
struct Line {
    shaped: Rc<WrappedLine>,
    start: usize,
    top: Pixels,
    height: Pixels,
    indent: Pixels,
    bullet: Option<SharedString>,
    size: f32,
    color: Hsla,
    quote: bool,
    /// Note tags: the byte of each, its icon and its color.
    tags: Vec<(usize, &'static str, &'static str)>,
}

pub struct Editor {
    pub rich: Rich,
    focus: FocusHandle,
    /// Bytes: where the selection started and where the caret is.
    anchor: usize,
    caret: usize,
    marked: Option<Range<usize>>,
    dragging: bool,
    lines: Vec<Line>,
    /// What `lines` was made for. Cleared by every edit.
    shaped_for: Option<(Pixels, bool)>,
    at: Bounds<Pixels>,
    width: Pixels,
    /// Set when the box is as wide as its text: its least width.
    fits: Option<Pixels>,
    size: f32,
    light: bool,
    /// Formats for what is typed next.
    next: Vec<Format>,
    /// Set in a single line, such as a title: what it says when empty.
    hint: Option<SharedString>,
    undo: Vec<(Rich, usize)>,
    redo: Vec<(Rich, usize)>,
    /// Where typing would go on, to undo a run of letters at once.
    typing: Option<usize>,
}

impl EventEmitter<Event> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Editor {
    pub fn new(rich: Rich, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        cx.on_focus(&focus, window, |_, _, cx| {
            cx.emit(Event::Focused);
            cx.notify();
        })
        .detach();
        cx.on_blur(&focus, window, |this, _, cx| {
            this.typing = None;
            this.next.clear();
            cx.emit(Event::Blurred);
            cx.notify();
        })
        .detach();
        Self {
            rich,
            focus,
            anchor: 0,
            caret: 0,
            marked: None,
            dragging: false,
            lines: Vec::new(),
            shaped_for: None,
            at: Bounds::default(),
            width: px(width),
            fits: None,
            size: BODY,
            light: false,
            next: Vec::new(),
            hint: None,
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
        }
    }

    /// A single line, such as a title. Enter does nothing in it.
    pub fn line(text: &str, hint: &'static str, size: f32, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut rich = Rich::parse("<p></p>").expect("a paragraph");
        rich.insert(&text.replace('\n', " "), 0);
        Self { size, hint: Some(hint.into()), ..Self::new(rich, width, window, cx) }
    }

    /// As wide as its text, up to the width it has now.
    pub fn fitting(mut self, least: f32) -> Self {
        self.fits = Some(px(least));
        self
    }

    pub fn light(mut self) -> Self {
        self.light = true;
        self
    }

    pub fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.rich.text.len());
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }


    pub fn state(&self) -> State {
        let chars = self.chars(&self.selection());
        let at = if chars.is_empty() { chars.start.saturating_sub(1) } else { chars.start };
        let style = self.rich.mark_at(at).map(|m| Style::of(m)).unwrap_or_default();
        let para = &self.rich.paras[self.rich.para_at(chars.start)];
        let look = Look::of(para, self.size);
        // What is typed next may look otherwise.
        let on = |now: bool, format: &Format| now != self.next.contains(format);
        let block = para.blocks.last().map_or("p", |b| match name(&b.tag) {
            "p" if b.tag.contains("nt-pagetitle") => "title",
            "p" if b.tag.contains("nt-cite") => "cite",
            other => other,
        });
        State {
            body: self.hint.is_none(),
            bold: on(style.bold, &BOLD),
            italic: on(style.italic, &ITALIC),
            underline: on(style.underline, &UNDERLINE),
            strike: on(style.strike, &STRIKE),
            list: para.blocks.iter().rev().map(|b| name(&b.tag)).find(|n| matches!(*n, "ul" | "ol")).map(Into::into),
            block: block.to_owned(),
            font: style.font.unwrap_or_else(|| "Default".into()),
            points: (style.size.unwrap_or(look.size) * 1.5).round() / 2.0,
            align: look.align,
            tags: self.rich.tags_at(chars.start),
        }
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn chars(&self, range: &Range<usize>) -> Range<usize> {
        self.rich.chars(range.start)..self.rich.chars(range.end)
    }

    fn remember(&mut self) {
        self.undo.push((self.rich.clone(), self.caret));
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.shaped_for = None;
        cx.emit(Event::Changed);
        cx.notify();
    }

    pub fn replace(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let text = if self.hint.is_some() { text.replace(['\r', '\n'], " ") } else { text.replace('\r', "") };
        if range.is_empty() && text.is_empty() {
            return;
        }
        // Letters typed one after another are undone together, by words.
        let goes_on = self.typing == Some(range.start) && range.is_empty() && text.graphemes(true).count() == 1 && !text.starts_with(char::is_whitespace);
        if !goes_on && self.marked.is_none() {
            self.remember();
        }
        let chars = self.chars(&range);
        let at = chars.start;
        if !chars.is_empty() {
            self.rich.remove(chars);
        }
        let added = self.rich.insert(&text, at);
        if added > 0 {
            for format in std::mem::take(&mut self.next) {
                self.apply(&format, at..at + added);
            }
        }
        self.caret = range.start + text.len();
        self.anchor = self.caret;
        self.typing = (!text.is_empty()).then_some(self.caret);
        self.changed(cx);
    }

    fn apply(&mut self, format: &Format, chars: Range<usize>) {
        match format {
            Format::Inline(names) => self.rich.toggle(chars, names),
            Format::Style(property, value) => self.rich.set_style(chars, property, value.as_deref()),
            Format::Size(points) => {
                // All the letters of a paragraph are drawn in one size.
                let (first, last) = (self.rich.para_at(chars.start), self.rich.para_at(chars.end));
                let mut at = 0;
                let mut range = 0..0;
                for (i, line) in self.rich.text.split('\n').enumerate() {
                    if i == first {
                        range.start = at;
                    }
                    at += line.chars().count();
                    if i == last {
                        range.end = at;
                    }
                    at += 1;
                }
                self.rich.set_style(range, "font-size", Some(&format!("{points}pt")));
            }
            Format::Block(kind) => self.rich.set_block(chars, kind),
            Format::List(kind) => self.rich.toggle_list(chars, kind),
            Format::Tag(id) => self.rich.toggle_tag(chars.start, id),
            Format::NoTags => self.rich.remove_tags(chars.start),
            Format::Align(to) => self.rich.set_para_style(chars, "text-align", (*to != "left").then_some(to)),
            Format::Indent(deeper) => self.rich.indent(chars, *deeper),
            Format::Move(_) => {}
            Format::Clear => self.rich.clear_format(chars),
        }
    }

    pub fn format(&mut self, format: Format, cx: &mut Context<Self>) {
        let chars = self.chars(&self.selection());
        if self.hint.is_some() {
            return;
        }
        if chars.is_empty() && matches!(format, Format::Inline(_) | Format::Style(..)) {
            // Asked twice, a format goes back.
            let old = self.next.len();
            self.next.retain(|f| f != &format);
            if self.next.len() == old {
                self.next.push(format);
            }
            cx.notify();
            return;
        }
        self.remember();
        self.typing = None;
        let (anchor, caret) = (self.rich.chars(self.anchor), self.rich.chars(self.caret));
        if let Format::Move(down) = format {
            let start = |at: usize, rich: &Rich| rich.text.split('\n').take(rich.para_at(at)).map(|l| l.chars().count() + 1).sum::<usize>();
            let from = start(caret, &self.rich);
            match self.rich.move_para(caret, down) {
                Some(to) => {
                    self.caret = self.rich.bytes(to + caret - from);
                    self.anchor = self.caret;
                }
                None => {
                    self.undo.pop();
                    return;
                }
            }
        } else {
            let before = self.rich.len();
            self.apply(&format, chars);
            // A note tag adds or takes a character before the caret.
            let moved = |at: usize, len: usize| (at + len).saturating_sub(before).min(len);
            let len = self.rich.len();
            (self.anchor, self.caret) = (self.rich.bytes(moved(anchor, len)), self.rich.bytes(moved(caret, len)));
        }
        self.changed(cx);
    }

    pub fn step_history(&mut self, back: bool, cx: &mut Context<Self>) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some((rich, caret)) = from.pop() else { return };
        to.push((std::mem::replace(&mut self.rich, rich), self.caret));
        self.caret = caret.min(self.rich.text.len());
        while !self.rich.text.is_char_boundary(self.caret) {
            self.caret -= 1;
        }
        self.anchor = self.caret;
        self.typing = None;
        self.changed(cx);
    }

    fn go(&mut self, to: usize, select: bool, cx: &mut Context<Self>) {
        self.next.clear();
        self.caret = to;
        if !select {
            self.anchor = to;
        }
        self.typing = None;
        cx.notify();
    }

    fn before(&self, at: usize) -> usize {
        self.rich.text[..at].graphemes(true).next_back().map_or(0, |g| at - g.len())
    }

    fn after(&self, at: usize) -> usize {
        self.rich.text[at..].graphemes(true).next().map_or(at, |g| at + g.len())
    }

    /// Where a byte is drawn, from the top left of the box.
    fn place(&self, at: usize) -> Option<(Point<Pixels>, Pixels)> {
        let line = self.lines.iter().rev().find(|l| l.start <= at)?;
        let inside = line.shaped.position_for_index(at - line.start, line.height)?;
        Some((point(line.indent + inside.x, line.top + inside.y), line.height))
    }

    fn at_point(&self, to: Point<Pixels>) -> usize {
        let Some(line) = self.lines.iter().rev().find(|l| l.top <= to.y).or(self.lines.first()) else { return 0 };
        let rows = line.shaped.wrap_boundaries().len() as f32;
        let y = (to.y - line.top).max(px(0.)).min(line.height * (rows + 0.5));
        let (Ok(i) | Err(i)) = line.shaped.closest_index_for_position(point(to.x - line.indent, y), line.height);
        line.start + i
    }

    fn vertical(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        let Some((at, height)) = self.place(self.caret) else { return };
        let y = if down { at.y + height * 1.5 } else { at.y - height * 0.5 };
        let to = if y < px(0.) {
            0
        } else if self.lines.last().is_some_and(|l| y > l.top + l.shaped.size(l.height).height) {
            self.rich.text.len()
        } else {
            self.at_point(point(at.x, y))
        };
        self.go(to, select, cx);
    }

    /// The start or the end of the row the caret is on.
    fn row_edge(&self, end: bool) -> usize {
        let Some((at, height)) = self.place(self.caret) else { return self.caret };
        self.at_point(point(if end { px(1e5) } else { px(0.) }, at.y + height / 2.))
    }

    fn word(&self, forward: bool) -> usize {
        let mut words = self.rich.text.unicode_word_indices();
        if forward {
            words.map(|(i, w)| i + w.len()).find(|i| *i > self.caret).unwrap_or(self.rich.text.len())
        } else {
            words.by_ref().map(|(i, _)| i).take_while(|i| *i < self.caret).last().unwrap_or(0)
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        let local = event.position - self.at.origin;
        let to = self.at_point(local);
        // A to-do box is ticked with one click on it.
        for at in [to, self.before(to)] {
            let (Some((from, height)), Some((until, _))) = (self.place(at), self.place(self.after(at))) else { continue };
            let inside = local.x >= from.x - px(6.) && local.x < until.x && local.y >= from.y && local.y < from.y + height;
            if inside && self.rich.text[at..].starts_with(['☐', '☑']) {
                self.remember();
                let at = self.rich.chars(at);
                if self.rich.tick(at) {
                    self.changed(cx);
                    return;
                }
                self.undo.pop();
            }
        }
        if event.click_count >= 2 {
            let word = self.rich.text.split_word_bound_indices().find(|(i, w)| *i <= to && to < i + w.len());
            if let Some((start, word)) = word {
                (self.anchor, self.caret) = (start, start + word.len());
                cx.notify();
            }
            return;
        }
        self.dragging = true;
        self.go(to, event.modifiers.shift, cx);
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            self.go(self.at_point(event.position - self.at.origin), true, cx);
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.dragging = false;
    }

    pub fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        self.replace(self.selection(), "", cx);
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
            self.write(&text, cx);
        }
    }

    /// Writes where the caret is, in place of what is selected.
    pub fn write(&mut self, text: &str, cx: &mut Context<Self>) {
        self.replace(self.selection(), text, cx);
    }

    pub fn copy(&mut self, cx: &mut Context<Self>) {
        let range = self.selection();
        if !range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.rich.text[range].to_owned()));
        }
    }

    /// Lays the text out, unless it already is. Returns its size.
    fn shape(&mut self, window: &mut Window, theme: &Theme) -> gpui::Size<Pixels> {
        if self.shaped_for != Some((self.width, theme.dark)) {
            self.shaped_for = Some((self.width, theme.dark));
            self.lines = self.lay_out(window, theme);
        }
        let height = self.lines.last().map_or(px(0.), |l| l.top + l.shaped.size(l.height).height);
        let width = match self.fits {
            // Room for the caret after the last letter.
            Some(least) => self.lines.iter().map(|l| l.indent + l.shaped.size(l.height).width + px(2.)).fold(least, Pixels::max).min(self.width),
            None => self.width,
        };
        size(width, height)
    }

    fn lay_out(&self, window: &mut Window, theme: &Theme) -> Vec<Line> {
        let mut out = Vec::with_capacity(self.rich.paras.len());
        let mut runs = self.rich.runs.iter().map(|(n, mark)| (*n, &**mark));
        let mut run = runs.next();
        let (mut start, mut top) = (0, px(0.));
        let bullets = bullets(&self.rich.paras);
        for ((para, text), bullet) in self.rich.paras.iter().zip(self.rich.text.split('\n')).zip(bullets) {
            let mut look = Look::of(para, self.size);
            let ink = look.color.and_then(|c| color(c[usize::from(theme.dark)])).unwrap_or(theme.note);
            let base = Base { color: ink, italic: look.italic, light: look.light || self.light };
            let mut styles: Vec<TextRun> = Vec::new();
            let mut shown = String::with_capacity(text.len());
            let mut tags = Vec::new();
            let mut largest: Option<f32> = None;
            let mut rest = text;
            while let Some((left, mark)) = run.as_mut() {
                let bytes = rest.char_indices().nth(*left).map_or(rest.len(), |(i, _)| i);
                let used = rest[..bytes].chars().count();
                if bytes > 0 {
                    let style = Style::of(mark);
                    let size = style.size.unwrap_or(look.size);
                    largest = Some(largest.map_or(size, |l| l.max(size)));
                    styles.push(styled(bytes, &base, &style, theme));
                    match &mark.atom {
                        Some(raw) => {
                            let (icon, color) = tag_icon(raw);
                            tags.push((shown.len(), icon, color));
                            // Room for the icon, in as many bytes as the character.
                            shown.push('\u{2003}');
                        }
                        None => shown.push_str(&rest[..bytes]),
                    }
                }
                rest = &rest[bytes..];
                *left -= used;
                if *left > 0 {
                    // The line break is a character of this run too.
                    *left -= 1;
                    if *left == 0 {
                        run = runs.next();
                    }
                    break;
                }
                run = runs.next();
            }
            look.size = largest.unwrap_or(look.size);
            let indent = px(look.indent + if tags.is_empty() { 0.0 } else { 4.0 });
            let height = px(look.size * look.row);
            let shaped = window.text_system().shape_text(shown.into(), px(look.size), &styles, Some(self.width - indent), None);
            let shaped = shaped.ok().and_then(|mut lines| lines.pop()).unwrap_or_default();
            let tall = shaped.size(height).height;
            top += px(look.above);
            out.push((look.align, Line { shaped: Rc::new(shaped), start, top, height, indent, bullet: bullet.map(Into::into), size: look.size, color: ink, quote: look.quote, tags }));
            start += text.len() + 1;
            top += tall + px(look.below);
        }
        let wide = match self.fits {
            Some(least) => out.iter().map(|(_, l)| l.indent + l.shaped.size(l.height).width).fold(least, Pixels::max),
            None => self.width,
        };
        out.into_iter()
            .map(|(align, mut line)| {
                let spare = (wide - line.indent - line.shaped.size(line.height).width).max(px(0.));
                line.indent += match align {
                    Align::Left => px(0.),
                    Align::Center => spare / 2.,
                    Align::Right => spare,
                };
                line
            })
            .collect()
    }

    fn utf16(&self, at: usize) -> usize {
        self.rich.text[..at].encode_utf16().count()
    }

    fn from_utf16(&self, at: usize) -> usize {
        let mut units = 0;
        for (i, c) in self.rich.text.char_indices() {
            if units >= at {
                return i;
            }
            units += c.len_utf16();
        }
        self.rich.text.len()
    }

    fn target(&self, range: Option<Range<usize>>) -> Range<usize> {
        range.map(|r| self.from_utf16(r.start)..self.from_utf16(r.end)).or_else(|| self.marked.clone()).unwrap_or_else(|| self.selection())
    }
}

/// The letters of a paragraph before their own format.
struct Base {
    color: Hsla,
    italic: bool,
    light: bool,
}

fn styled(len: usize, base: &Base, style: &Style, theme: &Theme) -> TextRun {
    let mut run = plain(len, base.color);
    if let Some(family) = style.font.as_deref() {
        run.font = font(SharedString::from(if matches!(family, "ui-monospace" | "Menlo") { "Consolas".to_owned() } else { family.to_owned() }));
    }
    if style.link {
        run.color = theme.link;
    }
    if style.marked {
        run.background_color = Some(theme.marker);
    }
    if let Some(c) = style.color.as_deref().and_then(color) {
        run.color = c;
    }
    if let Some(c) = style.background.as_deref().and_then(color) {
        run.background_color = Some(c);
        // Light letters do not show on a light marker.
        if theme.dark && style.color.is_none() && c.l > 0.5 {
            run.color = rgb(0x1b1b1b).into();
        }
    }
    if base.light {
        run.font.weight = gpui::FontWeight::LIGHT;
    }
    if style.bold {
        run.font = run.font.bold();
    }
    if base.italic || style.italic {
        run.font = run.font.italic();
    }
    run.underline = (style.underline || style.link).then(|| UnderlineStyle { thickness: px(1.), color: None, wavy: false });
    run.strikethrough = style.strike.then(|| StrikethroughStyle { thickness: px(1.), color: None });
    run
}

fn plain(len: usize, color: Hsla) -> TextRun {
    TextRun { len, font: font(FONT), color, background_color: None, underline: None, strikethrough: None }
}

pub fn color(value: &str) -> Option<Hsla> {
    let hex = u32::from_str_radix(hex(value)?.strip_prefix('#')?, 16).ok()?;
    Some(rgb(hex).into())
}

impl EntityInputHandler for Editor {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let range = self.target(Some(range));
        actual.replace(self.utf16(range.start)..self.utf16(range.end));
        Some(self.rich.text[range].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let range = self.selection();
        Some(UTF16Selection { range: self.utf16(range.start)..self.utf16(range.end), reversed: self.caret < self.anchor })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.utf16(r.start)..self.utf16(r.end))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.replace(self.target(range), text, cx);
        self.marked = None;
    }

    /// Text being composed, such as an accent or a Chinese word.
    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let range = self.target(range);
        let start = range.start;
        self.replace(range, text, cx);
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        if let Some(selected) = selected {
            let base = self.utf16(start);
            self.anchor = self.from_utf16(base + selected.start);
            self.caret = self.from_utf16(base + selected.end);
        }
    }

    fn bounds_for_range(&mut self, range: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let (at, height) = self.place(self.from_utf16(range.start))?;
        Some(Bounds::new(bounds.origin + at, size(px(2.), height)))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.utf16(self.at_point(at - self.at.origin)))
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
            .key_context("Editor")
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_action(cx.listener(|this, _: &Left, _, cx| {
                let range = this.selection();
                this.go(if range.is_empty() { this.before(this.caret) } else { range.start }, false, cx);
            }))
            .on_action(cx.listener(|this, _: &Right, _, cx| {
                let range = this.selection();
                this.go(if range.is_empty() { this.after(this.caret) } else { range.end }, false, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| this.go(this.before(this.caret), true, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| this.go(this.after(this.caret), true, cx)))
            .on_action(cx.listener(|this, _: &WordLeft, _, cx| this.go(this.word(false), false, cx)))
            .on_action(cx.listener(|this, _: &WordRight, _, cx| this.go(this.word(true), false, cx)))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.vertical(false, false, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.vertical(true, false, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.vertical(false, true, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.vertical(true, true, cx)))
            .on_action(cx.listener(|this, _: &Home, _, cx| this.go(this.row_edge(false), false, cx)))
            .on_action(cx.listener(|this, _: &End, _, cx| this.go(this.row_edge(true), false, cx)))
            .on_action(cx.listener(|this, _: &SelectHome, _, cx| this.go(this.row_edge(false), true, cx)))
            .on_action(cx.listener(|this, _: &SelectEnd, _, cx| this.go(this.row_edge(true), true, cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.anchor = 0;
                this.go(this.rich.text.len(), true, cx);
            }))
            .on_action(cx.listener(|this, _: &Backspace, _, cx| {
                let range = this.selection();
                this.replace(if range.is_empty() { this.before(range.start)..range.start } else { range }, "", cx);
            }))
            .on_action(cx.listener(|this, _: &Delete, _, cx| {
                let range = this.selection();
                this.replace(if range.is_empty() { range.end..this.after(range.end) } else { range }, "", cx);
            }))
            .on_action(cx.listener(|this, _: &Enter, _, cx| {
                if this.hint.is_none() {
                    this.replace(this.selection(), "\n", cx);
                } else {
                    cx.emit(Event::Enter);
                }
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &Cut, _, cx| this.cut(cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
            .on_action(cx.listener(|this, _: &Deeper, _, cx| this.format(Format::Indent(true), cx)))
            .on_action(cx.listener(|this, _: &Shallower, _, cx| this.format(Format::Indent(false), cx)))
            .on_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(Event::Escape)))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.step_history(true, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.step_history(false, cx)))
            .on_action(cx.listener(|this, _: &Bold, _, cx| this.format(BOLD, cx)))
            .on_action(cx.listener(|this, _: &Italic, _, cx| this.format(ITALIC, cx)))
            .on_action(cx.listener(|this, _: &Underline, _, cx| this.format(UNDERLINE, cx)))
            .on_action(cx.listener(|this, _: &Todo, _, cx| this.format(Format::Tag("todo"), cx)))
            .child(Text { editor: cx.entity() })
    }
}

struct Text {
    editor: Entity<Editor>,
}

impl Element for Text {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let theme = Theme::of(window);
        let room = self.editor.update(cx, |e, _| e.shape(window, &theme));
        let mut style = gpui::Style::default();
        style.size.width = room.width.into();
        style.size.height = room.height.into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut Window, cx: &mut App) {
        self.editor.update(cx, |e, _| e.at = bounds);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let focus = self.editor.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);
        let theme = Theme::of(window);
        let view = window.content_mask().bounds;
        let editor = self.editor.read(cx);
        let selected = editor.selection();
        let mut quads = Vec::new();
        let mut texts = Vec::new();
        let mut pictures = Vec::new();
        for line in &editor.lines {
            let origin = bounds.origin + point(line.indent, line.top);
            let tall = line.shaped.size(line.height).height;
            // Long notes: only the paragraphs in view are drawn.
            if origin.y + tall < view.top() || origin.y > view.bottom() {
                continue;
            }
            let end = line.start + line.shaped.len();
            if !selected.is_empty() && selected.start <= end && selected.end > line.start {
                let (from, to) = (selected.start.max(line.start), selected.end.min(end));
                if let (Some((a, h)), Some((b, _))) = (editor.place(from), editor.place(to)) {
                    let mut y = a.y;
                    while y <= b.y {
                        let x = if y == a.y { a.x } else { line.indent };
                        let more = if selected.end > end { px(5.) } else { px(0.) };
                        let until = if y < b.y { bounds.size.width } else { b.x + more };
                        quads.push(fill(Bounds::new(bounds.origin + point(x, y), size(until - x, h)), theme.selection));
                        y += h;
                    }
                }
            }
            if line.quote {
                quads.push(fill(Bounds::new(point(origin.x - px(13.), origin.y), size(px(3.), tall)), theme.title_line));
            }
            let tags = line.tags.iter().filter_map(|(at, icon, hue)| {
                let (at, _) = editor.place(line.start + at)?;
                let picture = crate::icons::line(icon, 16., 2., color(hue)?, &theme, cx)?;
                let y = at.y + (line.height - px(16.)) / 2.;
                Some((Bounds::new(bounds.origin + point(at.x - px(6.), y), size(px(16.), px(16.))), picture))
            });
            pictures.extend(tags);
            texts.push((line.shaped.clone(), origin, line.height, line.bullet.clone().map(|b| (b, line.size, line.color))));
        }
        let hint = editor.hint.clone().filter(|_| editor.rich.text.is_empty());
        let caret = (focus.is_focused(window) && selected.is_empty()).then(|| editor.place(editor.caret)).flatten();
        let (text_size, light) = (px(editor.size), editor.light);
        window.with_content_mask(Some(ContentMask { bounds: bounds.dilate(px(40.)) }), |window| {
            for quad in quads {
                window.paint_quad(quad);
            }
            for (line, origin, height, bullet) in texts {
                // A line that fails to draw leaves a gap; the text is safe.
                let _ = line.paint_background(origin, height, TextAlign::Left, None, window, cx);
                let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
                if let Some((bullet, size, color)) = bullet {
                    let run = plain(bullet.len(), color);
                    let mark = window.text_system().shape_line(bullet, px(size), &[run], None);
                    let _ = mark.paint(origin - point(mark.width() + px(8.), px(0.)), height, TextAlign::Left, None, window, cx);
                }
            }
            for (at, picture) in pictures {
                let _ = window.paint_image(at, at, Corners::default(), picture, 0, false);
            }
            if let Some(hint) = hint {
                let mut run = plain(hint.len(), theme.text3);
                if light {
                    run.font.weight = gpui::FontWeight::LIGHT;
                }
                let line = window.text_system().shape_line(hint, text_size, &[run], None);
                let _ = line.paint(bounds.origin, bounds.size.height, TextAlign::Left, None, window, cx);
            }
            if let Some((at, height)) = caret {
                window.paint_quad(fill(Bounds::new(bounds.origin + at, size(px(1.), height)), theme.note));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    fn open<'a>(html: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(keys()));
        let rich = Rich::parse(html).unwrap();
        let (editor, cx) = cx.add_window_view(|window, cx| Editor::new(rich, 400.0, window, cx));
        editor.update_in(cx, |editor, window, cx| window.focus(&editor.focus, cx));
        cx.run_until_parked();
        (editor, cx)
    }

    fn html(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
        editor.update(cx, |e, _| e.rich.html())
    }

    #[gpui::test]
    fn types_and_undoes_by_words(cx: &mut TestAppContext) {
        let (editor, cx) = open("<p><b>a</b></p>", cx);
        cx.simulate_keystrokes("end");
        cx.simulate_input("ño dos");
        assert_eq!(html(&editor, cx), "<p><b>año dos</b></p>");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(html(&editor, cx), "<p><b>año</b></p>");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(html(&editor, cx), "<p><b>a</b></p>");
        cx.simulate_keystrokes("ctrl-y ctrl-y enter");
        cx.simulate_input("z");
        assert_eq!(html(&editor, cx), "<p><b>año dos</b></p><p><b>z</b></p>");
    }

    #[gpui::test]
    fn selects_formats_and_moves_text(cx: &mut TestAppContext) {
        let (editor, cx) = open("<p>uno</p><p>dos 🙂</p>", cx);
        cx.simulate_keystrokes("shift-right shift-right ctrl-b");
        assert_eq!(html(&editor, cx), "<p><b>un</b>o</p><p>dos 🙂</p>");
        cx.simulate_keystrokes("ctrl-x down end backspace backspace ctrl-v");
        assert_eq!(html(&editor, cx), "<p>o</p><p>dosun</p>");
        cx.simulate_keystrokes("ctrl-a delete");
        assert_eq!(html(&editor, cx), "<p></p>");
        cx.simulate_keystrokes("backspace delete left right up down");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(html(&editor, cx), "<p>o</p><p>dosun</p>");
    }

    #[gpui::test]
    fn formats_what_comes_next_and_keeps_the_caret(cx: &mut TestAppContext) {
        let (editor, cx) = open("<p>ab</p>", cx);
        cx.simulate_keystrokes("end ctrl-b");
        cx.simulate_input("cd");
        assert_eq!(html(&editor, cx), "<p>ab<b>cd</b></p>");
        cx.simulate_keystrokes("ctrl-1");
        cx.simulate_input("e");
        editor.update(cx, |e, cx| {
            assert_eq!(e.state().tags, ["todo"]);
            e.format(Format::Size(20.0), cx);
            assert_eq!(e.state().points, 20.0);
            e.format(Format::NoTags, cx);
            e.write("f", cx);
            assert_eq!(e.rich.text, "abcdef");
        });
    }

    #[gpui::test]
    fn composes_accents(cx: &mut TestAppContext) {
        let (editor, cx) = open("<p>🙂</p>", cx);
        cx.simulate_keystrokes("end");
        editor.update_in(cx, |e, window, cx| {
            e.replace_and_mark_text_in_range(None, "´", Some(1..1), window, cx);
            assert_eq!(e.marked_text_range(window, cx), Some(2..3));
            e.replace_text_in_range(None, "é", window, cx);
            assert_eq!(e.marked_text_range(window, cx), None);
        });
        assert_eq!(html(&editor, cx), "<p>🙂é</p>");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(html(&editor, cx), "<p>🙂</p>");
    }
}
