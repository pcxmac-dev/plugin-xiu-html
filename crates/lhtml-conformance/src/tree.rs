//! Read html5lib tree-construction sections without trimming the input or the dumped node values.

use std::collections::BTreeMap;

use lhtml_dom::{Namespace, QualName};
use lhtml_parse::{ParseError, ParseOptions, parse_fragment, parse_str};

use crate::{Case, Outcome};

pub(crate) fn run(source: &str, scripted_directory: bool) -> Result<Vec<Case>, String> {
    let lines: Vec<_> = source.lines().collect();
    let mut blocks = lines.split(|line| *line == "#data");
    if blocks.next().unwrap_or_default().iter().any(|line| !line.is_empty()) {
        return Err("content before #data".into());
    }
    let mut cases = Vec::new();
    for (index, block) in blocks.enumerate() {
        let ordinal = index + 1;
        cases.push(run_case(ordinal, block, scripted_directory).map_err(|reason| format!("case {ordinal}: {reason}"))?);
    }
    if cases.is_empty() {
        return Err("no #data cases".into());
    }
    Ok(cases)
}

fn run_case(ordinal: usize, lines: &[&str], scripted_directory: bool) -> Result<Case, String> {
    let mut sections = BTreeMap::<&str, Vec<&str>>::new();
    let mut section = "#data";
    sections.insert(section, Vec::new());
    for &line in lines {
        match line {
            "#errors" | "#new-errors" | "#document" | "#document-fragment" | "#script-on" | "#script-off" => {
                if sections.insert(line, Vec::new()).is_some() {
                    return Err(format!("duplicate {line}"));
                }
                section = line;
            }
            _ => sections.get_mut(section).unwrap().push(line),
        }
    }
    let data = sections["#data"].join("\n");
    let expected = sections.get("#document").ok_or("missing #document")?.join("\n");
    // A blank line separates test cases and is not part of the dump. A multiline text
    // node ends with a quote, so trimming here preserves newlines *inside* its value.
    let expected = expected.trim_end_matches('\n');
    let context = sections
        .get("#document-fragment")
        .map(|lines| fragment_name(&lines.join("\n")))
        .transpose()?;
    let expected_errors = sections
        .get("#errors")
        .ok_or("missing #errors")?
        .iter()
        .filter(|line| !line.trim().is_empty())
        .count();
    let annotations = sections.get("#new-errors").map(Vec::as_slice).unwrap_or_default();
    if sections.contains_key("#script-on") && sections.contains_key("#script-off") {
        return Err("conflicting scripting flags".into());
    }
    for flag in ["#script-on", "#script-off"] {
        if sections
            .get(flag)
            .is_some_and(|lines| lines.iter().any(|line| !line.is_empty()))
        {
            return Err(format!("unexpected content under {flag}"));
        }
    }
    let scripting =
        sections.contains_key("#script-on") || (scripted_directory && !sections.contains_key("#script-off"));
    let id = crate::case_id(&[
        Some("tree"),
        Some(&data),
        context.as_ref().map(|name| name.ns.url()),
        context.as_ref().map(|name| name.local.as_str()),
        Some(if scripting { "on" } else { "off" }),
    ]);
    let label = ordinal.to_string();
    if scripting {
        return Ok(Case {
            id,
            label,
            output: Outcome::Skip("no script engine (D13)".into()),
            errors: Outcome::Skip("no script engine (D13)".into()),
        });
    }

    let url = "about:blank".parse().expect("valid static URL");
    let mut options = ParseOptions::default();
    if !annotations.is_empty() {
        // A named occurrence may come after the usual retention limit.
        options.max_errors = options.max_errors.max(expected_errors);
    }
    let (dump, errors, dropped, limit) = if let Some(context) = context {
        let parsed = parse_fragment(context, &data, url, &options);
        (
            parsed.document.dump_children(parsed.root),
            parsed.errors,
            parsed.errors_dropped,
            parsed.tree_limit,
        )
    } else {
        let parsed = parse_str(&data, url, &options);
        (
            parsed.document.dump(),
            parsed.errors,
            parsed.errors_dropped,
            parsed.tree_limit,
        )
    };
    if let Some(limit) = limit {
        let reason = format!("tree construction stopped at the {limit:?} limit");
        return Ok(Case {
            id,
            label,
            output: Outcome::Fail(reason.clone()),
            errors: Outcome::Fail(reason),
        });
    }
    Ok(Case {
        id,
        label,
        output: compare_dump(expected, dump.strip_suffix('\n').unwrap_or(&dump)),
        errors: compare_errors(expected_errors, annotations, &errors, dropped),
    })
}

// #errors gives the total. Each #new-errors line names one occurrence within
// that total (html5lib-tests 71bd617 and 3438ae3). Legacy descriptions are free text.
fn compare_errors(expected: usize, annotations: &[&str], errors: &[ParseError], dropped: usize) -> Outcome {
    let actual = errors.len() + dropped;
    if expected != actual {
        return Outcome::Fail(format!("expected {expected} errors, got {actual}"));
    }
    if !annotations.is_empty() {
        let mut available = BTreeMap::new();
        for error in errors {
            *available.entry(error.code.name()).or_insert(0usize) += 1;
        }
        for line in annotations
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
        {
            // Upstream prefixes codes with a parenthesized position or source range.
            let code = line.split_once(") ").map_or(line, |(_, code)| code);
            match available.get_mut(code) {
                Some(n) if *n > 0 => *n -= 1,
                _ => return Outcome::Fail(format!("missing #new-errors occurrence of {code}")),
            }
        }
    }
    Outcome::Pass
}

fn fragment_name(context: &str) -> Result<QualName, String> {
    let words: Vec<_> = context.split_ascii_whitespace().collect();
    match words.as_slice() {
        [local] | ["html", local] => Ok(QualName::html(*local)),
        ["svg", local] => Ok(QualName::new(Namespace::Svg, *local)),
        ["math", local] => Ok(QualName::new(Namespace::MathMl, *local)),
        _ => Err(format!("invalid #document-fragment context {context:?}")),
    }
}

fn compare_dump(expected: &str, actual: &str) -> Outcome {
    if expected == actual {
        return Outcome::Pass;
    }
    let common = expected
        .split('\n')
        .zip(actual.split('\n'))
        .take_while(|(want, got)| want == got)
        .count();
    let want = expected.split('\n').nth(common);
    let got = actual.split('\n').nth(common);
    Outcome::Fail(format!("dump line {}: expected {want:?}, got {got:?}", common + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str) -> Result<Vec<Case>, String> {
        super::run(source, false)
    }

    #[test]
    fn preserves_multiline_input_and_output_and_separates_cases() {
        let first =
            "#data\n left  \n\nright \n\n#errors\n#document-fragment\nspan\n#document\n| \" left  \n\nright \n\"\n";
        let second = "#data\n<mrow/>\n#errors\n#document-fragment\nmath math\n#document\n| <math mrow>\n";
        let source = format!("{first}\n{second}").replace('\n', "\r\n");
        let cases = run(&source).unwrap();
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[0].label, "1");
        assert_eq!(cases[1].label, "2");
        assert!(cases.iter().all(|c| matches!(c.output, Outcome::Pass)));
        assert!(cases.iter().all(|c| matches!(c.errors, Outcome::Pass)));
    }

    #[test]
    fn count_and_tree_are_graded_independently() {
        let source = "#data\nA\n#errors\nunexpected\n#document-fragment\ndiv\n#document\n| \"A\"";
        let cases = run(source).unwrap();
        assert!(matches!(cases[0].output, Outcome::Pass));
        assert!(matches!(cases[0].errors, Outcome::Fail(_)));
        let cases = run(&source
            .replace("#errors\nunexpected", "#errors")
            .replace("| \"A\"", "| \"B\""))
        .unwrap();
        assert!(matches!(cases[0].output, Outcome::Fail(_)));
        assert!(matches!(cases[0].errors, Outcome::Pass));
    }

    #[test]
    fn tree_id_follows_input_context_and_effective_scripting() {
        let source = "#data\nA\n#errors\n#document-fragment\np\n#document\n| \"A\"";
        let id = |source: &str, scripted| super::run(source, scripted).unwrap().remove(0).id;
        let original = id(source, false);
        assert_eq!(original, id(&source.replace("| \"A\"", "bad oracle"), false));
        assert_eq!(
            original,
            id(&source.replace("#errors\n", "#errors\nextra\n#script-off\n"), true)
        );
        for changed in [
            source.replace("A\n#errors", "B\n#errors"),
            source.replace("\np\n", "\nsvg p\n"),
            source.replace("\np\n", "\ndiv\n"),
            source.replace("#document-fragment\np\n", ""),
            source.replace("#errors\n", "#errors\n#script-on\n"),
        ] {
            assert_ne!(original, id(&changed, false));
        }
        assert_ne!(original, id(source, true));
    }

    #[test]
    fn new_error_codes_identify_distinct_occurrences_within_the_legacy_total() {
        let source = "#data\n</aside><!--\n#errors\nignored end tag\nunfinished comment\n#new-errors\n  \n(1:13) eof-in-comment\n#document-fragment\ndiv\n#document\n| <!--  -->";
        let verdict = |source: &str| run(source).unwrap().remove(0).errors;
        assert_eq!(verdict(source), Outcome::Pass);
        for wrong in [
            source.replace("ignored end tag\n", ""),
            source.replace("eof-in-comment", "eof-in-tag"),
            source.replace("eof-in-comment", "eof-in-comment\n(1:13) eof-in-comment"),
        ] {
            assert!(matches!(verdict(&wrong), Outcome::Fail(_)));
        }
    }

    #[test]
    fn checks_named_occurrences_past_default_retention() {
        let count = ParseOptions::default().max_errors;
        let data = "</aside>".repeat(count);
        let errors = "unmatched end tag\n".repeat(count);
        let source = format!(
            "#data\n{data}<!--\n#errors\n{errors}unfinished comment\n#new-errors\neof-in-comment\n#document-fragment\ndiv\n#document\n| <!--  -->"
        );
        assert_eq!(run(&source).unwrap()[0].errors, Outcome::Pass);
    }

    #[test]
    fn scalar_sorted_attribute_dump_fails() {
        let source = "#data\n<p \u{e000}=bmp \u{10000}=pair>\n#errors\n#document-fragment\ndiv\n#document\n| <p>";
        let bmp = "|   \u{e000}=\"bmp\"";
        let pair = "|   \u{10000}=\"pair\"";
        let scalar_order = format!("{source}\n{bmp}\n{pair}");
        let utf16_order = format!("{source}\n{pair}\n{bmp}");
        assert!(matches!(run(&scalar_order).unwrap()[0].output, Outcome::Fail(_)));
        assert_eq!(run(&utf16_order).unwrap()[0].output, Outcome::Pass);
    }

    #[test]
    fn errors_beyond_parser_retention_still_count() {
        let count = ParseOptions::default().max_errors + 1;
        let data = "</article>".repeat(count);
        let errors = "unmatched end tag\n".repeat(count);
        let source = format!("#data\n{data}\n#errors\n{errors}#document-fragment\ndiv\n#document\n");
        let cases = run(&source).unwrap();
        assert!(matches!(cases[0].errors, Outcome::Pass));
        assert!(matches!(cases[0].output, Outcome::Pass));
    }

    #[test]
    fn scripting_markers_and_malformed_sections() {
        let source = "#data\n\n#errors\n#document-fragment\nsvg svg\n#script-on\n#document\n";
        let cases = run(source).unwrap();
        let implicit = super::run(&source.replace("#script-on\n", ""), true).unwrap();
        assert!(matches!(implicit[0].output, Outcome::Skip(_)));
        let off = super::run(&source.replace("#script-on", "#script-off"), true).unwrap();
        assert!(matches!(off[0].output, Outcome::Pass));
        assert!(matches!(cases[0].output, Outcome::Skip(_)));
        assert!(matches!(cases[0].errors, Outcome::Skip(_)));
        assert!(matches!(
            run(&source.replace("#script-on", "#script-off")).unwrap()[0].output,
            Outcome::Pass
        ));
        for bad in [
            source.replace("#document\n", ""),
            source.replace("#errors\n", ""),
            source.replace("#script-on", "#script-on\n#script-off"),
            source.replace("svg svg", "unknown svg"),
            source.replace("#document\n", "#document\n#document\n"),
            String::new(),
        ] {
            assert!(run(&bad).is_err(), "{bad:?}");
        }
    }
}
