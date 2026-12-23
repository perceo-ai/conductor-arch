//! `docs/rune/WP-30-CHECKLIST.md` has one row for every row in Part 1 of
//! `docs/rune/PARITY.md`, and a row that claims a result names its proof.
//! The switch-over waits on this file, so it must not drift from the
//! inventory or cite a test that is not there.

use std::fs;
use std::path::PathBuf;

use crate::support::{crate_root, report};

/// The Part 1 sections that list what the Electron app does. 1.1 lists
/// what it never had, so it has no checklist rows.
const SECTIONS: [&str; 7] = ["1.2", "1.3", "1.4", "1.5", "1.6", "1.7", "1.8"];

fn docs() -> PathBuf {
    crate_root().join("../../docs/rune")
}

/// The cells of a Markdown table row, or nothing for any other line.
fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split('|').map(str::trim).collect())
}

fn is_rule(line: &str) -> bool {
    line.trim_start().starts_with("|--")
}

/// Every Part 1 row as `(id, name)`: `("1.2.01", "Main window")`.
fn inventory() -> Vec<(String, String)> {
    let text = fs::read_to_string(docs().join("PARITY.md")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let mut rows = Vec::new();
    let mut section = None;
    let mut index = 0;
    for (at, line) in lines.iter().enumerate() {
        if line.starts_with('#') {
            section = SECTIONS
                .into_iter()
                .find(|section| line.starts_with(&format!("## {section} ")));
            index = 0;
            continue;
        }
        let row = cells(line);
        let (Some(section), Some([name, ..])) = (section, row.as_deref()) else {
            continue;
        };
        let is_header = lines.get(at + 1).is_some_and(|next| is_rule(next));
        if is_rule(line) || is_header {
            continue;
        }
        index += 1;
        rows.push((format!("{section}.{index:02}"), (*name).to_owned()));
    }
    rows
}

struct Row {
    id: String,
    name: String,
    result: String,
    proof: String,
    notes: String,
}

fn is_id(cell: &str) -> bool {
    let parts: Vec<&str> = cell.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Every checklist row whose first cell is a Part 1 ID.
fn checklist() -> Vec<Row> {
    let text = fs::read_to_string(docs().join("WP-30-CHECKLIST.md")).unwrap();
    text.lines()
        .filter_map(cells)
        .filter_map(|cells| match cells.as_slice() {
            [id, name, _package, result, proof, notes] if is_id(id) => Some(Row {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
                result: result.trim_matches('`').to_owned(),
                proof: (*proof).to_owned(),
                notes: (*notes).to_owned(),
            }),
            _ => None,
        })
        .collect()
}

/// What is wrong with one entry of a `pass` or `changed` row's Proof cell:
/// `src/screens/chat/tests.rs::sends_on_enter`, or a snapshot path. Both
/// are relative to the crate.
fn missing_proof(entry: &str) -> Option<String> {
    let entry = entry.trim().trim_matches('`');
    let (path, test) = match entry.split_once("::") {
        Some((path, test)) => (path, test.rsplit("::").next()),
        None => (entry, None),
    };
    let file = crate_root().join(path);
    if path.is_empty() || !file.is_file() {
        return Some(format!("no file `{path}` in crates/rune-desktop"));
    }
    let test = test?;
    let source = fs::read_to_string(&file).unwrap_or_default();
    let declared = source.contains(&format!("fn {test}("));
    (!declared).then(|| format!("no `fn {test}` in `{path}`"))
}

fn proof_offences(row: &Row) -> Vec<String> {
    let id = &row.id;
    let has_proof = !row.proof.is_empty();
    match row.result.as_str() {
        "pass" | "changed" => {
            let mut found: Vec<String> = row
                .proof
                .split("<br>")
                .filter_map(missing_proof)
                .map(|problem| format!("  {id}: {problem}"))
                .collect();
            if row.result == "changed" && row.notes.is_empty() {
                found.push(format!("  {id}: `changed` needs Notes saying what and why"));
            }
            found
        }
        "manual" if !row.proof.contains("](#") => {
            vec![format!(
                "  {id}: `manual` needs a link to its entry under Manual checks"
            )]
        }
        "fail" if !has_proof => vec![format!("  {id}: `fail` needs an issue link")],
        "todo" | "manual" | "fail" => Vec::new(),
        other => vec![format!("  {id}: `{other}` is not a result")],
    }
}

#[test]
fn the_checklist_has_one_row_for_every_part_1_row() {
    let inventory = inventory();
    assert!(
        inventory.len() > 80,
        "the parser no longer matches PARITY.md Part 1 ({} rows)",
        inventory.len()
    );
    let checklist = checklist();

    let mut found = Vec::new();
    for (id, name) in &inventory {
        let rows: Vec<&Row> = checklist.iter().filter(|row| &row.id == id).collect();
        match rows.as_slice() {
            [] => found.push(format!("  {id} ({name}) has no row")),
            [row] if &row.name != name => found.push(format!(
                "  {id} is `{}` here but `{name}` in PARITY.md",
                row.name
            )),
            [_] => {}
            _ => found.push(format!("  {id} ({name}) has {} rows", rows.len())),
        }
    }
    found.extend(
        checklist
            .iter()
            .filter(|row| !inventory.iter().any(|(id, _)| id == &row.id))
            .map(|row| format!("  {} ({}) is not a Part 1 row", row.id, row.name)),
    );
    report(
        "docs/rune/WP-30-CHECKLIST.md must have exactly one row per PARITY.md Part 1 row.",
        &found,
    );
}

#[test]
fn every_checklist_result_names_its_proof() {
    let found: Vec<String> = checklist().iter().flat_map(proof_offences).collect();
    report(
        "A checklist row with a result must name proof that exists. \
         See \"How to fill in a row\" in docs/rune/WP-30-CHECKLIST.md.",
        &found,
    );
}
