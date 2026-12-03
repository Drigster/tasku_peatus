use regex::Regex;
use std::sync::LazyLock;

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
        .map(|c| c.get(2).unwrap().as_str().to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse_csv_line;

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
    fn commas_inside_a_semicolon_line_stay_in_the_field() {
        let parts = parse_csv_line("a;10001-1,10002-1;b", ';');
        assert_eq!(&parts[..3], ["a", "10001-1,10002-1", "b"]);
    }

    #[test]
    fn other_delimiters_work() {
        let parts = parse_csv_line("a|b", '|');
        assert_eq!(&parts[..2], ["a", "b"]);
    }
}
