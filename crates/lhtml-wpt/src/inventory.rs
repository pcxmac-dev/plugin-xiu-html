//! Inventory of files and the offline box-model selection.

use crate::classify::{Classification, classify, needs_bytes};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::Path;

pub const SELECTION: &str = include_str!("../selection/css-box-model.txt");
const KINDS: [&str; 12] = [
    "support",
    "manual",
    "conformancechecker",
    "wdspec",
    "aamtest",
    "visual",
    "crashtest",
    "print-reftest",
    "testharness",
    "test262",
    "reftest",
    "spec",
];

pub fn selectors() -> impl Iterator<Item = &'static str> {
    SELECTION
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
}

fn selector_matches(selector: &str, path: &str) -> bool {
    let (dir, glob) = selector.rsplit_once('/').expect("selection file uses absolute paths");
    let Some((parent, file)) = path.rsplit_once('/') else {
        return false;
    };
    if dir != parent {
        return false;
    }
    let prefix = glob.strip_suffix('*').expect("selection file uses trailing globs");
    if let Some((choices, suffix)) = prefix.strip_prefix('{').and_then(|s| s.split_once('}')) {
        return choices
            .split(',')
            .any(|c| file.strip_prefix(c).is_some_and(|rest| rest.starts_with(suffix)));
    }
    file.starts_with(prefix)
}

pub fn selector_for(path: &str) -> Option<&'static str> {
    selectors().find(|selector| selector_matches(selector, path))
}

fn scope(id: &str) -> String {
    let path = id.trim_start_matches('/');
    let Some((first, rest)) = path.split_once('/') else {
        return "/".into();
    };
    if first == "css"
        && let Some((second, _)) = rest.split_once('/')
    {
        return format!("/{first}/{second}/");
    }
    format!("/{first}/")
}

fn files(root: &Path, selected_only: bool, missing_dirs_ok: bool) -> Result<Vec<String>, String> {
    if !root.is_dir() {
        return Err(format!("missing WPT directory {}", root.display()));
    }
    let mut dirs: Vec<_> = if selected_only {
        selectors()
            .filter_map(|s| s.trim_start_matches('/').rsplit_once('/').map(|(d, _)| d.to_owned()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    } else {
        vec![String::new()]
    };
    let mut paths = Vec::new();
    while let Some(dir) = dirs.pop() {
        let entries = match fs::read_dir(root.join(&dir)) {
            Ok(entries) => entries,
            Err(e) if selected_only && missing_dirs_ok && e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("reading /{dir}: {e}")),
        };
        for entry in entries {
            let e = entry.map_err(|e| e.to_string())?;
            let name = e
                .file_name()
                .into_string()
                .map_err(|_| format!("non-UTF-8 filename under /{dir}"))?;
            if name == ".git" {
                continue;
            }
            let path = if dir.is_empty() { name } else { format!("{dir}/{name}") };
            let kind = e.file_type().map_err(|e| format!("/{path}: {e}"))?;
            if kind.is_dir() {
                if !selected_only {
                    dirs.push(path)
                }
            } else {
                let id = format!("/{path}");
                if !selected_only || selector_for(&id).is_some() {
                    paths.push(id)
                }
            }
        }
    }
    paths.sort();
    Ok(paths)
}

fn classify_file(root: &Path, id: &str) -> Result<Classification, String> {
    let bytes = if needs_bytes(id) {
        let path = root.join(id.trim_start_matches('/'));
        fs::read(path).map_err(|e| format!("{id}: {e}"))?
    } else {
        vec![]
    };
    std::panic::catch_unwind(|| classify(id, &bytes))
        .map_err(|_| format!("{id}: parser panicked during inventory"))?
        .map_err(|e| format!("{id}: {e}"))
}

/// Selected IDs in byte order. A sample may contain only some selector directories.
pub fn select(root: &Path) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    for id in files(root, true, true)? {
        let c = classify_file(root, &id)?;
        if c.kind == "reftest" && !c.reference {
            ids.push(id)
        }
    }
    Ok(ids)
}

/// Hash of sorted IDs, each terminated by LF, including the final ID.
pub fn selection_sha256(ids: &[String]) -> String {
    let mut sha = Sha256::new();
    for id in ids {
        sha.update(id.as_bytes());
        sha.update(b"\n");
    }
    format!("{:x}", sha.finalize())
}

#[derive(Default)]
struct Counts {
    files: usize,
    approx: usize,
    items: usize,
    references: usize,
    relations: usize,
    selected: usize,
    kinds: BTreeMap<&'static str, usize>,
}

impl Counts {
    fn add(&mut self, c: &Classification, selected: bool) {
        self.files += 1;
        self.approx += usize::from(c.method == "approx");
        self.items += c.items;
        self.references += usize::from(c.reference);
        self.relations += c.relations;
        self.selected += usize::from(selected);
        *self.kinds.entry(c.kind).or_default() += 1;
    }
}

#[derive(Default)]
struct Summary(BTreeMap<String, Counts>);

impl Summary {
    fn add(&mut self, id: &str, c: &Classification, selected_only: bool) {
        let selector = selector_for(id);
        let selected = selector.is_some() && c.kind == "reftest" && !c.reference;
        if !selected_only {
            self.0.entry("TOTAL".into()).or_default().add(c, selected);
            self.0.entry(scope(id)).or_default().add(c, selected);
        }
        if let Some(selector) = selector {
            self.0
                .entry(format!("selection {selector}"))
                .or_default()
                .add(c, selected);
        }
    }
    fn tsv(&self) -> String {
        let mut tsv = format!(
            "scope\tfiles\titems-unvalidated\treference-files\trelations\tmethod-approx\tselected\t{}\n",
            KINDS.join("\t")
        );
        for (scope, c) in &self.0 {
            write!(
                tsv,
                "{scope}\t{}\t{}\t{}\t{}\t{}\t{}",
                c.files, c.items, c.references, c.relations, c.approx, c.selected
            )
            .unwrap();
            for k in KINDS {
                write!(tsv, "\t{}", c.kinds.get(k).unwrap_or(&0)).unwrap()
            }
            tsv.push('\n');
        }
        tsv
    }
}

/// Full inventory or the direct children matched by the six selectors. The latter
/// emits exactly the same selection summary lines as the full walk.
pub fn write(root: &Path, out: &Path, selected_only: bool) -> Result<(), String> {
    let mut inventory = String::from("path\ttype\treference\tname-flags\tmethod\trelations\titems-unvalidated\n");
    let mut summary = Summary::default();
    let mut ids = Vec::new();
    for id in files(root, selected_only, false)? {
        let c = classify_file(root, &id)?;
        writeln!(
            inventory,
            "{id}\t{}\t{}\t{}\t{}\t{}\t{}",
            c.kind,
            c.reference,
            c.flags.join(","),
            c.method,
            c.relations,
            c.items
        )
        .unwrap();
        if c.kind == "reftest" && !c.reference && selector_for(&id).is_some() {
            ids.push(id.clone())
        }
        summary.add(&id, &c, selected_only);
    }
    let suffix = if selected_only { "-selected" } else { "" };
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    for (stem, tsv) in [("inventory", inventory), ("inventory-summary", summary.tsv())] {
        fs::write(out.join(format!("{stem}{suffix}.tsv")), tsv).map_err(|e| e.to_string())?;
    }
    println!(
        "selected {} reftest files; SHA-256 {} (sorted IDs with LF)",
        ids.len(),
        selection_sha256(&ids)
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_children_and_braces() {
        for id in [
            "/css/CSS2/margin-padding-clear/margin-top-1.xht",
            "/css/CSS2/normal-flow/max-height-2.xht",
            "/css/css-ui/box-sizing-a.html",
        ] {
            assert!(selector_for(id).is_some(), "{id}");
        }
        for id in [
            "/css/CSS2/box/reference/foo.html",
            "/css/CSS2/margin-padding-clear/clear-x.xht",
            "/css/css-ui/box.html",
        ] {
            assert!(selector_for(id).is_none(), "{id}");
        }
    }
    #[test]
    fn corpus_selection_summary() {
        let Some(root) = crate::corpus::configured().unwrap() else {
            crate::corpus::report_unavailable("WPT selection inventory");
            return;
        };
        let mut summary = Summary::default();
        for id in files(&root, true, false).unwrap() {
            summary.add(&id, &classify_file(&root, &id).unwrap(), true);
        }
        let baseline =
            fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("expected/inventory-summary.tsv")).unwrap();
        let expected: Vec<_> = baseline
            .lines()
            .filter(|s| s.starts_with("scope\t") || s.starts_with("selection "))
            .collect();
        assert_eq!(summary.tsv().lines().collect::<Vec<_>>(), expected);
    }
}
