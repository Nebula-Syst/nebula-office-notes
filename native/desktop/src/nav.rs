//! The rail, the sections and pages, and the search and recent notes.

use gpui::{div, prelude::*, px, uniform_list, AnyElement, ClickEvent, Context, Div, FontWeight, HighlightStyle, SharedString, Stateful, StyledText};

use crate::editor::color;
use crate::menu::{Act, View};
use crate::organize::{Dragged, Ghost, Mark};
use crate::ribbon::tip;
use crate::theme::Theme;
use crate::{icons, Hit, Named, Shell};
use notes_core::colors;
use notes_core::notes::listed;

const PANE: f32 = 168.0;
const ROW: f32 = 36.0;
const RESULT: f32 = 88.0;

fn untitled(title: &str) -> (SharedString, bool) {
    let title = title.trim();
    if title.is_empty() { ("Untitled Page".into(), true) } else { (title.to_owned().into(), false) }
}

impl Shell {
    pub fn rail(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |view: View, icon: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let on = self.view == view && (view != View::Notebooks || self.nav);
            div()
                .id(label)
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .w_full()
                .h(px(44.))
                .when(on, |d| d.bg(theme.selected_strong).child(div().absolute().left_0().top(px(8.)).bottom(px(8.)).w(px(3.)).rounded_r(px(2.)).bg(theme.accent)))
                .when(!on, |d| d.hover(|s| s.bg(theme.hover)))
                .child(icons::glyph(icon, 20., if on { theme.accent_text } else { theme.text2 }, theme, cx))
                .tooltip(tip(label, ""))
                .on_click(cx.listener(move |this, _, window, cx| this.run(if view == View::Notebooks && this.view == view { Act::Sections } else { Act::View(view) }, window, cx)))
        };
        let account = self.menu("account", theme, cx);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .w(px(48.))
            .pt(px(4.))
            .pb(px(10.))
            .border_r_1()
            .border_color(theme.line)
            .bg(theme.rail)
            .child(button(View::Notebooks, "notebooks", "Notebooks", cx))
            .child(button(View::Search, "search", "Search", cx))
            .child(button(View::Recent, "recent", "Recent Notes", cx))
            .child(div().flex_1())
            .child(
                div()
                    .id("account")
                    .relative()
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(gpui::rgb(0x0f6c6c))
                    .child(icons::glyph("user", 18., gpui::white(), theme, cx))
                    .children(account)
                    .on_click(cx.listener(|this, _, _, cx| this.open_menu("account", cx))),
            )
    }

    fn pane(theme: &Theme) -> Div {
        div().flex().flex_none().flex_col().w(px(PANE)).h_full().border_r_1().border_color(theme.line2).bg(theme.pane)
    }

    fn foot(&self, label: &'static str, act: Option<Act>, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let hue = if act.is_some() { theme.accent_text } else { theme.disabled };
        let add = div()
            .id(label)
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(32.))
            .px(px(10.))
            .rounded(px(6.))
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hue)
            .child(icons::glyph("plus", 16., hue, theme, cx))
            .child(label)
            .when_some(act, |d, act| d.hover(|s| s.bg(theme.hover)).on_click(cx.listener(move |this, _, window, cx| this.run(act.clone(), window, cx))));
        div().flex().flex_none().items_center().h(px(44.)).px(px(8.)).border_t_1().border_color(theme.line).child(add)
    }

    /// A name, or the box to change it.
    fn label(&self, what: &Named, name: SharedString, dim: bool, theme: &Theme) -> AnyElement {
        match &self.renaming {
            Some((renaming, editor)) if renaming == what => {
                div().flex_1().min_w_0().h(px(26.)).px(px(4.)).flex().items_center().overflow_hidden().border_1().border_color(theme.focus).rounded(px(4.)).bg(theme.input).child(editor.clone()).into_any_element()
            }
            _ => div().flex_1().min_w_0().truncate().when(dim, |d| d.italic().text_color(theme.text3)).child(name).into_any_element(),
        }
    }

    fn twisty(&self, folded: bool, id: String, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(SharedString::from(format!("fold {id}")))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(18.))
            .ml(px(-4.))
            .rounded(px(3.))
            .hover(|s| s.bg(theme.active))
            .child(icons::glyph(if folded { "chevRight" } else { "chevDown" }, 14., theme.text3, theme, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let folded = this.notes.fold(&id);
                this.told("Could not fold it", folded, cx);
            }))
    }

    /// A row that can be dragged, and where others can be left. `group` is set
    /// in those of the sections.
    fn movable(&self, row: Stateful<Div>, id: String, group: Option<bool>, name: String, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let page = group.is_none();
        let mark = self.drop.as_ref().filter(|d| d.0 == id && cx.has_active_drag()).map(|d| d.1);
        let indent = if page { 14. + f32::from(self.drop_level) * 16. } else { 8. };
        let line = |d: Div| div().absolute().left(px(indent)).right(px(8.)).h(px(2.)).bg(theme.accent).child(d);
        let (over, right) = (id.clone(), id.clone());
        let row = row.relative().when(mark == Some(Mark::Into), |d| d.bg(theme.accent_soft)).on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.context(Some(right.clone()), event.position, cx);
            }),
        );
        let row = match mark {
            Some(Mark::Before) => row.child(line(div()).top_0()),
            Some(Mark::After) => row.child(line(div()).bottom_0()),
            _ => row,
        };
        if page && self.sort != notes_core::notes::Sort::Manual {
            return row;
        }
        row.on_drag(Dragged { id, page, name }, |dragged, _, _, cx| cx.new(|_| Ghost(dragged.name.clone())))
            .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<Dragged>, _, cx| {
                if !event.bounds.contains(&event.event.position) {
                    return;
                }
                let at = (event.event.position - event.bounds.origin, event.bounds.size.height);
                let part = at.0.y / at.1;
                let of_page = event.drag(cx).page;
                let mark = match group {
                    Some(false) if of_page => Mark::Into,
                    Some(true) if !of_page && part > 0.25 && part < 0.75 => Mark::Into,
                    _ if of_page != page => return,
                    _ if part < 0.5 => Mark::Before,
                    _ => Mark::After,
                };
                let level = (((f32::from(at.0.x) - 14.) / 16.).round()).clamp(0., 2.) as u8;
                let new = Some((over.clone(), mark));
                if this.drop != new || this.drop_level != level {
                    (this.drop, this.drop_level) = (new, level);
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, dragged: &Dragged, window, cx| this.dropped(dragged, window, cx)))
    }

    pub fn sections(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let notebook = self.notebook();
        let book = self.notes.notebooks().into_iter().nth(notebook);
        let (name, hue) = book.map_or(("No notebook".into(), String::new()), |n| (SharedString::from(n.name), n.color));
        let menu = self.menu("notebooks", theme, cx);
        let dot = || div().absolute().right(px(2.)).w(px(2.)).h(px(4.)).rounded(px(1.)).bg(gpui::white().opacity(0.85));
        let cover = div().relative().flex_none().w(px(14.)).h(px(18.)).rounded(px(2.)).bg(color(colors::section(&hue, theme.dark)).unwrap_or(theme.accent)).child(dot().top(px(3.))).child(dot().top(px(9.)));
        let picker = div()
            .id("notebook")
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .h(px(34.))
            .px(px(6.))
            .rounded(px(6.))
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|s| s.bg(theme.hover))
            .child(cover)
            .child(self.label(&Named::Notebook(notebook), name, false, theme))
            .child(icons::glyph("chevDown", 14., theme.text, theme, cx))
            .children(menu)
            .on_click(cx.listener(|this, _, _, cx| this.open_menu("notebooks", cx)));
        let mut rows = Vec::new();
        for (i, section) in self.notes.sections.iter().enumerate().filter(|(_, s)| s.notebook == notebook && !s.hidden) {
            let what = Named::Section(section.id.clone());
            let (id, group, old) = (section.id.clone(), section.group, section.name.clone());
            let row = div()
                .id(("section", i))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(ROW))
                .pl(px(12. + f32::from(section.depth) * 14.))
                .pr(px(8.))
                .when(i == self.section, |d| d.bg(theme.selected))
                .when(i != self.section, |d| d.hover(|s| s.bg(theme.hover)))
                .when(group.is_some() && self.row.as_ref() == Some(&section.id), |d| d.bg(theme.hover));
            let row = self.movable(row, section.id.clone(), Some(group.is_some()), section.name.clone(), theme, cx);
            let row = match group {
                Some(folded) => row.child(self.twisty(folded, section.id.clone(), theme, cx)).child(icons::glyph("sectionGroup", 16., theme.text3, theme, cx)),
                None => row.child(div().flex_none().w(px(6.)).h(px(22.)).ml(px(-4.)).rounded(px(3.)).bg(color(colors::section(&section.color, theme.dark)).unwrap_or(theme.text3))),
            };
            rows.push(row.child(self.label(&what, section.name.clone().into(), false, theme)).when(section.protected, |d| d.child(icons::glyph(if section.locked { "lock" } else { "unlock" }, 14., theme.text3, theme, cx))).on_click(cx.listener(
                move |this, event: &ClickEvent, window, cx| {
                    if event.click_count() > 1 {
                        this.rename(what.clone(), &old, window, cx);
                        return;
                    }
                    window.focus(&this.focus.clone(), cx);
                    if group.is_some() {
                        let folded = this.notes.fold(&id);
                        this.told("Could not fold it", folded, cx);
                    } else {
                        this.choose(i, window, cx);
                    }
                    this.row = Some(id.clone());
                },
            )));
        }
        let empty = rows.is_empty().then(|| div().px(px(14.)).py(px(16.)).text_color(theme.text3).child("This notebook has no sections yet. Add one to start writing."));
        Self::pane(theme)
            .child(div().flex().flex_none().items_center().h(px(44.)).pl(px(8.)).pr(px(6.)).child(picker))
            .child(div().id("sections").flex_1().min_h_0().overflow_y_scroll().text_size(px(14.)).children(rows).children(empty))
            .child(self.foot("Add section", Some(Act::NewSection), theme, cx))
    }

    pub fn page_list(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.notes.sections.get(self.section).filter(|s| !s.locked && s.group.is_none());
        let pages = open.map(|s| listed(&s.pages, self.sort)).unwrap_or_default();
        let empty = match open {
            _ if !pages.is_empty() => None,
            Some(_) => Some("No pages in this section. Press Add page to start one."),
            None => Some("This section is password protected."),
        };
        let theme = *theme;
        // Only the rows in view are laid out.
        let rows = uniform_list(
            "pages",
            pages.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let current = this.page.as_ref().map(|p| p.read(cx).id().to_owned());
                let mut rows = Vec::with_capacity(range.len());
                for (at, level, parent) in pages[range].iter().copied() {
                    let Some(page) = this.notes.sections.get(this.section).and_then(|s| s.pages.get(at)) else { continue };
                    let (title, dim) = untitled(&page.title);
                    let (id, old) = (page.id.clone(), page.title.clone());
                    let chosen = current.as_deref() == Some(&id);
                    let name = title.to_string();
                    let (row_id, aimed) = (id.clone(), id.clone());
                    let row = this.movable(
                        div()
                            .id(at)
                            .h(px(ROW))
                            .w_full()
                            .flex()
                            .items_center()
                            .text_size(px(14.))
                            .pl(px(14. + f32::from(level) * 16. - if parent { 12. } else { 0. }))
                            .pr(px(8.))
                            .when(chosen, |d| d.bg(theme.selected))
                            .when(!chosen, |d| d.hover(|s| s.bg(theme.hover)))
                            .when(parent, |d| d.child(this.twisty(page.collapsed, id.clone(), &theme, cx).mr(px(-2.))))
                            .child(this.label(&Named::Page(id.clone()), title, dim, &theme))
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                window.focus(&this.focus.clone(), cx);
                                this.open(&id, window, cx);
                                this.row = Some(aimed.clone());
                                if event.click_count() > 1 {
                                    this.rename(Named::Page(id.clone()), &old, window, cx);
                                }
                            })),
                        row_id,
                        None,
                        name,
                        &theme,
                        cx,
                    );
                    rows.push(row);
                }
                rows
            }),
        );
        let menu = self.menu("sort", &theme, cx);
        let sort = div()
            .id("sort")
            .relative()
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .hover(|s| s.bg(theme.hover))
            .child(icons::glyph("sort", 18., theme.text2, &theme, cx))
            .children(menu)
            .tooltip(tip("Sort pages", ""))
            .on_click(cx.listener(|this, _, _, cx| this.open_menu("sort", cx)));
        Self::pane(&theme)
            .child(div().flex().flex_none().items_center().justify_end().h(px(44.)).pr(px(6.)).child(sort))
            .children(empty.map(|text| div().px(px(14.)).py(px(16.)).text_color(theme.text3).child(text)))
            .child(rows.flex_1())
            .child(self.foot("Add page", self.can_add_page().then_some(Act::NewPage), &theme, cx))
    }

    /// The search, or the recent notes.
    pub fn side(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = self.view == View::Search;
        let hits = if searching { self.found.clone() } else { Some(self.recent.clone()) };
        let theme = *theme;
        let close = div()
            .id("close")
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .hover(|s| s.bg(theme.hover))
            .child(icons::glyph("x", 16., theme.text2, &theme, cx))
            .on_click(cx.listener(|this, _, window, cx| this.run(Act::View(View::Notebooks), window, cx)));
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(44.))
            .pl(px(14.))
            .pr(px(8.))
            .child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(if searching { "Search" } else { "Recent Notes" }))
            .child(close);
        let query = searching.then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(32.))
                .mx(px(10.))
                .mb(px(8.))
                .px(px(9.))
                .border_1()
                .border_color(theme.line_strong)
                .rounded(px(6.))
                .bg(theme.input)
                .child(icons::glyph("search", 16., theme.text3, &theme, cx))
                .child(div().flex_1().min_w_0().overflow_hidden().child(self.query.clone()))
        });
        let count = hits.as_ref().filter(|_| searching).map(|h| match h.len() {
            1 => "1 RESULT".to_owned(),
            n => format!("{n} RESULTS"),
        });
        let empty = match &hits {
            None => Some(("search", "Search titles and text in your notebooks.")),
            Some(h) if h.is_empty() && !searching => Some(("recent", "Pages you edit show up here.")),
            _ => None,
        };
        let hits = hits.unwrap_or_default();
        let rows = uniform_list("hits", hits.len(), cx.processor(move |this, range: std::ops::Range<usize>, _, cx| range.filter_map(|i| Some(this.hit(i, hits.get(i)?, &theme, cx))).collect()));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(PANE * 2.))
            .h_full()
            .border_r_1()
            .border_color(theme.line2)
            .bg(theme.pane)
            .child(head)
            .children(query)
            .children(count.map(|n| div().flex_none().px(px(14.)).pt(px(10.)).pb(px(4.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text3).child(n)))
            .children(empty.map(|(icon, text)| {
                div().flex().flex_col().items_center().gap(px(8.)).px(px(24.)).pt(px(32.)).text_color(theme.text3).child(icons::glyph(icon, 28., theme.text3, &theme, cx)).child(div().text_center().child(text))
            }))
            .child(rows.flex_1())
    }

    fn hit(&self, i: usize, hit: &Hit, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some((section, page)) = self.notes.sections.get(hit.section).and_then(|s| Some((s, s.pages.iter().find(|p| p.id == hit.id)?))) else {
            return div().h(px(RESULT)).into_any_element();
        };
        let id = hit.id.clone();
        let chosen = self.page.as_ref().is_some_and(|p| p.read(cx).id() == id);
        let marks = hit.marks.iter().map(|m| (m.clone(), HighlightStyle { background_color: Some(theme.found), ..Default::default() }));
        div()
            .id(i)
            .w_full()
            .h(px(if self.view == View::Search { RESULT } else { 52. }))
            .px(px(14.))
            .py(px(8.))
            .border_b_1()
            .border_color(theme.line2)
            .overflow_hidden()
            .when(chosen, |d| d.bg(theme.selected))
            .when(!chosen, |d| d.hover(|s| s.bg(theme.hover)))
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(untitled(&page.title).0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .mt(px(2.))
                    .text_size(px(11.))
                    .text_color(theme.text3)
                    .child(div().flex_none().size(px(8.)).rounded(px(2.)).bg(color(colors::section(&section.color, theme.dark)).unwrap_or(theme.text3)))
                    .child(div().flex_1().truncate().child(format!("{} › {}", section.notebook_name, section.name)))
                    .child(div().flex_none().child(notes_core::dates::relative(&page.modified))),
            )
            .when(!hit.text.is_empty(), |d| {
                d.child(div().mt(px(3.)).h(px(34.)).overflow_hidden().text_size(px(12.)).line_height(px(17.)).text_color(theme.text2).child(StyledText::new(hit.text.clone()).with_highlights(marks)))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.open(&id, window, cx)))
            .into_any_element()
    }
}
