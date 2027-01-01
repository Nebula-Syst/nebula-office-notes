//! The page on screen: its notes, pictures and ink.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    canvas, div, fill, img, point, prelude::*, px, rgb, size, transparent_black, AnyElement, Bounds, Context, Entity, EventEmitter, Focusable, Hsla, ImageSource, MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder, Pixels, Point, RenderImage, SharedString,
    ScrollHandle, TextRun, WeakEntity, Window,
};
use serde_json::{json, Value};

use crate::editor::{self, color, Editor, Format, State};
use notes_core::notes::{now, text};
use notes_core::look::BODY;
use notes_core::parts::{parts, Cell, Part};
use crate::theme::{Theme, FONT};

/// Widest a note gets before its lines break.
const WIDEST: f32 = 640.0;
const INK: &str = "#1f1f1f";

pub struct Page {
    pub value: Value,
    pub title: Entity<Editor>,
    outlines: Vec<Outline>,
    pictures: HashMap<String, Option<Arc<RenderImage>>>,
    assets: PathBuf,
    scroll: ScrollHandle,
    /// The text last written in, which the toolbar formats.
    active: Option<WeakEntity<Editor>>,
    /// The note being moved, and where in it the mouse took it.
    moving: Option<(usize, Point<Pixels>)>,
    /// The last note was made by a click and has nothing in it yet.
    fresh: bool,
}

pub enum Event {
    Edited,
    /// The caret moved, so the ribbon may look otherwise.
    Moved,
}

impl EventEmitter<Event> for Page {}

struct Outline {
    /// Its place in the file.
    at: usize,
    parts: Vec<Shown>,
    edited: bool,
}

enum Shown {
    Text(Entity<Editor>),
    Still(Part),
}

impl Page {
    pub fn new(value: Value, root: &Path, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| Editor::line(text(&value, "title"), "", 80.0 / 3.0, 900.0, window, cx).fitting(284.0).light());
        cx.subscribe(&title, |_, _, event, cx| match event {
            editor::Event::Changed => cx.emit(Event::Edited),
            _ => {}
        })
        .detach();
        cx.observe(&title, |_, _, cx| cx.emit(Event::Moved)).detach();
        cx.on_release(|this, cx| {
            // Pictures leave the graphics memory with their page.
            for picture in this.pictures.drain().filter_map(|(_, p)| p) {
                cx.drop_image(picture, None);
            }
        })
        .detach();
        let mut page = Self { value, title, outlines: Vec::new(), pictures: HashMap::new(), assets: root.join("assets"), scroll: ScrollHandle::new(), active: None, moving: None, fresh: false };
        for at in 0..page.value["outlines"].as_array().map_or(0, Vec::len) {
            page.show_outline(at, window, cx);
        }
        page
    }

    pub fn id(&self) -> &str {
        text(&self.value, "id")
    }

    fn show_outline(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let place = &self.value["outlines"][at];
        // A note that was never resized is as wide as its text.
        let wide = place["w"].as_f64().map(|w| (w as f32).clamp(40.0, 4000.0));
        let index = self.outlines.len();
        let parts = parts(text(place, "html"));
        let parts = parts
            .into_iter()
            .map(|part| match part {
                Part::Text(rich) => {
                    let editor = cx.new(|cx| {
                        let editor = Editor::new(rich, wide.unwrap_or(WIDEST), window, cx);
                        if wide.is_some() { editor } else { editor.fitting(40.0) }
                    });
                    cx.observe(&editor, |_, _, cx| cx.emit(Event::Moved)).detach();
                    cx.subscribe(&editor, move |this, _, event, cx| match event {
                        editor::Event::Changed => {
                            this.outlines[index].edited = true;
                            this.fresh &= index + 1 < this.outlines.len();
                            cx.emit(Event::Edited);
                        }
                        _ => {}
                    })
                    .detach();
                    Shown::Text(editor)
                }
                Part::Picture { asset, width, html } => {
                    let width = if width > 0.0 { width } else { 600.0 };
                    self.read_picture(&asset, width * window.scale_factor(), cx);
                    Shown::Still(Part::Picture { asset, width, html })
                }
                part => Shown::Still(part),
            })
            .collect();
        self.outlines.push(Outline { at, parts, edited: false });
    }

    /// Reads a picture away from the screen's thread, and keeps only the size shown.
    fn read_picture(&mut self, asset: &str, width: f32, cx: &mut Context<Self>) {
        if self.pictures.insert(asset.into(), None).is_some() {
            return;
        }
        let (path, asset) = (self.assets.join(asset), asset.to_owned());
        let read = cx.background_executor().spawn(async move {
            let full = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
            let width = (width as u32).clamp(1, 4096);
            let small = if full.width() > width { full.thumbnail(width, u32::MAX) } else { full };
            let mut pixels = small.into_rgba8();
            // The graphics card takes blue first.
            pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
        });
        cx.spawn(async move |this, cx| {
            let Some(picture) = read.await else { return };
            // Nothing to do if the page was closed meanwhile.
            let _ = this.update(cx, |this, cx| {
                this.pictures.insert(asset, Some(picture));
                cx.notify();
            });
        })
        .detach();
    }

    /// What to write in the page's file.
    pub fn commit(&mut self, cx: &gpui::App) -> Value {
        self.value["title"] = json!(self.title.read(cx).rich.text);
        for outline in self.outlines.iter_mut().filter(|o| o.edited) {
            let html: String = outline
                .parts
                .iter()
                .map(|part| match part {
                    Shown::Text(editor) => editor.read(cx).rich.html(),
                    Shown::Still(Part::Picture { html, .. } | Part::Table { html, .. } | Part::Other { html, .. }) => html.clone(),
                    Shown::Still(Part::Text(rich)) => rich.html(),
                })
                .collect();
            self.value["outlines"][outline.at]["html"] = json!(html);
            outline.edited = false;
        }
        let mut value = self.value.clone();
        if let Some(list) = value["outlines"].as_array_mut().filter(|_| self.fresh) {
            list.pop();
        }
        value
    }

    /// What a command acts on: the note or title written in last.
    pub fn active(&self) -> Option<Entity<Editor>> {
        self.active.as_ref().and_then(WeakEntity::upgrade)
    }

    /// Learns which text has the focus.
    pub fn find_active(&mut self, window: &Window, cx: &gpui::App) {
        let notes = self.outlines.iter().flat_map(|o| &o.parts).filter_map(|p| if let Shown::Text(e) = p { Some(e) } else { None });
        if let Some(editor) = notes.chain([&self.title]).find(|e| e.focus_handle(cx).is_focused(window)) {
            self.active = Some(editor.downgrade());
        }
    }

    /// How the text being written looks, if any is.
    pub fn state(&self, window: &Window, cx: &gpui::App) -> Option<State> {
        let editor = self.active()?;
        editor.focus_handle(cx).is_focused(window).then(|| editor.read(cx).state())
    }

    pub fn set(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        self.value[key] = value;
        cx.emit(Event::Edited);
        cx.notify();
    }

    pub fn format(&mut self, format: Format, cx: &mut Context<Self>) {
        if let Some(editor) = self.active() {
            editor.update(cx, |editor, cx| editor.format(format, cx));
        }
    }

    /// A click on the paper starts a note there.
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The window would take the focus back after this.
        window.prevent_default();
        let at = event.position - self.scroll.bounds().origin - self.scroll.offset();
        let (x, y) = (f32::from(at.x).round().max(8.0), (f32::from(at.y) - 20.0).round().max(90.0));
        if self.fresh {
            // The empty one moves here instead.
            let place = &mut self.value["outlines"][self.outlines.len() - 1];
            (place["x"], place["y"]) = (json!(x), json!(y));
        } else {
            let id = format!("o{}", now().replace(|c: char| !c.is_ascii_digit(), ""));
            let Some(list) = self.value["outlines"].as_array_mut() else { return };
            list.push(json!({ "id": id, "x": x, "y": y, "w": null, "html": "<p></p>" }));
            let index = list.len() - 1;
            self.show_outline(index, window, cx);
            self.fresh = true;
        }
        if let Some(Shown::Text(editor)) = self.outlines.last().and_then(|o| o.parts.first()) {
            let focus = editor.focus_handle(cx);
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((index, held)) = self.moving else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.moving = None;
            return;
        }
        let to = event.position - self.scroll.offset() - held;
        let place = &mut self.value["outlines"][self.outlines[index].at];
        (place["x"], place["y"]) = (json!(f32::from(to.x).round().max(8.0)), json!(f32::from(to.y).round().max(0.0)));
        cx.emit(Event::Edited);
        cx.notify();
    }

    fn part(&self, part: &Shown, theme: &Theme, window: &Window) -> AnyElement {
        match part {
            Shown::Text(editor) => editor.clone().into_any_element(),
            Shown::Still(Part::Picture { asset, width, .. }) => match self.pictures.get(asset) {
                Some(Some(picture)) => {
                    let size = picture.size(0);
                    let (w, h) = (size.width.0 as f32, size.height.0 as f32);
                    img(ImageSource::Render(picture.clone())).w(px(*width)).h(px(width * h / w)).into_any_element()
                }
                _ => div().w(px(*width)).h(px(width * 0.6)).bg(theme.hover).into_any_element(),
            },
            Shown::Still(Part::Table { rows, .. }) => table(rows, theme, window),
            Shown::Still(Part::Other { text, .. }) => div().px_1().bg(theme.hover).child(text.clone()).into_any_element(),
            Shown::Still(Part::Text(rich)) => div().child(rich.text.clone()).into_any_element(),
        }
    }

    fn outline(&self, index: usize, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let outline = &self.outlines[index];
        let place = &self.value["outlines"][outline.at];
        let n = |key: &str, or: f64| place[key].as_f64().unwrap_or(or) as f32;
        let (x, y) = (n("x", 48.0), n("y", 130.0));
        let active = outline.parts.iter().any(|p| matches!(p, Shown::Text(e) if e.focus_handle(cx).is_focused(window)));
        let group = SharedString::from(format!("note {index}"));
        let (line, bar) = (theme.frame, theme.frame_bar);
        let none = transparent_black();
        let dots = crate::icons::glyph("more", 12., theme.text3, theme, cx).opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)).when(active, |d| d.opacity(1.));
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .pr(px(80.))
            .pb(px(200.))
            .child(
                div()
                    .group(group.clone())
                    .relative()
                    .min_w(px(40.))
                    .pt(px(9.))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(-6.))
                            .right(px(-6.))
                            .bottom(px(-6.))
                            .border_1()
                            .border_color(if active { line } else { none })
                            .group_hover(group.clone(), move |s| s.border_color(if active { line } else { line.opacity(0.55) })),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(-6.))
                            .right(px(-6.))
                            .h(px(9.))
                            .flex()
                            .justify_center()
                            .items_center()
                            .overflow_hidden()
                            .cursor_move()
                            .border_1()
                            .border_color(if active { line } else { none })
                            .when(active, |d| d.bg(bar))
                            .group_hover(group, move |s| s.bg(if active { bar } else { bar.opacity(0.7) }))
                            .child(dots)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.moving = Some((index, event.position - this.scroll.offset() - point(px(x), px(y))));
                                }),
                            ),
                    )
                    .child(div().relative().flex().flex_col().items_start().children(outline.parts.iter().map(|p| self.part(p, theme, window)))),
            )
    }
}

/// A table with its columns as wide as their longest line.
fn table(rows: &[Vec<Cell>], theme: &Theme, window: &Window) -> AnyElement {
    let wide = |cell: &Cell| {
        let mut run = TextRun { len: 0, font: gpui::font(FONT), color: theme.note, background_color: None, underline: None, strikethrough: None };
        if cell.bold {
            run.font.weight = gpui::FontWeight::SEMIBOLD;
        }
        let longest = cell.text.split('\n').map(|line| {
            run.len = line.len();
            window.text_system().shape_line(line.to_owned().into(), px(BODY), &[run.clone()], None).width()
        });
        (longest.fold(px(0.), Pixels::max) + px(13.)).ceil().clamp(px(60.), px(360.))
    };
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let columns: Vec<Pixels> = (0..count).map(|i| rows.iter().filter_map(|r| r.get(i)).map(wide).fold(px(60.), Pixels::max)).collect();
    let line = rgb(0xa6a6a6);
    div()
        .my(px(2.))
        .flex()
        .flex_col()
        .border_t_1()
        .border_l_1()
        .border_color(line)
        .children(rows.iter().map(|row| {
            div().flex().children(row.iter().zip(&columns).map(|(cell, width)| {
                let text = div().w(*width).px(px(6.)).py(px(2.)).border_r_1().border_b_1().border_color(line).child(cell.text.clone());
                if cell.bold { text.font_weight(gpui::FontWeight::SEMIBOLD) } else { text }
            }))
        }))
        .into_any_element()
}

/// Ruled or squared paper.
fn rules(kind: &str, color: Hsla) -> impl IntoElement {
    let step = match kind {
        "narrow" | "grid-medium" => 20.0,
        "standard" => 29.0,
        "wide" => 34.0,
        "grid-small" => 13.0,
        "grid-large" => 32.0,
        "grid-xl" => 48.0,
        _ => 24.0_f32,
    };
    let squared = kind.starts_with("grid");
    canvas(
        |_, _, _| (),
        move |paper, _, window, _| {
            let view = window.content_mask().bounds;
            let lines = |from: Pixels, until: Pixels, origin: Pixels| {
                let first = (f32::from(from - origin) / step).floor().max(1.0);
                (0..).map(move |i| origin + px((first + i as f32) * step - 1.0)).take_while(move |at| *at < until)
            };
            for y in lines(view.top(), view.bottom(), paper.top()) {
                window.paint_quad(fill(Bounds::new(point(view.left(), y), size(view.size.width, px(1.))), color));
            }
            for x in lines(view.left(), view.right(), paper.left()).take_while(|_| squared) {
                window.paint_quad(fill(Bounds::new(point(x, view.top()), size(px(1.), view.size.height)), color));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let strokes: Vec<Stroke> = self.value["ink"].as_array().into_iter().flatten().filter_map(|i| stroke(i, &theme)).collect();
        let (mut right, mut bottom) = (900.0_f32, 600.0_f32);
        for p in strokes.iter().flat_map(|s| &s.points) {
            (right, bottom) = (right.max(p.0 + 80.0), bottom.max(p.1 + 200.0));
        }
        let ink = canvas(|_, _, _| (), move |bounds, _, window, _| strokes.iter().for_each(|s| s.paint(bounds, window))).absolute().left_0().top_0().w(px(right)).h(px(bottom));
        let paper = notes_core::colors::paper(text(&self.value, "color"), theme.dark).and_then(color).unwrap_or(theme.paper);
        let rule = color(text(&self.value, "ruleColor")).unwrap_or(theme.rule);
        let created = text(&self.value, "created");
        let meta = div()
            .flex()
            .gap(px(28.))
            .pt(px(6.))
            .pl(px(14.))
            .text_size(px(38.0 / 3.0))
            .text_color(theme.meta)
            .children([notes_core::dates::long(created), notes_core::dates::time(created)].map(|s| div().whitespace_nowrap().child(s)));
        div()
            .id("paper")
            .relative()
            .size_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .bg(paper)
            .text_color(theme.note)
            .font_family(FONT)
            .text_size(px(BODY))
            .line_height(px(BODY * 1.38))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::drag))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.moving = None))
            .children(self.value["rules"].as_str().map(|kind| rules(kind, rule)))
            .child(
                div()
                    .absolute()
                    .left(px(36.))
                    .top(px(44.))
                    .child(div().px(px(2.)).pb(px(4.)).border_b_1().border_color(theme.title_line).child(self.title.clone()))
                    .child(meta),
            )
            .children((0..self.outlines.len()).map(|i| self.outline(i, &theme, window, cx)).collect::<Vec<_>>())
            .child(ink)
    }
}

struct Stroke {
    points: Vec<(f32, f32)>,
    width: f32,
    color: Hsla,
}

impl Stroke {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let at = |p: &(f32, f32)| -> Point<Pixels> { bounds.origin + point(px(p.0), px(p.1)) };
        let Some((first, rest)) = self.points.split_first() else { return };
        let mut path = PathBuilder::stroke(px(self.width));
        path.move_to(at(first));
        rest.iter().for_each(|p| path.line_to(at(p)));
        if let Ok(path) = path.build() {
            window.paint_path(path, self.color);
        }
    }
}

fn stroke(item: &Value, theme: &Theme) -> Option<Stroke> {
    let n = |key: &str| item[key].as_f64().unwrap_or_default() as f32;
    // Black ink is light on dark paper.
    let mut ink = color(text(item, "color")).filter(|_| !(theme.dark && text(item, "color") == INK)).unwrap_or(theme.text);
    if item["highlighter"] == true {
        ink = ink.opacity(0.4);
    }
    let (a, b) = ((n("x1"), n("y1")), (n("x2"), n("y2")));
    let (l, r, t, d) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
    let (cx, cy) = ((l + r) / 2.0, (t + d) / 2.0);
    let points = match text(item, "kind") {
        "rect" => vec![(l, t), (r, t), (r, d), (l, d), (l, t)],
        "triangle" => vec![(cx, t), (r, d), (l, d), (cx, t)],
        "diamond" => vec![(cx, t), (r, cy), (cx, d), (l, cy), (cx, t)],
        "ellipse" => (0..=48).map(|i| (i as f32 / 48.0) * std::f32::consts::TAU).map(|s| (cx + s.cos() * (r - l) / 2.0, cy + s.sin() * (d - t) / 2.0)).collect(),
        kind @ ("arrow" | "doubleArrow") => {
            let angle = (b.1 - a.1).atan2(b.0 - a.0);
            let head = |tip: (f32, f32), turn: f32| [2.6_f32, -2.6].map(|s| (tip.0 + (angle + turn + s).cos() * 14.0, tip.1 + (angle + turn + s).sin() * 14.0));
            let [b1, b2] = head(b, 0.0);
            let mut points = vec![a, b, b1, b, b2];
            if kind == "doubleArrow" {
                let [a1, a2] = head(a, std::f32::consts::PI);
                points.splice(0..0, [a1, a, a2]);
            }
            points
        }
        "line" => vec![a, b],
        _ => item["points"].as_array().into_iter().flatten().map(|p| (p[0].as_f64().unwrap_or_default() as f32, p[1].as_f64().unwrap_or_default() as f32)).collect(),
    };
    (points.len() > 1).then(|| Stroke { points, width: n("width").max(1.0), color: ink })
}
