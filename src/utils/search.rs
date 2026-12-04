//! Stop search: case- and accent-insensitive, matching names, stop ids and
//! SIRI ids, and forgiving typos in names.
//!
//! Results are ranked by how they match: the start of a word in the name or
//! the start of an id first, then anywhere in the name or an id, then names
//! within a few typos, fewest first. Alphabetical within each.

use crate::utils::transit::db::SearchStop;

/// Results shown at most.
pub const MAX_RESULTS: usize = 50;

/// The searchable stops, with their names folded once.
#[derive(Debug, PartialEq)]
pub struct SearchIndex {
    pub stops: Vec<SearchStop>,
    folded: Vec<Vec<char>>,
}

impl SearchIndex {
    pub fn new(stops: Vec<SearchStop>) -> Self {
        let folded = stops
            .iter()
            .map(|stop| fold(&stop.name).chars().collect())
            .collect();
        Self { stops, folded }
    }

    /// The stops matching `query`, best first, at most [`MAX_RESULTS`].
    pub fn search(&self, query: &str) -> Vec<&SearchStop> {
        let query: Vec<char> = fold(query.trim()).chars().collect();
        if query.is_empty() {
            return Vec::new();
        }
        let query_text: String = query.iter().collect();
        let mut found: Vec<(Match, &SearchStop)> = self
            .stops
            .iter()
            .zip(&self.folded)
            .filter_map(|(stop, name)| {
                rank(stop, name, &query, &query_text).map(|matched| (matched, stop))
            })
            .collect();
        found.sort_by(|(a, a_stop), (b, b_stop)| {
            a.cmp(b)
                .then_with(|| a_stop.name.cmp(&b_stop.name))
                .then_with(|| a_stop.stop_id.cmp(&b_stop.stop_id))
        });
        found.truncate(MAX_RESULTS);
        found.into_iter().map(|(_, stop)| stop).collect()
    }
}

/// How a stop matched; the smaller, the better.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
enum Match {
    WordStart,
    Inside,
    Typos(usize),
}

fn rank(stop: &SearchStop, name: &[char], query: &[char], query_text: &str) -> Option<Match> {
    let ids = [stop.stop_id.as_str(), stop.siri_id.as_str()];
    let starts = word_starts(name);
    if ids.iter().any(|id| id.starts_with(query_text))
        || starts.iter().any(|&start| name[start..].starts_with(query))
    {
        return Some(Match::WordStart);
    }
    if ids.iter().any(|id| id.contains(query_text)) || name.windows(query.len()).any(|w| w == query)
    {
        return Some(Match::Inside);
    }
    let allowed = allowed_typos(query.len());
    if allowed == 0 {
        return None;
    }
    // Compare against the part of the name starting at each word, a little
    // shorter or longer than the query, so a missing or extra letter counts
    // as one typo.
    let mut best = usize::MAX;
    for &start in &starts {
        let rest = &name[start..];
        let shortest = query.len().saturating_sub(allowed).max(1);
        for len in shortest..=(query.len() + allowed).min(rest.len()) {
            best = best.min(damerau_levenshtein(query, &rest[..len]));
        }
    }
    (best <= allowed).then_some(Match::Typos(best))
}

/// Typos forgiven in a query of `len` letters: none in a short one, where
/// any word would match.
fn allowed_typos(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

/// Where the words of `name` start.
fn word_starts(name: &[char]) -> Vec<usize> {
    (0..name.len())
        .filter(|&i| name[i].is_alphanumeric() && (i == 0 || !name[i - 1].is_alphanumeric()))
        .collect()
}

/// Lowercase without accents, so `Pärnu` and `parnu` compare equal.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' => 'a',
            'õ' | 'ö' | 'ò' | 'ó' | 'ô' | 'ø' => 'o',
            'ü' | 'ù' | 'ú' | 'û' | 'ū' => 'u',
            'é' | 'è' | 'ê' | 'ë' | 'ē' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ī' => 'i',
            'š' => 's',
            'ž' => 'z',
            'č' | 'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Edits between `a` and `b`: insertions, deletions, substitutions and
/// swaps of two neighbouring letters, each counting as one.
pub fn damerau_levenshtein(a: &[char], b: &[char]) -> usize {
    let width = b.len() + 1;
    let mut d = vec![0usize; (a.len() + 1) * width];
    for i in 0..=a.len() {
        d[i * width] = i;
    }
    for (j, cell) in d.iter_mut().enumerate().take(width) {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[(i - 1) * width + j] + 1)
                .min(d[i * width + j - 1] + 1)
                .min(d[(i - 1) * width + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[(i - 2) * width + j - 2] + 1);
            }
            d[i * width + j] = best;
        }
    }
    d[a.len() * width + b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{test_fixtures, utils::transit::db};

    fn index() -> SearchIndex {
        SearchIndex::new(db::search_stops(&test_fixtures::db()).unwrap())
    }

    fn found(index: &SearchIndex, query: &str) -> Vec<String> {
        index
            .search(query)
            .iter()
            .map(|stop| format!("{} {}", stop.name, stop.stop_id))
            .collect()
    }

    #[test]
    fn names_match_without_case_or_accents() {
        let index = index();
        assert_eq!(found(&index, "viru"), ["Viru 10001-1", "Viru 10001-2"]);
        assert_eq!(found(&index, "VIRU"), found(&index, "viru"));
        assert_eq!(found(&index, "parnu"), ["Pärnu mnt depoo 10012-1"]);
        assert_eq!(found(&index, "mnt"), ["Pärnu mnt depoo 10012-1"]);
    }

    #[test]
    fn a_shorter_name_comes_first_among_equal_matches() {
        assert_eq!(
            found(&index(), "ringi"),
            ["Ringi 10013-1", "Ringi lõpp 10014-1"]
        );
    }

    #[test]
    fn typos_are_forgiven_in_longer_queries() {
        let index = index();
        assert_eq!(found(&index, "kadriog"), ["Kadriorg 10011-1"]);
        assert_eq!(found(&index, "kadirorg"), ["Kadriorg 10011-1"]);
        assert_eq!(found(&index, "kaubmaja"), ["Kaubamaja 10002-1"]);
    }

    #[test]
    fn short_queries_match_exactly() {
        assert_eq!(
            found(&index(), "ka"),
            ["Kadriorg 10011-1", "Kaubamaja 10002-1"]
        );
        assert!(found(&index(), "kq").is_empty());
    }

    #[test]
    fn stops_are_found_by_stop_id_and_siri_id() {
        let index = index();
        assert_eq!(found(&index, "10011"), ["Kadriorg 10011-1"]);
        assert_eq!(found(&index, "1011"), ["Kadriorg 10011-1"]);
    }

    #[test]
    fn unserved_and_unparsable_stops_and_empty_queries_find_nothing() {
        let index = index();
        assert!(found(&index, "tuhi").is_empty());
        assert!(found(&index, "vigane").is_empty());
        assert!(found(&index, "").is_empty());
        assert!(found(&index, "   ").is_empty());
    }

    #[test]
    fn word_starts_rank_before_inside_matches_before_typos() {
        let stop = |id: &str, name: &str| SearchStop {
            stop_id: id.to_string(),
            siri_id: String::new(),
            name: name.to_string(),
            sister_id: None,
            routes: Vec::new(),
        };
        let index = SearchIndex::new(vec![
            stop("3", "Lalmaru"), // one typo of "almar" at the start
            stop("2", "Kalmaru"), // inside
            stop("1", "Almaru"),  // word start
        ]);
        let names: Vec<&str> = index
            .search("almar")
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["Almaru", "Kalmaru", "Lalmaru"]);
    }

    #[test]
    fn folding_drops_case_and_estonian_accents() {
        assert_eq!(
            fold("Pärnu MNT Õismäe Ülemiste šŽ"),
            "parnu mnt oismae ulemiste sz"
        );
    }

    #[test]
    fn a_swap_of_two_letters_is_one_edit() {
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(
            damerau_levenshtein(&chars("kadirorg"), &chars("kadriorg")),
            1
        );
        assert_eq!(
            damerau_levenshtein(&chars("kadriog"), &chars("kadriorg")),
            1
        );
        assert_eq!(damerau_levenshtein(&chars(""), &chars("abc")), 3);
        assert_eq!(damerau_levenshtein(&chars("abc"), &chars("abc")), 0);
    }
}
