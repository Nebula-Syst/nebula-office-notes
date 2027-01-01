//! The title bar and the ribbon, laid out as in the original.

use gpui::{div, prelude::*, px, AnyElement, App, Context, Div, Focusable, FontWeight, Hsla, SharedString, Stateful, Window};

use crate::editor::{self, color, Format, State};
use crate::menu::{row, Act, Item, View};
use crate::page::{Change, Kit, Select, Tool};
use crate::panes::Extra;
use crate::theme::{self, Theme};
use crate::{icons, Shell};
use notes_core::colors;
use notes_core::ink::{self, PENS, SHAPES};
use notes_core::look::Align;
use notes_core::notes::Sort;
use notes_core::rich::NOTE_TAGS;

const TABS: [&str; 6] = ["Home", "Insert", "Draw", "View", "Help", "Table"];
/// The tab that is there only in a table.
pub const TABLE: usize = 5;
const SHADES: [&str; 6] = ["#f2f2f2", "#d9d9d9", "#dce9f8", "#fde7d6", "#e0f2e0", "#ece2f6"];
const SUB: Format = Format::Inline(&["sub"]);
const SUP: Format = Format::Inline(&["sup"]);
const STYLES: [(&str, &str, &str); 9] = [
    ("h1", "Heading 1", "Ctrl+Alt+1"),
    ("h2", "Heading 2", "Ctrl+Alt+2"),
    ("h3", "Heading 3", "Ctrl+Alt+3"),
    ("h4", "Heading 4", "Ctrl+Alt+4"),
    ("h5", "Heading 5", "Ctrl+Alt+5"),
    ("h6", "Heading 6", "Ctrl+Alt+6"),
    ("p class=\"nt-pagetitle\"", "Page Title", ""),
    ("p class=\"nt-cite\"", "Citation", ""),
    ("blockquote", "Quote", ""),
];
const FONTS: [(&str, &str); 11] = [
    ("Default", ""),
    ("Arial", "Arial, Helvetica, sans-serif"),
    ("Helvetica", "Helvetica, Arial, sans-serif"),
    ("Verdana", "Verdana, Geneva, sans-serif"),
    ("Tahoma", "Tahoma, Verdana, sans-serif"),
    ("Trebuchet MS", "'Trebuchet MS', sans-serif"),
    ("Georgia", "Georgia, serif"),
    ("Times New Roman", "'Times New Roman', Times, serif"),
    ("Garamond", "Garamond, Georgia, serif"),
    ("Courier New", "'Courier New', Courier, monospace"),
    ("Monospace", "ui-monospace, Menlo, Consolas, monospace"),
];
const RULES: [(&str, &str); 8] = [
    ("narrow", "Narrow Ruled"),
    ("college", "College Ruled"),
    ("standard", "Standard Ruled"),
    ("wide", "Wide Ruled"),
    ("grid-small", "Small Grid"),
    ("grid-medium", "Medium Grid"),
    ("grid-large", "Large Grid"),
    ("grid-xl", "Very Large Grid"),
];

/// What a button says when the mouse rests on it.
struct Tip {
    label: SharedString,
    keys: &'static str,
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        div()
            .flex()
            .gap(px(8.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(4.))
            .bg(theme.tip)
            .text_color(theme.on_tip)
            .font_family(theme::UI_FONT)
            .text_size(px(12.))
            .child(self.label.clone())
            .when(!self.keys.is_empty(), |d| d.child(div().opacity(0.7).child(self.keys)))
    }
}

pub fn tip(label: impl Into<SharedString>, keys: &'static str) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    let label = label.into();
    move |_, cx| cx.new(|_| Tip { label: label.clone(), keys }).into()
}

/// What the ribbon needs to know of the text being written.
struct Now<'a> {
    theme: &'a Theme,
    state: Option<State>,
    wide: f32,
}

impl Now<'_> {
    fn body(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.body)
    }

    fn is(&self, test: impl Fn(&State) -> bool) -> bool {
        self.state.as_ref().is_some_and(test)
    }
}

fn group(children: Vec<AnyElement>, first: bool, theme: &Theme) -> AnyElement {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .px(px(6.))
        .h_full()
        .when(first, |d| d.pl_0())
        .when(!first, |d| d.child(div().absolute().left_0().top(px(6.)).bottom(px(6.)).w(px(1.)).bg(theme.line)))
        .children(children)
        .into_any_element()
}

fn stack(rows: Vec<Vec<AnyElement>>) -> AnyElement {
    let gap = if rows.len() > 2 { 1. } else { 2. };
    div().flex().flex_col().justify_center().gap(px(gap)).children(rows.into_iter().map(|r| div().flex().items_center().gap(px(1.)).children(r))).into_any_element()
}

impl Shell {
    /// Hover, tooltip and click of a button. Without an act it is dimmed.
    fn live(&self, button: Stateful<Div>, label: &'static str, keys: &'static str, act: Option<Act>, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let (hover, active) = (theme.hover, theme.active);
        button.when(self.menu.is_none(), |d| d.tooltip(tip(label, keys))).when_some(act, |d, act| {
            d.hover(move |s| s.bg(hover)).active(move |s| s.bg(active)).on_click(cx.listener(move |this, _, window, cx| {
                this.run(act.clone(), window, cx);
                cx.notify();
            }))
        })
    }

    fn small(&self, icon: &'static str, label: &'static str, keys: &'static str, act: Option<Act>, on: bool, now: &Now, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = now.theme;
        let button = div()
            .id(label)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .min_w(px(28.))
            .h(px(28.))
            .px(px(5.))
            .rounded(px(7.))
            .text_size(px(12.))
            .text_color(if act.is_some() { theme.text } else { theme.disabled })
            .when(on, |d| d.bg(theme.pressed))
            .child(icons::command(icon, 16., act.is_none(), theme.card, theme, cx));
        self.live(button, label, keys, act, theme, cx)
    }

    /// A small button with its name beside it, in a pile of three.
    fn named(&self, icon: &'static str, label: &'static str, short: &'static str, keys: &'static str, act: Option<Act>, now: &Now, cx: &mut Context<Self>) -> AnyElement {
        self.small(icon, label, keys, act, false, now, cx).h(px(22.)).justify_start().child(short).into_any_element()
    }

    fn big(&self, icon: &'static str, label: &'static str, lines: &[&'static str], act: Option<Act>, on: bool, now: &Now, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = now.theme;
        let menu = matches!(act, Some(Act::Menu(_)));
        let color = if act.is_some() { theme.text } else { theme.disabled };
        let last = lines.len().saturating_sub(1);
        let button = div()
            .id(label)
            .relative()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .min_w(px(44.))
            .h(px(64.))
            .pt(px(6.))
            .px(px(4.))
            .rounded(px(10.))
            .text_size(px(11.))
            .line_height(px(12.65))
            .text_color(color)
            .when(on, |d| d.bg(theme.pressed))
            .child(div().mb(px(3.)).child(icons::command(icon, 26., act.is_none(), theme.card, theme, cx)))
            .children(lines.iter().enumerate().map(|(i, line)| {
                div().flex().items_center().gap(px(2.)).whitespace_nowrap().child(*line).when(menu && i == last, |d| d.child(icons::glyph("chevDown", 10., theme.text3, theme, cx)))
            }));
        self.live(button, label, "", act, theme, cx)
    }

    /// The arrow beside a button, and the menu that hangs from it.
    fn arrow(&self, menu: &'static str, can: bool, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let button = div().id(menu).relative().flex().items_center().justify_center().w(px(16.)).h(px(28.)).rounded(px(7.));
        let color = if can { theme.text3 } else { theme.disabled };
        let hanging = self.menu(menu, theme, cx);
        let button = button.child(icons::glyph("chevDown", 12., color, theme, cx)).children(hanging);
        if can { self.live(button, "More", "", Some(Act::Menu(menu)), theme, cx).into_any_element() } else { button.into_any_element() }
    }

    fn combo(&self, menu: &'static str, label: &'static str, value: String, width: f32, now: &Now, cx: &mut Context<Self>) -> AnyElement {
        let theme = now.theme;
        let can = now.body();
        let hanging = self.menu(menu, theme, cx);
        let combo = div()
            .id(menu)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w(px(width))
            .h(px(26.))
            .pl(px(7.))
            .border_1()
            .border_color(theme.line_strong)
            .rounded(px(4.))
            .bg(theme.input)
            .text_size(px(12.))
            .child(div().flex_1().truncate().child(value))
            .child(div().w(px(18.)).flex().justify_center().child(icons::glyph("chevDown", 12., theme.text3, theme, cx)))
            .children(hanging)
            .when(self.menu.is_none(), |d| d.tooltip(tip(label, "")))
            .when(can, |d| d.on_click(cx.listener(move |this, _, _, cx| this.open_menu(menu, cx))));
        combo.into_any_element()
    }

    /// A box of samples with an arrow for the rest.
    fn gallery(&self, menu: &'static str, can: bool, items: AnyElement, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let hanging = self.menu(menu, theme, cx);
        let more = div().id(menu).relative().flex().items_center().justify_center().w(px(18.)).h_full().border_l_1().border_color(theme.line).child(icons::glyph("chevDown", 12., theme.text3, theme, cx)).children(hanging);
        div()
            .flex()
            .flex_none()
            .my(px(2.))
            .h(px(64.))
            .border_1()
            .border_color(theme.line)
            .rounded(px(4.))
            .bg(theme.input)
            .child(items)
            .child(if can { self.live(more, "More", "", Some(Act::Menu(menu)), theme, cx) } else { more })
            .into_any_element()
    }

    /// What a gallery is in a narrow window.
    fn folded(&self, menu: &'static str, icon: &'static str, label: &'static str, now: &Now, cx: &mut Context<Self>) -> AnyElement {
        let hanging = self.menu(menu, now.theme, cx);
        self.small(icon, label, "", Some(Act::Menu(menu)), false, now, cx)
            .text_color(now.theme.text)
            .child(label)
            .child(icons::glyph("chevDown", 12., now.theme.text3, now.theme, cx))
            .children(hanging)
            .into_any_element()
    }

    fn home(&self, now: &Now, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = now.theme;
        let (body, text) = (now.body(), now.state.is_some());
        let act = |format: Format| body.then_some(Act::Format(format));
        let plain = |d: Stateful<Div>| d.into_any_element();
        let clipboard = vec![
            plain(self.big("paste", "Paste", &["Paste"], self.page.is_some().then_some(Act::Paste), false, now, cx)),
            stack(vec![
                vec![self.named("cut", "Cut", "Cut", "Ctrl+X", text.then_some(Act::Cut), now, cx)],
                vec![self.named("copy", "Copy", "Copy", "Ctrl+C", self.page.is_some().then_some(Act::Copy), now, cx)],
                vec![self.named("formatPainter", "Format Painter", "Format", "", None, now, cx)],
            ]),
        ];
        let (font, points) = now.state.as_ref().filter(|s| s.body).map_or_else(Default::default, |s| (s.font.clone(), s.points.to_string()));
        let step = |up: bool| {
            let at = now.state.as_ref()?.points;
            let next = if up { editor::SIZES.iter().find(|s| **s > at) } else { editor::SIZES.iter().rev().find(|s| **s < at) };
            act(Format::Size(*next?))
        };
        let bar = |color: Hsla| div().absolute().left(px(6.)).right(px(6.)).bottom(px(4.)).h(px(3.)).rounded(px(1.)).bg(color.opacity(if body { 1. } else { 0.8 }));
        let mark = act(Format::Style("background-color", Some(self.marker.into())));
        let ink = act(Format::Style("color", Some(self.letters.into())));
        let (marker, letters) = (color(self.marker).unwrap_or(theme.marker), color(self.letters).unwrap_or(theme.danger));
        let fonts = vec![stack(vec![
            vec![
                self.combo("fonts", "Font", font, 128., now, cx),
                self.combo("sizes", "Font Size", points, 52., now, cx),
                plain(self.small("grow", "Increase Font Size", "", step(true), false, now, cx)),
                plain(self.small("shrink", "Decrease Font Size", "", step(false), false, now, cx)),
            ],
            vec![
                plain(self.small("bold", "Bold", "Ctrl+B", act(editor::BOLD), now.is(|s| s.bold), now, cx)),
                plain(self.small("italic", "Italic", "Ctrl+I", act(editor::ITALIC), now.is(|s| s.italic), now, cx)),
                plain(self.small("underline", "Underline", "Ctrl+U", act(editor::UNDERLINE), now.is(|s| s.underline), now, cx)),
                plain(self.small("strike", "Strikethrough", "", act(editor::STRIKE), now.is(|s| s.strike), now, cx)),
                plain(self.small("subscript", "Subscript", "", act(SUB).filter(|_| false), false, now, cx)),
                plain(self.small("superscript", "Superscript", "", act(SUP).filter(|_| false), false, now, cx)),
                plain(self.small("highlight", "Text Highlight Color", "", mark, false, now, cx).child(bar(marker))),
                self.arrow("markers", body, theme, cx),
                plain(self.small("fontColor", "Font Color", "", ink, false, now, cx).child(bar(letters))),
                self.arrow("letters", body, theme, cx),
                plain(self.small("clearFormat", "Clear All Formatting", "", act(Format::Clear), false, now, cx)),
            ],
        ])];
        let list = |kind: &str| now.is(|s| s.list.as_deref() == Some(kind));
        let align = match now.state.as_ref().map(|s| s.align) {
            Some(Align::Center) => "alignCenter",
            Some(Align::Right) => "alignRight",
            _ => "alignLeft",
        };
        let paragraph = vec![stack(vec![
            vec![
                plain(self.small("bullets", "Bullets", "", act(Format::List("ul")), list("ul"), now, cx)),
                self.arrow("bullets", false, theme, cx),
                plain(self.small("numbering", "Numbering", "", act(Format::List("ol")), list("ol"), now, cx)),
                self.arrow("numbers", false, theme, cx),
                plain(self.small("outdent", "Decrease Indent Position", "Shift+Tab", act(Format::Indent(false)), false, now, cx)),
                plain(self.small("indent", "Increase Indent Position", "Tab", act(Format::Indent(true)), false, now, cx)),
            ],
            vec![
                {
                    let hanging = self.menu("align", theme, cx);
                    plain(self.small(align, "Paragraph Alignment", "", body.then_some(Act::Menu("align")), false, now, cx).child(icons::glyph("chevDown", 12., if body { theme.text3 } else { theme.disabled }, theme, cx)).children(hanging))
                },
                plain(self.small("paraUp", "Move Paragraph Up", "", act(Format::Move(false)), false, now, cx)),
                plain(self.small("paraDown", "Move Paragraph Down", "", act(Format::Move(true)), false, now, cx)),
            ],
        ])];
        let styles = if now.wide < 1180. {
            self.folded("styles", "pilcrow", "Styles", now, cx)
        } else {
            let sample = |i: usize| {
                let (kind, label, _) = STYLES[i];
                let (size, hue) = match i {
                    0 => (15., if theme.dark { "#8fbaf0" } else { "#1e4e8c" }),
                    1 => (14., if theme.dark { "#8fbaf0" } else { "#2e75b6" }),
                    2 => (13., if theme.dark { "#8fbaf0" } else { "#2e75b6" }),
                    3 => (12., if theme.dark { "#8fbaf0" } else { "#2e75b6" }),
                    _ => (12., if theme.dark { "#9fd18f" } else { "#3b6e2f" }),
                };
                div()
                    .id(label)
                    .flex()
                    .items_center()
                    .w(px(104.))
                    .h(px(30.))
                    .px(px(9.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(theme.input)
                    .text_size(px(size))
                    .text_color(color(hue).unwrap_or(theme.text))
                    .when(i != 5, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(i == 3 || i == 5, |d| d.italic())
                    .when(now.is(|s| s.block == kind), |d| d.border_color(theme.accent).bg(theme.accent_soft))
                    .child(label)
                    .when(body, |d| d.hover(|s| s.bg(theme.hover)).on_click(cx.listener(move |this, _, window, cx| this.run(Act::Format(Format::Block(kind)), window, cx))))
            };
            let row = |from: usize| div().flex().gap(px(1.)).children((from..from + 3).map(sample));
            let items = div().p(px(1.)).flex().flex_col().child(row(0)).child(row(3)).into_any_element();
            self.gallery("styles", true, items, theme, cx)
        };
        let tags = if now.wide < 1540. {
            self.folded("tags", "flag", "Tags", now, cx)
        } else {
            let sample = |i: usize| {
                let tag = &NOTE_TAGS[i];
                div()
                    .id(tag.id)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .w(px(150.))
                    .h(px(20.))
                    .px(px(8.))
                    .rounded(px(3.))
                    .text_size(px(12.))
                    .text_color(if body { theme.text } else { theme.disabled })
                    .when(now.is(|s| s.tags.iter().any(|t| t == tag.id)), |d| d.bg(theme.accent_soft))
                    .child(icons::command(TAG_ICONS[i], 16., !body, theme.input, theme, cx))
                    .child(tag.label)
                    .when(body, |d| d.hover(|s| s.bg(theme.hover)).on_click(cx.listener(move |this, _, window, cx| this.run(Act::Format(Format::Tag(tag.id)), window, cx))))
            };
            let items = div().p(px(1.)).flex().flex_col().children((0..3).map(|r| div().flex().gap(px(1.)).children((0..2).map(|c| sample(r * 2 + c))))).into_any_element();
            self.gallery("tags", true, items, theme, cx)
        };
        let todo = now.is(|s| s.tags.iter().any(|t| t == "todo"));
        let tags = vec![
            plain(self.big("todoDone", "To Do Tag", &["To Do"], act(Format::Tag("todo")), todo, now, cx)),
            tags,
            plain(self.big("findTags", "Find Tags", &["Find Tags"], Some(Act::Extra(Extra::Tags)), self.extra == Some(Extra::Tags), now, cx)),
        ];
        vec![
            group(clipboard, true, theme),
            group(fonts, false, theme),
            group(paragraph, false, theme),
            group(vec![styles], false, theme),
            group(tags, false, theme),
            group(vec![plain(self.big("dictate", "Dictate", &["Dictate"], None, false, now, cx))], false, theme),
            group(vec![plain(self.big("mail", "Email Page", &["Email Page"], self.page.is_some().then_some(Act::Email), false, now, cx))], false, theme),
        ]
    }

    fn shapes(&self, now: &Now, cx: &mut Context<Self>) -> AnyElement {
        let theme = now.theme;
        let can = self.page.is_some();
        let one = |(name, label): &(&'static str, &'static str), cx: &mut Context<Self>| {
            let on = self.kit.tool == Tool::Shape && self.kit.shape == *name;
            let button = div().id(*name).size(px(26.)).rounded(px(4.)).flex().items_center().justify_center().when(on, |d| d.bg(theme.pressed)).child(icons::command(name, 16., !can, theme.input, theme, cx));
            self.live(button, label, "", can.then_some(Act::Shape(name)), theme, cx)
        };
        let items = div().p(px(4.)).flex().flex_col().gap(px(2.)).children(SHAPES.chunks(4).map(|row| div().flex().gap(px(2.)).children(row.iter().map(|n| one(n, cx)).collect::<Vec<_>>())).collect::<Vec<_>>()).into_any_element();
        self.gallery("shapes", can, items, theme, cx)
    }

    fn insert(&self, now: &Now, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = now.theme;
        let can = now.state.is_some();
        let b = |icon, label, lines: &[&'static str], cx: &mut Context<Self>| self.big(icon, label, lines, None, false, now, cx).into_any_element();
        let stamps = stack(vec![
            vec![self.named("date", "Date", "Date", "", can.then_some(Act::Date), now, cx)],
            vec![self.named("time", "Time", "Time", "", can.then_some(Act::Time), now, cx)],
            vec![self.named("dateTime", "Date & Time", "Date & Time", "", can.then_some(Act::DateTime), now, cx)],
        ]);
        let page = self.page.is_some();
        let hanging = self.menu("table", theme, cx);
        let table = self.big("table", "Table", &["Table"], page.then_some(Act::Menu("table")), false, now, cx).children(hanging).into_any_element();
        let file = self.big("file", "Attach File", &["File"], page.then_some(Act::Files(true)), false, now, cx).into_any_element();
        let picture = self.big("picture", "Pictures", &["Picture"], page.then_some(Act::Files(false)), false, now, cx).into_any_element();
        vec![
            group(vec![table], true, theme),
            group(vec![file, b("printout", "File Printout", &["Printout"], cx)], false, theme),
            group(vec![picture, b("screenshot", "Screenshot", &["Screenshot"], cx)], false, theme),
            group(vec![b("link", "Link", &["Link"], cx)], false, theme),
            group(vec![b("equation", "Equation", &["Equation"], cx)], false, theme),
            group(vec![stamps], false, theme),
            group(vec![self.shapes(now, cx), b("hrLine", "Horizontal Line", &["Horizontal", "Line"], cx)], false, theme),
            group(vec![b("recordAudio", "Audio Recording", &["Audio", "Recording"], cx), b("recordVideo", "Video Recording", &["Video", "Recording"], cx)], false, theme),
            group(vec![b("template", "Page Templates", &["Page", "Templates"], cx), self.space(now, cx)], false, theme),
        ]
    }

    fn space(&self, now: &Now, cx: &mut Context<Self>) -> AnyElement {
        self.big("insertSpace", "Insert Space", &["Insert", "Space"], self.page.is_some().then_some(Act::Tool(Tool::Space)), self.kit.tool == Tool::Space, now, cx).into_any_element()
    }

    fn draw(&self, now: &Now, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = now.theme;
        let Kit { tool, pen: held, to_shape, .. } = self.kit;
        let (can, some) = self.page.as_ref().map_or((false, false), |p| (true, p.read(cx).has_selected().1));
        let b = |icon, label, lines: &[&'static str], act: Act, on: bool, cx: &mut Context<Self>| self.big(icon, label, lines, can.then_some(act), on, now, cx).into_any_element();
        let pen = |i: usize, cx: &mut Context<Self>| {
            let pen = &PENS[i];
            let name = if pen.highlighter { "inkHighlighter" } else { "inkPen" };
            let on = tool == Tool::Pen && held == Some(i);
            let button = div().id(("pen", i)).w(px(32.)).h(px(30.)).rounded(px(4.)).flex().items_center().justify_center().when(on, |d| d.bg(theme.pressed)).child(icons::pen(name, pen.color, 22., !can, theme.input, theme, cx));
            self.live(button, pen.label, "", can.then_some(Act::Pen(i)), theme, cx)
        };
        let pens = div().p(px(1.)).flex().flex_col().children((0..PENS.len().div_ceil(4)).map(|r| div().flex().gap(px(1.)).children((r * 4..PENS.len().min(r * 4 + 4)).map(|i| pen(i, cx)).collect::<Vec<_>>())).collect::<Vec<_>>()).into_any_element();
        let hanging = self.menu("penSettings", theme, cx);
        vec![
            group(
                vec![
                    b("type", "Type", &["Type"], Act::Tool(Tool::Type), tool == Tool::Type, cx),
                    b("lasso", "Lasso Select", &["Lasso", "Select"], Act::Tool(Tool::Lasso), tool == Tool::Lasso, cx),
                    self.space(now, cx),
                    b("eraser", "Eraser", &["Eraser"], Act::Tool(Tool::Eraser), tool == Tool::Eraser, cx),
                ],
                true,
                theme,
            ),
            group(
                vec![
                    self.gallery("pens", can, pens, theme, cx),
                    self.big("palette", "Color & Thickness", &["Color &", "Thickness"], can.then_some(Act::Menu("penSettings")), false, now, cx).children(hanging).into_any_element(),
                ],
                false,
                theme,
            ),
            group(vec![self.shapes(now, cx), b("inkToShape", "Ink to Shape", &["Ink to", "Shape"], Act::ToShape, to_shape, cx)], false, theme),
            group(vec![self.big("trash", "Delete", &["Delete"], some.then_some(Act::DeleteInk), false, now, cx).into_any_element()], false, theme),
        ]
    }

    fn table(&self, now: &Now, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = now.theme;
        let (lines, header, _) = self.page.as_ref().and_then(|p| p.read(cx).table()).unwrap_or((true, false, Align::Left));
        let b = |icon, label, lines: &[&'static str], act: Act, on: bool, cx: &mut Context<Self>| {
            let hanging = if let Act::Menu(menu) = act { self.menu(menu, theme, cx) } else { None };
            self.big(icon, label, lines, Some(act), on, now, cx).children(hanging).into_any_element()
        };
        vec![
            group(vec![b("pointer", "Select", &["Select"], Act::Menu("tableSelect"), false, cx)], true, theme),
            group(vec![b("trash", "Delete", &["Delete"], Act::Menu("tableDelete"), false, cx)], false, theme),
            group(
                vec![
                    b("rowAbove", "Insert Above", &["Insert", "Above"], Act::Change(Change::Above), false, cx),
                    b("rowBelow", "Insert Below", &["Insert", "Below"], Act::Change(Change::Below), false, cx),
                    b("colLeft", "Insert Left", &["Insert", "Left"], Act::Change(Change::Left), false, cx),
                    b("colRight", "Insert Right", &["Insert", "Right"], Act::Change(Change::Right), false, cx),
                ],
                false,
                theme,
            ),
            group(
                vec![
                    b("grid", "Hide Borders", &["Hide", "Borders"], Act::Change(Change::Borders), !lines, cx),
                    b("headerRow", "Header Row", &["Header", "Row"], Act::Change(Change::Header), header, cx),
                    b("pageColor", "Shading", &["Shading"], Act::Menu("tableShading"), false, cx),
                    b("alignLeft", "Cell Alignment", &["Align"], Act::Menu("tableAlign"), false, cx),
                ],
                false,
                theme,
            ),
            group(
                vec![b("sortAZ", "Sort", &["Sort"], Act::Menu("tableSort"), false, cx), b("tableToText", "Convert to Text", &["Convert to", "Text"], Act::Change(Change::ToText), false, cx)],
                false,
                theme,
            ),
        ]
    }

    fn view(&self, now: &Now, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = now.theme;
        let page = self.page.is_some();
        let b = |icon, label, lines: &[&'static str], act: Option<Act>, cx: &mut Context<Self>| {
            let hanging = if let Some(Act::Menu(menu)) = act { self.menu(menu, theme, cx) } else { None };
            self.big(icon, label, lines, act, false, now, cx).children(hanging).into_any_element()
        };
        vec![
            group(
                vec![
                    b("panel", "Navigation Panes", &["Navigation", "Panes"], Some(Act::Menu("panes")), cx),
                    b("reader", "Immersive Reader", &["Immersive", "Reader"], None, cx),
                    b("fullPage", "Full Page View", &["Full Page", "View"], Some(Act::FullPage), cx),
                ],
                true,
                theme,
            ),
            group(
                vec![
                    b("pageColor", "Page Color", &["Page", "Color"], page.then_some(Act::Menu("paper")), cx),
                    b("ruleLines", "Rule Lines", &["Rule", "Lines"], page.then_some(Act::Menu("rules")), cx),
                    b("switchBackground", "Switch Background", &["Switch", "Background"], None, cx),
                ],
                false,
                theme,
            ),
            group(vec![b("trash", "Deleted Notes", &["Deleted", "Notes"], Some(Act::DeletedNotes), cx), self.big("history", "Page Versions", &["Page", "Versions"], page.then_some(Act::Extra(Extra::Versions)), self.extra == Some(Extra::Versions), now, cx).into_any_element()], false, theme),
            group(
                vec![
                    b("zoomOut", "Zoom Out", &["Zoom", "Out"], None, cx),
                    b("zoomIn", "Zoom In", &["Zoom", "In"], None, cx),
                    stack(vec![vec![self.named("zoom100", "100%", "100%", "", None, now, cx)], vec![self.named("pageWidth", "Page Width", "Page Width", "", None, now, cx)]]),
                ],
                false,
                theme,
            ),
            group(
                vec![b("external", "New Window", &["New", "Window"], None, cx), b(["monitor", "sun", "moon"][usize::from(theme::choice()).min(2)], "App Theme", &["Theme"], Some(Act::Menu("theme")), cx)],
                false,
                theme,
            ),
        ]
    }

    fn help(&self, now: &Now, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let b = |icon, label, lines: &[&'static str], act, cx: &mut Context<Self>| self.big(icon, label, lines, act, false, now, cx).into_any_element();
        vec![group(
            vec![b("question", "Help", &["Help"], Some(Act::Source), cx), b("keyboard", "Keyboard Shortcuts", &["Keyboard", "Shortcuts"], None, cx), b("info", "About Notes", &["About", "Notes"], Some(Act::Source), cx)],
            true,
            now.theme,
        )]
    }

    pub fn title_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (undo, redo) = self.page.as_ref().map_or((false, false), |p| p.read(cx).can_undo());
        let button = |id: &'static str, icon: &'static str, keys: &'static str, act: Option<Act>, cx: &mut Context<Self>| {
            let d = div().id(id).relative().size(px(28.)).flex().items_center().justify_center().rounded(px(6.)).child(icons::command(icon, 18., act.is_none(), theme.chrome, theme, cx));
            self.live(d, id, keys, act, theme, cx)
        };
        let title = self.page.as_ref().map(|p| {
            let title = p.read(cx).title.read(cx).rich.text.trim().to_owned();
            let notebook = self.notes.sections.get(self.section).map(|s| s.notebook_name.clone()).unwrap_or_default();
            format!("{} - {notebook}", if title.is_empty() { "Untitled Page".into() } else { title })
        });
        let more = self.menu("more", theme, cx);
        let share = self.menu("share", theme, cx);
        let (cloud, hue, said) = if self.error.is_some() { ("cloudAlert", theme.danger, "Not saved") } else { ("cloudCheck", theme.text2, "All changes saved") };
        let sync = div().id("sync").h(px(28.)).px(px(6.)).flex().items_center().rounded(px(6.)).child(icons::glyph(cloud, 18., hue, theme, cx));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(40.))
            .pl(px(8.))
            .pr(px(10.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(div().flex().items_center().gap(px(8.)).px(px(4.)).mr(px(8.)).font_weight(FontWeight::SEMIBOLD).child(icons::logo(20., theme, cx)).child("Notes"))
                    .child(button("Undo", "undo", "Ctrl+Z", undo.then_some(Act::Undo), cx))
                    .child(button("Redo", "redo", "Ctrl+Y", redo.then_some(Act::Redo), cx))
                    .child(button("More commands", "more", "", Some(Act::Menu("more")), cx).children(more)),
            )
            .child(div().max_w(gpui::relative(0.5)).truncate().text_color(theme.text2).child(title.unwrap_or_else(|| "Notes".into())))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .justify_end()
                    .gap(px(6.))
                    .child(div().min_w_0().truncate().text_color(theme.danger).children(self.error.clone()))
                    .child(self.live(sync, said, "Ctrl+S", Some(Act::Save), theme, cx))
                    .child(
                        self.live(
                            div().id("share").relative().flex().items_center().gap(px(6.)).h(px(28.)).px(px(10.)).rounded(px(6.)).child(icons::command("share", 16., false, theme.chrome, theme, cx)).child("Share"),
                            "Share",
                            "",
                            self.page.is_some().then_some(Act::Menu("share")),
                            theme,
                            cx,
                        )
                        .children(share),
                    ),
            )
    }

    pub fn ribbon(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Now { theme, state: self.page.as_ref().and_then(|p| p.read(cx).state(window, cx)), wide: window.viewport_size().width.into() };
        let hover = theme.hover;
        let tab = |id: &'static str, chosen: bool| {
            div()
                .id(id)
                .relative()
                .flex()
                .items_center()
                .h_full()
                .px(px(10.))
                .rounded(px(4.))
                .text_color(if chosen { theme.accent_text } else { theme.text2 })
                .when(chosen, |d| {
                    d.font_weight(FontWeight::SEMIBOLD).child(div().absolute().left(px(10.)).right(px(10.)).bottom(px(2.)).h(px(3.)).rounded(px(2.)).bg(theme.accent))
                })
                .hover(move |s| s.bg(hover))
                .child(id)
        };
        let in_table = self.page.as_ref().is_some_and(|p| p.read(cx).table().is_some());
        let file = self.menu("file", theme, cx);
        let asked = self.menu("ask", theme, cx);
        let fold = div().id("fold").flex().items_center().justify_center().w(px(26.)).h(px(24.)).rounded(px(6.)).child(icons::glyph(if self.ribbon { "chevUp" } else { "chevDown" }, 16., theme.text2, theme, cx));
        let tabs = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(30.))
            .px(px(4.))
            .child(tab("File", false).children(file).on_click(cx.listener(|this, _, _, cx| this.open_menu("file", cx))))
            .children(TABS.iter().enumerate().filter(|(i, _)| *i != TABLE || in_table).map(|(i, name)| {
                tab(name, i == self.tab).on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                    this.ribbon = event.click_count() < 2 || !this.ribbon;
                    this.tab = i;
                    cx.notify();
                }))
            }))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .ml(px(6.))
                    .pl(px(8.))
                    .h(px(24.))
                    .w(px(160.))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            let focus = this.ask.focus_handle(cx);
                            window.focus(&focus, cx);
                        }),
                    )
                    .child(icons::glyph("tellMe", 14., theme.text3, theme, cx))
                    .child(self.ask.clone())
                    .children(asked),
            )
            .child(div().flex_1())
            .child(self.live(fold, if self.ribbon { "Collapse the Ribbon" } else { "Always show the Ribbon" }, "", Some(Act::Ribbon), theme, cx));
        let groups = match self.tab {
            _ if !self.ribbon || self.full => Vec::new(),
            0 => self.home(&now, cx),
            1 => self.insert(&now, cx),
            2 => self.draw(&now, cx),
            3 => self.view(&now, cx),
            TABLE => self.table(&now, cx),
            _ => self.help(&now, cx),
        };
        let panel = (!groups.is_empty()).then(|| {
            div().id("ribbon").flex().items_center().h(px(78.)).px(px(6.)).py(px(4.)).border_1().border_color(theme.card_line).rounded(px(8.)).bg(theme.card).overflow_x_scroll().children(groups)
        });
        div().flex().flex_none().flex_col().px(px(8.)).pb(px(6.)).child(tabs).children(panel)
    }

    /// Every command a menu or "Tell me" can offer.
    fn commands(&self) -> Vec<Item> {
        let page = self.page.is_some();
        vec![
            row("New Page", "newPage", Act::NewPage).keys("Ctrl+Alt+N").into(),
            row("New Subpage", "subpage", Act::NewSubpage).keys("Ctrl+Alt+Shift+N").into(),
            row("New Section", "newSection", Act::NewSection).keys("Ctrl+Alt+T").into(),
            row("New Section Group", "sectionGroup", Act::NewGroup(None)).into(),
            row("New Notebook", "notebook", Act::NewNotebook).into(),
            row("Make Subpage", "subpage", Act::Level(true)).keys("Ctrl+Alt+]").when(page).into(),
            row("Promote Subpage", "promote", Act::Level(false)).keys("Ctrl+Alt+[").when(page).into(),
            row("Move or Copy Page...", "folderOpen", Act::MoveOrCopy).when(page).into(),
            row("Copy Link to Page", "link", Act::CopyLink).when(page).into(),
            row("Delete Page", "trash", Act::DeletePage).when(page).into(),
            row("Next Page", "down", Act::StepPage(true)).keys("Ctrl+PageDown").when(page).into(),
            row("Previous Page", "up", Act::StepPage(false)).keys("Ctrl+PageUp").when(page).into(),
            row("Lock All Protected Sections", "lock", Act::LockAll).keys("Ctrl+Alt+L").into(),
            row("Deleted Notes", "trash", Act::DeletedNotes).into(),
            row("Page Versions", "history", Act::Extra(Extra::Versions)).when(page).into(),
            row("Find Tags", "findTags", Act::Extra(Extra::Tags)).into(),
            row("Search Notebooks", "search", Act::View(View::Search)).keys("Ctrl+E").into(),
            row("Recent Notes", "recent", Act::View(View::Recent)).into(),
            row("Copy Page as Text", "copy", Act::CopyPage).when(page).into(),
            row("Email Page", "mail", Act::Email).when(page).into(),
            row("Full Page View", "fullPage", Act::FullPage).keys("F11").into(),
            row("Insert Table", "table", Act::Table(3, 3)).when(page).into(),
            row("Insert Picture", "picture", Act::Files(false)).when(page).into(),
            row("Attach File", "file", Act::Files(true)).when(page).into(),
            row("Page Color", "pageColor", Act::Menu("paper")).when(page).into(),
            row("Rule Lines", "ruleLines", Act::Menu("rules")).when(page).into(),
            row("Collapse the Ribbon", "chevUp", Act::Ribbon).into(),
        ]
    }

    pub fn items(&self, id: &str, theme: &Theme, cx: &mut Context<Self>) -> Vec<Item> {
        let page = self.page.is_some();
        let state = self.page.as_ref().and_then(|p| p.read(cx).active()).map(|e| e.read(cx).state()).filter(|s| s.body);
        let body = state.is_some();
        let value = |key: &str| self.page.as_ref().and_then(|p| p.read(cx).value[key].as_str().map(str::to_owned));
        let themes = || {
            [("Use System Setting", "monitor"), ("Light", "sun"), ("Dark", "moon")].into_iter().zip(0..).map(|((label, icon), n)| row(label, icon, Act::Theme(n)).checked(theme::choice() == n).into())
        };
        match id {
            "pens" => PENS.iter().enumerate().map(|(i, p)| row(p.label, if p.highlighter { "inkHighlighter" } else { "inkPen" }, Act::Pen(i)).checked(self.kit.pen == Some(i)).into()).collect(),
            "shapes" => SHAPES.iter().map(|(name, label)| row(*label, name, Act::Shape(name)).into()).collect(),
            "penSettings" => {
                let mut items = vec![Item::Head("Color"), Item::Colors(ink::COLORS.iter().map(|c| (*c, Act::Ink(Some(c), None, None))).collect()), Item::Line, Item::Head("Thickness")];
                items.extend(ink::WIDTHS.iter().map(|w| row(format!("{w} pt"), "", Act::Ink(None, Some(*w), None)).checked(self.kit.width == *w).into()));
                let marker = self.kit.highlighter;
                items.extend([Item::Line, row("Highlighter", "", Act::Ink(None, None, Some(!marker))).checked(marker).into()]);
                items
            }
            "file" => {
                let mut items: Vec<Item> = vec![
                    row("New Page", "newPage", Act::NewPage).keys("Ctrl+Alt+N").when(self.can_add_page()).into(),
                    row("New Section", "newSection", Act::NewSection).keys("Ctrl+Alt+T").into(),
                    row("New Section Group", "sectionGroup", Act::NewGroup(None)).into(),
                    row("New Notebook...", "notebook", Act::NewNotebook).into(),
                    Item::Line,
                    row("Import...", "upload", None).into(),
                    row("Export", "download", None).into(),
                    row("Share...", "share", Act::Menu("share")).when(page).into(),
                    row("Print...", "print", None).into(),
                    Item::Line,
                    row("Save Now", "sync", Act::Save).keys("Ctrl+S").into(),
                    row("Deleted Notes", "trash", Act::DeletedNotes).into(),
                    row("Lock All Protected Sections", "lock", Act::LockAll).keys("Ctrl+Alt+L").into(),
                    row("Theme", ["monitor", "sun", "moon"][usize::from(theme::choice()).min(2)], None).sub(themes().collect()).into(),
                    Item::Line,
                ];
                items.push(row("About Notes", "info", Act::Source).into());
                items
            }
            "more" => self.commands(),
            "ask" => {
                let words = notes_core::parts::fold(&self.ask.read(cx).rich.text);
                let mut all = self.commands();
                all.extend(STYLES.iter().map(|(kind, label, _)| row(*label, "pilcrow", Act::Format(Format::Block(kind))).when(body).into()));
                all.extend(NOTE_TAGS.iter().zip(TAG_ICONS).map(|(tag, icon)| row(tag.label, icon, Act::Format(Format::Tag(tag.id))).when(body).into()));
                all.extend(themes());
                all.retain(|item| matches!(item, Item::Row(r) if words.split_whitespace().all(|w| notes_core::parts::fold(r.label()).contains(w))));
                all.truncate(10);
                if all.is_empty() { vec![Item::Head("No commands found")] } else { all }
            }
            "share" => vec![row("Copy Page as Text", "copy", Act::CopyPage).into(), row("Email Page", "mail", Act::Email).into()],
            "account" => {
                let mut items = vec![Item::Head("Theme")];
                items.extend(themes());
                items.extend([Item::Line, row("About Notes", "info", Act::Source).into()]);
                items
            }
            "theme" => themes().collect(),
            "table" => vec![Item::Picker, Item::Line, row("Insert Table...", "table", None).into()],
            "tableSelect" => [("Select Table", Select::Table), ("Select Column", Select::Column), ("Select Row", Select::Row), ("Select Cell", Select::Cell)].map(|(label, what)| row(label, "", Act::Select(what)).into()).into(),
            "tableDelete" => [("Delete Table", Change::DeleteTable), ("Delete Columns", Change::DeleteColumns), ("Delete Rows", Change::DeleteRows)].map(|(label, what)| row(label, "", Act::Change(what)).into()).into(),
            "tableShading" => {
                let hues = colors::MARKERS.iter().chain(&SHADES).map(|c| (*c, Act::Change(Change::Shade(Some(c))))).collect();
                vec![Item::Colors(hues), Item::Line, row("No Color", "", Act::Change(Change::Shade(None))).into()]
            }
            "tableAlign" => {
                let now = self.page.as_ref().and_then(|p| p.read(cx).table()).map(|t| t.2);
                let ways = [("left", "Align Left", "alignLeft", Align::Left), ("center", "Center", "alignCenter", Align::Center), ("right", "Align Right", "alignRight", Align::Right)];
                ways.map(|(to, label, icon, is)| row(label, icon, Act::Change(Change::Align(to))).checked(now == Some(is)).into()).into()
            }
            "tableSort" => vec![row("Sort Ascending", "", Act::Change(Change::Sort(false))).into(), row("Sort Descending", "", Act::Change(Change::Sort(true))).into()],
            "fonts" => FONTS
                .iter()
                .map(|(label, family)| {
                    let set = Format::Style("font-family", (!family.is_empty()).then(|| (*family).into()));
                    let first = family.split(',').next().unwrap_or_default().trim_matches('\'');
                    let on = state.as_ref().is_some_and(|s| s.font == *label || (!first.is_empty() && s.font == first));
                    row(*label, "", Act::Format(set)).checked(on).into()
                })
                .collect(),
            "sizes" => editor::SIZES.iter().map(|n| row(n.to_string(), "", Act::Format(Format::Size(*n))).checked(state.as_ref().is_some_and(|s| s.points == *n)).into()).collect(),
            "markers" | "letters" => {
                let (property, colors, none) = if id == "markers" { ("background-color", &colors::MARKERS[..], "No Color") } else { ("color", &colors::LETTERS[..], "Automatic") };
                vec![
                    Item::Colors(colors.iter().map(|c| (*c, Act::Format(Format::Style(property, Some((*c).into()))))).collect()),
                    Item::Line,
                    row(none, if id == "markers" { "x" } else { "fontColor" }, Act::Format(Format::Style(property, None))).into(),
                ]
            }
            "align" => [("left", "Align Left", "alignLeft", Align::Left), ("center", "Center", "alignCenter", Align::Center), ("right", "Align Right", "alignRight", Align::Right)]
                .into_iter()
                .map(|(to, label, icon, is)| row(label, icon, Act::Format(Format::Align(to))).checked(state.as_ref().is_some_and(|s| s.align == is)).into())
                .collect(),
            "styles" => {
                let mut items: Vec<Item> = STYLES.iter().map(|(kind, label, keys)| row(*label, "", Act::Format(Format::Block(kind))).keys(keys).when(body).into()).collect();
                items.push(row("Normal", "", Act::Format(Format::Block("p"))).keys("Ctrl+Alt+0").when(body).into());
                items
            }
            "tags" => {
                let on = |id: &str| state.as_ref().is_some_and(|s| s.tags.iter().any(|t| t == id));
                let mut items: Vec<Item> = NOTE_TAGS.iter().zip(TAG_ICONS).map(|(tag, icon)| row(tag.label, icon, Act::Format(Format::Tag(tag.id))).checked(on(tag.id)).when(body).into()).collect();
                items.extend([Item::Line, row("Remove Tag", "x", Act::Format(Format::NoTags)).when(body).into(), row("Find Tags", "findTags", Act::Extra(Extra::Tags)).into()]);
                items
            }
            "panes" => vec![
                row("Navigation Pane", "panel", Act::Sections).checked(self.nav).into(),
                row("Pages Pane", "fileText", Act::Pages).checked(self.pages).into(),
            ],
            "paper" => {
                let now = value("color");
                vec![
                    row("No Color", "", Act::Paper(None)).checked(now.is_none()).into(),
                    Item::Line,
                    Item::Colors(colors::PAPERS.iter().map(|c| (if theme.dark { c.dark } else { c.light }, Act::Paper(Some(c.id)))).collect()),
                ]
            }
            "rules" => {
                let now = value("rules");
                let mut items = vec![Item::Head("Rule Lines")];
                for (i, (kind, label)) in RULES.iter().enumerate() {
                    if i == 4 {
                        items.push(Item::Head("Grid Lines"));
                    }
                    items.push(row(*label, "", Act::Rules(Some(kind))).checked(now.as_deref() == Some(kind)).into());
                }
                items.extend([Item::Line, row("None", "", Act::Rules(None)).checked(now.is_none()).into(), Item::Line, row("Always Create Pages with Rule Lines", "", Act::DefaultRules).checked(self.prefs["defaultRules"].is_string()).into()]);
                items
            }
            "sort" => {
                let mut items = vec![Item::Head("Sort pages by")];
                let kinds = [(Sort::Manual, "None (your order)"), (Sort::Created, "Date created"), (Sort::Modified, "Date modified"), (Sort::Name, "Alphabetical")];
                items.extend(kinds.map(|(sort, label)| row(label, "", Act::Sort(sort)).checked(self.sort == sort).into()));
                items
            }
            "notebooks" => {
                let current = self.notebook();
                let mut items = vec![Item::Head("Notebooks")];
                items.extend(self.notes.notebooks().into_iter().enumerate().map(|(i, n)| row(n.name, "", Act::Notebook(i)).swatch(color(colors::section(&n.color, theme.dark))).checked(i == current).into()));
                items.extend([Item::Line, row("Add Notebook", "plus", Act::NewNotebook).into(), row("Notebook Settings", "notebook", None).sub(self.notebook_items(theme)).into()]);
                items
            }
            "context" => self.context_items(theme),
            "tagGroup" | "tagScope" => self.extra_items(id),
            _ => Vec::new(),
        }
    }
}

/// The glass icons of the note tags, in their order.
const TAG_ICONS: [&str; 26] = [
    "tag:todo", "tag:important", "tag:question", "tag:remember", "tag:definition", "tag:highlight", "tag:contact", "tag:address", "tag:phone", "tag:website", "tag:idea", "tag:password", "tag:critical",
    "tag:projectA", "tag:projectB", "tag:movie", "tag:book", "tag:music", "tag:source", "tag:discuss", "tag:email", "tag:meeting", "tag:callback", "tag:priority1", "tag:priority2", "tag:client",
];
