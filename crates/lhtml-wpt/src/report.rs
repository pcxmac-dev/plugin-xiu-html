//! Machine-readable observations and reproducible Markdown tables.
use crate::{expect, inventory};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub status: String,
    pub id: String,
    pub reason: String,
    pub max: u8,
    pub pixels: u64,
    pub mode: String,
    pub tags: String,
    pub ms: u128,
}

pub fn output_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/lhtml-wpt")
}

const COLUMNS: &str = "# status\tid\treason\tmax\tpixels\tmode\ttags\tms";

pub fn write_results(path: &Path, adapter: &str, rows: &[Row]) -> Result<(), String> {
    let mut ids: Vec<_> = rows.iter().map(|r| r.id.clone()).collect();
    ids.sort();
    let mut tsv = format!(
        "# {}\n# WPT {} | observed IDs SHA-256 {}\n{COLUMNS}\n",
        adapter.replace(['\t', '\r', '\n'], " "),
        crate::corpus::PINNED_WPT_REVISION,
        inventory::selection_sha256(&ids)
    );
    for r in rows {
        writeln!(
            tsv,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.status,
            r.id,
            r.reason.replace(['\t', '\r', '\n'], " "),
            r.max,
            r.pixels,
            r.mode,
            r.tags,
            r.ms
        )
        .unwrap();
    }
    parse_results(&tsv)?;
    fs::create_dir_all(path.parent().ok_or("results need an output directory")?).map_err(|e| e.to_string())?;
    fs::write(path, tsv).map_err(|e| e.to_string())
}

fn parse_results(input: &str) -> Result<Vec<Row>, String> {
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, line) in input.lines().enumerate() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        let [status, id, reason, max, pixels, mode, tags, ms] = fields.as_slice() else {
            return Err(format!("results line {} needs eight fields", i + 1));
        };
        if !expect::valid_status(status) || !id.starts_with('/') || !seen.insert(*id) || reason.is_empty() {
            return Err(format!("invalid or duplicate result on line {}: {id}", i + 1));
        }
        rows.push(Row {
            status: (*status).into(),
            id: (*id).into(),
            reason: (*reason).into(),
            max: max.parse().map_err(|_| "invalid max")?,
            pixels: pixels.parse().map_err(|_| "invalid pixels")?,
            mode: (*mode).into(),
            tags: (*tags).into(),
            ms: ms.parse().map_err(|_| "invalid ms")?,
        });
    }
    Ok(rows)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn candidate(path: &Path) -> Result<(), String> {
    let mut rows = parse_results(&read(path)?)?;
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    let mut out = expect::header();
    for row in rows {
        if inventory::selector_for(&row.id).is_some() {
            writeln!(out, "{}\t{}\t{}", row.status, row.id, row.reason).unwrap();
        }
    }
    fs::create_dir_all(output_dir()).map_err(|e| e.to_string())?;
    fs::write(output_dir().join("css-box-model.tsv"), out).map_err(|e| e.to_string())
}

fn family(id: &str) -> String {
    let stem = id.rsplit('/').next().unwrap_or(id).split('.').next().unwrap_or(id);
    if stem.starts_with("border-") && stem.contains("-applies-to-") {
        return "border-*-applies-to-*".into();
    }
    let mut words = stem.split('-');
    let first = words.next().unwrap_or("");
    match words.next() {
        Some(second) if !second.bytes().all(|b| b.is_ascii_digit()) => format!("{first}-{second}-*"),
        _ => format!("{first}-*"),
    }
}

fn prefix(reason: &str) -> &str {
    // Keep the stable blocking capability. File names and drawing counts are per test.
    match reason.split_once(':') {
        Some(("fail", rest)) if rest.starts_with("!=") => "fail:!=",
        Some(("fail", _)) => "fail:==",
        Some(("drawer", _)) => reason.split('=').next().unwrap_or(reason),
        Some(("missing-asset" | "engine", _)) => reason.split(':').next().unwrap_or(reason),
        _ => reason,
    }
}

fn markdown_table(out: &mut String, tsv: &str) {
    for (i, line) in tsv.lines().enumerate() {
        let cols = line
            .split('\t')
            .map(|s| s.replace('|', "\\|").replace('*', "\\*"))
            .collect::<Vec<_>>();
        writeln!(out, "| {} |", cols.join(" | ")).unwrap();
        if i == 0 {
            writeln!(out, "| {} |", vec!["---"; cols.len()].join(" | ")).unwrap()
        }
    }
    out.push('\n');
}

fn measurements(rows: &[Row], summary: &str) -> String {
    let mut table = String::from(
        "Selector\tInventoried\tSelected\tObserved\tRun\tPass\tFail\tUnsupported\tHarness\tError\tOptional\tAhem assumption\tPass without Ahem assumption\thtml\txht-as-html\txht-as-html+cdata\n",
    );
    let mut details = String::from("Selector\tStatus\tReason group\tFiles\n");
    // Retain zeroes so two backend tables have the same columns even when a gate never fires.
    let gates = [
        "xhtml-needs-xml-parser",
        "border-style",
        "drawer",
        "flag",
        "dpi",
        "image-format",
        "harness:script",
        "harness:reftest-wait",
        "harness:wpt-serve",
        "harness:headers",
        "harness:other-origin",
    ];
    let mut blocked = format!("Selector\t{}\n", gates.join("\t"));
    for selector in inventory::selectors() {
        let key = format!("selection {selector}\t");
        let counts = summary
            .lines()
            .find(|l| l.starts_with(&key))
            .map(|l| l.split('\t').collect::<Vec<_>>())
            .unwrap_or_default();
        let cases: Vec<_> = rows
            .iter()
            .filter(|r| inventory::selector_for(&r.id) == Some(selector))
            .collect();
        let bin = |s: &str| cases.iter().filter(|r| r.status == s).count();
        let tagged = |r: &Row, t: &str| r.tags.split(',').any(|tag| tag == t);
        let pass = bin("pass");
        let fail = bin("fail");
        write!(
            table,
            "{selector}\t{}\t{}\t{}\t{}\t{pass}\t{fail}\t{}\t{}\t{}",
            counts.get(1).unwrap_or(&"pending"),
            counts.get(6).unwrap_or(&"pending"),
            cases.len(),
            pass + fail,
            bin("unsupported"),
            bin("harness"),
            bin("error")
        )
        .unwrap();
        for tag in ["optional", "assumption:ahem-glyphs"] {
            write!(table, "\t{}", cases.iter().filter(|r| tagged(r, tag)).count()).unwrap()
        }
        write!(
            table,
            "\t{}",
            cases
                .iter()
                .filter(|r| r.status == "pass" && !tagged(r, "assumption:ahem-glyphs"))
                .count()
        )
        .unwrap();
        for mode in ["html", "xht-as-html", "xht-as-html+cdata"] {
            write!(table, "\t{}", cases.iter().filter(|r| r.mode == mode).count()).unwrap()
        }
        table.push('\n');
        blocked.push_str(selector);
        for gate in gates {
            let count = cases
                .iter()
                .filter(|r| r.reason == gate || r.reason.strip_prefix(gate).is_some_and(|rest| rest.starts_with(':')))
                .count();
            write!(blocked, "\t{count}").unwrap();
        }
        blocked.push('\n');
        let mut reasons = BTreeMap::new();
        for r in cases.iter().filter(|r| r.status != "pass") {
            *reasons.entry((&r.status, prefix(&r.reason))).or_insert(0) += 1;
        }
        for ((status, reason), count) in reasons {
            writeln!(details, "{selector}\t{status}\t{reason}\t{count}").unwrap()
        }
    }
    let mut out = String::new();
    markdown_table(&mut out, &table);
    markdown_table(&mut out, &blocked);
    markdown_table(&mut out, &details);
    let mut families = BTreeMap::new();
    for r in rows
        .iter()
        .filter(|r| matches!(r.status.as_str(), "fail" | "unsupported"))
    {
        *families.entry((family(&r.id), prefix(&r.reason))).or_insert(0) += 1;
    }
    let mut families = Vec::from_iter(families);
    families.sort_by_key(|((family, reason), n)| (std::cmp::Reverse(*n), family.clone(), *reason));
    let mut gaps = String::from("Filename family\tReason\tFiles\n");
    for ((family, reason), n) in families {
        writeln!(gaps, "{family}\t{reason}\t{n}").unwrap()
    }
    markdown_table(&mut out, &gaps);
    out
}

pub fn generate(paths: &[PathBuf]) -> Result<(), String> {
    let inventory_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("expected/inventory-summary.tsv");
    let summary = read(&inventory_path)?;
    let mut out = String::from("<!-- BEGIN measured results -->\n\n");
    for path in paths {
        let text = read(path)?;
        let rows = parse_results(&text)?;
        let name = path.file_name().ok_or("missing results filename")?.to_string_lossy();
        writeln!(out, "### {name}\n").unwrap();
        if let Some(adapter) = text.lines().next().and_then(|l| l.strip_prefix("# ")) {
            writeln!(out, "{adapter}\n").unwrap();
        }
        if let Some(pin) = text.lines().find_map(|l| l.strip_prefix("# WPT ")) {
            writeln!(out, "WPT {pin}\n").unwrap();
        }
        let totals = ["pass", "fail", "unsupported", "harness", "error"].map(|status| {
            let count = rows.iter().filter(|r| r.status == status).count();
            format!("{status} {count}")
        });
        writeln!(out, "{} observed files. {}.\n", rows.len(), totals.join(", ")).unwrap();
        out.push_str(&measurements(&rows, &summary));
    }
    out.push_str("### File inventory\n\n");
    markdown_table(&mut out, &summary);
    out.push_str("<!-- END measured results -->\n");
    fs::create_dir_all(output_dir()).map_err(|e| e.to_string())?;
    fs::write(output_dir().join("report.md"), out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observations_and_assumption_counts() {
        let tsv = "pass\t/css/CSS2/box/example.html\t-\t0\t0\thtml\toptional,assumption:ahem-glyphs\t12";
        let rows = parse_results(tsv).unwrap();
        assert_eq!(rows[0].ms, 12);
        assert!(parse_results(&format!("{tsv}\n{tsv}")).is_err());
        let md = measurements(&rows, "selection /css/CSS2/box/*\t10\t0\t0\t0\t0\t8");
        assert!(md.contains("| 10 | 8 | 1 | 1 | 1 | 0 | 0 | 0 | 0 | 1 | 1 | 0 |"));
        assert_eq!(family("/css/border-left-applies-to-001.xht"), "border-*-applies-to-*");
    }
}
