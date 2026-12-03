//! The user's favourite stops, by stop id, in the order they were added.
//!
//! Kept in the data directory, not the cache: Android and cleanup tools clear
//! caches. A stop id names one platform; stop names repeat across platforms.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::utils::preferences::app_data_dir;

fn path() -> PathBuf {
    app_data_dir().join("favourites.txt")
}

/// The favourites. A missing file means none; an unreadable one is logged
/// and treated as none. Blocking.
pub fn load() -> Vec<String> {
    load_from(&path())
}

/// Replaces the stored favourites. Blocking.
pub fn save(ids: &[String]) -> io::Result<()> {
    save_to(&path(), ids)
}

fn load_from(path: &Path) -> Vec<String> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            log::warn!("Could not read the favourites: {e}");
            Vec::new()
        }
    }
}

/// One id per line; blank lines and repeats are skipped.
fn parse(text: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in text.lines().map(str::trim).filter(|id| !id.is_empty()) {
        if !ids.iter().any(|known| known == id) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// Written to a temporary file first and moved over the old one, so a crash
/// midway can't leave a half-written list.
fn save_to(path: &Path, ids: &[String]) -> io::Result<()> {
    let temporary = path.with_extension("txt.tmp");
    let mut text = ids.join("\n");
    text.push('\n');
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)
}

/// `ids` with `id` added at the end, or removed if it was there.
pub fn toggled(ids: &[String], id: &str) -> Vec<String> {
    if ids.iter().any(|known| known == id) {
        ids.iter().filter(|known| *known != id).cloned().collect()
    } else {
        let mut ids = ids.to_vec();
        ids.push(id.to_string());
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tasku_peatus_favourites_test_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("favourites.txt")
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn saved_favourites_load_in_the_same_order() {
        let path = temp_file("round_trip");
        save_to(&path, &ids(&["10002-1", "10001-2", "10001-1"])).unwrap();
        assert_eq!(load_from(&path), ids(&["10002-1", "10001-2", "10001-1"]));
    }

    #[test]
    fn no_file_means_no_favourites() {
        assert!(load_from(&temp_file("missing")).is_empty());
    }

    #[test]
    fn blank_lines_and_repeats_are_skipped() {
        assert_eq!(
            parse("10001-1\n\n  10002-1 \n10001-1\n"),
            ids(&["10001-1", "10002-1"])
        );
    }

    #[test]
    fn saving_replaces_the_whole_file() {
        let path = temp_file("replace");
        save_to(&path, &ids(&["a", "b", "c"])).unwrap();
        save_to(&path, &ids(&["b"])).unwrap();
        assert_eq!(load_from(&path), ids(&["b"]));
        assert!(!path.with_extension("txt.tmp").exists());
    }

    #[test]
    fn toggling_adds_at_the_end_or_removes() {
        let list = ids(&["a", "b"]);
        assert_eq!(toggled(&list, "c"), ids(&["a", "b", "c"]));
        assert_eq!(toggled(&list, "a"), ids(&["b"]));
    }
}
