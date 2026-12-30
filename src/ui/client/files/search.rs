//! One short-lived worker per open picker. Only relative names are indexed.
//! Traverse and rank the index off the terminal input thread.
use ignore::WalkBuilder;
use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{Atom, AtomKind, CaseMatching, Normalization},
};
use std::{
    cmp::Reverse,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
use tokio::sync::watch;
use unicode_normalization::UnicodeNormalization;

const MAX_FILES: usize = 100_000;
const MAX_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_RESULTS: usize = 100;

#[derive(Clone, Default)]
pub(super) struct Matches {
    pub query: String,
    pub paths: Vec<String>,
    pub scanning: bool,
    pub limited: bool,
    pub unavailable: bool,
}

pub(super) struct Search {
    pub input: mpsc::Sender<String>,
    pub output: watch::Receiver<Matches>,
}

impl Search {
    pub fn start(root: PathBuf) -> std::io::Result<Self> {
        let (input, queries) = mpsc::channel();
        let (results, output) = watch::channel(Matches {
            scanning: true,
            ..Default::default()
        });
        std::thread::Builder::new()
            .name("file-picker".into())
            .spawn(move || run(root, queries, results))?;
        Ok(Self { input, output })
    }
}

fn run(root: PathBuf, queries: mpsc::Receiver<String>, results: watch::Sender<Matches>) {
    let mut walk = WalkBuilder::new(&root)
        .require_git(false)
        // Negated ignore rules can otherwise expose hidden entries.
        .filter_entry(|e| e.depth() == 0 || !e.file_name().as_encoded_bytes().starts_with(b"."))
        .build();
    let mut files = Vec::new();
    let mut bytes = 0;
    let mut page = Matches {
        scanning: true,
        ..Default::default()
    };
    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    loop {
        if results.is_closed() {
            return;
        }
        // Publish early in a large tree. Continue from this iterator when
        // typing changes the query, so backspacing never restarts the walk.
        let previous = files.len();
        let mut next = None;
        if page.scanning {
            let since = Instant::now();
            while since.elapsed() < Duration::from_millis(40) {
                let Some(entry) = walk.next() else {
                    page.scanning = false;
                    break;
                };
                if results.is_closed() {
                    return;
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        page.unavailable |= error.depth() == Some(0);
                        continue;
                    }
                };
                if !entry.file_type().is_some_and(|t| t.is_file()) {
                    continue;
                }
                let Some(path) = entry
                    .path()
                    .strip_prefix(&root)
                    .ok()
                    .and_then(|p| p.to_str())
                else {
                    continue;
                };
                if path.is_empty() || path.contains(char::is_control) {
                    continue;
                }
                bytes += path.len();
                if files.len() == MAX_FILES || bytes > MAX_BYTES {
                    page.scanning = false;
                    page.limited = true;
                    break;
                }
                files.push(path.to_owned());
            }
        } else {
            let Ok(query) = queries.recv() else { return };
            next = Some(query);
        }

        // For an unchanged query, only new paths can displace the previous
        // top results. A different query needs the entire index.
        if let Some(query) = queries.try_iter().last().or(next) {
            page.query = query;
            page.paths = ranked(&files, &page.query, &mut matcher);
        } else {
            page.paths = ranked(
                page.paths.iter().chain(&files[previous..]),
                &page.query,
                &mut matcher,
            );
        }
        if results.send(page.clone()).is_err() {
            return;
        }
    }
}

fn ranked<'a>(
    files: impl IntoIterator<Item = &'a String>,
    query: &str,
    matcher: &mut Matcher,
) -> Vec<String> {
    // Treat regex punctuation and leading ! or ^ as ordinary filename characters.
    // Normalize only for scoring. Insert the exact spelling from disk.
    let query: String = query.strip_prefix("./").unwrap_or(query).nfc().collect();
    let pattern = Atom::new(
        &query,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Fuzzy,
        false,
    );
    let mut buf = Vec::new();
    let mut scores = Vec::new();
    let mut normalized = String::new();
    for path in files {
        let candidate = if path.is_ascii() {
            path
        } else {
            normalized.clear();
            normalized.extend(path.nfc());
            &normalized
        };
        if let Some(score) = pattern.score(Utf32Str::new(candidate, &mut buf), matcher) {
            scores.push((Reverse(score), path.len(), path));
        }
    }
    if scores.len() > MAX_RESULTS {
        scores.select_nth_unstable(MAX_RESULTS);
        scores.truncate(MAX_RESULTS);
    }
    scores.sort_unstable();
    scores
        .into_iter()
        .map(|(_, _, path)| path.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn fuzzy_scores_use_paths_literal_punctuation_and_stable_ties() {
        let files = [
            "src/feed.rs",
            "src/main.rs",
            "test/main_record_spec",
            "a/^foo.rs",
            "a/z.rs",
            "a/b.rs",
        ]
        .map(str::to_owned);
        let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
        let search = |q, matcher: &mut Matcher| ranked(&files, q, matcher);
        assert_eq!(
            search("SMRS", &mut matcher),
            ["src/main.rs", "test/main_record_spec"]
        );
        assert_eq!(search("./src/mn", &mut matcher), ["src/main.rs"]);
        assert_eq!(search("^fo", &mut matcher), ["a/^foo.rs"]);
        assert_eq!(
            search("a/", &mut matcher),
            ["a/b.rs", "a/z.rs", "a/^foo.rs"]
        );
        assert_eq!(search("", &mut matcher)[0], "a/b.rs");
    }

    #[test]
    fn composed_and_decomposed_queries_keep_the_filename_on_disk() {
        let files = ["cafe\u{301}.md".to_owned()];
        let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
        for query in ["café", "cafe\u{301}.md", "cafe"] {
            assert_eq!(ranked(&files, query, &mut matcher), files);
        }
    }

    #[tokio::test]
    async fn filters_hidden_ignored_and_unsafe_names_and_refines_beyond_first_hundred() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for i in 0..120 {
            fs::write(root.join(format!("{i:03}.txt")), "").unwrap();
        }
        fs::write(root.join(".gitignore"), "!.hidden.txt\n!.private/\n").unwrap();
        fs::create_dir(root.join(".private")).unwrap();
        fs::write(root.join(".private/hidden.txt"), "").unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/needle.txt"), "").unwrap();
        fs::write(root.join("src/.gitignore"), "ignore.txt\n").unwrap();
        for name in ["src/ignore.txt", ".hidden.txt", "unsafe\nname.txt"] {
            fs::write(root.join(name), "").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("src"), root.join("link")).unwrap();

        let mut search = Search::start(root.into()).unwrap();
        for (q, expected) in [
            ("", 100),
            ("nedl", 1),
            ("ignore", 0),
            ("hidden", 0),
            ("unsafe", 0),
            ("link", 0),
            ("119", 1),
        ] {
            if !q.is_empty() {
                search.input.send(q.into()).unwrap();
            }
            let matches = tokio::time::timeout(
                Duration::from_secs(5),
                search.output.wait_for(|m| {
                    !m.scanning && m.query == q && (!q.is_empty() || !m.paths.is_empty())
                }),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(matches.paths.len(), expected, "query {q}");
            if q == "nedl" {
                assert_eq!(matches.paths, ["src/needle.txt"]);
            }
        }
    }
}
