//! A table of a note: its cells can be written in, and its rows and columns
//! added, moved and taken out. The tags around them stay as written.

use std::cmp::Ordering;

use crate::look::{Align, Look, BODY};
use crate::parts::{css, fold, pieces, plain};
use crate::rich::{attr, name, with_css, Rich, Token};

pub struct Grid {
    open: String,
    rows: Vec<Row>,
    /// What closes it.
    end: String,
}

struct Row {
    /// What is written between the row before and this one, such as `<tbody>`.
    before: String,
    open: String,
    cells: Vec<Cell>,
}

pub enum Cell {
    Text(Rich),
    /// Something this app only shows, as written.
    Still(String),
}

/// A cell by its row and its column.
pub type At = (usize, usize);

impl Cell {
    fn new(html: &str) -> Self {
        Rich::parse(html).map_or_else(|| Self::Still(html.into()), Self::Text)
    }

    fn empty(tag: &str) -> Self {
        Self::new(&format!("<{tag}><br></{tag}>"))
    }

    pub fn html(&self) -> String {
        match self {
            Self::Text(rich) => rich.html(),
            Self::Still(html) => html.clone(),
        }
    }

    pub fn text(&self) -> String {
        plain(&self.html())
    }

    /// Its tag, as written.
    fn tag(&self) -> &str {
        match self {
            Self::Text(rich) => rich.cell().unwrap_or("<td>"),
            Self::Still(html) => pieces(html).first().map_or("<td>", |p| p.1),
        }
    }

    fn set_tag(&mut self, tag: &str) {
        match self {
            Self::Text(rich) => rich.set_cell(tag),
            Self::Still(html) => {
                let old = pieces(html).first().map_or(0, |p| p.1.len());
                let inside = html[old..].rfind("</").map_or("", |end| &html[old..old + end]);
                *html = format!("{tag}{inside}</{}>", name(tag));
            }
        }
    }

    pub fn shade(&self) -> Option<String> {
        css(self.tag(), "background-color")
    }

    pub fn is_header(&self) -> bool {
        name(self.tag()) == "th"
    }

    pub fn align(&self) -> Align {
        match self {
            Self::Text(rich) => Look::of(&rich.paras[0], BODY).align,
            Self::Still(_) => Align::Left,
        }
    }
}

impl Grid {
    /// The HTML of an empty table, and the line under it to go on writing.
    pub fn new(rows: usize, columns: usize) -> String {
        let row = format!("<tr>{}</tr>", "<td><br></td>".repeat(columns));
        format!("<table><tbody>{}</tbody></table>", row.repeat(rows))
    }

    pub fn parse(html: &str) -> Option<Self> {
        // Cells that take the place of others are only shown.
        if !html.starts_with("<table") || html.contains("colspan") || html.contains("rowspan") {
            return None;
        }
        let mut all = pieces(html).into_iter();
        let open = all.next()?.1.to_owned();
        let mut rows: Vec<Row> = Vec::new();
        let (mut before, mut cell) = (String::new(), String::new());
        // Tables inside a cell have cells too.
        let (mut depth, mut in_row) = (0, false);
        for (token, raw) in all {
            let edge = match token {
                Token::Open("td" | "th", _) => 1,
                Token::Close("td" | "th") => -1,
                _ => 0,
            };
            if depth > 0 || edge > 0 {
                cell.push_str(raw);
                depth += edge;
                if depth == 0 {
                    rows.last_mut().filter(|_| in_row)?.cells.push(Cell::new(&std::mem::take(&mut cell)));
                }
                continue;
            }
            match token {
                Token::Open("tr", _) => {
                    rows.push(Row { before: std::mem::take(&mut before), open: raw.into(), cells: Vec::new() });
                    in_row = true;
                }
                Token::Close("tr") => in_row = false,
                _ if in_row => {}
                _ => before.push_str(raw),
            }
        }
        (rows.iter().any(|r| !r.cells.is_empty()) && depth == 0).then_some(Self { open, rows, end: before })
    }

    pub fn html(&self) -> String {
        let mut out = self.open.clone();
        for row in &self.rows {
            out.push_str(&row.before);
            out.push_str(&row.open);
            row.cells.iter().for_each(|c| out.push_str(&c.html()));
            out.push_str("</tr>");
        }
        out + &self.end
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[Cell]> {
        self.rows.iter().map(|r| &r.cells[..])
    }

    /// Takes the cells out, to be drawn by others. `html_of` puts them back.
    pub fn take(&mut self) -> Vec<Vec<Cell>> {
        self.rows.iter_mut().map(|r| std::mem::take(&mut r.cells)).collect()
    }

    /// Its HTML with these in place of its cells.
    pub fn html_of(&self, cells: &[Vec<String>]) -> String {
        let rows = self.rows.iter().zip(cells).map(|(row, cells)| format!("{}{}{}</tr>", row.before, row.open, cells.concat()));
        format!("{}{}{}", self.open, rows.collect::<String>(), self.end)
    }

    pub fn cell(&mut self, (row, column): At) -> Option<&mut Cell> {
        self.rows.get_mut(row)?.cells.get_mut(column)
    }

    /// The nearest cell there is.
    pub fn near(&self, (row, column): At) -> At {
        let row = row.min(self.rows.len() - 1);
        (row, column.min(self.rows[row].cells.len().saturating_sub(1)))
    }

    pub fn insert_row(&mut self, at: usize) {
        let like = &mut self.rows[at.saturating_sub(1)..];
        let count = like[0].cells.len();
        let before = if at == 0 { std::mem::take(&mut like[0].before) } else { String::new() };
        self.rows.insert(at, Row { before, open: "<tr>".into(), cells: (0..count).map(|_| Cell::empty("td")).collect() });
    }

    pub fn insert_column(&mut self, at: usize) {
        for row in &mut self.rows {
            let at = at.min(row.cells.len());
            let header = row.cells.get(at.saturating_sub(1)).is_some_and(Cell::is_header);
            row.cells.insert(at, Cell::empty(if header { "th" } else { "td" }));
        }
    }

    /// False when nothing is left of the table.
    pub fn delete_rows(&mut self, from: usize, to: usize) -> bool {
        let mut gone: String = self.rows.drain(from..=to.min(self.rows.len() - 1)).map(|r| r.before).collect();
        match self.rows.get_mut(from) {
            Some(next) => next.before.insert_str(0, &gone),
            None => {
                gone.push_str(&self.end);
                self.end = gone;
            }
        }
        !self.rows.is_empty()
    }

    /// False when nothing is left of the table.
    pub fn delete_columns(&mut self, from: usize, to: usize) -> bool {
        for row in &mut self.rows {
            let end = (to + 1).min(row.cells.len());
            row.cells.drain(from.min(end)..end);
        }
        self.rows.iter().any(|r| !r.cells.is_empty())
    }

    pub fn borders_hidden(&self) -> bool {
        attr(&self.open, "class").is_some_and(|c| c.split(' ').any(|c| c == "nt-noborders"))
    }

    pub fn toggle_borders(&mut self) {
        let old = attr(&self.open, "class");
        let mut classes: Vec<&str> = old.iter().flat_map(|c| c.split(' ')).filter(|c| !c.is_empty() && *c != "nt-noborders").collect();
        if !self.borders_hidden() {
            classes.push("nt-noborders");
        }
        let bare = old.as_ref().map_or_else(|| self.open.clone(), |old| self.open.replacen(&format!(" class=\"{old}\""), "", 1));
        self.open = if classes.is_empty() { bare } else { bare.replacen("<table", &format!("<table class=\"{}\"", classes.join(" ")), 1) };
    }

    pub fn has_header(&self) -> bool {
        self.rows[0].cells.first().is_some_and(Cell::is_header)
    }

    pub fn toggle_header(&mut self) {
        let to = if self.has_header() { "td" } else { "th" };
        for cell in &mut self.rows[0].cells {
            let tag = format!("<{to}{}", &cell.tag()[3..]);
            cell.set_tag(&tag);
        }
    }

    fn each(&mut self, (from, to): (At, At), mut change: impl FnMut(&mut Cell)) {
        for row in self.rows.iter_mut().take(to.0 + 1).skip(from.0) {
            row.cells.iter_mut().take(to.1 + 1).skip(from.1).for_each(&mut change);
        }
    }

    pub fn set_shade(&mut self, cells: (At, At), color: Option<&str>) {
        self.each(cells, |cell| cell.set_tag(&with_css(cell.tag(), "background-color", color)));
    }

    pub fn set_align(&mut self, cells: (At, At), to: &str) {
        self.each(cells, |cell| cell.set_tag(&with_css(cell.tag(), "text-align", Some(to))));
    }

    pub fn clear(&mut self, cells: (At, At)) {
        self.each(cells, |cell| {
            let tag = cell.tag().to_owned();
            *cell = Cell::empty("td");
            cell.set_tag(&tag);
        });
    }

    /// Sorts the rows under the header by what a column says.
    pub fn sort(&mut self, column: usize, descending: bool) {
        let first = usize::from(self.has_header());
        let mut rows: Vec<(String, String, Vec<Cell>)> = self.rows[first..]
            .iter_mut()
            .map(|r| (r.cells.get(column).map(|c| fold(&c.text())).unwrap_or_default(), std::mem::take(&mut r.open), std::mem::take(&mut r.cells)))
            .collect();
        rows.sort_by(|a, b| {
            let order = natural(&a.0, &b.0);
            if descending { order.reverse() } else { order }
        });
        for (row, (_, open, cells)) in self.rows[first..].iter_mut().zip(rows) {
            (row.open, row.cells) = (open, cells);
        }
    }

    /// A paragraph for each row.
    pub fn to_text(&self) -> String {
        let cell = |cell: &Cell| match cell {
            // Lists and paragraphs of its own are left as plain text.
            Cell::Text(rich) if rich.paras.iter().all(|p| p.blocks.len() == 1) => {
                let html = rich.html();
                let inside = &html[cell.tag().len()..html.len() - "</td>".len()];
                inside.strip_suffix("<br>").unwrap_or(inside).to_owned()
            }
            _ => cell.text().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', " "),
        };
        let row = |row: &Row| {
            let text = row.cells.iter().map(cell).collect::<Vec<_>>().join("\t");
            format!("<p>{}</p>", if text.is_empty() { "<br>" } else { &text })
        };
        self.rows.iter().map(row).collect()
    }
}

/// By letters, with the numbers in them by what they are worth.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.trim(), b.trim());
    loop {
        let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
        let (m, n) = (digits(a), digits(b));
        let order = if m > 0 && n > 0 {
            let (x, y) = (a[..m].trim_start_matches('0'), b[..n].trim_start_matches('0'));
            (a, b) = (&a[m..], &b[n..]);
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            let (mut x, mut y) = (a.chars(), b.chars());
            let order = x.next().cmp(&y.next());
            if a.is_empty() || b.is_empty() {
                return order;
            }
            (a, b) = (x.as_str(), y.as_str());
            order
        };
        if order.is_ne() {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEB: &str = "<table class=\"x\"><colgroup><col></colgroup><thead><tr><th>N</th><th>€</th></tr></thead><tbody><tr id=\"a\"><td>b</td><td>10 €</td></tr><tr><td>á</td><td><pre>9 €</pre></td></tr></tbody></table>";

    fn grid(html: &str) -> Grid {
        Grid::parse(html).expect("a table")
    }

    #[test]
    fn keeps_what_it_reads() {
        for html in [WEB, &Grid::new(2, 3), "<table><tbody><tr><td>a<table><tbody><tr><td>b</td></tr></tbody></table></td></tr></tbody></table>"] {
            assert_eq!(grid(html).html(), html);
            let mut taken = grid(html);
            let cells: Vec<Vec<String>> = taken.take().iter().map(|r| r.iter().map(Cell::html).collect()).collect();
            assert_eq!(taken.html_of(&cells), html);
        }
        for html in ["<p>a</p>", "<table></table>", "<table><tbody><tr><td colspan=\"2\">a</td></tr></tbody></table>", "<table><tbody><tr><td>a"] {
            assert!(Grid::parse(html).is_none(), "{html}");
        }
    }

    #[test]
    fn rows_and_columns_come_and_go() {
        let mut g = grid("<table><tbody><tr><td>a</td></tr></tbody></table>");
        g.insert_row(0);
        g.insert_column(1);
        g.insert_row(2);
        let empty = "<tr><td><br></td><td><br></td></tr>";
        assert_eq!(g.html(), format!("<table><tbody>{empty}<tr><td>a</td><td><br></td></tr>{empty}</tbody></table>"));
        assert!(g.delete_rows(0, 0) && g.delete_rows(1, 1) && g.delete_columns(1, 1));
        assert_eq!(g.html(), "<table><tbody><tr><td>a</td></tr></tbody></table>");
        assert!(!g.delete_columns(0, 0));
        // Its body stays where it was when the row that opens it goes.
        let mut g = grid(WEB);
        assert!(g.delete_rows(1, 1));
        assert!(g.html().contains("</thead><tbody><tr><td>á"));
        assert_eq!(g.near((9, 9)), (1, 1));
        assert!(!g.delete_rows(0, 5));
    }

    #[test]
    fn changes_how_cells_look() {
        let mut g = grid(WEB);
        g.toggle_borders();
        assert!(g.borders_hidden() && g.html().starts_with("<table class=\"x nt-noborders\">"));
        g.toggle_borders();
        assert_eq!(g.html(), WEB);
        g.toggle_header();
        assert!(!g.has_header());
        g.toggle_header();
        assert_eq!(g.html(), WEB);
        g.set_shade(((1, 0), (2, 1)), Some("#ffffff"));
        g.set_align(((2, 1), (2, 1)), "right");
        assert!(g.html().contains("<td style=\"background-color: #ffffff; text-align: right\"><pre>9 €</pre></td>"));
        assert_eq!(g.rows().nth(1).unwrap()[0].shade().as_deref(), Some("#ffffff"));
        g.set_shade(((0, 0), (9, 9)), None);
        g.clear(((2, 1), (2, 1)));
        assert!(g.html().ends_with("<td style=\"text-align: right\"><br></td></tr></tbody></table>"));
    }

    #[test]
    fn sorts_under_its_header() {
        let first = |g: &Grid| g.rows().map(|r| r[0].text()).collect::<String>();
        let mut g = grid(WEB);
        g.sort(0, false);
        assert_eq!(first(&g), "Náb");
        g.sort(0, true);
        assert_eq!(first(&g), "Nbá");
        g.sort(1, false);
        assert_eq!(first(&g), "Náb");
        assert!(natural("a2", "a10").is_lt() && natural("a", "ab").is_lt() && natural("", "").is_eq() && natural("01", "1").is_eq());
    }

    #[test]
    fn becomes_text() {
        let g = grid("<table><tbody><tr><td><b>a</b></td><td><ul><li>x &amp;</li><li>y</li></ul></td></tr><tr><td><br></td></tr></tbody></table>");
        assert_eq!(g.to_text(), "<p><b>a</b>\tx &amp; y</p><p><br></p>");
    }
}
