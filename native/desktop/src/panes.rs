//! The pane at the right of the page: the tags there are, or the earlier
//! versions of the page.

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, SharedString, Task, Window};

use crate::menu::{row, Act, Item};
use crate::theme::Theme;
use crate::{icons, Shell};
use notes_core::notes::read_page;
use notes_core::parts::page_text;
use notes_core::rich::find_tag;
use notes_core::tags::{set_done, tags, Tagged};

#[derive(Clone, Copy, PartialEq)]
pub enum Extra {
    Tags,
    Versions,
}

const GROUPS: [&str; 5] = ["Tag name", "Section", "Page title", "Date", "Note text"];
const SCOPES: [&str; 4] = ["This page", "This section", "This notebook", "All notebooks"];

/// A tag, and the page it is in.
pub struct Found {
    tag: Tagged,
    page: String,
    title: String,
    section: String,
    modified: String,
}

pub struct TagList {
    pub group: usize,
    pub scope: usize,
    pub open: bool,
}

impl Shell {
    pub fn show_extra(&mut self, which: Extra, cx: &mut Context<Self>) {
        self.extra = (self.extra != Some(which)).then_some(which);
        if self.extra == Some(Extra::Tags) {
            self.find_tags(cx);
        }
        cx.notify();
    }

    pub fn find_tags(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
        let (notebook, section, page) = (self.notebook(), self.section, self.current.clone());
        let mut pages = Vec::new();
        for (i, s) in self.notes.sections.iter().enumerate().filter(|(_, s)| !s.locked) {
            for p in &s.pages {
                let inside = match self.list.scope {
                    0 => Some(&p.id) == page.as_ref(),
                    1 => i == section,
                    2 => s.notebook == notebook,
                    _ => true,
                };
                if inside {
                    pages.push((p.id.clone(), p.title.clone(), s.name.clone(), p.modified.clone()));
                }
            }
        }
        let root = self.root.clone();
        let read = cx.background_executor().spawn(async move {
            let Ok(files) = notes_core::Storage::open(root) else { return Vec::new() };
            let mut all = Vec::new();
            for (page, title, section, modified) in pages {
                let Some(value) = read_page(&files, &page) else { continue };
                all.extend(tags(&value).into_iter().map(|tag| Found { tag, page: page.clone(), title: if title.trim().is_empty() { "Untitled Page".into() } else { title.clone() }, section: section.clone(), modified: modified.clone() }));
            }
            all
        });
        self.finding = cx.spawn(async move |this, cx| {
            let found = read.await;
            // The window may have closed.
            let _ = this.update(cx, |this, cx| {
                this.tagged = found;
                this.finding = Task::ready(());
                cx.notify();
            });
        });
    }

    fn tick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.tagged.get(at) else { return };
        let (id, done) = (found.page.clone(), !found.tag.done);
        if !self.save(cx) {
            return;
        }
        let ticked = self.notes.page(&id).and_then(|mut page| {
            let there = set_done(&mut page, &self.tagged[at].tag, done);
            if there {
                self.notes.save(&mut page)?;
            }
            Ok(there)
        });
        match ticked {
            Ok(true) => {
                self.tagged[at].tag.done = done;
                if self.current.as_deref() == Some(&id) {
                    self.page = None;
                    self.open(&id, window, cx);
                }
            }
            Ok(false) => self.say("That note has changed. Refresh Results and try again.", None, cx),
            Err(_) => self.say("That note can't be opened now. Refresh Results and try again.", None, cx),
        }
        cx.notify();
    }

    /// Those shown, by groups.
    fn grouped(&self) -> Vec<(String, Vec<usize>)> {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, f) in self.tagged.iter().enumerate() {
            let kind = find_tag(&f.tag.tag);
            if self.list.open && (f.tag.done || !kind.is_some_and(|k| k.check)) {
                continue;
            }
            let key = match self.list.group {
                0 => kind.map_or_else(|| f.tag.tag.clone(), |k| k.label.into()),
                1 => f.section.clone(),
                2 => f.title.clone(),
                3 => notes_core::dates::short(&f.modified),
                _ => f.tag.text.chars().next().map_or_else(|| "#".into(), |c| c.to_uppercase().collect()),
            };
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(group) => group.1.push(i),
                None => groups.push((key, vec![i])),
            }
        }
        if self.list.group == 3 {
            let newest = |g: &(String, Vec<usize>)| g.1.iter().map(|i| self.tagged[*i].modified.clone()).max();
            groups.sort_by_key(|g| std::cmp::Reverse(newest(g)));
        } else {
            groups.sort_by_cached_key(|g| notes_core::parts::fold(&g.0));
        }
        groups
    }

    pub fn summary_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let safe = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let group = std::mem::replace(&mut self.list.group, 0);
        let html: String = self
            .grouped()
            .into_iter()
            .map(|(name, items)| {
                let rows = items.into_iter().map(|i| {
                    let f = &self.tagged[i];
                    let done = if find_tag(&f.tag.tag).is_some_and(|k| k.check) { format!(" data-done=\"{}\"", f.tag.done) } else { String::new() };
                    format!("<p><span class=\"nt-tag\" data-tag=\"{}\"{done} contenteditable=\"false\"></span>{} (<a href=\"#page={}\">{}</a>)</p>", f.tag.tag, safe(&f.tag.text), f.page, safe(&f.title))
                });
                format!("<h2>{}</h2>{}", safe(&name), rows.collect::<String>())
            })
            .collect();
        self.list.group = group;
        if html.is_empty() {
            return self.say("There are no tagged notes to summarize.", None, cx);
        }
        self.page_with("Tags Summary", serde_json::json!([{ "id": "o-summary", "x": 48, "y": 140, "w": 640, "html": html }]), window, cx);
    }

    /// A new page with something in it.
    pub fn page_with(&mut self, title: &str, outlines: serde_json::Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.new_page(false, window, cx) else { return };
        let done = self.save(cx).then(|| {
            let mut page = self.notes.page(&id)?;
            page["title"] = title.into();
            page["outlines"] = outlines;
            self.notes.save(&mut page)
        });
        if let Some(done) = done {
            self.told("Could not write the page", done, cx);
        }
        self.page = None;
        self.open(&id, window, cx);
    }

    /// A box that opens a list of options.
    fn chooser(&self, label: &'static str, menu: &'static str, value: &'static str, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let hanging = self.menu(menu, theme, cx);
        div()
            .mb(px(12.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text2).child(label))
            .child(
                div()
                    .id(menu)
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .px(px(9.))
                    .border_1()
                    .border_color(theme.line_strong)
                    .rounded(px(6.))
                    .bg(theme.input)
                    .child(div().flex_1().child(value))
                    .child(icons::glyph("chevDown", 14., theme.text3, theme, cx))
                    .children(hanging)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_menu(menu, cx))),
            )
            .into_any_element()
    }

    pub fn extra_items(&self, id: &str) -> Vec<Item> {
        let (names, now, act): (&[&'static str], usize, fn(usize) -> Act) = if id == "tagGroup" { (&GROUPS, self.list.group, Act::TagGroup) } else { (&SCOPES, self.list.scope, Act::TagScope) };
        names.iter().enumerate().map(|(i, name)| row(*name, "", act(i)).checked(i == now).into()).collect()
    }

    pub fn extra_pane(&self, which: Extra, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let close = div()
            .id("close extra")
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .hover(|s| s.bg(theme.hover))
            .child(icons::glyph("x", 16., theme.text2, theme, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.show_extra(which, cx)));
        let title = if which == Extra::Tags { "Tags Summary" } else { "Page Versions" };
        let head = div().flex().flex_none().items_center().h(px(44.)).pl(px(14.)).pr(px(8.)).child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title)).child(close);
        let body = if which == Extra::Tags { self.tag_list(theme, cx) } else { self.version_list(theme, cx) };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(300.))
            .h_full()
            .border_l_1()
            .border_color(theme.line)
            .bg(theme.pane)
            .child(head)
            .child(div().id("extra").flex_1().min_h_0().overflow_y_scroll().children(body))
            .into_any_element()
    }

    fn tag_list(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = self.list.open;
        let check = div()
            .id("only open")
            .flex()
            .items_center()
            .gap(px(8.))
            .child(tick_box(open, theme, cx))
            .child("Show only unchecked items")
            .on_click(cx.listener(|this, _, _, cx| {
                this.list.open = !this.list.open;
                cx.notify();
            }));
        let refresh = self.small_button("Refresh Results", false, theme).on_click(cx.listener(|this, _, _, cx| this.find_tags(cx)));
        let summary = self.small_button("Create Summary Page", false, theme).on_click(cx.listener(|this, _, window, cx| this.summary_page(window, cx)));
        let controls = div()
            .px(px(14.))
            .child(self.chooser("Group tags by", "tagGroup", GROUPS[self.list.group], theme, cx))
            .child(self.chooser("Search", "tagScope", SCOPES[self.list.scope], theme, cx))
            .child(check)
            .child(div().flex().flex_wrap().gap(px(8.)).mt(px(8.)).mb(px(12.)).child(refresh).child(summary));
        let mut out = vec![controls.into_any_element()];
        let groups = self.grouped();
        if groups.is_empty() {
            out.push(self.nothing("findTags", "No tagged notes found.", "", theme, cx));
        }
        for (name, items) in groups {
            out.push(div().px(px(14.)).pt(px(10.)).pb(px(4.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text3).child(format!("{name} ({})", items.len())).into_any_element());
            for i in items {
                let f = &self.tagged[i];
                let kind = find_tag(&f.tag.tag);
                let lead = if kind.is_some_and(|k| k.check) {
                    tick_box(f.tag.done, theme, cx).id("tick").on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.tick(i, window, cx);
                    })).into_any_element()
                } else {
                    icons::glyph(kind.map_or("flag", |k| k.icon), 16., kind.and_then(|k| crate::editor::color(k.color)).unwrap_or(theme.text3), theme, cx).into_any_element()
                };
                let id = f.page.clone();
                let text: SharedString = if f.tag.text.is_empty() { "(empty)".into() } else { f.tag.text.clone().into() };
                out.push(
                    div()
                        .id(("tag", i))
                        .flex()
                        .gap(px(8.))
                        .px(px(14.))
                        .py(px(8.))
                        .border_b_1()
                        .border_color(theme.line2)
                        .hover(|s| s.bg(theme.hover))
                        .child(lead)
                        .child(div().flex_1().min_w_0().child(div().when(f.tag.done, |d| d.line_through()).child(text)).child(div().mt(px(2.)).truncate().text_size(px(11.)).text_color(theme.text3).child(format!("{} · {}", f.title, f.section))))
                        .on_click(cx.listener(move |this, _, window, cx| this.open(&id, window, cx)))
                        .into_any_element(),
                );
            }
        }
        out
    }

    fn version_list(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(page) = self.current.clone() else { return vec![self.nothing("", "Open a page to see its versions.", "", theme, cx)] };
        if self.versions.is_empty() {
            return vec![self.nothing("history", "No earlier versions yet. A version is kept each time you come back to edit a page after a while.", "", theme, cx)];
        }
        let mut out = vec![div().px(px(14.)).pb(px(8.)).text_size(px(12.)).text_color(theme.text3).child("Earlier versions of this page. Restoring keeps the current version as a version too.").into_any_element()];
        for (i, (at, text)) in self.versions.iter().enumerate() {
            let when = notes_core::dates::when(at);
            let (title, full) = (format!("Version from {when}"), text.clone());
            let (message, act) = (format!("The page will go back to how it was on {when}."), Act::RestoreVersion(page.clone(), at.clone()));
            let short: String = if text.is_empty() { "(empty page)".into() } else { text.chars().take(140).collect() };
            out.push(
                div()
                    .id(("version", i))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(14.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(theme.line2)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(when))
                    .child(div().max_h(px(34.)).overflow_hidden().text_size(px(12.)).line_height(px(17.)).text_color(theme.text2).child(short))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(self.small_button("Preview", false, theme).on_click(cx.listener(move |this, _, window, cx| this.read(title.clone(), if full.is_empty() { "(empty page)".into() } else { full.clone() }, window, cx))))
                            .child(self.small_button("Restore", false, theme).on_click(cx.listener(move |this, _, window, cx| this.confirm("Restore this version?", message.clone(), "Restore", false, act.clone(), window, cx)))),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    /// Reads the versions of the page on screen again, if they are shown.
    pub fn read_versions(&mut self) {
        self.versions = match (&self.current, self.extra) {
            (Some(id), Some(Extra::Versions)) => self.notes.versions(id).into_iter().map(|(at, page)| (at, page_text(&page))).collect(),
            _ => Vec::new(),
        };
    }

    pub fn restore_version(&mut self, page: &str, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.rearrange(true, |notes| notes.restore_version(page, at), window, cx) {
            Some(Ok(())) => self.say("Version restored", None, cx),
            Some(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => self.fail("That version is no longer available.", cx),
            Some(Err(err)) => self.fail(format!("Couldn't restore this version: {err}"), cx),
            None => {}
        }
        self.read_versions();
    }
}

pub fn tick_box(on: bool, theme: &Theme, cx: &gpui::App) -> gpui::Div {
    let white = if theme.dark { gpui::rgb(0x1f1f1f).into() } else { gpui::white() };
    div()
        .flex_none()
        .size(px(15.))
        .mt(px(1.))
        .rounded(px(3.))
        .border_1()
        .border_color(if on { theme.accent } else { theme.text3 })
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.bg(theme.accent).child(icons::glyph("check", 12., white, theme, cx)))
}

