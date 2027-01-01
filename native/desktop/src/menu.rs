//! Drop-down menus, and everything a button or a menu can do.

use gpui::{deferred, anchored, div, point, prelude::*, px, AnyElement, Context, Hsla, MouseButton, SharedString};

use crate::dialog::Reply;
use crate::editor::{color, Format};
use crate::page::{Change, Select, Tool};
use crate::panes::Extra;
use crate::theme::Theme;
use notes_core::notes::Sort;
use crate::{icons, Shell};

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Notebooks,
    Search,
    Recent,
}

#[derive(Clone)]
pub enum Act {
    Format(Format),
    Cut,
    Copy,
    Paste,
    Undo,
    Redo,
    Date,
    Time,
    DateTime,
    Email,
    CopyPage,
    NewPage,
    NewSection,
    NewNotebook,
    RenameNotebook,
    Notebook(usize),
    Save,
    View(View),
    Sections,
    Pages,
    FullPage,
    Ribbon,
    Paper(Option<&'static str>),
    Rules(Option<&'static str>),
    Theme(u8),
    Sort(Sort),
    Menu(&'static str),
    Source,
    /// Rows and columns.
    Table(usize, usize),
    Change(Change),
    Select(Select),
    Tool(Tool),
    /// One of the pens there are.
    Pen(usize),
    /// Another color, width or kind for the pen.
    Ink(Option<&'static str>, Option<f64>, Option<bool>),
    Shape(&'static str),
    ToShape,
    DeleteInk,
    /// Asks for pictures, or for files to attach.
    Files(bool),
    NewSubpage,
    /// Beside the page aimed at, or under it.
    NewPageBy(bool),
    /// In the notebook, or in a group.
    NewGroup(Option<String>),
    NewSectionIn(String),
    Rename,
    Fold,
    ColorTo(&'static str),
    NotebookColor(&'static str),
    NotebookMove(bool),
    MoveOrCopy,
    CopyLink,
    Password,
    Unprotect(String),
    LockSection,
    LockAll,
    Level(bool),
    Duplicate,
    DeletePage,
    /// Asked about already, or not yet.
    DeleteSection(bool),
    DeleteNotebook(bool),
    DeletedNotes,
    Restore(String),
    /// One thing deleted, or all of them.
    Purge(Option<String>),
    StepPage(bool),
    Extra(Extra),
    TagGroup(usize),
    TagScope(usize),
    RestoreVersion(String, String),
    Reply(Reply),
    DefaultRules,
    Unlock,
    Again,
}

/// The biggest table the picker makes.
const PICKER: (usize, usize) = (8, 10);

pub enum Item {
    /// Squares to choose the size of a table.
    Picker,
    Line,
    Head(&'static str),
    Row(Row),
    Colors(Vec<(&'static str, Act)>),
}

pub struct Row {
    label: SharedString,
    icon: Option<&'static str>,
    swatch: Option<Hsla>,
    checked: bool,
    keys: &'static str,
    /// None while this app can't do it.
    act: Option<Act>,
    /// A menu that opens beside it.
    sub: Vec<Item>,
    danger: bool,
}

/// A row with its icon. Those without an act are shown dimmed.
pub fn row(label: impl Into<SharedString>, icon: &'static str, act: impl Into<Option<Act>>) -> Row {
    Row { label: label.into(), icon: (!icon.is_empty()).then_some(icon), swatch: None, checked: false, keys: "", act: act.into(), sub: Vec::new(), danger: false }
}

impl Row {
    pub fn act(&self) -> Option<Act> {
        self.act.clone()
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn keys(mut self, keys: &'static str) -> Self {
        self.keys = keys;
        self
    }

    pub fn sub(mut self, items: Vec<Item>) -> Self {
        self.sub = items;
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn swatch(mut self, color: Option<Hsla>) -> Self {
        self.swatch = color;
        self
    }

    pub fn when(mut self, can: bool) -> Self {
        self.act = self.act.filter(|_| can);
        self
    }
}

impl From<Row> for Item {
    fn from(row: Row) -> Self {
        Self::Row(row)
    }
}

impl Shell {
    /// The open menu, if it is this one, to hang from what opens it.
    pub fn menu(&self, id: &'static str, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.menu != Some(id) {
            return None;
        }
        self.subs.borrow_mut().clear();
        let menu = self.list_of(self.items(id, theme, cx), 0, theme, cx).on_mouse_down_out(cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
            if this.subs.borrow().iter().any(|b| b.contains(&event.position)) {
                return;
            }
            this.menu = None;
            // The button that opened it is about to be clicked, maybe.
            this.closed = Some((id, std::time::Instant::now()));
            cx.notify();
        }));
        if id == "context" {
            return Some(deferred(anchored().position(self.menu_at).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(1).into_any_element());
        }
        // The account's opens beside its button, from the bottom.
        let (anchor, offset) = if id == "account" { (gpui::Anchor::BottomLeft, point(px(40.), px(0.))) } else { (gpui::Anchor::TopLeft, point(px(0.), px(2.))) };
        let hung = div().absolute().left_0().top(gpui::relative(1.)).child(deferred(anchored().anchor(anchor).offset(offset).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(1));
        Some(hung.into_any_element())
    }

    fn list_of(&self, items: Vec<Item>, depth: usize, theme: &Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let items = items.into_iter().enumerate().map(|(i, item)| self.item(i, item, depth, theme, cx)).collect::<Vec<_>>();
        div()
            .id("menu")
            .occlude()
            .min_w(px(200.))
            .max_w(px(360.))
            .max_h(px(560.))
            .overflow_y_scroll()
            .p(px(4.))
            .flex()
            .flex_col()
            .border_1()
            .border_color(theme.card_line)
            .rounded(px(8.))
            .bg(theme.menu)
            .text_color(theme.text)
            .text_size(px(13.))
            .font_weight(gpui::FontWeight::NORMAL)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(items)
    }

    pub fn open_menu(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let again = self.closed.take().is_some_and(|(closed, at)| closed == id && at.elapsed().as_millis() < 500);
        self.menu = (!again).then_some(id);
        self.picked = (0, 0);
        self.sub.clear();
        cx.notify();
    }

    /// Opens the menu of something at a point of the window.
    pub fn context(&mut self, target: Option<String>, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        (self.target, self.menu_at, self.menu) = (target, at, Some("context"));
        self.sub.clear();
        cx.notify();
    }

    fn item(&self, i: usize, item: Item, depth: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::Line => div().h(px(1.)).flex_none().my(px(4.)).mx(px(8.)).bg(theme.line).into_any_element(),
            Item::Head(label) => {
                div().flex_none().px(px(10.)).pt(px(6.)).pb(px(4.)).text_size(px(11.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(theme.text3).child(label).into_any_element()
            }
            Item::Picker => {
                let (rows, columns) = self.picked;
                let label = if rows == 0 { "Insert Table".into() } else { format!("{columns} x {rows} Table") };
                let square = |r: usize, c: usize, cx: &mut Context<Self>| {
                    let on = r <= rows && c <= columns;
                    div()
                        .id(("square", r * 100 + c))
                        .size(px(18.))
                        .rounded(px(2.))
                        .border_1()
                        .border_color(if on { theme.accent } else { theme.line_strong })
                        .bg(if on { theme.accent_soft } else { theme.input })
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.picked != (r, c) {
                                this.picked = (r, c);
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| this.pick(Act::Table(r, c), window, cx)))
                };
                let squares: Vec<_> = (1..=PICKER.0).map(|r| div().flex().gap(px(2.)).children((1..=PICKER.1).map(|c| square(r, c, cx)).collect::<Vec<_>>())).collect();
                div().px(px(8.)).py(px(6.)).child(div().mb(px(6.)).text_size(px(12.)).text_color(theme.text2).child(label)).child(div().flex().flex_col().gap(px(2.)).children(squares)).into_any_element()
            }
            Item::Colors(colors) => div()
                .flex()
                .flex_wrap()
                .w(px(184.))
                .gap(px(6.))
                .p(px(6.))
                .children(colors.into_iter().enumerate().map(|(n, (hue, act))| {
                    div()
                        .id(("color", n))
                        .size(px(22.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(theme.line_strong)
                        .bg(color(hue).unwrap_or(theme.paper))
                        .hover(|s| s.border_color(theme.focus))
                        .on_click(cx.listener(move |this, _, window, cx| this.pick(act.clone(), window, cx)))
                }))
                .into_any_element(),
            Item::Row(row) => {
                let more = !row.sub.is_empty();
                let can = row.act.is_some() || more;
                let open = more && self.sub.get(depth) == Some(&i);
                let sub = open.then(|| {
                    let subs = self.subs.clone();
                    let area = gpui::canvas(move |bounds, _, _| subs.borrow_mut().push(bounds), |_, _, _, _| ()).absolute().top_0().left_0().size_full();
                    let list = self.list_of(row.sub, depth + 1, theme, cx);
                    let hung = anchored().snap_to_window_with_margin(px(8.)).child(div().relative().child(list).child(area));
                    div().absolute().top(px(-5.)).left(gpui::relative(1.)).child(deferred(hung).with_priority(2 + depth))
                });
                let lead = if row.checked {
                    Some(icons::glyph("check", 16., theme.text, theme, cx))
                } else if let Some(swatch) = row.swatch {
                    Some(div().size(px(14.)).rounded(px(3.)).bg(swatch))
                } else {
                    row.icon.map(|name| icons::command(name, 16., !can, theme.menu, theme, cx))
                };
                div()
                    .id(("item", i))
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .min_h(px(30.))
                    .pl(px(8.))
                    .pr(px(10.))
                    .rounded(px(4.))
                    .text_color(if !can { theme.disabled } else if row.danger { theme.danger } else { theme.text })
                    .when(open, |d| d.bg(theme.hover))
                    .child(div().w(px(16.)).flex_none().children(lead))
                    .child(div().flex_1().truncate().child(row.label))
                    .child(div().text_color(theme.text3).text_size(px(12.)).child(row.keys))
                    .when(more, |d| d.child(icons::glyph("chevRight", 14., theme.text3, theme, cx)))
                    .children(sub)
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over && (more || this.sub.len() > depth) {
                            this.sub.truncate(depth);
                            this.sub.extend(more.then_some(i));
                            cx.notify();
                        }
                    }))
                    .when_some(row.act, |d, act| d.hover(|s| s.bg(theme.hover)).on_click(cx.listener(move |this, _, window, cx| this.pick(act.clone(), window, cx))))
                    .into_any_element()
            }
        }
    }

    fn pick(&mut self, act: Act, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.run(act, window, cx);
        cx.notify();
    }
}
