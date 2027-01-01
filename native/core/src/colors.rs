//! The colors of Nebula Office Notes.

/// A color by name, for light and dark.
pub struct Named {
    pub id: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
}

const fn named(id: &'static str, light: &'static str, dark: &'static str) -> Named {
    Named { id, light, dark }
}

/// Sections and notebooks.
pub const SECTIONS: [Named; 16] = [
    named("blue", "#3a7bd5", "#6ea4ef"),
    named("yellow", "#f5b335", "#f7c55e"),
    named("green", "#1e9a50", "#4cc27c"),
    named("red", "#d9483b", "#ef7a6f"),
    named("purple", "#8a4fc7", "#b88ae6"),
    named("cyan", "#1aa3b8", "#4fcbdc"),
    named("orange", "#ec7a2c", "#f39d5f"),
    named("magenta", "#c43e8e", "#e57ab9"),
    named("mist", "#8aa7d6", "#a6bde3"),
    named("lavender", "#ae9ad6", "#c4b5e3"),
    named("tan", "#c6a37a", "#d8bc9b"),
    named("lime", "#a6c43a", "#c1db66"),
    named("apple", "#68b354", "#8ccc7c"),
    named("teal", "#2a8a8a", "#5cb5b5"),
    named("chalk", "#d98b84", "#e6aaa5"),
    named("silver", "#9aa0a6", "#b6bbc0"),
];

/// Paper.
pub const PAPERS: [Named; 16] = [
    named("blue", "#dce9f8", "#1d2a3a"),
    named("yellow", "#fff6cc", "#3a3420"),
    named("green", "#e0f2e0", "#1f3324"),
    named("red", "#fbe0dd", "#3d2422"),
    named("purple", "#ece2f6", "#2f2540"),
    named("cyan", "#d9f2f5", "#1b3438"),
    named("orange", "#fde7d6", "#3d2b1c"),
    named("magenta", "#f8def0", "#3b2133"),
    named("mist", "#e8eef8", "#252c38"),
    named("lavender", "#f0ecf8", "#2c2938"),
    named("tan", "#f5ece0", "#352e25"),
    named("lime", "#f0f6d8", "#2d3320"),
    named("apple", "#e4f3df", "#24321f"),
    named("teal", "#dbeeee", "#1e3232"),
    named("chalk", "#f8e9e8", "#352727"),
    named("silver", "#eeeff0", "#2a2b2d"),
];

/// Letters.
pub const LETTERS: [&str; 18] = [
    "#000000", "#434343", "#666666", "#999999", "#c0c0c0", "#ffffff",
    "#c00000", "#e8590c", "#f2c200", "#2b8a3e", "#0b7285", "#1c5fd4",
    "#7e2fa8", "#c2255c", "#8b5a2b", "#5c940d", "#1864ab", "#5f3dc4",
];

/// Behind letters.
pub const MARKERS: [&str; 12] = [
    "#fff176", "#a5f3a1", "#81e6f8", "#f9a8d4", "#93c5fd", "#fdba74",
    "#c4b5fd", "#d1d5db", "#fde047", "#86efac", "#fca5a5", "#e5e7eb",
];

fn pick(list: &'static [Named], id: &str, dark: bool) -> Option<&'static str> {
    list.iter().find(|c| c.id == id).map(|c| if dark { c.dark } else { c.light })
}

/// What the color of a section is called.
pub fn label(id: &str) -> &'static str {
    const NAMES: [&str; 16] = ["Blue", "Yellow", "Green", "Red", "Purple", "Cyan", "Orange", "Magenta", "Blue Mist", "Lavender", "Tan", "Lemon Lime", "Apple", "Teal", "Red Chalk", "Silver"];
    SECTIONS.iter().position(|c| c.id == id).map_or("", |i| NAMES[i])
}

pub fn section(id: &str, dark: bool) -> &'static str {
    pick(&SECTIONS, id, dark).unwrap_or(if dark { "#4f4f4f" } else { "#c8c8c8" })
}

pub fn paper(id: &str, dark: bool) -> Option<&'static str> {
    pick(&PAPERS, id, dark)
}

/// The least used of the first colors.
pub fn next<'a>(used: impl Iterator<Item = &'a str>) -> &'static str {
    let used: Vec<&str> = used.collect();
    SECTIONS[..8].iter().min_by_key(|c| used.iter().filter(|u| **u == c.id).count()).map_or("blue", |c| c.id)
}
