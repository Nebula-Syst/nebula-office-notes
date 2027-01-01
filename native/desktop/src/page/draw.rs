//! Drawing on the page, and selecting, moving and deleting notes and ink.

use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{canvas, div, point, px, size, App, Bounds, Context, CursorStyle, Entity, FillOptions, FillRule, Hsla, KeyDownEvent, LineCap, LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, Window};
use notes_core::ink::{Item, Rect, Seg, BLACK, BLACK_ON_DARK, PENS, P};
use serde_json::json;

use super::{color, Event, Page, Shown};
use crate::history::{Layout, Step};
use crate::theme::Theme;

/// How near an eraser or a click has to be.
const ERASER: f64 = 6.0;
const CLICK: f64 = 4.0;
/// Arrows pressed one after another are undone at once.
const NUDGES: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Type,
    Pen,
    Eraser,
    Lasso,
    Shape,
    Space,
}

/// The tools as they are set, for every page.
#[derive(Clone)]
pub struct Kit {
    pub tool: Tool,
    /// Which of `PENS` it is, unless its color or its width were changed.
    pub pen: Option<usize>,
    pub color: String,
    pub width: f64,
    pub highlighter: bool,
    pub shape: &'static str,
    /// Strokes become the shape they look like.
    pub to_shape: bool,
}

impl Default for Kit {
    fn default() -> Self {
        let mut kit = Self { tool: Tool::Type, pen: None, color: String::new(), width: 0.0, highlighter: false, shape: "line", to_shape: false };
        kit.take(0);
        kit
    }
}

impl Kit {
    pub fn take(&mut self, pen: usize) {
        let p = &PENS[pen];
        (self.pen, self.color, self.width, self.highlighter) = (Some(pen), p.color.into(), p.width, p.highlighter);
    }
}

/// A piece of ink with its outline, which takes long to make.
#[derive(PartialEq)]
pub struct Drawn {
    pub item: Item,
    path: Vec<Seg>,
    filled: bool,
    bounds: Rect,
}

impl Drawn {
    pub fn new(item: Item) -> Self {
        let (path, filled) = item.path();
        Self { bounds: item.bounds(), path, filled, item }
    }

    fn paint(&self, origin: Point<Pixels>, chosen: bool, theme: &Theme, window: &mut Window) {
        let view = window.content_mask().bounds;
        let b = Bounds::new(origin + at((self.bounds.x, self.bounds.y)), size(px(self.bounds.w as f32), px(self.bounds.h as f32)));
        if !view.intersects(&b.dilate(px(40.))) {
            return;
        }
        let hue = if theme.dark && self.item.color == BLACK { BLACK_ON_DARK } else { &self.item.color };
        let mut ink = color(hue).unwrap_or(theme.text);
        if self.item.is_highlighter() {
            ink = ink.opacity(0.45);
        }
        if chosen {
            // A glow around it.
            self.trace(origin, if self.filled { 3. } else { self.item.width as f32 + 3. }, true, theme.focus.opacity(0.45), window);
        }
        self.trace(origin, self.item.width as f32, !self.filled, ink, window);
    }

    fn trace(&self, origin: Point<Pixels>, width: f32, line: bool, ink: Hsla, window: &mut Window) {
        let style = if line {
            PathStyle::Stroke(StrokeOptions { line_width: width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() })
        } else {
            // A stroke that crosses itself has no holes.
            PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero })
        };
        let mut path = PathBuilder::default().with_style(style);
        for seg in &self.path {
            match *seg {
                Seg::Move(p) => path.move_to(origin + at(p)),
                Seg::Line(p) => path.line_to(origin + at(p)),
                Seg::Curve(c, p) => path.curve_to(origin + at(p), origin + at(c)),
                Seg::Close => path.close(),
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
    }
}

fn at((x, y): P) -> Point<Pixels> {
    point(px(x as f32), px(y as f32))
}

/// What the mouse is doing while it is held, with how things were before.
pub(super) enum Doing {
    Draw(Item),
    Erase { last: P, before: Layout },
    Lasso(Vec<P>),
    /// Everything from a height on, moved down or up.
    Space { from: f64, by: f64, least: f64, notes: BTreeSet<usize> },
    Move { from: P, by: P, least: P },
    Width { note: usize, from: f64, was: f64, now: Option<f64> },
}

impl Page {
    pub(super) fn point(&self, at: Point<Pixels>) -> P {
        let at = at - self.scroll.bounds().origin - self.scroll.offset();
        (f32::from(at.x).into(), f32::from(at.y).into())
    }

    /// Where a note is drawn, in the page.
    pub(super) fn place_of(&self, note: usize) -> Option<Rect> {
        let b = *self.places.borrow().get(&note)?;
        let (x, y) = self.point(b.origin);
        Some(Rect { x, y, w: f32::from(b.size.width).into(), h: f32::from(b.size.height).into() })
    }

    pub(super) fn layout(&self) -> Layout {
        let place = |o: &super::Outline| {
            let p = &self.value["outlines"][o.at];
            (p["x"].clone(), p["y"].clone(), p["w"].clone(), o.gone)
        };
        Layout { ink: self.ink.clone(), places: self.outlines.iter().map(place).collect() }
    }

    /// Puts everything back where it was. Notes made since stay.
    pub(super) fn set_layout(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) {
        self.ink = layout.ink;
        for (i, (x, y, w, gone)) in layout.places.into_iter().enumerate() {
            let at = self.outlines[i].at;
            let place = &mut self.value["outlines"][at];
            let resized = place["w"] != w;
            (place["x"], place["y"], place["w"]) = (x, y, w);
            self.outlines[i].gone = gone;
            if resized {
                self.rebuild(i, window, cx);
            }
        }
        self.clear_selection(cx);
        self.ink_changed(cx);
    }

    fn ink_changed(&mut self, cx: &mut Context<Self>) {
        self.ink_edited = true;
        cx.emit(Event::Edited);
        cx.notify();
    }

    fn log_layout(&mut self, before: Layout) {
        self.log.borrow_mut().push(Step::Layout(before));
    }

    pub fn set_kit(&mut self, kit: Kit, window: &mut Window, cx: &mut Context<Self>) {
        self.kit = kit;
        if !matches!(self.kit.tool, Tool::Type | Tool::Lasso) {
            self.clear_selection(cx);
        }
        if self.kit.tool != Tool::Type {
            // Delete and Escape go to the page.
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    pub(super) fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.focus.clone();
        window.focus(&focus, cx);
        self.find_active(window, cx);
    }

    /// Whether some ink is selected, and whether there is anything to delete.
    pub fn has_selected(&self) -> (bool, bool) {
        (!self.chosen.is_empty(), !self.chosen.is_empty() || !self.notes.is_empty())
    }

    pub(super) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.has_selected().1 {
            self.chosen.clear();
            self.notes.clear();
            cx.notify();
        }
    }

    pub(super) fn select_everything(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_page(window, cx);
        self.chosen = self.ink.iter().map(|d| d.item.id.clone()).collect();
        self.notes = (0..self.outlines.len()).filter(|i| !self.outlines[*i].gone).collect();
        cx.notify();
    }

    /// Restyles the ink selected.
    pub fn restyle(&mut self, color: Option<&str>, width: Option<f64>, highlighter: Option<bool>, cx: &mut Context<Self>) {
        let before = self.layout();
        self.change_chosen(|item| item.restyle(color, width, highlighter));
        self.log_layout(before);
        self.ink_changed(cx);
    }

    fn change_chosen(&mut self, change: impl Fn(&mut Item)) {
        for drawn in self.ink.iter_mut().filter(|d| self.chosen.contains(&d.item.id)) {
            let mut item = drawn.item.clone();
            change(&mut item);
            *drawn = Rc::new(Drawn::new(item));
        }
    }

    pub fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if !self.has_selected().1 {
            return;
        }
        let before = self.layout();
        self.ink.retain(|d| !self.chosen.contains(&d.item.id));
        for note in &self.notes {
            self.outlines[*note].gone = true;
        }
        self.log_layout(before);
        self.clear_selection(cx);
        self.ink_changed(cx);
    }

    /// The top and left of what is selected, which the page's edges stop.
    fn edge(&self) -> P {
        let ink = self.chosen_bounds().map(|b| (b.x, b.y));
        let notes = self.notes.iter().map(|i| {
            let place = &self.value["outlines"][self.outlines[*i].at];
            (place["x"].as_f64().unwrap_or_default(), place["y"].as_f64().unwrap_or_default())
        });
        let (x, y) = notes.chain(ink).fold((f64::INFINITY, f64::INFINITY), |a, b| (a.0.min(b.0), a.1.min(b.1)));
        (if x.is_finite() { x.max(0.0) } else { 0.0 }, if y.is_finite() { y.max(0.0) } else { 0.0 })
    }

    fn chosen_bounds(&self) -> Option<Rect> {
        Rect::union(self.ink.iter().filter(|d| self.chosen.contains(&d.item.id)).map(|d| d.bounds))
    }

    fn shift(&mut self, (dx, dy): P) {
        self.change_chosen(|item| item.shift(dx, dy));
        for note in self.notes.clone() {
            self.shift_note(note, dx, dy);
        }
    }

    fn shift_note(&mut self, note: usize, dx: f64, dy: f64) {
        let place = &mut self.value["outlines"][self.outlines[note].at];
        for (key, by) in [("x", dx), ("y", dy)] {
            place[key] = json!((place[key].as_f64().unwrap_or_default() + by).round().max(0.0));
        }
    }

    fn nudge(&mut self, by: P, cx: &mut Context<Self>) {
        if self.nudged.is_none_or(|last| last.elapsed() > NUDGES) {
            let before = self.layout();
            self.log_layout(before);
        }
        self.nudged = Some(Instant::now());
        let (x, y) = self.edge();
        self.shift((by.0.max(-x), by.1.max(-y)));
        self.ink_changed(cx);
    }

    /// Keys while no text is being written.
    pub(super) fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let key = &event.keystroke;
        let (command, shift) = (key.modifiers.secondary(cx), key.modifiers.shift);
        let any = self.has_selected().1;
        let step = if shift { 1.0 } else { 10.0 };
        match key.key.as_str() {
            "z" if command => self.step(!shift, window, cx),
            "y" if command => self.step(false, window, cx),
            "a" if command => self.select_everything(window, cx),
            "delete" | "backspace" if any => self.delete_selected(cx),
            "left" if any => self.nudge((-step, 0.0), cx),
            "right" if any => self.nudge((step, 0.0), cx),
            "up" if any => self.nudge((0.0, -step), cx),
            "down" if any => self.nudge((0.0, step), cx),
            "escape" if any => self.clear_selection(cx),
            "enter" if self.notes.len() == 1 => {
                let note = self.notes.pop_first().unwrap_or_default();
                let last = self.texts().into_iter().rfind(|(s, _)| s.outline == note).map(|(_, e)| e.clone());
                self.clear_selection(cx);
                if let Some(last) = last {
                    self.go(&last, None, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Selects the ink under the mouse, if there is any.
    pub(super) fn pick(&mut self, at: P, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.ink.iter().rev().find(|d| d.item.hit(at, at, CLICK)).map(|d| d.item.id.clone()) else { return false };
        self.clear_selection(cx);
        self.chosen.insert(id);
        self.focus_page(window, cx);
        cx.notify();
        true
    }

    pub(super) fn grab_note(&mut self, note: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        if !self.notes.contains(&note) {
            self.clear_selection(cx);
            self.notes.insert(note);
        }
        self.focus_page(window, cx);
        self.grab(event, cx);
    }

    fn grab(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.doing = Some(Doing::Move { from: self.point(event.position), by: (0.0, 0.0), least: self.edge() });
        cx.notify();
    }

    pub(super) fn grab_width(&mut self, note: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        let Some(place) = self.place_of(note) else { return };
        self.doing = Some(Doing::Width { note, from: self.point(event.position).0, was: place.w, now: None });
        cx.notify();
    }

    fn start(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        self.focus_page(window, cx);
        let at = self.point(event.position);
        let kit = &self.kit;
        self.doing = match kit.tool {
            Tool::Type => None,
            Tool::Pen => Some(Doing::Draw(Item::stroke(&kit.color, kit.width, kit.highlighter, at, 0.5))),
            Tool::Shape => Some(Doing::Draw(Item::shape(kit.shape, &kit.color, kit.width, at, at))),
            Tool::Eraser => Some(Doing::Erase { last: at, before: self.layout() }),
            Tool::Lasso => {
                self.clear_selection(cx);
                Some(Doing::Lasso(vec![at]))
            }
            Tool::Space => {
                let tops: Vec<(usize, f64)> = (0..self.outlines.len()).filter(|i| !self.outlines[*i].gone).filter_map(|i| Some((i, self.place_of(i)?.y))).filter(|t| t.1 >= at.1).collect();
                let ink = self.ink.iter().map(|d| d.bounds.y).filter(|y| *y >= at.1);
                let top = tops.iter().map(|t| t.1).chain(ink).fold(f64::INFINITY, f64::min);
                // Space taken away only pulls things up to the line.
                let least = if top.is_finite() { at.1 - top } else { f64::NEG_INFINITY };
                Some(Doing::Space { from: at.1, by: 0.0, least, notes: tops.iter().map(|t| t.0).collect() })
            }
        };
        if self.kit.tool == Tool::Eraser {
            self.held(at, false, window, cx);
        }
        cx.notify();
    }

    /// The mouse moved with its button down.
    fn held(&mut self, at: P, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.doing {
            Some(Doing::Draw(item)) => item.draw_to(at, 0.5, shift),
            Some(Doing::Lasso(points)) => points.push(at),
            Some(Doing::Erase { last, .. }) => {
                let from = std::mem::replace(last, at);
                self.ink.retain(|d| !d.item.hit(from, at, ERASER));
            }
            Some(Doing::Space { from, by, least, .. }) => *by = (at.1 - *from).max(*least),
            Some(Doing::Move { from, by, least }) => {
                let to = ((at.0 - from.0).max(-least.0), (at.1 - from.1).max(-least.1));
                // A click that trembles moves nothing.
                if *by != (0.0, 0.0) || to.0.hypot(to.1) >= 2.0 {
                    *by = to;
                }
            }
            Some(Doing::Width { note, from, was, now }) => {
                let by = at.0 - *from;
                if now.is_some() || by.abs() >= 2.0 {
                    let wide = (*was + by).round().max(80.0);
                    *now = Some(wide);
                    for part in &self.outlines[*note].parts {
                        if let Shown::Text(editor) = part {
                            editor.update(cx, |e, cx| e.fix_width(px(wide as f32), cx));
                        }
                    }
                }
            }
            None => return,
        }
        let _ = window;
        cx.notify();
    }

    fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doing) = self.doing.take() else { return };
        cx.notify();
        let before = self.layout();
        match doing {
            Doing::Draw(item) => {
                let Some(item) = item.finish(self.kit.to_shape) else { return };
                self.ink.push(Rc::new(Drawn::new(item)));
                self.log_layout(before);
            }
            Doing::Erase { before, .. } => {
                if before.ink.len() == self.ink.len() {
                    return;
                }
                self.log_layout(before);
            }
            Doing::Lasso(points) => {
                if points.len() >= 3 {
                    self.chosen = self.ink.iter().filter(|d| d.item.inside(&points)).map(|d| d.item.id.clone()).collect::<HashSet<_>>();
                    let middle = |i: &usize| self.place_of(*i).is_some_and(|r| notes_core::ink::encloses(&points, (r.x + r.w / 2.0, r.y + r.h / 2.0)));
                    self.notes = (0..self.outlines.len()).filter(|i| !self.outlines[*i].gone).filter(middle).collect();
                }
                return;
            }
            Doing::Space { from, by, notes, .. } => {
                if by.abs() <= 1.0 {
                    return;
                }
                for drawn in self.ink.iter_mut().filter(|d| d.bounds.y >= from) {
                    let mut item = drawn.item.clone();
                    item.shift(0.0, by);
                    *drawn = Rc::new(Drawn::new(item));
                }
                notes.into_iter().for_each(|note| self.shift_note(note, 0.0, by));
                self.log_layout(before);
            }
            Doing::Move { by, .. } => {
                if by.0.hypot(by.1) < 1.0 {
                    return;
                }
                self.shift(by);
                self.log_layout(before);
            }
            Doing::Width { note, now, .. } => {
                let Some(now) = now else { return };
                let at = self.outlines[note].at;
                self.value["outlines"][at]["w"] = json!(now);
                self.rebuild(note, window, cx);
                self.log_layout(before);
            }
        }
        self.ink_changed(cx);
    }

    /// How far a note is drawn from its place while it is being moved.
    pub(super) fn moved(&self, note: usize) -> P {
        match &self.doing {
            Some(Doing::Move { by, .. }) if self.notes.contains(&note) => *by,
            Some(Doing::Space { by, notes, .. }) if notes.contains(&note) => (0.0, *by),
            _ => (0.0, 0.0),
        }
    }

    /// The width a note is being given.
    pub(super) fn widened(&self, note: usize) -> Option<f64> {
        match &self.doing {
            Some(Doing::Width { note: held, now, .. }) if *held == note => *now,
            _ => None,
        }
    }

    /// The end of everything drawn, for how far the page goes.
    pub(super) fn ink_end(&self) -> P {
        Rect::union(self.ink.iter().map(|d| d.bounds)).map_or((0.0, 0.0), |b| (b.x + b.w, b.y + b.h))
    }

    /// The ink of the page. Highlighters go under the letters, which their
    /// light would otherwise cover.
    pub(super) fn show_ink(&self, under: bool, theme: &Theme) -> impl IntoElement {
        let mut ink: Vec<(Rc<Drawn>, bool, P)> = Vec::new();
        for drawn in self.ink.iter().filter(|d| d.item.is_highlighter() == under) {
            let chosen = self.chosen.contains(&drawn.item.id);
            let by = match &self.doing {
                Some(Doing::Move { by, .. }) if chosen => *by,
                Some(Doing::Space { from, by, .. }) if drawn.bounds.y >= *from => (0.0, *by),
                _ => (0.0, 0.0),
            };
            ink.push((drawn.clone(), chosen, by));
        }
        if let Some(Doing::Draw(item)) = self.doing.as_ref().filter(|d| matches!(d, Doing::Draw(i) if i.is_highlighter() == under)) {
            ink.push((Rc::new(Drawn::new(item.clone())), false, (0.0, 0.0)));
        }
        let theme = theme.clone();
        canvas(|_, _, _| (), move |bounds, _, window, _| ink.iter().for_each(|(d, chosen, by)| d.paint(bounds.origin + at(*by), *chosen, &theme, window))).absolute().top_0().left_0().size_full()
    }

    /// What lies over the page: the tool in use, the lasso, the box around
    /// the ink selected and the space being made.
    pub(super) fn show_tools(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        let all = self.scroll.bounds().size;
        let more = self.scroll.max_offset();
        let whole = || div().absolute().top_0().left_0().w(all.width + more.x).h(all.height + more.y);
        if self.kit.tool != Tool::Type {
            let cursor = match self.kit.tool {
                Tool::Space => CursorStyle::ResizeUpDown,
                _ => CursorStyle::Crosshair,
            };
            out.push(whole().id("tool").block_mouse_except_scroll().cursor(cursor).on_mouse_down(MouseButton::Left, cx.listener(Self::start)).into_any_element());
        }
        if let Some(b) = self.chosen_bounds() {
            let by = if let Some(Doing::Move { by, .. }) = &self.doing { *by } else { (0.0, 0.0) };
            let corner = at((b.x + by.0 - 4.0, b.y + by.1 - 4.0));
            out.push(
                div()
                    .id("chosen")
                    .absolute()
                    .left(corner.x)
                    .top(corner.y)
                    .w(px(b.w as f32 + 8.))
                    .h(px(b.h as f32 + 8.))
                    .border_1()
                    .border_dashed()
                    .border_color(theme.focus)
                    .cursor_move()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            this.focus_page(window, cx);
                            this.grab(event, cx);
                        }),
                    )
                    .into_any_element(),
            );
        }
        match &self.doing {
            Some(Doing::Space { from, by, .. }) => {
                let band = whole().top(px(from.min(from + by) as f32)).h(px(by.abs() as f32)).bg(theme.focus.opacity(0.1));
                out.extend([band.into_any_element(), whole().top(px(*from as f32)).h(px(2.)).border_t_2().border_dashed().border_color(theme.focus).into_any_element()]);
            }
            Some(Doing::Lasso(points)) if points.len() > 1 => {
                let (points, ink) = (points.clone(), theme.focus);
                let paint = move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
                    for mut path in [PathBuilder::fill(), PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(3.)])] {
                        let filled = matches!(path.style, PathStyle::Fill(_));
                        path.move_to(bounds.origin + at(points[0]));
                        points[1..].iter().for_each(|p| path.line_to(bounds.origin + at(*p)));
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, if filled { ink.opacity(0.08) } else { ink });
                        }
                    }
                };
                out.push(canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full().into_any_element());
            }
            _ => {}
        }
        if self.doing.is_some() {
            out.push(follow(cx.entity()).into_any_element());
        }
        out
    }
}

/// Follows the mouse while it is held, also out of the page.
fn follow(page: Entity<Page>) -> impl IntoElement {
    let paint = move |_: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
        let held = page.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() {
                held.update(cx, |p, cx| match event.pressed_button {
                    Some(MouseButton::Left) => p.held(p.point(event.position), event.modifiers.shift, window, cx),
                    // It was let go out of the window.
                    _ => p.release(window, cx),
                });
            }
        });
        let held = page.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Left {
                held.update(cx, |p, cx| p.release(window, cx));
            }
        });
    };
    canvas(|_, _, _| (), paint).absolute().size_0()
}
