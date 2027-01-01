//! Dates as the person's system writes them.

use chrono::{DateTime, Datelike, Local, Locale};

/// The system's language, such as `es_ES`.
fn locale() -> Locale {
    static LOCALE: std::sync::OnceLock<Locale> = std::sync::OnceLock::new();
    *LOCALE.get_or_init(|| {
        let tag = sys_locale::get_locale().unwrap_or_default().replace('-', "_");
        let language = tag.split('_').next().unwrap_or_default();
        let any = || Locale::try_from(format!("{language}_{}", language.to_uppercase()).as_str());
        Locale::try_from(tag.as_str()).or_else(|_| any()).unwrap_or(Locale::en_US)
    })
}

fn local(iso: &str) -> Option<DateTime<Local>> {
    Some(DateTime::parse_from_rfc3339(iso).ok()?.with_timezone(&Local))
}

fn long_in(date: &DateTime<Local>, locale: Locale) -> String {
    let form = match format!("{locale:?}").split('_').next() {
        Some("es" | "pt" | "ca" | "gl") => "%A, %-d de %B de %Y",
        Some("en") if locale == Locale::en_US => "%A, %B %-d, %Y",
        Some("de" | "da" | "nb" | "fi" | "cs") => "%A, %-d. %B %Y",
        _ => "%A, %-d %B %Y",
    };
    date.format_localized(form, locale).to_string()
}

fn time_in(date: &DateTime<Local>, locale: Locale) -> String {
    date.format(if locale == Locale::en_US { "%-I:%M %p" } else { "%-H:%M" }).to_string()
}

/// "viernes, 1 de enero de 2027", under a page's title.
pub fn long(iso: &str) -> String {
    local(iso).map_or_else(String::new, |d| long_in(&d, locale()))
}

/// "11:28"
pub fn time(iso: &str) -> String {
    local(iso).map_or_else(String::new, |d| time_in(&d, locale()))
}

/// "1/1/2027", to write in a note.
pub fn short(iso: &str) -> String {
    let form = if locale() == Locale::en_US { "%-m/%-d/%Y" } else { "%-d/%-m/%Y" };
    local(iso).map_or_else(String::new, |d| d.format(form).to_string())
}

/// "1/1/2027, 11:28:00", in what is exported.
pub fn stamp(iso: &str) -> String {
    let form = if locale() == Locale::en_US { "%-I:%M:%S %p" } else { "%-H:%M:%S" };
    local(iso).map_or_else(String::new, |d| format!("{}, {}", short(iso), d.format(form)))
}

/// "1 ene 2027, 11:28", when something was kept.
pub fn when(iso: &str) -> String {
    let form = if locale() == Locale::en_US { "%b %-d, %Y" } else { "%-d %b %Y" };
    local(iso).map_or_else(String::new, |d| format!("{}, {}", d.format_localized(form, locale()), time_in(&d, locale())))
}

/// For lists: the time today, a weekday this week, or else the day.
pub fn relative(iso: &str) -> String {
    let (Some(date), now) = (local(iso), Local::now()) else { return String::new() };
    let days = (now.date_naive() - date.date_naive()).num_days();
    match days {
        0 => time_in(&date, locale()),
        1 => "Yesterday".into(),
        2..=6 => date.format_localized("%A", locale()).to_string(),
        _ if date.year() == now.year() => date.format_localized("%-d %b", locale()).to_string(),
        _ => date.format_localized("%-d %b %Y", locale()).to_string(),
    }
}

/// The heading of the recent notes a page goes under.
pub fn group(iso: &str) -> &'static str {
    let Some(date) = local(iso) else { return "Older" };
    match (Local::now().date_naive() - date.date_naive()).num_days() {
        ..=0 => "Today",
        1..=6 => "This Week",
        7..=30 => "This Month",
        _ => "Older",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_dates_like_the_system() {
        let date = local("2027-01-01T12:28:00.000Z").unwrap();
        assert_eq!(long_in(&date, Locale::es_ES), "viernes, 1 de enero de 2027");
        assert_eq!(long_in(&date, Locale::en_US), "Friday, January 1, 2027");
        assert!(time_in(&date, Locale::es_ES).ends_with(":28"));
        assert_eq!(long("no"), "");
    }
}
