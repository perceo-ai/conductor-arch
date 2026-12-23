//! Reading this crate's own source, for the checks that enforce
//! `docs/rune/QUALITY.md`.

use std::fs;
use std::path::{Path, PathBuf};

/// One Rust source file under `src/`.
pub struct Source {
    /// Path relative to the crate, with `/` separators: `src/ui/mod.rs`.
    pub path: String,
    /// The code a person would run: no comments, and nothing from the first
    /// `#[cfg(test)]` on (test modules sit at the end of a file).
    pub code: Vec<(usize, String)>,
    /// The file as written.
    pub text: String,
}

impl Source {
    pub fn is_under(&self, directory: &str) -> bool {
        self.path.starts_with(directory)
    }
}

pub fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every `.rs` file under `src/`, except files that are tests throughout:
/// a `tests.rs`, and anything in a `tests/` folder beside one.
pub fn sources() -> Vec<Source> {
    let mut files = Vec::new();
    collect(&crate_root().join("src"), &mut files);
    files.sort();
    files
        .into_iter()
        .filter(|path| path.file_name().is_none_or(|name| name != "tests.rs"))
        .filter(|path| {
            let inside = path.strip_prefix(crate_root()).unwrap_or(path);
            !inside.components().any(|part| part.as_os_str() == "tests")
        })
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            Source {
                path: path
                    .strip_prefix(crate_root())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
                code: code_lines(&text),
                text,
            }
        })
        .collect()
}

fn collect(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

fn code_lines(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .take_while(|(_, line)| line.trim() != "#[cfg(test)]")
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .map(|(index, line)| (index + 1, line.to_owned()))
        .collect()
}

/// Fail with every offence listed, one per line, under the rule broken.
pub fn report(rule: &str, offences: &[String]) {
    assert!(
        offences.is_empty(),
        "\n{rule}\nSee docs/rune/QUALITY.md.\n\n{}\n",
        offences.join("\n")
    );
}
