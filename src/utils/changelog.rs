//! What changed in each version, read from `CHANGELOG.md`, which is built
//! into the app, and whether to point it out after an update.
//!
//! The changelog follows [Keep a Changelog](https://keepachangelog.com/): a
//! `## [version] - date` heading per release, `### Added` and the like for
//! groups, and `-` items that may continue on indented lines or nest one
//! level. Items use `**bold**`, `` `code` `` and `[links](url)`; nothing
//! else of Markdown is understood.

use std::sync::LazyLock;

/// The releases in `CHANGELOG.md`, newest first.
pub static RELEASES: LazyLock<Vec<Release>> =
    LazyLock::new(|| parse(include_str!("../../CHANGELOG.md")));

/// This build's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// Such as "0.9.0", or "Unreleased" for what is not out yet.
    pub version: String,
    /// Such as "2026-12-17".
    pub date: Option<String>,
    pub groups: Vec<Group>,
}

impl Release {
    pub fn is_unreleased(&self) -> bool {
        self.version.eq_ignore_ascii_case("unreleased")
    }
}

/// The changes of one kind, such as "Added". The oldest releases list their
/// changes without a group, under `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub title: Option<String>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// 0 for an item of the group, 1 for one nested under the item before.
    pub depth: u8,
    pub text: Vec<Run>,
}

/// A piece of an item's text with one style.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// Reads the releases from a changelog. Text before the first release and
/// the link references at the end are left out.
pub fn parse(changelog: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = vec![];
    // The item being read, which can continue on the next lines.
    let mut item: Option<(u8, String)> = None;

    fn finish(releases: &mut [Release], item: &mut Option<(u8, String)>) {
        let (Some(release), Some((depth, text))) = (releases.last_mut(), item.take()) else {
            return;
        };
        if release.groups.is_empty() {
            release.groups.push(Group {
                title: None,
                items: vec![],
            });
        }
        let group = release.groups.last_mut().expect("just made sure");
        group.items.push(Item {
            depth,
            text: runs(&text),
        });
    }

    for line in changelog.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            finish(&mut releases, &mut item);
            let (version, date) = match heading.split_once(" - ") {
                Some((version, date)) => (version, Some(date.trim().to_string())),
                None => (heading, None),
            };
            releases.push(Release {
                version: version.trim().trim_matches(['[', ']']).to_string(),
                date,
                groups: vec![],
            });
        } else if let Some(title) = line.strip_prefix("### ") {
            finish(&mut releases, &mut item);
            if let Some(release) = releases.last_mut() {
                release.groups.push(Group {
                    title: Some(title.trim().to_string()),
                    items: vec![],
                });
            }
        } else if releases.is_empty() {
            // The introduction.
        } else if let Some(text) = line.strip_prefix("- ") {
            finish(&mut releases, &mut item);
            item = Some((0, text.to_string()));
        } else if let Some(text) = line.trim_start().strip_prefix("- ")
            && line.starts_with("  ")
        {
            finish(&mut releases, &mut item);
            item = Some((1, text.to_string()));
        } else if line.starts_with(' ') && !line.trim().is_empty() {
            if let Some((_, text)) = &mut item {
                text.push(' ');
                text.push_str(line.trim());
            }
        } else {
            // A blank line, or a link reference such as "[0.9.0]: https://…".
            finish(&mut releases, &mut item);
        }
    }
    finish(&mut releases, &mut item);
    releases
}

/// Splits an item's text into runs of one style each.
fn runs(text: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = vec![];
    let mut current = Run::default();
    let mut rest = text;

    fn push(runs: &mut Vec<Run>, current: &mut Run) {
        if !current.text.is_empty() {
            let next = Run {
                text: String::new(),
                ..current.clone()
            };
            runs.push(std::mem::replace(current, next));
        }
    }

    while let Some(c) = rest.chars().next() {
        if !current.code && rest.starts_with("**") {
            push(&mut runs, &mut current);
            current.bold = !current.bold;
            rest = &rest[2..];
        } else if c == '`' {
            push(&mut runs, &mut current);
            current.code = !current.code;
            rest = &rest[1..];
        } else if !current.code
            && c == '['
            && let Some((label, url, after)) = link(rest)
        {
            push(&mut runs, &mut current);
            runs.push(Run {
                text: label.to_string(),
                link: Some(url.to_string()),
                ..current.clone()
            });
            rest = after;
        } else {
            current.text.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    push(&mut runs, &mut current);
    runs
}

/// A `[label](url)` at the start of `text`: the label, the url and what
/// follows it.
fn link(text: &str) -> Option<(&str, &str, &str)> {
    let (label, rest) = text.strip_prefix('[')?.split_once("](")?;
    let (url, after) = rest.split_once(')')?;
    (!label.contains(']')).then_some((label, url, after))
}

/// What to do about the version last seen, when the app starts.
#[derive(Debug, PartialEq)]
pub enum OnStart {
    /// The same version as last time.
    Nothing,
    /// A first start: note this version, but there is nothing new to tell.
    Note,
    /// Updated since the last start: point out what's new.
    Tell,
}

/// `seen` is the version noted last; `ran_before` whether the app left
/// anything behind, as versions before this was noted did.
pub fn on_start(seen: Option<&str>, current: &str, ran_before: bool) -> OnStart {
    match seen {
        Some(seen) if seen == current => OnStart::Nothing,
        Some(_) => OnStart::Tell,
        None if ran_before => OnStart::Tell,
        None => OnStart::Note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(item: &Item) -> String {
        item.text.iter().map(|run| run.text.as_str()).collect()
    }

    const SAMPLE: &str = "# Changelog

All notable changes, see [Keep a Changelog](https://keepachangelog.com/).

## [Unreleased]

### Added

- **About page:** in the More tab, with the version, and
  where the data comes from.

## [0.9.0] - 2026-12-17

### Added

- One.
- **Android:**
  - release builds are `arm64-v8a` only;
  - shrunk with R8.

### Fixed

- Two.

## [0.5.0] - 2026-04-06

- The first release.

[0.9.0]: https://example.com/0.9.0
";

    #[test]
    fn reads_the_releases_newest_first_without_the_introduction() {
        let releases = parse(SAMPLE);
        let versions: Vec<_> = releases.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(versions, ["Unreleased", "0.9.0", "0.5.0"]);
        assert!(releases[0].is_unreleased());
        assert_eq!(releases[0].date, None);
        assert_eq!(releases[1].date.as_deref(), Some("2026-12-17"));
    }

    #[test]
    fn joins_an_item_continued_on_the_next_line() {
        let releases = parse(SAMPLE);
        let item = &releases[0].groups[0].items[0];
        assert_eq!(
            text(item),
            "About page: in the More tab, with the version, and where the data comes from."
        );
    }

    #[test]
    fn keeps_groups_and_nested_items() {
        let release = &parse(SAMPLE)[1];
        let titles: Vec<_> = release.groups.iter().map(|g| g.title.as_deref()).collect();
        assert_eq!(titles, [Some("Added"), Some("Fixed")]);
        let depths: Vec<_> = release.groups[0].items.iter().map(|i| i.depth).collect();
        assert_eq!(depths, [0, 0, 1, 1]);
        assert_eq!(text(&release.groups[1].items[0]), "Two.");
    }

    #[test]
    fn changes_without_a_group_and_link_references_at_the_end() {
        let release = &parse(SAMPLE)[2];
        assert_eq!(release.groups.len(), 1);
        assert_eq!(release.groups[0].title, None);
        assert_eq!(release.groups[0].items.len(), 1);
        assert_eq!(text(&release.groups[0].items[0]), "The first release.");
    }

    #[test]
    fn styles_bold_code_and_links() {
        let runs = runs("**Bold `code`:** plain [a link](https://x.ee) end");
        let styles: Vec<_> = runs
            .iter()
            .map(|r| (r.text.as_str(), r.bold, r.code, r.link.as_deref()))
            .collect();
        assert_eq!(
            styles,
            [
                ("Bold ", true, false, None),
                ("code", true, true, None),
                (":", true, false, None),
                (" plain ", false, false, None),
                ("a link", false, false, Some("https://x.ee")),
                (" end", false, false, None),
            ]
        );
    }

    #[test]
    fn stars_inside_code_stay_as_they_are() {
        let runs = runs("`a**b`");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "a**b");
        assert!(runs[0].code && !runs[0].bold);
    }

    #[test]
    fn the_real_changelog_has_this_version_or_unreleased_changes_first() {
        let first = &RELEASES[0];
        assert!(first.is_unreleased() || first.version == VERSION);
        assert!(RELEASES.iter().all(|r| !r.groups.is_empty()));
    }

    #[test]
    fn tells_only_after_an_update() {
        assert_eq!(on_start(Some("0.10.0"), "0.10.0", true), OnStart::Nothing);
        assert_eq!(on_start(Some("0.9.0"), "0.10.0", true), OnStart::Tell);
        // Versions before this one noted nothing, but left their data.
        assert_eq!(on_start(None, "0.10.0", true), OnStart::Tell);
        assert_eq!(on_start(None, "0.10.0", false), OnStart::Note);
    }
}
