//! The phone's ribbon and menus, with the commands of the original.

use notes_core::colors;
use notes_core::ink::{self, Kit, Tool as Kind, PENS, SHAPES};
use notes_core::notes::Sort;
use notes_core::rich::NOTE_TAGS;
use slint::{Color, Image};

use crate::page::Now;
use crate::{art, Item, Tool};

pub const STYLES: [(&str, &str); 10] = [
    ("h1", "Heading 1"),
    ("h2", "Heading 2"),
    ("h3", "Heading 3"),
    ("h4", "Heading 4"),
    ("h5", "Heading 5"),
    ("h6", "Heading 6"),
    ("p class=\"nt-pagetitle\"", "Page Title"),
    ("p class=\"nt-cite\"", "Citation"),
    ("blockquote", "Quote"),
    ("p", "Normal"),
];
pub const SIZES: [f32; 14] = [8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 36.0, 48.0, 72.0];

/// The biggest table the picker makes: rows and columns.
pub const PICKER: (usize, usize) = (5, 6);
/// Backgrounds of cells, after the colors of markers.
pub const SHADES: [&str; 6] = ["#f2f2f2", "#d9d9d9", "#dce9f8", "#fde7d6", "#e0f2e0", "#ece2f6"];

/// What the ribbon and the menus show depends on.
pub struct About<'a> {
    pub dark: bool,
    pub theme: u8,
    pub sort: Sort,
    pub marker: &'a str,
    pub letters: &'a str,
    /// The text being written, if any.
    pub now: Option<&'a Now>,
    /// The table being written in: whether it has lines and a header.
    pub table: Option<(bool, bool)>,
    /// Its background.
    pub paper: Option<&'a str>,
    pub screen: i32,
    pub open_section: bool,
    pub kit: &'a Kit,
    /// Something that can be deleted.
    pub selected: bool,
    /// What can be undone, and done again.
    pub undo: (bool, bool),
}

/// The tab that is there only in a table.
pub const TABLE: i32 = 6;

/// Every button of a tab. Those this app can't do yet are dimmed.
pub fn tools(tab: i32, a: &About) -> Vec<Tool> {
    let base = |id: &str, icon: &str, can: bool| Tool { id: id.into(), icon: art::command(icon, a.dark, !can), can, ..Default::default() };
    let line = || Tool { kind: 1, ..Default::default() };
    let text = a.now.is_some();
    let b = |id: &str, icon: &str| base(id, icon, text);
    let on = |id: &str, icon: &str, test: &dyn Fn(&Now) -> bool| Tool { on: a.now.is_some_and(test), ..base(id, icon, text) };
    let menu = |id: &str, icon: &str, label: &str, can: bool| Tool { menu: true, label: label.into(), ..base(id, icon, can) };
    let boxed = |id: &str, label: String, width: f32| Tool { id: id.into(), kind: 2, label: label.into(), width, can: text, ..Default::default() };
    let arrow = |id: &str| Tool { id: id.into(), kind: 3, can: text, ..Default::default() };
    let inked = |id: &str, icon: &str, hue: &str| Tool { bar: art::color(hue), ..base(id, icon, text) };
    let off = |names: &[&str]| names.iter().map(|n| base(n, n, false)).collect::<Vec<_>>();
    match tab {
        1 => {
            let (font, size) = a.now.map_or_else(Default::default, |n| (n.font.clone(), n.points.to_string()));
            let align = ["alignLeft", "alignCenter", "alignRight"][a.now.map_or(0, |n| n.align as usize).min(2)];
            vec![
                b("paste", "paste"),
                b("cut", "cut"),
                b("copy", "copy"),
                base("painter", "formatPainter", false),
                line(),
                Tool { can: false, ..boxed("fonts", font, 112.0) },
                boxed("sizes", size, 54.0),
                b("grow", "grow"),
                b("shrink", "shrink"),
                on("bold", "bold", &|n| n.bold),
                on("italic", "italic", &|n| n.italic),
                on("underline", "underline", &|n| n.underline),
                on("strike", "strike", &|n| n.strike),
                base("sub", "subscript", false),
                base("sup", "superscript", false),
                inked("mark", "highlight", a.marker),
                arrow("markers"),
                inked("ink", "fontColor", a.letters),
                arrow("letters"),
                b("clear", "clearFormat"),
                line(),
                on("ul", "bullets", &|n| n.list == "ul"),
                on("ol", "numbering", &|n| n.list == "ol"),
                b("outdent", "outdent"),
                b("indent", "indent"),
                menu("align", align, "", text),
                b("up", "paraUp"),
                b("down", "paraDown"),
                line(),
                menu("styles", "pilcrow", "Styles", text),
                line(),
                on("tag:todo", "todoDone", &|n| n.tags.iter().any(|t| t == "todo")),
                menu("tags", "flag", "Tags", text),
                base("findTags", "findTags", true),
                line(),
                base("dictate", "dictate", false),
                line(),
                base("mail", "mail", false),
            ]
        }
        2 => {
            let mut all = vec![menu("table", "table", "Table", true)];
            all.push(line());
            all.extend(off(&["file", "printout", "picture", "screenshot", "link", "equation"]));
            all.push(line());
            all.extend([b("date", "date"), b("time", "time"), b("dateTime", "dateTime")]);
            all.push(line());
            all.push(menu("shapes", "rect", "Shapes", true));
            all.extend(off(&["hrLine", "recordAudio", "recordVideo", "template"]));
            all.push(Tool { on: a.kit.tool == Kind::Space, ..base("tool:space", "insertSpace", true) });
            all
        }
        3 => {
            let tool = |id: &str, icon: &str, kind: Kind| Tool { on: a.kit.tool == kind, ..base(id, icon, true) };
            let pen = a.kit.pen.map(|i| &PENS[i]);
            let icon = if a.kit.highlighter { "inkHighlighter" } else { "inkPen" };
            let color = pen.map_or(a.kit.color.as_str(), |p| p.color);
            let all = vec![
                tool("tool:type", "type", Kind::Type),
                tool("tool:lasso", "lasso", Kind::Lasso),
                tool("tool:space", "insertSpace", Kind::Space),
                tool("tool:eraser", "eraser", Kind::Eraser),
                line(),
                Tool { on: a.kit.tool == Kind::Pen, icon: art::pen(icon, color, a.dark, false), ..menu("pens", "type", "Pens", true) },
                menu("penSettings", "palette", "", true),
                line(),
                Tool { on: a.kit.tool == Kind::Shape, ..menu("shapes", "rect", "Shapes", true) },
                Tool { on: a.kit.to_shape, ..base("to-shape", "inkToShape", true) },
                line(),
                base("delete-ink", "trash", a.selected),
            ];
            all
        }
        4 => {
            let mut all = vec![menu("paper", "pageColor", "Page Color", true)];
            all.extend(off(&["ruleLines"]));
            all.push(line());
            all.extend([base("trash", "trash", true), base("history", "history", true)]);
            all.extend([base("zoom:out", "zoomOut", true), base("zoom:in", "zoomIn", true), base("zoom:100", "zoom100", true), base("zoom:fit", "pageWidth", true)]);
            all.push(line());
            all.push(menu("theme", ["monitor", "sun", "moon"][usize::from(a.theme).min(2)], "Theme", true));
            all
        }
        TABLE => {
            let (lines, header) = a.table.unwrap_or((true, false));
            let t = |id: &str, icon: &str| base(id, icon, true);
            vec![
                menu("tableDelete", "trash", "Delete", true),
                line(),
                t("table:above", "rowAbove"),
                t("table:below", "rowBelow"),
                t("table:left", "colLeft"),
                t("table:right", "colRight"),
                line(),
                Tool { on: !lines, ..t("table:borders", "grid") },
                Tool { on: header, ..t("table:header", "headerRow") },
                menu("tableShading", "pageColor", "Shading", true),
                menu("align", "alignLeft", "Align", true),
                line(),
                menu("tableSort", "sortAZ", "Sort", true),
                t("table:text", "tableToText"),
            ]
        }
        _ => off(&["question", "keyboard", "info"]),
    }
}

/// The rows of a menu, and its colors.
pub fn items(id: &str, a: &About) -> (Vec<Item>, Vec<Color>) {
    let row = |id: &str, label: &str, icon: &str, can: bool| Item {
        id: id.into(),
        label: label.into(),
        icon: if icon.is_empty() { Image::default() } else { art::command(icon, a.dark, !can) },
        can,
        ..Default::default()
    };
    let check = |id: String, label: &str, icon: &str, checked: bool| Item { checked, ..row(&id, label, icon, true) };
    let line = || Item { kind: 1, ..Default::default() };
    let head = |label: &str| Item { kind: 2, label: label.into(), ..Default::default() };
    let themes = || {
        [("Use System Setting", "monitor"), ("Light", "sun"), ("Dark", "moon")].into_iter().enumerate().map(|(i, (label, icon))| check(format!("theme:{i}"), label, icon, usize::from(a.theme) == i)).collect::<Vec<_>>()
    };
    let text = a.now.is_some();
    let list = match id {
        "more" | "file" => {
            let mut all = Vec::new();
            if a.screen == 2 {
                all.extend([row("undo", "Undo", "undo", a.undo.0), row("redo", "Redo", "redo", a.undo.1), line()]);
            }
            all.extend([row("new-page", "New Page", "newPage", a.screen > 0 && a.open_section), row("new-subpage", "New Subpage", "subpage", a.screen == 2), row("new-section", "New Section", "newSection", true), row("new-group", "New Section Group", "sectionGroup", true), row("new-notebook", "New Notebook", "notebook", true), line()]);
            all.push(match a.screen {
                0 => row("rename", "Rename Notebook", "penLine", true),
                _ => row("rename", "Rename Section", "penLine", a.screen == 1),
            });
            all.push(row("copy-page", "Copy Page as Text", "copy", a.screen == 2));
            all.extend([row("import", "Import...", "upload", false), row("export", "Export", "download", false), row("save", "Save Now", "sync", true), line(), row("trash", "Deleted Notes", "trash", true), row("lock-all", "Lock All Protected Sections", "lock", true), line(), head("Theme")]);
            all.extend(themes());
            all
        }
        "pens" => PENS
            .iter()
            .enumerate()
            .map(|(i, p)| Item { icon: art::pen(if p.highlighter { "inkHighlighter" } else { "inkPen" }, p.color, a.dark, false), ..check(format!("pen:{i}"), p.label, "", a.kit.pen == Some(i)) })
            .collect(),
        "shapes" => SHAPES.iter().map(|(name, label)| row(&format!("shape:{name}"), label, name, true)).collect(),
        "penSettings" => {
            let mut all = vec![line(), head("Thickness")];
            all.extend(ink::WIDTHS.iter().map(|w| check(format!("pen-width:{w}"), &format!("{w} pt"), "", a.kit.width == *w)));
            all.extend([line(), check("pen-kind".into(), "Highlighter", "", a.kit.highlighter)]);
            return (all, ink::COLORS.iter().map(|c| art::color(c)).collect());
        }
        "share" => vec![row("copy-page", "Copy Page as Text", "copy", true), row("mail", "Email Page", "mail", false)],
        "theme" => themes(),
        "sizes" => SIZES.iter().map(|n| check(format!("size:{n}"), &n.to_string(), "", a.now.is_some_and(|now| now.points == *n))).collect(),
        "align" => [("left", "Align Left", "alignLeft"), ("center", "Center", "alignCenter"), ("right", "Align Right", "alignRight")]
            .into_iter()
            .enumerate()
            .map(|(i, (to, label, icon))| check(format!("align:{to}"), label, icon, a.now.is_some_and(|n| n.align as usize == i)))
            .collect(),
        "styles" => STYLES.iter().map(|(kind, label)| row(&format!("block:{kind}"), label, "", text)).collect(),
        "tags" => {
            let mut all: Vec<Item> = NOTE_TAGS.iter().map(|t| check(format!("tag:{}", t.id), t.label, &format!("tag:{}", t.id), a.now.is_some_and(|n| n.tags.iter().any(|on| on == t.id)))).collect();
            all.extend([line(), row("no-tags", "Remove Tag", "x", text)]);
            all
        }
        "markers" => return (vec![line(), row("no-mark", "No Color", "x", text)], colors::MARKERS.iter().map(|c| art::color(c)).collect()),
        "letters" => return (vec![line(), row("no-ink", "Automatic", "fontColor", text)], colors::LETTERS.iter().map(|c| art::color(c)).collect()),
        "paper" => return (vec![line(), check("no-paper".into(), "No Color", "", a.paper.is_none())], colors::PAPERS.iter().map(|c| art::color(if a.dark { c.dark } else { c.light })).collect()),
        "table" => return (vec![line(), head("Touch the last cell of the table")], vec![art::color(if a.dark { "#3a3a3a" } else { "#f9f9f9" }); PICKER.0 * PICKER.1]),
        "tableShading" => return (vec![line(), row("table:shade", "No Color", "x", true)], colors::MARKERS.iter().chain(&SHADES).map(|c| art::color(c)).collect()),
        "tableDelete" => vec![row("table:delete", "Delete Table", "", true), row("table:columns", "Delete Column", "", true), row("table:rows", "Delete Row", "", true)],
        "tableSort" => vec![row("table:sort:up", "Sort Ascending", "", true), row("table:sort:down", "Sort Descending", "", true)],
        "sort" => {
            let kinds = [(Sort::Manual, "None (your order)"), (Sort::Created, "Date created"), (Sort::Modified, "Date modified"), (Sort::Name, "Alphabetical")];
            std::iter::once(head("Sort pages by")).chain(kinds.into_iter().enumerate().map(|(i, (sort, label))| check(format!("sort:{i}"), label, "", a.sort == sort))).collect()
        }
        _ => Vec::new(),
    };
    (list, Vec::new())
}
