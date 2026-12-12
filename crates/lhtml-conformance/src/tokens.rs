use crate::{Case, Outcome, case_id};
use lhtml_parse::ParseError;
use lhtml_parse::input::preprocess;
use lhtml_parse::tokenizer::{Token, Tokenizer, TokenizerState};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Suite {
    #[serde(default)]
    tests: Vec<Test>,
    #[serde(default, rename = "xmlViolationTests")]
    xml_tests: Vec<Test>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Test {
    input: String,
    output: Vec<Value>,
    #[serde(default)]
    errors: Vec<ExpectedError>,
    last_start_tag: Option<String>,
    #[serde(default)]
    double_escaped: bool,
    #[serde(default = "data_state")]
    initial_states: Vec<String>,
}

#[derive(Deserialize)]
struct ExpectedError {
    code: String,
    line: u32,
    col: u32,
}

impl ExpectedError {
    fn matches(&self, error: &ParseError) -> bool {
        self.code == error.code.name() && self.line == error.position.line && self.col == error.position.column
    }
}

fn data_state() -> Vec<String> {
    vec!["Data state".into()]
}

fn state(name: &str) -> Result<TokenizerState, String> {
    match name {
        "Data state" => Ok(TokenizerState::Data),
        "PLAINTEXT state" => Ok(TokenizerState::PlainText),
        "RCDATA state" => Ok(TokenizerState::RcData),
        "RAWTEXT state" => Ok(TokenizerState::RawText),
        "Script data state" => Ok(TokenizerState::ScriptData),
        "CDATA section state" => Ok(TokenizerState::CdataSection),
        other => Err(format!("unrecognized tokenizer initial state {other:?}")),
    }
}

// doubleEscaped uses a second layer of \uXXXX escapes, including UTF-16 pairs.
// Preserve every other literal backslash. Isolated surrogates have no Rust str representation.
fn unescape(s: &str) -> Result<String, &'static str> {
    let mut units = Vec::new();
    let mut rest = s;
    while let Some((before, after)) = rest.split_once("\\u") {
        units.extend(before.encode_utf16());
        if let Some(hex) = after.get(..4).filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit())) {
            units.push(u16::from_str_radix(hex, 16).unwrap());
            rest = &after[4..];
        } else {
            units.extend("\\u".encode_utf16());
            rest = after;
        }
    }
    units.extend(rest.encode_utf16());
    String::from_utf16(&units).map_err(|_| "isolated UTF-16 surrogate outside the tokenizer's str interface")
}

fn unescape_value(value: &mut Value) -> Result<(), &'static str> {
    match value {
        Value::String(s) => *s = unescape(s)?,
        Value::Array(values) => {
            for v in values {
                unescape_value(v)?;
            }
        }
        Value::Object(map) => {
            for (name, mut v) in std::mem::take(map) {
                unescape_value(&mut v)?;
                map.insert(unescape(&name)?, v);
            }
        }
        _ => {}
    }
    Ok(())
}

// html5lib compares a run of consecutive character tokens as one string, and makes
// the final self-closing boolean on a start tag optional when false.
fn normalize(tokens: Vec<Value>) -> Vec<Value> {
    let mut out = Vec::new();
    let mut text = String::new();
    for mut token in tokens {
        if let Some(fields) = token.as_array_mut() {
            if let [Value::String(kind), Value::String(chars)] = fields.as_slice()
                && kind == "Character"
            {
                text.push_str(chars);
                continue;
            }
            if fields.len() == 4 && fields[0] == "StartTag" && fields[3] == false {
                fields.pop();
            }
        }
        if !text.is_empty() {
            out.push(json!(["Character", std::mem::take(&mut text)]));
        }
        out.push(token);
    }
    if !text.is_empty() {
        out.push(json!(["Character", text]));
    }
    out
}

fn tokenize(input: &str, initial: TokenizerState, last: Option<&str>) -> (Vec<Value>, Vec<ParseError>) {
    let mut tokenizer = Tokenizer::new(input);
    tokenizer.set_state(initial);
    tokenizer.set_last_start_tag(last);
    let mut tokens = Vec::new();
    loop {
        tokens.push(match tokenizer.next_token() {
            Token::Characters(text) => json!(["Character", text]),
            Token::Comment(text) => json!(["Comment", text]),
            Token::Doctype(d) => json!(["DOCTYPE", d.name, d.public_id, d.system_id, !d.force_quirks]),
            Token::StartTag(tag) => {
                let attrs: Map<_, _> = tag
                    .attrs
                    .into_iter()
                    .map(|a| (a.name.local, Value::String(a.value)))
                    .collect();
                json!(["StartTag", tag.name, attrs, tag.self_closing])
            }
            Token::EndTag(tag) => json!(["EndTag", tag.name]),
            Token::Eof => break,
        });
    }
    let mut errors = tokenizer.take_errors();
    use_fixture_columns(input, &mut errors);
    (normalize(tokens), errors)
}

// The parser indexes Unicode scalar values. html5lib-tests indexes UTF-16 code
// units (see corpus commit 457a78a). An astral character adds one unit only
// to positions strictly after it on the same preprocessed line.
fn use_fixture_columns(input: &str, errors: &mut [ParseError]) {
    if errors.is_empty() {
        return;
    }
    let mut astral_columns = BTreeMap::<u32, Vec<u32>>::new();
    for (line, text) in input.split('\n').enumerate() {
        for (col, c) in text.chars().enumerate() {
            if c.len_utf16() == 2 {
                astral_columns.entry(line as u32 + 1).or_default().push(col as u32 + 1);
            }
        }
    }
    for error in errors {
        if let Some(columns) = astral_columns.get(&error.position.line) {
            error.position.column += columns.partition_point(|&col| col < error.position.column) as u32;
        }
    }
}

fn compare_errors(expected: &[ExpectedError], actual: &[ParseError], legacy_markers: usize) -> Outcome {
    let count = expected.len() + legacy_markers;
    if count != actual.len() {
        return Outcome::Fail(format!("expected {count} errors, got {}", actual.len()));
    }
    if legacy_markers != 0 {
        // Old files may interleave unlocated "ParseError" markers with the tokens.
        // The structured expectations must still occur in order among those errors.
        let mut actual = actual.iter();
        for e in expected {
            if !actual.any(|a| e.matches(a)) {
                return Outcome::Fail(format!("missing expected {}:{}: {}", e.line, e.col, e.code));
            }
        }
        return Outcome::Skip("legacy ParseError marker has no code, line or column".into());
    }
    for (i, (e, a)) in expected.iter().zip(actual).enumerate() {
        if !e.matches(a) {
            return Outcome::Fail(format!(
                "error {}: expected {}:{}: {}, got {a}",
                i + 1,
                e.line,
                e.col,
                e.code
            ));
        }
    }
    Outcome::Pass
}

fn skipped(reason: &str) -> (Outcome, Outcome) {
    (Outcome::Skip(reason.into()), Outcome::Skip(reason.into()))
}

fn evaluate(test: &Test, initial: TokenizerState) -> (Outcome, Outcome) {
    let mut expected = test.output.clone();
    expected.retain(|v| v != "ParseError");
    let legacy_markers = test.output.len() - expected.len();
    let input = if test.double_escaped {
        match unescape(&test.input) {
            Ok(input) => input,
            Err(reason) => return skipped(reason),
        }
    } else {
        test.input.clone()
    };
    let (actual, actual_errors) = tokenize(&preprocess(&input), initial, test.last_start_tag.as_deref());
    let errors = compare_errors(&test.errors, &actual_errors, legacy_markers);
    let decoded = if test.double_escaped {
        expected.iter_mut().try_for_each(unescape_value)
    } else {
        Ok(())
    };
    let output = match decoded {
        Err(reason) => Outcome::Fail(format!("expected output contains {reason}")),
        Ok(()) => {
            let expected = normalize(expected);
            if actual == expected {
                Outcome::Pass
            } else {
                Outcome::Fail(format!(
                    "expected {}, got {}",
                    Value::Array(expected),
                    Value::Array(actual)
                ))
            }
        }
    };
    (output, errors)
}

pub(crate) fn run(source: &str) -> Result<Vec<Case>, String> {
    let suite: Suite = serde_json::from_str(source).map_err(|e| format!("invalid tokenizer .test: {e}"))?;
    let mut cases = Vec::new();
    for (xml, tests) in [(false, suite.tests), (true, suite.xml_tests)] {
        for (i, test) in tests.iter().enumerate() {
            let ordinal = i + 1;
            if test.initial_states.is_empty() {
                return Err(format!("tokenizer case {ordinal} has no initial states"));
            }
            for name in &test.initial_states {
                let initial = state(name)?;
                let id = case_id(&[
                    Some(if xml { "xml-token" } else { "token" }),
                    Some(&test.input),
                    Some(name),
                    test.last_start_tag.as_deref(),
                    Some(if test.double_escaped { "true" } else { "false" }),
                ]);
                let short = name.trim_end_matches(" state").replace(' ', "-");
                let prefix = if xml { "xml-" } else { "" };
                let label = format!("{prefix}{ordinal}@{short}");
                let (output, errors) = if xml {
                    skipped("XML violation policy outside the HTML tokenizer")
                } else {
                    evaluate(test, initial)
                };
                cases.push(Case {
                    id,
                    label,
                    output,
                    errors,
                });
            }
        }
    }
    if cases.is_empty() {
        return Err("tokenizer file contains no cases".into());
    }
    Ok(cases)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_prime_last_start_tag_and_keep_its_token_out_of_results() {
        let cases = run(
            r#"{"tests":[{"initialStates":["RCDATA state","RAWTEXT state"],"lastStartTag":"pane",
            "input":"&amp;</PANE><z/>","output":[["Character","&"],["EndTag","pane"],["StartTag","z",{},true]]}]}"#,
        )
        .unwrap();
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[1].label, "1@RAWTEXT");
        assert!(matches!(cases[0].output, Outcome::Pass));
        assert!(matches!(cases[1].output, Outcome::Fail(_)));
        assert!(cases.iter().all(|case| matches!(case.errors, Outcome::Pass)));
    }

    #[test]
    fn decodes_both_layers_including_attribute_names_and_pairs() {
        let cases = run(r#"{"tests":[{"doubleEscaped":true,"input":"<x \\u2603='\\uD83D\\uDE80'>\\u000D!",
            "output":[["StartTag","x",{"\\u2603":"\\uD83D\\uDE80"},false],["Character","\\u000A"],["Character","!"]]}]}"#)
            .unwrap();
        assert!(matches!(cases[0].output, Outcome::Pass));
        assert!(matches!(cases[0].errors, Outcome::Pass));
        assert_eq!(unescape(r"\u_ZYX\path").unwrap(), r"\u_ZYX\path");
    }

    #[test]
    fn fixture_error_columns_count_utf16_units_on_each_preprocessed_line() {
        let source = json!({"tests":[{
            "initialStates":["CDATA section state"],
            "input":"\u{1fffe}\r\n\u{1f680}\u{1fffe}",
            "output":[["Character","\u{1fffe}\n\u{1f680}\u{1fffe}"]],
            "errors":[
                {"code":"noncharacter-in-input-stream","line":1,"col":1},
                {"code":"noncharacter-in-input-stream","line":2,"col":3},
                {"code":"eof-in-cdata","line":2,"col":5}
            ]
        }]});
        let cases = run(&source.to_string()).unwrap();
        assert_eq!(cases[0].errors, Outcome::Pass);
    }

    #[test]
    fn unrepresentable_input_and_xml_policies_count_as_skips() {
        let cases = run(r#"{"tests":[{"doubleEscaped":true,"input":"\\uDFFF","output":[]}],"xmlViolationTests":[{"input":"a","output":[]}]}"#)
            .unwrap();
        assert_eq!(cases.len(), 2);
        assert!(
            cases
                .iter()
                .all(|case| matches!(case.output, Outcome::Skip(_)) && matches!(case.errors, Outcome::Skip(_)))
        );
    }

    #[test]
    fn legacy_parse_errors_without_position_cannot_earn_an_error_pass() {
        let cases = run(r#"{"tests":[{"input":"a</>b","output":[["Character","a"],"ParseError",["Character","b"]]}]}"#)
            .unwrap();
        assert!(matches!(cases[0].output, Outcome::Pass));
        assert!(matches!(cases[0].errors, Outcome::Skip(_)));
    }

    #[test]
    fn last_start_tag_preserves_input_positions_and_equal_counts_cannot_hide_wrong_errors() {
        let test = json!({
            "input":"\0</pane>", "initialStates":["Script data state"], "lastStartTag":"pane",
            "output":[["Character","\u{fffd}"],["EndTag","pane"]],
            "errors":[{"code":"unexpected-null-character","line":1,"col":1}]
        });
        let run_one = |test| run(&json!({"tests":[test]}).to_string()).unwrap().remove(0);
        let good = run_one(test.clone());
        assert_eq!(good.output, Outcome::Pass);
        assert_eq!(good.errors, Outcome::Pass);
        // Column seven would be correct only if a synthetic "<pane>" preceded the input.
        for (field, wrong) in [("code", json!("eof-in-tag")), ("line", json!(2)), ("col", json!(7))] {
            let mut broken = test.clone();
            broken["errors"][0][field] = wrong;
            let case = run_one(broken);
            assert_eq!(case.output, Outcome::Pass);
            assert!(matches!(case.errors, Outcome::Fail(_)), "{field} was ignored");
        }
    }

    #[test]
    fn tokenizer_ids_depend_only_on_the_input_and_initialization() {
        let test = json!({"input":"x","output":[["Character","x"]]});
        let run_one = |test| run(&json!({"tests":[test]}).to_string()).unwrap().remove(0);
        let original = run_one(test.clone());
        for (field, value) in [
            ("input", json!("y")),
            ("initialStates", json!(["RCDATA state"])),
            ("lastStartTag", json!("x")),
            ("doubleEscaped", json!(true)),
        ] {
            let mut changed = test.clone();
            changed[field] = value;
            assert_ne!(run_one(changed).id, original.id, "{field} was ignored");
        }
        let mut edited = test;
        edited["description"] = json!("renamed");
        edited["output"] = json!([]);
        edited["errors"] = json!([{"code":"eof-in-tag","line":9,"col":8}]);
        let suite = json!({"tests":[{"input":"other","output":[]}, edited]});
        let moved = run(&suite.to_string()).unwrap().pop().unwrap();
        assert_eq!(original.id, moved.id);
        assert_ne!(original.label, moved.label);
    }

    #[test]
    fn rejects_missing_output_and_empty_suites() {
        assert!(run(r#"{"tests":[{"input":"unscored"}]}"#).is_err());
        assert!(run(r#"{"tests":[]}"#).is_err());
        assert!(run(r#"{"tests":[{"initialStates":[],"input":"","output":[]}]}"#).is_err());
        assert!(run(r#"{"tests":[{"input":"","output":[],"errors":[{"code":"eof-in-tag","line":1}]}]}"#).is_err());
    }
}
