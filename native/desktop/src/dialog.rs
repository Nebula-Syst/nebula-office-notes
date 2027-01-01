//! Dialogs over the window and the messages at its foot.

use std::time::{Duration, Instant};

use gpui::{deferred, div, prelude::*, px, AnyElement, Context, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton, SharedString, Window};

use crate::editor::{self, color, Editor};
use crate::menu::Act;
use crate::theme::Theme;
use crate::{icons, Shell};
use notes_core::colors;

/// A section that was opened locks again after this long without use.
const LOCK_AFTER: Duration = Duration::from_secs(600);

pub enum Kind {
    /// What it says, and what to do if it is so.
    Confirm(SharedString, Act),
    /// A protected section, and what to do once it is open.
    Unlock(String, Option<Act>),
    Password(String),
    /// What is moved, and where to.
    Move(String, Option<Place>),
    Deleted,
    Read(SharedString),
}

#[derive(Clone, PartialEq)]
pub enum Place {
    Section(String),
    /// A notebook, or a group of it.
    Notebook(usize, Option<String>),
}

#[derive(Clone)]
pub enum Reply {
    Close,
    Ok,
    Copy,
    RemovePassword,
    Restore(String),
    Purge(String, String),
    Empty,
    To(Place),
}

pub struct Dialog {
    kind: Kind,
    title: SharedString,
    width: f32,
    fields: Vec<(&'static str, Entity<Editor>)>,
    error: SharedString,
    focus: FocusHandle,
    /// Left and right: its name, whether it is the main one and a dangerous one.
    buttons: Vec<(&'static str, bool, bool, Reply)>,
}

pub struct Toast {
    id: usize,
    text: SharedString,
    act: Option<(&'static str, Act)>,
    bad: bool,
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl Shell {
    pub fn say(&mut self, text: impl Into<SharedString>, act: Option<(&'static str, Act)>, cx: &mut Context<Self>) {
        self.toast(text.into(), act, false, cx);
    }

    pub fn fail(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast(text.into(), None, true, cx);
    }

    fn toast(&mut self, text: SharedString, act: Option<(&'static str, Act)>, bad: bool, cx: &mut Context<Self>) {
        self.said += 1;
        let id = self.said;
        let long = if act.is_some() { 8 } else { 4 };
        self.toasts.push(Toast { id, text, act, bad });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(long)).await;
            // The window may have closed.
            let _ = this.update(cx, |this, cx| {
                this.toasts.retain(|t| t.id != id);
                cx.notify();
            });
        })
        .detach();
    }

    fn show_dialog(&mut self, kind: Kind, title: impl Into<SharedString>, width: f32, fields: &[(&'static str, bool, &'static str)], buttons: Vec<(&'static str, bool, bool, Reply)>, window: &mut Window, cx: &mut Context<Self>) {
        let fields: Vec<_> = fields
            .iter()
            .map(|(label, secret, hint)| {
                let editor = cx.new(|cx| {
                    let line = Editor::line("", hint, 13.0, width - 62.0, window, cx);
                    if *secret { line.secret() } else { line }
                });
                cx.subscribe_in(&editor, window, |this, from, event, window, cx| match event {
                    editor::Event::Enter => this.reply(Reply::Ok, window, cx),
                    editor::Event::Escape => this.reply(Reply::Close, window, cx),
                    editor::Event::Leave(editor::Way::Next | editor::Way::Before) => this.next_field(from, window, cx),
                    editor::Event::Changed => cx.notify(),
                    _ => {}
                })
                .detach();
                (*label, editor)
            })
            .collect();
        let focus = cx.focus_handle();
        if self.dialogs.is_empty() {
            self.back = window.focused(cx);
        }
        window.focus(&fields.first().map_or(focus.clone(), |f| f.1.focus_handle(cx)), cx);
        self.menu = None;
        self.dialogs.push(Dialog { kind, title: title.into(), width, fields, error: "".into(), focus, buttons });
        cx.notify();
    }

    fn next_field(&mut self, from: &Entity<Editor>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialogs.last() else { return };
        let at = dialog.fields.iter().position(|f| f.1 == *from).unwrap_or(0);
        if let Some((_, next)) = dialog.fields.get((at + 1) % dialog.fields.len().max(1)) {
            window.focus(&next.focus_handle(cx), cx);
        }
    }

    pub fn confirm(&mut self, title: impl Into<SharedString>, message: impl Into<SharedString>, ok: &'static str, danger: bool, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = vec![("Cancel", false, false, Reply::Close), (ok, true, danger, Reply::Ok)];
        self.show_dialog(Kind::Confirm(message.into(), act), title, 440., &[], buttons, window, cx);
    }

    pub fn read(&mut self, title: impl Into<SharedString>, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_dialog(Kind::Read(text.into()), title, 640., &[], vec![("Close", true, false, Reply::Close)], window, cx);
    }

    pub fn ask_password(&mut self, section: String, then: Option<Act>, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = vec![("Cancel", false, false, Reply::Close), ("Unlock", true, false, Reply::Ok)];
        self.show_dialog(Kind::Unlock(section, then), "Protected Section", 380., &[("Password", true, "")], buttons, window, cx);
    }

    pub fn password_dialog(&mut self, section: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.notes.sections.iter().find(|s| s.id == section) else { return };
        if found.locked {
            return self.ask_password(section, Some(Act::Password), window, cx);
        }
        let new = !found.protected;
        let mut buttons = vec![("Cancel", false, false, Reply::Close)];
        if !new {
            buttons.push(("Remove Password", false, false, Reply::RemovePassword));
        }
        buttons.push((if new { "Protect" } else { "Change Password" }, true, false, Reply::Ok));
        let fields = [(if new { "Enter password" } else { "New password" }, true, ""), ("Confirm password", true, "")];
        self.show_dialog(Kind::Password(section), if new { "Password Protection" } else { "Change Password" }, 420., &fields, buttons, window, cx);
    }

    pub fn move_dialog(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let section = self.notes.sections.iter().find(|s| s.id == id);
        let group = section.is_some_and(|s| s.group.is_some());
        let mut buttons = vec![("Cancel", false, false, Reply::Close)];
        if !group {
            buttons.push(("Copy", false, false, Reply::Copy));
        }
        buttons.push(("Move", true, false, Reply::Ok));
        let title = if section.is_some() { "Move or Copy Section" } else { "Move or Copy Page" };
        self.show_dialog(Kind::Move(id, None), title, 460., &[("", false, "Search")], buttons, window, cx);
    }

    pub fn deleted_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.save(cx) {
            self.show_dialog(Kind::Deleted, "Deleted Notes", 620., &[], vec![("Empty Deleted Notes", false, true, Reply::Empty), ("Close", true, false, Reply::Close)], window, cx);
        }
    }

    fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialogs.pop();
        let focus = match self.dialogs.last() {
            Some(under) => Some(under.fields.first().map_or(under.focus.clone(), |f| f.1.focus_handle(cx))),
            None => self.back.take(),
        };
        window.focus(&focus.unwrap_or_else(|| self.focus.clone()), cx);
        cx.notify();
    }

    fn wrong(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialogs.last_mut() {
            dialog.error = text.into();
        }
        cx.notify();
    }

    pub fn reply(&mut self, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialogs.last_mut() else { return };
        let typed = |i: usize, cx: &Context<Self>, d: &Dialog| d.fields.get(i).map(|f| f.1.read(cx).rich.text.clone()).unwrap_or_default();
        let (first, second) = (typed(0, cx, dialog), typed(1, cx, dialog));
        match (reply, &mut dialog.kind) {
            (Reply::Close, _) => {
                self.close_dialog(window, cx);
                self.target = self.target.take().filter(|_| !self.dialogs.is_empty());
            }
            (Reply::Ok, Kind::Confirm(_, act)) => {
                let act = act.clone();
                self.close_dialog(window, cx);
                self.run(act, window, cx);
            }
            (Reply::Ok, Kind::Unlock(section, then)) => {
                let (section, then) = (section.clone(), then.take());
                if first.is_empty() {
                    return self.wrong("Enter the password.", cx);
                }
                match self.notes.unlock(&section, &first) {
                    Ok(true) => {
                        self.close_dialog(window, cx);
                        self.lock_later(cx);
                        match then {
                            Some(act) => self.run(act, window, cx),
                            None => {
                                if let Some(at) = self.notes.sections.iter().position(|s| s.id == section) {
                                    self.select(at, window, cx);
                                }
                            }
                        }
                    }
                    Ok(false) => self.wrong("That password is not correct. Passwords are case-sensitive.", cx),
                    Err(err) => self.wrong(err.to_string(), cx),
                }
            }
            (Reply::Ok, Kind::Password(section)) => {
                let section = section.clone();
                if first.chars().count() < 4 {
                    return self.wrong("Use at least 4 characters.", cx);
                }
                if first != second {
                    return self.wrong("The passwords don't match.", cx);
                }
                let new = self.notes.sections.iter().any(|s| s.id == section && !s.protected);
                let name = self.name_of(&section);
                let done = self.rearrange(true, |notes| notes.protect(&section, &first), window, cx);
                match done {
                    Some(Ok(())) => {
                        self.close_dialog(window, cx);
                        self.lock_later(cx);
                        self.say(if new { format!("\"{name}\" is now password protected") } else { "Password changed".into() }, None, cx);
                    }
                    Some(Err(err)) => self.wrong(format!("Couldn't protect the section: {err}"), cx),
                    None => {}
                }
            }
            (Reply::RemovePassword, Kind::Password(section)) => {
                let section = section.clone();
                let message = format!("\"{}\" will no longer be encrypted. Anyone who can use this device will be able to read it.", self.name_of(&section));
                self.confirm("Remove password?", message, "Remove", false, Act::Unprotect(section), window, cx);
            }
            (Reply::To(place), Kind::Move(_, to)) => {
                *to = Some(place);
                cx.notify();
            }
            (reply @ (Reply::Ok | Reply::Copy), Kind::Move(id, to)) => {
                let (id, copy) = (id.clone(), matches!(reply, Reply::Copy));
                let Some(to) = to.clone() else {
                    let what = if self.notes.sections.iter().any(|s| s.id == id) { "Pick a notebook or section group." } else { "Pick a section." };
                    return self.say(what, None, cx);
                };
                self.move_to(id, to, copy, window, cx);
            }
            (Reply::Restore(id), _) => {
                let name = self.notes.deleted().into_iter().find(|d| d.id == id).map(|d| d.name).unwrap_or_default();
                if self.restore(&id, window, cx) {
                    self.say(format!("Restored \"{name}\""), None, cx);
                }
            }
            (Reply::Purge(id, name), _) => self.confirm("Delete permanently?", format!("\"{name}\" will be deleted for good. This can't be undone."), "Delete", true, Act::Purge(Some(id)), window, cx),
            (Reply::Empty, _) => {
                if !self.notes.deleted().is_empty() {
                    self.confirm("Empty Deleted Notes?", "Everything in Deleted Notes will be deleted for good.", "Empty", true, Act::Purge(None), window, cx);
                }
            }
            _ => {}
        }
    }

    fn move_to(&mut self, id: String, to: Place, copy: bool, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_of(&id);
        let done = self.rearrange(
            false,
            |notes| {
                Ok(match (&to, copy) {
                    (Place::Section(section), true) => notes.copy_page(&id, Some(section)).map(|_| true)?,
                    (Place::Section(section), false) => notes.move_page(&id, section, None, Some(0))?,
                    (Place::Notebook(notebook, group), true) => {
                        let copied = notes.copy_section(&id, *notebook)?;
                        group.is_none() || notes.move_section(&copied, *notebook, group.as_deref(), None)?
                    }
                    (Place::Notebook(notebook, group), false) => notes.move_section(&id, *notebook, group.as_deref(), None)?,
                })
            },
            window,
            cx,
        );
        match done {
            Some(Ok(true)) => {
                self.close_dialog(window, cx);
                if !copy {
                    match to {
                        Place::Section(_) => self.open(&id, window, cx),
                        Place::Notebook(..) => {
                            if let Some(at) = self.notes.sections.iter().position(|s| s.id == id && s.group.is_none()) {
                                self.select(at, window, cx);
                            }
                        }
                    }
                }
                self.say(format!("{} \"{name}\"", if copy { "Copied" } else { "Moved" }), None, cx);
            }
            Some(Ok(false)) => self.say("Can't move it there.", None, cx),
            Some(Err(err)) => self.fail(format!("Couldn't {} \"{name}\": {err}", if copy { "copy" } else { "move" }), cx),
            None => {}
        }
    }

    /// Protected sections lock again some time after the last key or click.
    fn lock_later(&mut self, cx: &mut Context<Self>) {
        self.used = Instant::now();
        self.locking = cx.spawn(async move |this, cx| loop {
            let Ok(left) = this.update(cx, |this, _| LOCK_AFTER.saturating_sub(this.used.elapsed())) else { return };
            if left.is_zero() {
                // The window may have closed, and then nothing is open.
                let _ = this.update(cx, |this, cx| this.lock(None, cx));
                return;
            }
            cx.background_executor().timer(left).await;
        });
    }

    /// Locks a section, or all of them.
    pub fn lock(&mut self, section: Option<&str>, cx: &mut Context<Self>) {
        if !self.save(cx) {
            return;
        }
        let done = match section {
            Some(id) => self.notes.lock(id),
            None => self.notes.lock_all(),
        };
        self.told("Could not lock the section", done, cx);
        if self.notes.sections.get(self.section).is_some_and(|s| s.locked) {
            self.page = None;
        }
        self.found = None;
        self.recent.clear();
        self.tagged.clear();
        cx.notify();
    }

    pub fn button(&self, label: impl Into<SharedString>, main: bool, danger: bool, theme: &Theme) -> gpui::Stateful<gpui::Div> {
        let label = label.into();
        let back = if danger { theme.danger } else { theme.accent };
        let on = if theme.dark { gpui::rgb(0x1f1f1f).into() } else { gpui::white() };
        let hover = theme.hover;
        div()
            .id(label.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .h(px(32.))
            .px(px(14.))
            .border_1()
            .rounded(px(6.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .when(main, |d| d.bg(back).border_color(back).text_color(on).hover(|s| s.opacity(0.9)))
            .when(!main, |d| d.bg(theme.input).border_color(theme.line_strong).text_color(if danger { theme.danger } else { theme.text }).hover(move |s| s.bg(hover)))
            .child(label)
    }

    pub fn small_button(&self, label: impl Into<SharedString>, danger: bool, theme: &Theme) -> gpui::Stateful<gpui::Div> {
        self.button(label, false, danger, theme).h(px(28.)).px(px(10.)).text_size(px(12.))
    }

    fn body(&self, dialog: &Dialog, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let message = |text: SharedString| div().mb(px(8.)).text_color(theme.text2).line_height(px(20.)).child(text).into_any_element();
        let mut out = Vec::new();
        match &dialog.kind {
            Kind::Confirm(text, _) => out.push(message(text.clone())),
            Kind::Read(text) => out.push(div().id("text").max_h(px(480.)).overflow_y_scroll().line_height(px(20.)).child(text.clone()).into_any_element()),
            Kind::Unlock(section, _) => out.push(message(format!("\"{}\" is password protected. Enter its password to see its pages.", self.name_of(section)).into())),
            Kind::Password(section) => {
                let name = self.name_of(section);
                let new = self.notes.sections.iter().any(|s| s.id == *section && !s.protected);
                out.push(message(if new { format!("Pages in \"{name}\" will be encrypted with this password. They lock again after 10 minutes without use, or with Lock All.") } else { format!("Change the password for \"{name}\", or remove it.") }.into()));
            }
            Kind::Move(id, _) => out.push(message(format!("Pick where \"{}\" should go.", self.name_of(id)).into())),
            Kind::Deleted => {}
        }
        out.extend(dialog.fields.iter().map(|(label, editor)| {
            let input = div().h(px(32.)).px(px(9.)).flex().items_center().overflow_hidden().border_1().border_color(theme.line_strong).rounded(px(6.)).bg(theme.input).child(editor.clone());
            div().mb(px(12.)).flex().flex_col().gap(px(6.)).when(!label.is_empty(), |d| d.child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.text2).child(*label))).child(input).into_any_element()
        }));
        match &dialog.kind {
            Kind::Move(id, to) => out.push(self.places(id, to.as_ref(), &notes_core::parts::fold(&dialog.fields[0].1.read(cx).rich.text), theme, cx)),
            Kind::Deleted => out.push(self.deleted_list(theme, cx)),
            Kind::Password(_) => out.push(div().text_size(px(12.)).text_color(theme.text3).child("Keep the password safe. If you forget it, nobody can recover these notes.").into_any_element()),
            _ => {}
        }
        if !dialog.error.is_empty() {
            out.push(div().mt(px(4.)).text_size(px(12.)).text_color(theme.danger).child(dialog.error.clone()).into_any_element());
        }
        out
    }

    /// Where something can be moved to.
    fn places(&self, id: &str, to: Option<&Place>, words: &str, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let page = !self.notes.sections.iter().any(|s| s.id == id);
        let has = |name: &str| words.trim().is_empty() || notes_core::parts::fold(name).contains(words.trim());
        let mut rows = Vec::new();
        for (n, book) in self.notes.notebooks().into_iter().enumerate() {
            let mut sub = Vec::new();
            let mut skip: Option<u8> = None;
            for section in self.notes.sections.iter().filter(|s| s.notebook == n) {
                if skip.is_some_and(|depth| section.depth > depth) {
                    continue;
                }
                skip = (section.id == id).then_some(section.depth);
                if skip.is_some() {
                    continue;
                }
                let depth = section.depth + 1;
                if section.group.is_some() {
                    let place = (!page).then(|| Place::Notebook(n, Some(section.id.clone())));
                    if page || has(&section.name) {
                        sub.push((section.name.clone(), depth, place, None));
                    }
                } else if page && !section.locked && (has(&section.name) || has(&book.name)) {
                    sub.push((section.name.clone(), depth, Some(Place::Section(section.id.clone())), Some(section.color.clone())));
                }
            }
            if if page { sub.iter().any(|s| s.2.is_some()) } else { has(&book.name) || !sub.is_empty() } {
                rows.push((book.name, 0, (!page).then_some(Place::Notebook(n, None)), None));
                rows.extend(sub);
            }
        }
        let none = rows.is_empty().then(|| div().p(px(12.)).text_color(theme.text3).child("No locations match."));
        let rows = rows.into_iter().enumerate().map(|(i, (name, depth, place, hue))| {
            let on = place.is_some() && place.as_ref() == to;
            let lead = match hue {
                Some(hue) => div().flex_none().w(px(6.)).h(px(16.)).rounded(px(3.)).bg(color(colors::section(&hue, theme.dark)).unwrap_or(theme.text3)),
                None => icons::glyph(if depth == 0 { "notebook" } else { "sectionGroup" }, 14., theme.text3, theme, cx),
            };
            div()
                .id(("place", i))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .h(px(30.))
                .pl(px(10. + f32::from(depth) * 16.))
                .pr(px(10.))
                .child(lead)
                .child(div().truncate().child(name))
                .when(place.is_none(), |d| d.text_color(theme.text3))
                .when(on, |d| d.bg(theme.accent_soft).text_color(theme.accent_text).font_weight(FontWeight::SEMIBOLD))
                .when_some(place, |d, place| {
                    d.when(!on, |d| d.hover(|s| s.bg(theme.hover))).on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        this.reply(Reply::To(place.clone()), window, cx);
                        if event.click_count() > 1 {
                            this.reply(Reply::Ok, window, cx);
                        }
                    }))
                })
        });
        div().id("places").max_h(px(320.)).overflow_y_scroll().border_1().border_color(theme.line).rounded(px(6.)).bg(theme.input).flex().flex_col().children(rows.collect::<Vec<_>>()).children(none).into_any_element()
    }

    fn deleted_list(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let all = self.notes.deleted();
        if all.is_empty() {
            return self.nothing("trash", "Deleted Notes is empty.", "Deleted pages, sections and notebooks stay here for 60 days.", theme, cx);
        }
        let rows = all.into_iter().enumerate().map(|(i, item)| {
            let icon = match item.kind.as_str() {
                "page" => "fileText",
                "notebook" => "notebook",
                _ => "folder",
            };
            let (id, purged, name) = (item.id.clone(), item.id.clone(), item.name.clone());
            div()
                .id(("deleted", i))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .px(px(2.))
                .py(px(10.))
                .border_b_1()
                .border_color(theme.line2)
                .child(icons::glyph(icon, 18., theme.text3, theme, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(item.name))
                        .child(div().truncate().mt(px(2.)).text_size(px(11.)).text_color(theme.text3).child(format!("{} · deleted {} · {} left", item.from, notes_core::dates::short(&item.at), plural(item.days, "day")))),
                )
                .child(self.small_button("Restore", false, theme).on_click(cx.listener(move |this, _, window, cx| this.reply(Reply::Restore(id.clone()), window, cx))))
                .child(self.small_button("Delete", true, theme).on_click(cx.listener(move |this, _, window, cx| this.reply(Reply::Purge(purged.clone(), name.clone()), window, cx))))
        });
        div().id("trash").max_h(px(460.)).overflow_y_scroll().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    /// What a list says when there is nothing in it.
    pub fn nothing(&self, icon: &str, text: &'static str, more: &'static str, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .py(px(32.))
            .text_color(theme.text3)
            .when(!icon.is_empty(), |d| d.child(icons::glyph(icon, 28., theme.text3, theme, cx)))
            .child(div().text_center().child(text))
            .when(!more.is_empty(), |d| d.child(div().text_center().text_size(px(12.)).child(more)))
            .into_any_element()
    }

    pub fn show_dialogs(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.dialogs.iter().enumerate().map(|(i, dialog)| {
            let x = div()
                .id("x")
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .hover(|s| s.bg(theme.hover))
                .child(icons::glyph("x", 16., theme.text2, theme, cx))
                .on_click(cx.listener(|this, _, window, cx| this.reply(Reply::Close, window, cx)));
            let buttons: Vec<_> = dialog.buttons.iter().map(|(label, main, danger, reply)| {
                let reply = reply.clone();
                self.button(*label, *main, *danger, theme).on_click(cx.listener(move |this, _, window, cx| this.reply(reply.clone(), window, cx)))
            }).collect();
            let card = div()
                .id(("dialog", i))
                .track_focus(&dialog.focus)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let typing = this.dialogs.last().is_some_and(|d| !d.fields.is_empty());
                    match event.keystroke.key.as_str() {
                        "enter" if !typing => this.reply(Reply::Ok, window, cx),
                        "escape" if !typing => this.reply(Reply::Close, window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .w(px(dialog.width))
                .max_w(gpui::relative(0.96))
                .border_1()
                .border_color(theme.card_line)
                .rounded(px(10.))
                .bg(theme.menu)
                .shadow_xl()
                .flex()
                .flex_col()
                .child(div().flex().items_center().gap(px(8.)).pt(px(14.)).pr(px(12.)).pb(px(6.)).pl(px(20.)).child(div().flex_1().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(dialog.title.clone())).child(x))
                .child(div().px(px(20.)).pt(px(8.)).pb(px(12.)).children(self.body(dialog, theme, cx)))
                .child(div().flex().justify_end().gap(px(8.)).px(px(20.)).pt(px(10.)).pb(px(18.)).children(buttons));
            let behind = div().id(("behind", i)).absolute().top_0().left_0().size_full().occlude().bg(gpui::black().opacity(0.32)).flex().items_center().justify_center();
            deferred(behind.child(card)).with_priority(2 + i).into_any_element()
        });
        shown.collect()
    }

    pub fn show_toasts(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.toasts.is_empty() {
            return None;
        }
        let rows = self.toasts.iter().map(|toast| {
            let id = toast.id;
            let on = if !toast.bad { theme.on_tip } else if theme.dark { gpui::rgb(0x1f1f1f).into() } else { gpui::white() };
            div()
                .id(("toast", id))
                .occlude()
                .flex()
                .items_center()
                .gap(px(10.))
                .min_h(px(40.))
                .py(px(6.))
                .pl(px(14.))
                .pr(px(6.))
                .rounded(px(8.))
                .bg(if toast.bad { theme.danger } else { theme.tip })
                .text_color(on)
                .shadow_md()
                .child(div().child(toast.text.clone()))
                .children(toast.act.clone().map(|(label, act)| {
                    div().id("act").px(px(8.)).py(px(6.)).font_weight(FontWeight::BOLD).underline().child(label).on_click(cx.listener(move |this, _, window, cx| {
                        this.toasts.retain(|t| t.id != id);
                        this.run(act.clone(), window, cx);
                    }))
                }))
                .child(div().id("close").size(px(28.)).flex().items_center().justify_center().child(icons::glyph("x", 14., on, theme, cx)).on_click(cx.listener(move |this, _, _, cx| {
                    this.toasts.retain(|t| t.id != id);
                    cx.notify();
                })))
        });
        let pile = div().absolute().bottom(px(20.)).left_0().w_full().flex().flex_col().items_center().gap(px(8.)).children(rows.collect::<Vec<_>>());
        Some(deferred(pile.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())).with_priority(20).into_any_element())
    }
}
