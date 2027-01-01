//! Ink: pen strokes, highlighters and shapes, in page coordinates, as the web
//! app keeps them. The outline of a stroke is that of perfect-freehand 1.2
//! (MIT, Steve Ruiz), which the web app draws with.

use std::f64::consts::PI;
use std::fmt::Write;

use serde_json::{json, Value};

pub type P = (f64, f64);

pub struct Pen {
    pub id: &'static str,
    pub label: &'static str,
    pub color: &'static str,
    pub width: f64,
    pub highlighter: bool,
}

const fn pen(id: &'static str, label: &'static str, color: &'static str, width: f64, highlighter: bool) -> Pen {
    Pen { id, label, color, width, highlighter }
}

pub const PENS: [Pen; 8] = [
    pen("pen-black", "Pen: Black, 0.5 mm", "#1f1f1f", 2.5, false),
    pen("pen-blue", "Pen: Blue, 0.5 mm", "#1c5fd4", 2.5, false),
    pen("pen-red", "Pen: Red, 0.5 mm", "#c42b1c", 2.5, false),
    pen("pen-green", "Pen: Green, 0.5 mm", "#2b8a3e", 2.5, false),
    pen("pen-purple", "Pen: Purple, 1 mm", "#7e2fa8", 4.0, false),
    pen("hl-yellow", "Highlighter: Yellow, 6 mm", "#ffe500", 16.0, true),
    pen("hl-green", "Highlighter: Green, 6 mm", "#5dff5d", 16.0, true),
    pen("hl-pink", "Highlighter: Pink, 6 mm", "#ff7ce0", 16.0, true),
];
pub const COLORS: [&str; 16] = [
    "#1f1f1f", "#6b6b6b", "#ffffff", "#c42b1c", "#e8590c", "#f2c200", "#2b8a3e", "#0b7285", "#1c5fd4", "#7e2fa8", "#c2255c", "#8b5a2b", "#ffe500", "#5dff5d", "#4fd8ff", "#ff7ce0",
];
pub const WIDTHS: [f64; 9] = [1.0, 1.5, 2.5, 4.0, 6.0, 9.0, 12.0, 16.0, 24.0];
/// Each shape: its kind, its name and its icon.
pub const SHAPES: [(&str, &str); 7] =
    [("line", "Line"), ("arrow", "Arrow"), ("doubleArrow", "Double Arrow"), ("rect", "Rectangle"), ("ellipse", "Ellipse"), ("triangle", "Triangle"), ("diamond", "Diamond")];

/// Black ink, which is light on dark paper.
pub const BLACK: &str = "#1f1f1f";
pub const BLACK_ON_DARK: &str = "#ececec";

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

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    /// Points with the pressure there was, and whether it is a highlighter.
    Stroke(Vec<(f64, f64, f64)>, bool),
    /// A kind and two corners, or two ends.
    Shape(String, P, P),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub color: String,
    pub width: f64,
    pub form: Form,
    /// As it was read, for what this app doesn't know.
    raw: Value,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn around(points: impl Iterator<Item = P>, pad: f64) -> Self {
        let (mut a, mut b) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        for (x, y) in points {
            (a, b) = ((a.0.min(x), a.1.min(y)), (b.0.max(x), b.1.max(y)));
        }
        Self { x: a.0 - pad, y: a.1 - pad, w: b.0 - a.0 + 2.0 * pad, h: b.1 - a.1 + 2.0 * pad }
    }

    pub fn union(all: impl IntoIterator<Item = Rect>) -> Option<Self> {
        all.into_iter().reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
        })
    }

    pub fn holds(&self, (x, y): P) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// A piece of an outline to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(P),
    Line(P),
    /// A curve: its control point and its end.
    Curve(P, P),
    Close,
}

/// The same outline for who reads SVG.
pub fn svg(path: &[Seg]) -> String {
    let mut out = String::new();
    for seg in path {
        // Writing to a string doesn't fail.
        let _ = match seg {
            Seg::Move((x, y)) => write!(out, "M{x:.2} {y:.2}"),
            Seg::Line((x, y)) => write!(out, "L{x:.2} {y:.2}"),
            Seg::Curve((a, b), (x, y)) => write!(out, "Q{a:.2} {b:.2} {x:.2} {y:.2}"),
            Seg::Close => write!(out, "Z"),
        };
    }
    out
}

fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

impl Item {
    pub fn stroke(color: &str, width: f64, highlighter: bool, from: P, pressure: f64) -> Self {
        Self { id: crate::notes::new_id('i'), color: color.into(), width, form: Form::Stroke(vec![(from.0, from.1, pressure)], highlighter), raw: json!({}) }
    }

    /// A shape as thick as the pen, within what suits one.
    pub fn shape(kind: &str, color: &str, width: f64, from: P, to: P) -> Self {
        Self { id: crate::notes::new_id('i'), color: color.into(), width: width.clamp(1.5, 8.0), form: Form::Shape(kind.into(), from, to), raw: json!({}) }
    }

    pub fn parse(raw: &Value) -> Option<Self> {
        let n = |key: &str| raw[key].as_f64();
        let form = if raw["type"] == "shape" {
            Form::Shape(raw["kind"].as_str()?.into(), (n("x1")?, n("y1")?), (n("x2")?, n("y2")?))
        } else {
            let points: Vec<_> = raw["points"].as_array()?.iter().filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64().unwrap_or(0.5)))).collect();
            if points.is_empty() {
                return None;
            }
            Form::Stroke(points, raw["highlighter"] == true)
        };
        Some(Self { id: raw["id"].as_str().unwrap_or_default().into(), color: raw["color"].as_str().unwrap_or(BLACK).into(), width: n("width").unwrap_or(2.5), form, raw: raw.clone() })
    }

    pub fn value(&self) -> Value {
        let mut out = self.raw.clone();
        (out["id"], out["color"], out["width"]) = (json!(self.id), json!(self.color), json!(self.width));
        match &self.form {
            Form::Stroke(points, highlighter) => {
                (out["type"], out["highlighter"], out["points"]) = (json!("stroke"), json!(highlighter), json!(points));
            }
            Form::Shape(kind, a, b) => {
                (out["type"], out["kind"]) = (json!("shape"), json!(kind));
                (out["x1"], out["y1"], out["x2"], out["y2"]) = (json!(a.0), json!(a.1), json!(b.0), json!(b.1));
            }
        }
        out
    }

    pub fn is_highlighter(&self) -> bool {
        matches!(self.form, Form::Stroke(_, true))
    }

    /// Another point of what is being drawn. Shift keeps shapes even.
    pub fn draw_to(&mut self, to: P, pressure: f64, even: bool) {
        match &mut self.form {
            Form::Stroke(points, _) => points.push((to.0, to.1, pressure)),
            Form::Shape(kind, a, b) => *b = if even { constrain(kind, *a, to) } else { to },
        }
    }

    /// What is kept of it when the pen is lifted. None for a shape too small
    /// to be meant. A stroke may become the shape it looks like.
    pub fn finish(mut self, to_shape: bool) -> Option<Self> {
        match &mut self.form {
            Form::Shape(_, a, b) => {
                if dist(*a, *b) < 3.0 {
                    return None;
                }
                (*a, *b) = ((tenth(a.0), tenth(a.1)), (tenth(b.0), tenth(b.1)));
            }
            Form::Stroke(points, highlighter) => {
                simplify(points);
                let plain: Vec<P> = points.iter().map(|p| (p.0, p.1)).collect();
                if let Some((kind, a, b)) = recognize(&plain).filter(|_| to_shape && !*highlighter) {
                    (self.form, self.width) = (Form::Shape(kind.into(), (tenth(a.0), tenth(a.1)), (tenth(b.0), tenth(b.1))), self.width.clamp(1.5, 8.0));
                }
            }
        }
        Some(self)
    }

    pub fn bounds(&self) -> Rect {
        match &self.form {
            Form::Shape(_, a, b) => Rect::around([*a, *b].into_iter(), self.width / 2.0),
            Form::Stroke(points, _) => Rect::around(points.iter().map(|p| (p.0, p.1)), self.width),
        }
    }

    pub fn shift(&mut self, dx: f64, dy: f64) {
        match &mut self.form {
            Form::Shape(_, a, b) => (*a, *b) = ((a.0 + dx, a.1 + dy), (b.0 + dx, b.1 + dy)),
            Form::Stroke(points, _) => points.iter_mut().for_each(|p| (p.0, p.1) = (p.0 + dx, p.1 + dy)),
        }
    }

    /// Restyles it, as far as each thing suits it.
    pub fn restyle(&mut self, color: Option<&str>, width: Option<f64>, highlighter: Option<bool>) {
        if let Some(color) = color {
            self.color = color.into();
        }
        match &mut self.form {
            Form::Shape(..) => self.width = width.map_or(self.width, |w| w.clamp(1.5, 8.0)),
            Form::Stroke(_, lit) => (self.width, *lit) = (width.unwrap_or(self.width), highlighter.unwrap_or(*lit)),
        }
    }

    /// Whether the way between two points passes within `r` of its ink.
    pub fn hit(&self, from: P, to: P, r: f64) -> bool {
        let b = self.bounds();
        if from.0.max(to.0) < b.x - r || from.0.min(to.0) > b.x + b.w + r || from.1.max(to.1) < b.y - r || from.1.min(to.1) > b.y + b.h + r {
            return false;
        }
        let near = |a: P, b: P| segments(from, to, a, b) <= r + self.width / 2.0;
        match &self.form {
            Form::Stroke(points, _) if points.len() == 1 => near((points[0].0, points[0].1), (points[0].0, points[0].1)),
            Form::Stroke(points, _) => points.windows(2).any(|w| near((w[0].0, w[0].1), (w[1].0, w[1].1))),
            Form::Shape(kind, a, b) => corners(kind, *a, *b).windows(2).any(|w| near(w[0], w[1])),
        }
    }

    /// Whether most of it lies inside a lasso.
    pub fn inside(&self, lasso: &[P]) -> bool {
        let points: Vec<P> = match &self.form {
            Form::Shape(_, a, b) => vec![*a, *b, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)],
            Form::Stroke(points, _) => points.iter().map(|p| (p.0, p.1)).collect(),
        };
        points.iter().filter(|p| encloses(lasso, **p)).count() as f64 / points.len() as f64 >= 0.6
    }

    /// Its outline, and whether it is to be filled or drawn as thick as it is.
    pub fn path(&self) -> (Vec<Seg>, bool) {
        match &self.form {
            Form::Stroke(points, highlighter) => {
                let pressed = points.iter().any(|p| p.2 != 0.5);
                let size = self.width * if *highlighter { 1.0 } else { 1.6 };
                (smooth(&outline(points, size, if *highlighter { 0.0 } else { 0.55 }, !pressed && !highlighter, !highlighter)), true)
            }
            Form::Shape(kind, a, b) => (shape_path(kind, *a, *b, self.width), false),
        }
    }
}

fn shape_path(kind: &str, a: P, b: P, width: f64) -> Vec<Seg> {
    let (l, t, r, d) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
    let (cx, cy) = ((l + r) / 2.0, (t + d) / 2.0);
    let head = |from: P, tip: P| {
        let (angle, long) = ((tip.1 - from.1).atan2(tip.0 - from.0) + PI, 10.0 + width * 2.0);
        let end = |turn: f64| (tip.0 + long * (angle + turn).cos(), tip.1 + long * (angle + turn).sin());
        [Seg::Move(end(-0.45)), Seg::Line(tip), Seg::Line(end(0.45))]
    };
    match kind {
        "rect" | "triangle" | "diamond" => {
            let corners = corners(kind, a, b);
            let mut out: Vec<Seg> = corners[1..corners.len() - 1].iter().map(|p| Seg::Line(*p)).collect();
            out.insert(0, Seg::Move(corners[0]));
            out.push(Seg::Close);
            out
        }
        "ellipse" => {
            // Sixteen arcs are as good as a circle to the eye.
            let (rx, ry, step) = ((r - l) / 2.0, (d - t) / 2.0, PI / 8.0);
            let at = |i: f64, out: f64| (cx + rx * out * (i * step).cos(), cy + ry * out * (i * step).sin());
            let mut path = vec![Seg::Move(at(0.0, 1.0))];
            path.extend((0..16).map(f64::from).map(|i| Seg::Curve(at(i + 0.5, 1.0 / (step / 2.0).cos()), at(i + 1.0, 1.0))));
            path.push(Seg::Close);
            path
        }
        _ => {
            let mut path = vec![Seg::Move(a), Seg::Line(b)];
            if kind != "line" {
                path.extend(head(a, b));
            }
            if kind == "doubleArrow" {
                path.extend(head(b, a));
            }
            path
        }
    }
}

/// The corners of a shape, back to the first one.
fn corners(kind: &str, a: P, b: P) -> Vec<P> {
    let (l, t, r, d) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
    let (cx, cy) = ((l + r) / 2.0, (t + d) / 2.0);
    match kind {
        "rect" => vec![(l, t), (r, t), (r, d), (l, d), (l, t)],
        "triangle" => vec![(cx, t), (r, d), (l, d), (cx, t)],
        "diamond" => vec![(cx, t), (r, cy), (cx, d), (l, cy), (cx, t)],
        "ellipse" => (0..=32).map(|i| f64::from(i) / 16.0 * PI).map(|s| (cx + (r - l) / 2.0 * s.cos(), cy + (d - t) / 2.0 * s.sin())).collect(),
        _ => vec![a, b],
    }
}

/// Keeps a shape square or round, and a line at a multiple of 45 degrees.
fn constrain(kind: &str, a: P, b: P) -> P {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    if matches!(kind, "line" | "arrow" | "doubleArrow") {
        let angle = (dy.atan2(dx) / (PI / 4.0)).round() * (PI / 4.0);
        let long = dx.hypot(dy);
        return (a.0 + long * angle.cos(), a.1 + long * angle.sin());
    }
    let size = dx.abs().max(dy.abs());
    let way = |d: f64| if d < 0.0 { -size } else { size };
    (a.0 + way(dx), a.1 + way(dy))
}

fn dist(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn to_segment(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    let t = if long > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// The shortest way between two segments: none when they cross.
fn segments(a: P, b: P, c: P, d: P) -> f64 {
    let side = |o: P, a: P, b: P| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let apart = |x: f64, y: f64| (x > 0.0 && y < 0.0) || (x < 0.0 && y > 0.0);
    if apart(side(c, d, a), side(c, d, b)) && apart(side(a, b, c), side(a, b, d)) {
        return 0.0;
    }
    to_segment(a, c, d).min(to_segment(b, c, d)).min(to_segment(c, a, b)).min(to_segment(d, a, b))
}

pub fn encloses(lasso: &[P], (x, y): P) -> bool {
    let mut inside = false;
    for (i, a) in lasso.iter().enumerate() {
        let b = lasso[(i + lasso.len() - 1) % lasso.len()];
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
    }
    inside
}

/// Drops the points that say nothing new.
fn simplify(points: &mut Vec<(f64, f64, f64)>) {
    if points.len() >= 3 {
        let (last, mut kept) = (points[points.len() - 1], vec![points[0]]);
        for p in &points[1..points.len() - 1] {
            let before = kept[kept.len() - 1];
            if dist((p.0, p.1), (before.0, before.1)) >= 0.75 {
                kept.push(*p);
            }
        }
        kept.push(last);
        *points = kept;
    }
    points.iter_mut().for_each(|p| *p = (tenth(p.0), tenth(p.1), (p.2 * 100.0).round() / 100.0));
}

/// The line, ellipse, rectangle or triangle a stroke looks like.
fn recognize(points: &[P]) -> Option<(&'static str, P, P)> {
    let (first, last) = (*points.first()?, *points.last()?);
    let long: f64 = points.windows(2).map(|w| dist(w[0], w[1])).sum();
    if points.len() < 4 || long < 24.0 {
        return None;
    }
    let b = Rect::around(points.iter().copied(), 0.0);
    let (size, gap) = (b.w.max(b.h), dist(first, last));
    if gap > long * 0.9 {
        let off = points.iter().map(|p| to_segment(*p, first, last)).fold(0.0, f64::max);
        return (off < (gap * 0.06).max(4.0)).then_some(("line", first, last));
    }
    // A closed shape ends near where it started.
    if gap > size * 0.3 || b.w < 12.0 || b.h < 12.0 {
        return None;
    }
    let (from, to) = ((b.x, b.y), (b.x + b.w, b.y + b.h));
    let mean = |off: &dyn Fn(&P) -> f64| points.iter().map(off).sum::<f64>() / points.len() as f64;
    let (rx, ry) = (b.w / 2.0, b.h / 2.0);
    let round = mean(&|p| (((p.0 - b.x - rx) / rx).hypot((p.1 - b.y - ry) / ry) - 1.0).abs());
    let turns = turns(points, size);
    if turns == 3 {
        return Some(("triangle", from, to));
    }
    if turns == 4 || (turns >= 3 && round > 0.12) {
        let edge = mean(&|p| (p.0 - from.0).abs().min((p.0 - to.0).abs()).min((p.1 - from.1).abs()).min((p.1 - to.1).abs()));
        if edge < size * 0.06 {
            return Some(("rect", from, to));
        }
    }
    (round < 0.12).then_some(("ellipse", from, to))
}

/// How many corners a closed stroke has.
fn turns(points: &[P], size: f64) -> usize {
    let step = (size / 20.0).max(3.0);
    let (mut even, mut way) = (vec![points[0]], 0.0);
    for w in points.windows(2) {
        way += dist(w[0], w[1]);
        if way >= step {
            even.push(w[1]);
            way = 0.0;
        }
    }
    let angle = |a: P, b: P| (b.1 - a.1).atan2(b.0 - a.0);
    let (mut corners, mut i) = (0, 2);
    while i + 2 < even.len() {
        let d = (angle(even[i - 2], even[i]) - angle(even[i], even[i + 2])).abs();
        let sharp = d.min(2.0 * PI - d) > 0.9;
        corners += usize::from(sharp);
        // What follows is the same corner.
        i += if sharp { 3 } else { 1 };
    }
    // Where it starts and ends reads as one more.
    corners + 1
}

/// Curves through the middle of each side.
fn smooth(points: &[P]) -> Vec<Seg> {
    let Some(first) = points.first() else { return Vec::new() };
    let mut out = vec![Seg::Move(*first)];
    for (i, a) in points.iter().enumerate().skip(1) {
        let b = points[(i + 1) % points.len()];
        out.push(Seg::Curve(*a, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)));
    }
    out.push(Seg::Close);
    out
}

const TURN: f64 = PI + 1e-4;

struct Point {
    at: P,
    pressure: f64,
    vector: P,
    way: f64,
    run: f64,
}

fn add(a: P, b: P, by: f64) -> P {
    (a.0 + b.0 * by, a.1 + b.1 * by)
}

fn side(a: P) -> P {
    (a.1, -a.0)
}

fn unit(a: P) -> P {
    let long = a.0.hypot(a.1);
    (a.0 / long, a.1 / long)
}

fn turn(p: P, around: P, by: f64) -> P {
    let ((sin, cos), dx, dy) = (by.sin_cos(), p.0 - around.0, p.1 - around.1);
    (dx * cos - dy * sin + around.0, dx * sin + dy * cos + around.1)
}

fn stream(input: &[(f64, f64, f64)], size: f64) -> Vec<Point> {
    // A streamline of 0.45.
    let follow = 0.15 + 0.55 * 0.85;
    let mut all = input.to_vec();
    if let [a, b] = input {
        all.truncate(1);
        all.extend((1..5).map(f64::from).map(|t| (a.0 + (b.0 - a.0) * (t / 4.0), a.1 + (b.1 - a.1) * (t / 4.0), 0.5)));
    }
    if all.len() == 1 {
        all.push((all[0].0 + 1.0, all[0].1 + 1.0, all[0].2));
    }
    let mut out = vec![Point { at: (all[0].0, all[0].1), pressure: all[0].2, vector: (1.0, 1.0), way: 0.0, run: 0.0 }];
    let (mut run, mut far, last) = (0.0, false, all.len() - 1);
    for (i, p) in all.iter().enumerate().skip(1) {
        let before = out[out.len() - 1].at;
        let at = if i == last { (p.0, p.1) } else { (before.0 + (p.0 - before.0) * follow, before.1 + (p.1 - before.1) * follow) };
        if at == before {
            continue;
        }
        let way = dist(at, before);
        run += way;
        if i < last && !far {
            if run < size {
                continue;
            }
            far = true;
        }
        out.push(Point { at, pressure: p.2, vector: unit((before.0 - at.0, before.1 - at.1)), way, run });
    }
    out[0].vector = out.get(1).map_or((0.0, 0.0), |p| p.vector);
    out
}

/// The polygon around a stroke.
fn outline(input: &[(f64, f64, f64)], size: f64, thinning: f64, simulate: bool, cap: bool) -> Vec<P> {
    if input.is_empty() || size <= 0.0 {
        return Vec::new();
    }
    let points = stream(input, size);
    let pressed = |before: f64, way: f64| {
        let speed = (way / size).min(1.0);
        (before + ((1.0 - speed).min(1.0) - before) * (speed * 0.275)).min(1.0)
    };
    let thick = |pressure: f64| size * (0.5 - thinning * (0.5 - pressure));
    let (last, total) = (points.len() - 1, points[points.len() - 1].run);
    // A smoothing of 0.6.
    let apart = (size * 0.6).powi(2);
    let far = |a: P, b: P| (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) > apart;
    let (mut left, mut right): (Vec<P>, Vec<P>) = Default::default();
    let mut pressure = points.iter().take(10).fold(points[0].pressure, |acc, p| (acc + if simulate { pressed(acc, p.way) } else { p.pressure }) / 2.0);
    let mut radius = thick(points[last].pressure);
    let mut first_radius = None;
    let mut vector = points[0].vector;
    let (mut pl, mut pr) = (points[0].at, points[0].at);
    let mut turned = false;
    for (i, p) in points.iter().enumerate() {
        if i < last && total - p.run < 3.0 {
            continue;
        }
        let mut now = p.pressure;
        if thinning == 0.0 {
            radius = size / 2.0;
        } else {
            if simulate {
                now = pressed(pressure, p.way);
            }
            radius = thick(now);
        }
        first_radius.get_or_insert(radius);
        radius = radius.max(0.01);
        let next = if i == last { p.vector } else { points[i + 1].vector };
        let dot = |a: P, b: P| a.0 * b.0 + a.1 * b.1;
        let ahead = if i == last { 1.0 } else { dot(p.vector, next) };
        if (dot(p.vector, vector) < 0.0 && !turned) || ahead < 0.0 {
            let off = side(vector);
            let (from, other) = (add(p.at, off, -radius), add(p.at, off, radius));
            let mut t = 0.0;
            while t <= 1.0 {
                pl = turn(from, p.at, TURN * t);
                left.push(pl);
                pr = turn(other, p.at, TURN * -t);
                right.push(pr);
                t += 1.0 / 13.0;
            }
            turned |= ahead < 0.0;
            continue;
        }
        turned = false;
        if i == last {
            left.push(add(p.at, side(p.vector), -radius));
            right.push(add(p.at, side(p.vector), radius));
            continue;
        }
        let off = side((next.0 + (p.vector.0 - next.0) * ahead, next.1 + (p.vector.1 - next.1) * ahead));
        let (l, r) = (add(p.at, off, -radius), add(p.at, off, radius));
        if i <= 1 || far(pl, l) {
            left.push(l);
            pl = l;
        }
        if i <= 1 || far(pr, r) {
            right.push(r);
            pr = r;
        }
        (pressure, vector) = (now, p.vector);
    }
    let (a, z) = (points[0].at, points[last].at);
    let fan = |from: P, around: P, by: f64, count: f64, whole: bool| {
        let (step, mut t, mut out) = (1.0 / count, 1.0 / count, Vec::new());
        while if whole { t <= 1.0 } else { t < 1.0 } {
            out.push(turn(from, around, by * t));
            t += step;
        }
        out
    };
    if last == 0 {
        let from = add(a, unit(side((-1.0, -1.0))), -first_radius.unwrap_or(radius));
        return fan(from, a, TURN * 2.0, 13.0, true);
    }
    let start = if cap {
        fan(right[0], a, TURN, 13.0, true)
    } else {
        let across = (left[0].0 - right[0].0, left[0].1 - right[0].1);
        [-0.5, -0.51, 0.51, 0.5].map(|by| add(a, across, by)).into()
    };
    let off = side((-points[last].vector.0, -points[last].vector.1));
    let end = if cap { fan(add(z, off, radius), z, TURN * 3.0, 29.0, false) } else { [radius, radius * 0.99, -radius * 0.99, -radius].map(|by| add(z, off, by)).into() };
    right.reverse();
    left.into_iter().chain(end).chain(right).chain(start).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made with the web app's own code, by `tests/ink.mjs`.
    #[test]
    fn draws_what_the_web_app_draws() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../tests/ink.json")).unwrap();
        assert!(cases.len() >= 20);
        let numbers = |s: &str| -> Vec<f64> { s.split(|c: char| !(c.is_ascii_digit() || ".-".contains(c))).filter_map(|n| n.parse().ok()).collect() };
        for (i, case) in cases.iter().enumerate() {
            let item = Item::parse(&case["item"]).unwrap();
            if let Some(path) = case["path"].as_str() {
                let (own, theirs) = (numbers(&svg(&item.path().0)), numbers(path));
                assert_eq!(own.len(), theirs.len(), "case {i}");
                let off = own.iter().zip(&theirs).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                assert!(off < 0.03, "case {i} is {off} off");
            }
            let done = item.finish(true).unwrap();
            let mut value = done.value();
            value["id"] = json!("x");
            assert_eq!(Item::parse(&value).unwrap().form, Item::parse(&case["done"]).unwrap().form, "case {i}");
        }
    }

    #[test]
    fn finds_what_is_touched_and_circled() {
        let line = Item::shape("line", BLACK, 2.0, (0.0, 0.0), (100.0, 0.0));
        // A quick swipe that jumps over it.
        assert!(line.hit((50.0, -40.0), (50.0, 40.0), 6.0) && !line.hit((50.0, 20.0), (50.0, 40.0), 6.0));
        let round = Item::shape("ellipse", BLACK, 2.0, (0.0, 0.0), (100.0, 100.0));
        assert!(round.hit((100.0, 50.0), (100.0, 50.0), 4.0) && !round.hit((50.0, 50.0), (50.0, 50.0), 4.0));
        let lasso = [(-10.0, -10.0), (70.0, -10.0), (70.0, 10.0), (-10.0, 10.0)];
        assert!(line.inside(&lasso) && !round.inside(&lasso));
        assert!(Item::shape("rect", BLACK, 2.0, (0.0, 0.0), (1.0, 1.0)).finish(false).is_none());
        let mut even = Item::shape("rect", BLACK, 2.0, (0.0, 0.0), (0.0, 0.0));
        even.draw_to((30.0, -10.0), 0.5, true);
        assert_eq!(even.form, Form::Shape("rect".into(), (0.0, 0.0), (30.0, -30.0)));
    }
}
