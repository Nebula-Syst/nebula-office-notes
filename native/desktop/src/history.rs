//! What was done to the page, in order: writing, tables, ink and moves.

use std::cell::RefCell;
use std::rc::Rc;

use notes_core::grid::At;
use notes_core::rich::Rich;
use serde_json::Value;

use crate::page::Drawn;

const LIMIT: usize = 100;

/// Where a text is: its note, its part of it, and its cell in a table.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub outline: usize,
    pub part: usize,
    pub cell: Option<At>,
}

/// How something was before it changed.
pub enum Step {
    /// A text and its caret. The title has no spot.
    Text(Option<Spot>, Rich, usize),
    /// The HTML of a note whose tables changed, and where the caret was.
    Note(usize, String, Option<Spot>),
    Layout(Layout),
}

/// The ink, and where each note is: its left, its top, its width and whether
/// it was deleted.
#[derive(Clone, PartialEq)]
pub struct Layout {
    pub ink: Vec<Rc<Drawn>>,
    pub places: Vec<(Value, Value, Value, bool)>,
}

#[derive(Default)]
pub struct History {
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
}

pub type Log = Rc<RefCell<History>>;

impl History {
    pub fn push(&mut self, step: Step) {
        self.undo.push(step);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// What can be undone, or done again.
    pub fn side(&mut self, back: bool) -> &mut Vec<Step> {
        if back { &mut self.undo } else { &mut self.redo }
    }

    /// Whether the last thing done was writing there.
    pub fn is_writing(&self, spot: Option<Spot>) -> bool {
        matches!(self.undo.last(), Some(Step::Text(at, ..)) if *at == spot)
    }
}
