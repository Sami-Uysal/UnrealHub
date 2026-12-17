use crate::i18n::I18n;
use chrono::{DateTime, Datelike, Local};

pub fn size(bytes: u64, text: &I18n) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    let number = if value >= 100.0 || unit == "B" {
        format!("{value:.0}")
    } else {
        format!("{value:.1}").replace('.', text.t("format.decimal"))
    };
    format!("{number} {unit}")
}

pub fn date(milliseconds: f64, text: &I18n) -> String {
    let local = |time: i64| DateTime::from_timestamp_millis(time).map(DateTime::<Local>::from);
    match local(milliseconds as i64) {
        Some(time) => date_at(time, Local::now(), text),
        None => String::new(),
    }
}

fn date_at(time: DateTime<Local>, now: DateTime<Local>, text: &I18n) -> String {
    let (day, today) = (time.date_naive(), now.date_naive());
    if day == today {
        return text.tf("format.today", &[("time", &time.format("%H:%M"))]);
    }
    if Some(day) == today.pred_opt() {
        return text.t("format.yesterday").to_string();
    }
    written(time, day.year() != today.year(), text)
}

pub fn moment(milliseconds: f64, text: &I18n) -> String {
    let time = DateTime::from_timestamp_millis(milliseconds as i64).map(DateTime::<Local>::from);
    time.map_or_else(String::new, |time| {
        format!("{} {}", written(time, true, text), time.format("%H:%M"))
    })
}

fn written(day: DateTime<Local>, year: bool, text: &I18n) -> String {
    let key = if year { "format.dayYear" } else { "format.day" };
    let month = format!("format.month{}", day.month());
    let mut values: Vec<(&str, &dyn std::fmt::Display)> = Vec::new();
    let (number, month, year) = (day.day(), text.t(&month), day.year());
    values.push(("day", &number));
    values.push(("month", &month));
    if key == "format.dayYear" {
        values.push(("year", &year));
    }
    text.tf(key, &values)
}

pub fn clock(milliseconds: f64) -> String {
    DateTime::from_timestamp_millis(milliseconds as i64)
        .map(|time| DateTime::<Local>::from(time).format("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn searchable(text: &str) -> String {
    text.to_lowercase().replace('ı', "i").replace('\u{307}', "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn writes_sizes_and_dates_in_each_language() {
        let (en, tr, zh) = (I18n::new("en"), I18n::new("tr"), I18n::new("zh-CN"));
        assert_eq!(size(0, &en), "0 B");
        assert_eq!(size(9_234_179_687, &en), "8.6 GB");
        assert_eq!(size(9_234_179_687, &tr), "8,6 GB");
        assert_eq!(size(214 << 30, &tr), "214 GB");
        let at = |year, month, day| {
            Local
                .with_ymd_and_hms(year, month, day, 14, 20, 0)
                .earliest()
                .unwrap()
        };
        let now = at(2026, 12, 17);
        assert_eq!(date_at(now, now, &tr), "Bugün 14:20");
        assert_eq!(date_at(at(2026, 12, 16), now, &tr), "Dün");
        assert_eq!(date_at(at(2026, 12, 9), now, &tr), "9 Aralık");
        assert_eq!(date_at(at(2026, 12, 9), now, &en), "Dec 9");
        assert_eq!(date_at(at(2025, 2, 9), now, &en), "Feb 9, 2025");
        assert_eq!(date_at(at(2025, 2, 9), now, &zh), "2025年2月9日");
        for text in [&en, &tr, &zh] {
            for month in 1..=12 {
                let key = format!("format.month{month}");
                assert_ne!(text.t(&key), key);
            }
        }
    }

    #[test]
    fn search_ignores_turkish_dots_and_case() {
        assert_eq!(searchable("IŞIK"), searchable("ışik"));
        assert_eq!(searchable("İstanbul"), "istanbul");
    }
}
