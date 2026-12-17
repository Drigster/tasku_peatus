use chrono::{Datelike, NaiveDate, NaiveDateTime};
use regex::Regex;
use std::sync::LazyLock;

use crate::utils::language::tr;

fn csv_pattern(delimiter: char) -> String {
    format!("(?:\"([^\"]*)\"|([^\"{}]*))(?:{}|$)", delimiter, delimiter)
}

// The transit feeds only ever use these two delimiters, and `parse_csv_line` is
// called once per line of multi-MB files (and once per departure row on every
// refresh), so the pattern must not be recompiled per call.
static SEMICOLON_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(&csv_pattern(';')).unwrap());
static COMMA_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(&csv_pattern(',')).unwrap());

pub fn parse_csv_line(line: &str, delimiter: char) -> Vec<String> {
    match delimiter {
        ';' => split_with(&SEMICOLON_REGEX, line),
        ',' => split_with(&COMMA_REGEX, line),
        _ => split_with(&Regex::new(&csv_pattern(delimiter)).unwrap(), line),
    }
}

fn split_with(regex: &Regex, line: &str) -> Vec<String> {
    regex
        .captures_iter(line)
        .map(|c| {
            let field = c.get(1).or(c.get(2));
            field.map_or("", |field| field.as_str()).to_string()
        })
        .collect()
}

/// A past moment the short way, such as "Today, 08:05" or "16 Dec, 23:59".
pub fn short_date_time(moment: NaiveDateTime, today: NaiveDate) -> String {
    let time = moment.format("%H:%M").to_string();
    let month = || tr!("month", number: moment.month());
    match Precision::of(moment.date(), today) {
        Precision::Time => tr!("today-at", time: time),
        Precision::Day => tr!("day-at", day: moment.day(), month: month(), time: time),
        Precision::Year => {
            let year = moment.year().to_string();
            tr!("day-of-year", day: moment.day(), month: month(), year: year)
        }
    }
}

/// How much of a moment is worth showing.
#[derive(Debug, PartialEq)]
enum Precision {
    /// Today, so only the time.
    Time,
    /// This year: the day and the time.
    Day,
    /// The day and the year.
    Year,
}

impl Precision {
    fn of(date: NaiveDate, today: NaiveDate) -> Self {
        if date == today {
            Self::Time
        } else if date.year() == today.year() {
            Self::Day
        } else {
            Self::Year
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_the_delimiter_and_keeps_empty_fields() {
        let parts = parse_csv_line("10001-2;1002;;Viru", ';');
        assert_eq!(&parts[..4], ["10001-2", "1002", "", "Viru"]);

        let parts = parse_csv_line("bus,73,29400,29400,Pärnu mnt depoo,900,Z", ',');
        assert_eq!(
            &parts[..7],
            ["bus", "73", "29400", "29400", "Pärnu mnt depoo", "900", "Z"]
        );
    }

    #[test]
    fn quoted_fields_lose_their_quotes_and_keep_delimiters() {
        let parts = parse_csv_line("10001-2;\"Viru; keskus\";\"\";1002", ';');
        assert_eq!(&parts[..4], ["10001-2", "Viru; keskus", "", "1002"]);
    }

    #[test]
    fn commas_inside_a_semicolon_line_stay_in_the_field() {
        let parts = parse_csv_line("a;10001-1,10002-1;b", ';');
        assert_eq!(&parts[..3], ["a", "10001-1,10002-1", "b"]);
    }

    #[test]
    fn other_delimiters_work() {
        let parts = parse_csv_line("a|b", '|');
        assert_eq!(&parts[..2], ["a", "b"]);
    }

    #[test]
    fn dates_are_as_short_as_they_can_be() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let precision = |y, m, d| Precision::of(NaiveDate::from_ymd_opt(y, m, d).unwrap(), today);
        assert_eq!(precision(2026, 12, 17), Precision::Time);
        assert_eq!(precision(2026, 12, 6), Precision::Day);
        assert_eq!(precision(2025, 12, 17), Precision::Year);
    }
}
