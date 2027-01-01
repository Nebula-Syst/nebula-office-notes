//! The icons of Nebula Office Notes, as SVG in the colors of the theme.

use crate::icons_data::{DARK, GLASS, LIGHT, LINE};

pub const LOGO: &str = include_str!("logo.svg");

fn find(table: &'static [(&str, &str)], name: &str) -> Option<&'static str> {
    table.binary_search_by(|(k, _)| (*k).cmp(name)).ok().map(|i| table[i].1)
}

/// A one-color icon, for arrows and navigation. `color` is `#rrggbb`.
pub fn line(name: &str, size: f32, stroke: f32, color: &str) -> Option<String> {
    let body = find(LINE, name)?.replace("currentColor", color);
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{size}\" height=\"{size}\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{stroke}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{body}</svg>"
    ))
}

/// A command's icon in its own colors, or its one-color one. `under` is the
/// color of what it lies on, and `pen` that of a pen's ink.
pub fn command(name: &str, size: f32, dark: bool, faded: bool, under: &str, pen: &str) -> Option<String> {
    let Some(body) = find(GLASS, name) else {
        let color = match (dark, faded) {
            (false, false) => "#4c4c4c",
            (false, true) => "#a6a6a6",
            (true, false) => "#c8c8c8",
            (true, true) => "#6b6b6b",
        };
        return line(name, size, 1.75, color);
    };
    let c = |name: &str| find(if dark { DARK } else { LIGHT }, name).unwrap_or("#808080");
    // Lines keep their width at any size.
    let unit = 20.0 / size;
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{size}\" height=\"{size}\" viewBox=\"0 0 20 20\"><defs>");
    for id in ["paper", "blue", "green", "red", "yellow", "amber", "purple"] {
        let stops = |out: &mut String, id: String, stops: &[(&str, &str)]| {
            out.push_str(&format!("<linearGradient id=\"{id}\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">"));
            stops.iter().for_each(|(at, color)| out.push_str(&format!("<stop offset=\"{at}\" stop-color=\"{color}\"/>")));
            out.push_str("</linearGradient>");
        };
        if id == "paper" {
            stops(&mut out, id.into(), &[("0.25", c("paper-top")), ("1", c("paper"))]);
            continue;
        }
        let tone = |kind: &str| c(&format!("{id}-{kind}"));
        stops(&mut out, format!("{id}-soft"), &[("0", c("glass-rim")), ("0.3", tone("soft-top")), ("1", tone("soft"))]);
        stops(&mut out, format!("{id}-solid"), &[("0", tone("top")), ("1", tone("deep"))]);
    }
    let fade = if faded { " opacity=\"0.4\"" } else { "" };
    out.push_str(&format!("</defs><g stroke-linecap=\"round\" stroke-linejoin=\"round\"{fade}>"));
    let mut rest = body;
    while let Some(at) = rest.find("class=\"") {
        out.push_str(&rest[..at]);
        rest = &rest[at + 7..];
        let end = rest.find('"').unwrap_or(rest.len());
        out.push_str(&paint(&rest[..end], unit, under, pen, c));
        rest = rest.get(end + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    out.push_str("</g></svg>");
    Some(out)
}

/// What a class of the original's icons.css paints with.
fn paint<'a>(classes: &str, unit: f32, under: &'a str, pen: &'a str, c: impl Fn(&str) -> &'a str) -> String {
    let mut words = classes.split(' ');
    let first = words.next().unwrap_or_default();
    let (mut fill, mut stroke, mut width) = ("none".to_owned(), "none", 0.9);
    let mut more = String::new();
    match first {
        "o" => stroke = c("ink"),
        "of" => (fill, stroke, width) = ("url(#paper)".into(), c("line"), 0.75),
        "s" | "tx" => fill = c("ink").into(),
        "w" => stroke = c("paper-top"),
        "txb" => fill = "url(#blue-solid)".into(),
        "txb2" => fill = c("blue").into(),
        "txw" => fill = "#fff".into(),
        "knock" => fill = under.into(),
        "wh" => stroke = "#fff",
        "glint" => {
            fill = "#fff".into();
            more.push_str(" opacity=\"0.85\"");
        }
        "halo" => (stroke, width) = (under, 3.0),
        "ink" => fill = pen.into(),
        "inkf" => (fill, stroke) = (pen.into(), c("ink")),
        _ => {
            let (accent, kind) = first.split_at(first.len().min(1));
            let name = match accent {
                "g" => "green",
                "r" => "red",
                "y" => "yellow",
                "n" => "amber",
                "p" => "purple",
                _ => "blue",
            };
            match kind {
                "f" => (fill, stroke, width) = (format!("url(#{name}-soft)"), c(if name == "yellow" { "amber" } else { name }), 0.75),
                "s" => fill = format!("url(#{name}-solid)"),
                "w" => fill = format!("url(#{name}-soft)"),
                _ => (stroke, width) = (c(name), if name == "yellow" { 2.5 } else { 0.9 }),
            }
        }
    }
    for word in words {
        match word {
            "thick" => width = 1.3,
            "grip" => width = 1.9,
            "dash" => more.push_str(&format!(" stroke-dasharray=\"{0} {0}\" stroke-linecap=\"butt\"", 1.5 * unit)),
            "ln" => more.push_str(" opacity=\"0.35\""),
            "glassy" => more.push_str(" fill-opacity=\"0.78\""),
            _ => {}
        }
    }
    format!("fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{}\"{more}", width * unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_every_icon() {
        for (name, _) in GLASS {
            let svg = command(name, 16.0, false, true, "#fff", "#000").unwrap();
            assert!(!svg.contains("class=") && !svg.contains("currentColor"), "{name}");
        }
        for (name, _) in LINE {
            assert!(!line(name, 16.0, 1.75, "#123456").unwrap().contains("currentColor"), "{name}");
        }
        assert!(line("no", 16.0, 1.0, "#000").is_none());
    }
}
