//! Drawing with a finger or a pen, and moving what lies on the paper.

use std::collections::{BTreeSet, HashSet};

use notes_core::ink::{encloses, svg, Item, Rect, Tool, BLACK, BLACK_ON_DARK, P};
use serde_json::json;
use slint::{Color, SharedString};

use crate::page::Page;
use crate::{art, Ink, Over};

/// How near an eraser or a touch has to be.
const ERASER: f64 = 6.0;
const TOUCH: f64 = 8.0;

/// A piece of ink with its outline, which takes long to make.
pub struct Drawn {
    pub item: Item,
    path: SharedString,
    filled: bool,
    bounds: Rect,
}

impl Drawn {
    pub fn new(item: Item) -> Self {
        let (path, filled) = item.path();
        Self { path: svg(&path).into(), filled, bounds: item.bounds(), item }
    }

    fn change(&mut self, change: impl FnOnce(&mut Item)) {
        change(&mut self.item);
        *self = Self::new(self.item.clone());
    }

    fn row(&self, dark: bool, (dx, dy): P, glow: bool) -> Ink {
        let color = art::color(if dark && self.item.color == BLACK { BLACK_ON_DARK } else { &self.item.color });
        let marker = self.item.is_highlighter();
        let color = if glow { art::color(if dark { "#6ea4ef" } else { "#2b6fd6" }).with_alpha(0.45) } else if marker { color.with_alpha(0.45) } else { color };
        let clear = Color::default();
        let b = self.bounds;
        let width = if self.filled { 0.0 } else { self.item.width as f32 };
        Ink {
            path: self.path.clone(),
            x: (b.x + dx) as f32,
            y: (b.y + dy) as f32,
            left: b.x as f32,
            top: b.y as f32,
            w: b.w.max(1.0) as f32,
            h: b.h.max(1.0) as f32,
            fill: if self.filled { color } else { clear },
            line: if self.filled && !glow { clear } else { color },
            width: if glow { width + 3.0 } else { width },
            under: marker,
        }
    }
}

/// What the finger is doing while it is down.
pub enum Doing {
    Draw(Item),
    Erase { last: P, any: bool },
    Lasso(Vec<P>),
    /// Everything from a height on, moved down or up.
    Space { from: f64, by: f64, least: f64, notes: BTreeSet<usize> },
    Move { from: P, by: P, least: P },
    Width { note: usize, from: f64, was: f64, now: Option<f64> },
}

impl Page {
    fn place_of(&self, note: usize) -> Rect {
        let (x, y, _) = self.place(note);
        let (w, h) = self.sizes.get(&note).copied().unwrap_or((40.0, 30.0));
        Rect { x, y, w, h }
    }

    fn all(&self) -> Vec<usize> {
        (0..self.outlines.len()).filter(|i| !self.outlines[*i].gone).collect()
    }

    /// How big the paper is, for a screen.
    pub fn extent(&self, screen: P) -> P {
        let notes = self.all().into_iter().map(|i| self.place_of(i));
        let end = Rect::union(notes.chain(self.ink.iter().map(|d| d.bounds)).map(|r| Rect { w: r.w.max(1.0), h: r.h.max(1.0), ..r }));
        let (right, bottom) = end.map_or((0.0, 0.0), |r| (r.x + r.w, r.y + r.h));
        (screen.0.max(right + 16.0), screen.1.max(bottom + 320.0))
    }

    /// Ink, and whatever can be deleted.
    pub fn has_selected(&self) -> (bool, bool) {
        (!self.chosen.is_empty(), !self.chosen.is_empty() || !self.notes.is_empty())
    }

    pub fn clear_selection(&mut self) {
        self.chosen.clear();
        self.notes.clear();
        self.show_ink();
        self.show_notes();
    }

    pub fn start(&mut self, tool: Tool, at: P) {
        let kit = self.kit.clone();
        self.doing = match tool {
            Tool::Type => None,
            Tool::Pen => Some(Doing::Draw(Item::stroke(&kit.color, kit.width, kit.highlighter, at, 0.5))),
            Tool::Shape => Some(Doing::Draw(Item::shape(kit.shape, &kit.color, kit.width, at, at))),
            Tool::Eraser => {
                self.remember(None);
                Some(Doing::Erase { last: at, any: false })
            }
            Tool::Lasso => {
                self.clear_selection();
                Some(Doing::Lasso(vec![at]))
            }
            Tool::Space => {
                let notes: BTreeSet<usize> = self.all().into_iter().filter(|i| self.place(*i).1 >= at.1).collect();
                let tops = notes.iter().map(|i| self.place(*i).1).chain(self.ink.iter().map(|d| d.bounds.y).filter(|y| *y >= at.1));
                let top = tops.fold(f64::INFINITY, f64::min);
                let least = if top.is_finite() { at.1 - top } else { f64::NEG_INFINITY };
                Some(Doing::Space { from: at.1, by: 0.0, least, notes })
            }
        };
        self.hold(at);
    }

    /// Takes what is selected, or a note by its bar.
    pub fn grab(&mut self, note: Option<usize>, at: P) {
        if let Some(note) = note.filter(|n| !self.notes.contains(n)) {
            self.clear_selection();
            self.notes.insert(note);
        }
        let notes = self.notes.iter().map(|i| self.place(*i)).map(|p| (p.0, p.1));
        let ink = self.chosen_bounds().map(|b| (b.x, b.y));
        let least = notes.chain(ink).fold((f64::INFINITY, f64::INFINITY), |a, b| (a.0.min(b.0), a.1.min(b.1)));
        self.doing = Some(Doing::Move { from: at, by: (0.0, 0.0), least: (least.0.max(0.0), least.1.max(0.0)) });
        self.show_notes();
    }

    pub fn grab_width(&mut self, note: usize, at: P) {
        self.doing = Some(Doing::Width { note, from: at.0, was: self.place_of(note).w, now: None });
    }

    pub fn hold(&mut self, at: P) {
        match &mut self.doing {
            Some(Doing::Draw(item)) => item.draw_to(at, 0.5, false),
            Some(Doing::Lasso(points)) => points.push(at),
            Some(Doing::Erase { last, any }) => {
                let from = std::mem::replace(last, at);
                let before = self.ink.len();
                self.ink.retain(|d| !d.item.hit(from, at, ERASER));
                *any |= before != self.ink.len();
            }
            Some(Doing::Space { from, by, least, .. }) => *by = (at.1 - *from).max(*least),
            Some(Doing::Move { from, by, least }) => {
                let to = ((at.0 - from.0).max(-least.0), (at.1 - from.1).max(-least.1));
                if *by != (0.0, 0.0) || to.0.hypot(to.1) >= 2.0 {
                    *by = to;
                }
            }
            Some(Doing::Width { from, was, now, .. }) => {
                if now.is_some() || (at.0 - *from).abs() >= 2.0 {
                    *now = Some((*was + at.0 - *from).round().max(80.0));
                }
            }
            None => return,
        }
        self.show_ink();
        self.show_notes();
    }

    /// The finger was lifted. True if something changed.
    pub fn release(&mut self) -> bool {
        let Some(doing) = self.doing.take() else { return false };
        let changed = match doing {
            Doing::Draw(item) => item.finish(self.kit.to_shape).is_some_and(|item| {
                self.remember(None);
                self.ink.push(Drawn::new(item));
                true
            }),
            Doing::Erase { any, .. } => {
                if !any {
                    self.forget();
                }
                any
            }
            Doing::Lasso(points) => {
                if points.len() >= 3 {
                    self.chosen = self.ink.iter().filter(|d| d.item.inside(&points)).map(|d| d.item.id.clone()).collect::<HashSet<_>>();
                    let middle = |i: &usize| {
                        let r = self.place_of(*i);
                        encloses(&points, (r.x + r.w / 2.0, r.y + r.h / 2.0))
                    };
                    self.notes = self.all().into_iter().filter(middle).collect();
                }
                false
            }
            Doing::Space { from, by, notes, .. } if by.abs() > 1.0 => {
                self.remember(None);
                self.ink.iter_mut().filter(|d| d.bounds.y >= from).for_each(|d| d.change(|i| i.shift(0.0, by)));
                notes.into_iter().for_each(|note| self.shift_note(note, (0.0, by)));
                true
            }
            Doing::Move { by, .. } if by.0.hypot(by.1) >= 1.0 => {
                self.remember(None);
                let chosen = &self.chosen;
                self.ink.iter_mut().filter(|d| chosen.contains(&d.item.id)).for_each(|d| d.change(|i| i.shift(by.0, by.1)));
                self.notes.clone().into_iter().for_each(|note| self.shift_note(note, by));
                true
            }
            Doing::Width { note, now: Some(now), .. } => {
                self.remember(None);
                let at = self.outlines[note].at;
                self.value["outlines"][at]["w"] = json!(now);
                true
            }
            _ => false,
        };
        self.show_ink();
        self.show_notes();
        changed
    }

    /// A second finger came: what the first started never was.
    pub fn abandon(&mut self) {
        if let Some(Doing::Erase { any, .. }) = self.doing.take() {
            if any {
                self.step(true);
            } else {
                self.forget();
            }
        }
        self.show_ink();
        self.show_notes();
    }

    fn shift_note(&mut self, note: usize, by: P) {
        let place = &mut self.value["outlines"][self.outlines[note].at];
        for (key, by) in [("x", by.0), ("y", by.1)] {
            place[key] = json!((place[key].as_f64().unwrap_or_default() + by).round().max(0.0));
        }
    }

    pub fn delete_selected(&mut self) {
        self.remember(None);
        self.ink.retain(|d| !self.chosen.contains(&d.item.id));
        for note in &self.notes {
            self.outlines[*note].gone = true;
        }
        self.refresh();
        self.clear_selection();
    }

    pub fn restyle(&mut self, color: Option<&str>, width: Option<f64>, highlighter: Option<bool>) {
        self.remember(None);
        let chosen = &self.chosen;
        self.ink.iter_mut().filter(|d| chosen.contains(&d.item.id)).for_each(|d| d.change(|i| i.restyle(color, width, highlighter)));
        self.show_ink();
    }

    /// Selects the ink that is touched, if there is any.
    pub fn pick(&mut self, at: P) -> bool {
        let found = self.ink.iter().rev().find(|d| d.item.hit(at, at, TOUCH)).map(|d| d.item.id.clone());
        let some = found.is_some();
        self.notes.clear();
        self.chosen = found.into_iter().collect();
        self.show_ink();
        self.show_notes();
        some
    }

    fn chosen_bounds(&self) -> Option<Rect> {
        Rect::union(self.ink.iter().filter(|d| self.chosen.contains(&d.item.id)).map(|d| d.bounds))
    }

    /// How far something is drawn from its place while it is being moved.
    pub fn moved(&self, note: usize) -> P {
        match &self.doing {
            Some(Doing::Move { by, .. }) if self.notes.contains(&note) => *by,
            Some(Doing::Space { by, notes, .. }) if notes.contains(&note) => (0.0, *by),
            _ => (0.0, 0.0),
        }
    }

    pub fn widened(&self, note: usize) -> Option<f64> {
        match &self.doing {
            Some(Doing::Width { note: held, now, .. }) if *held == note => *now,
            _ => None,
        }
    }

    pub fn show_ink(&mut self) {
        let mut rows = Vec::new();
        for drawn in &self.ink {
            let chosen = self.chosen.contains(&drawn.item.id);
            let by = match &self.doing {
                Some(Doing::Move { by, .. }) if chosen => *by,
                Some(Doing::Space { from, by, .. }) if drawn.bounds.y >= *from => (0.0, *by),
                _ => (0.0, 0.0),
            };
            if chosen {
                rows.push(drawn.row(self.dark, by, true));
            }
            rows.push(drawn.row(self.dark, by, false));
        }
        if let Some(Doing::Draw(item)) = &self.doing {
            rows.push(Drawn::new(item.clone()).row(self.dark, (0.0, 0.0), false));
        }
        crate::fill(&self.ink_rows, rows);
    }

    /// The lasso, the box around the ink selected and the space being made.
    pub fn over(&self) -> Over {
        let mut over = Over::default();
        if let Some(b) = self.chosen_bounds() {
            let by = if let Some(Doing::Move { by, .. }) = &self.doing { *by } else { (0.0, 0.0) };
            (over.x, over.y, over.w, over.h) = ((b.x + by.0 - 4.0) as f32, (b.y + by.1 - 4.0) as f32, b.w as f32 + 8.0, b.h as f32 + 8.0);
        }
        match &self.doing {
            Some(Doing::Lasso(points)) => {
                let list: Vec<String> = points.iter().map(|p| format!("{:.1} {:.1}", p.0, p.1)).collect();
                over.lasso = format!("M{} Z", list.join(" L")).into();
            }
            Some(Doing::Space { from, by, .. }) => (over.making, over.from, over.by) = (true, *from as f32, *by as f32),
            _ => {}
        }
        over
    }
}
