use crate::{Case, Outcome};
use lhtml_parse::input::preprocess;
use lhtml_parse::tokenizer::{Token, Tokenizer, TokenizerState};
use serde::Deserialize;
use serde_json::{Map, Value, json};

#[derive(Deserialize)]
struct Suite {
    #[serde(default)]
    tests: Vec<Test>,
    #[serde(default, rename = "xmlViolationTests")]
    xml_tests: Vec<InitialStates>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Test {
    input: String,
    output: Vec<Value>,
    #[serde(default)]
    errors: Vec<Value>,
    last_start_tag: Option<String>,
    #[serde(default)]
    double_escaped: bool,
    #[serde(flatten)]
    states: InitialStates,
}

#[derive(Deserialize)]
struct InitialStates {
    #[serde(rename = "initialStates", default = "data_state")]
    names: Vec<String>,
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

fn tokenize(input: &str, initial: TokenizerState, last: Option<&str>) -> Result<(Vec<Value>, usize), String> {
    // The public API records the last start tag as it emits it. Consume a synthetic
    // start tag first, verifying that it consists of exactly the requested name. The
    // prefix affects positions, which are outside this count-only comparison.
    let mut tokenizer = if let Some(name) = last {
        let mut t = Tokenizer::new(&format!("<{name}>{input}"));
        match t.next_token() {
            Token::StartTag(tag)
                if tag.name == name && tag.attrs.is_empty() && !tag.self_closing && t.take_errors().is_empty() => {}
            _ => return Err(format!("could not initialize lastStartTag {name:?}")),
        }
        t
    } else {
        Tokenizer::new(input)
    };
    tokenizer.set_state(initial);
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
    Ok((normalize(tokens), tokenizer.take_errors().len()))
}

fn skipped(id: String, reason: &str) -> Case {
    Case {
        id,
        output: Outcome::Skip(reason.to_owned()),
        errors: Outcome::Skip(reason.to_owned()),
    }
}

fn evaluate(id: String, test: &Test, initial: TokenizerState) -> Result<Case, String> {
    let mut expected = test.output.clone();
    let mut expected_errors = test.errors.len();
    // Older format files interleave "ParseError" markers with output tokens.
    expected.retain(|v| {
        if v == "ParseError" {
            expected_errors += 1;
            false
        } else {
            true
        }
    });
    let input = if test.double_escaped {
        match unescape(&test.input) {
            Ok(input) => input,
            Err(reason) => return Ok(skipped(id, reason)),
        }
    } else {
        test.input.clone()
    };
    let (actual, count) = tokenize(&preprocess(&input), initial, test.last_start_tag.as_deref())?;
    let errors = if count == expected_errors {
        Outcome::Pass
    } else {
        Outcome::Fail(format!("expected {expected_errors} errors, got {count}"))
    };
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
    Ok(Case { id, output, errors })
}

fn case_ids(ordinal: usize, states: &InitialStates) -> Result<Vec<(String, TokenizerState)>, String> {
    if states.names.is_empty() {
        return Err(format!("tokenizer case {ordinal} has no initial states"));
    }
    states
        .names
        .iter()
        .map(|name| {
            let initial = state(name)?;
            let short = name.trim_end_matches(" state").replace(' ', "-");
            Ok((format!("{ordinal}@{short}"), initial))
        })
        .collect()
}

pub(crate) fn run(source: &str) -> Result<Vec<Case>, String> {
    let suite: Suite = serde_json::from_str(source).map_err(|e| format!("invalid tokenizer .test: {e}"))?;
    let mut cases = Vec::new();
    for (i, test) in suite.tests.iter().enumerate() {
        for (id, initial) in case_ids(i + 1, &test.states)? {
            cases.push(evaluate(id, test, initial)?);
        }
    }
    // xmlViolationTests test an optional alteration of the HTML token stream for XML
    // tree APIs. The engine exposes the HTML tokenizer only.
    for (i, states) in suite.xml_tests.iter().enumerate() {
        for (id, _) in case_ids(i + 1, states)? {
            cases.push(skipped(
                format!("xml-{id}"),
                "XML violation policy outside the HTML tokenizer",
            ));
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
        assert_eq!(cases[1].id, "1@RAWTEXT");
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
    fn unrepresentable_input_and_xml_policies_count_as_skips() {
        let cases = run(r#"{"tests":[{"doubleEscaped":true,"input":"\\uDFFF","output":[]}],"xmlViolationTests":[{}]}"#)
            .unwrap();
        assert_eq!(cases.len(), 2);
        assert!(
            cases
                .iter()
                .all(|case| matches!(case.output, Outcome::Skip(_)) && matches!(case.errors, Outcome::Skip(_)))
        );
    }

    #[test]
    fn legacy_parse_errors_are_counted_beside_the_tokens() {
        let cases = run(r#"{"tests":[{"input":"a</>b","output":[["Character","a"],"ParseError",["Character","b"]]}]}"#)
            .unwrap();
        assert!(matches!(cases[0].output, Outcome::Pass));
        assert!(matches!(cases[0].errors, Outcome::Pass));
    }

    #[test]
    fn rejects_missing_output_and_empty_suites() {
        assert!(run(r#"{"tests":[{"input":"unscored"}]}"#).is_err());
        assert!(run(r#"{"tests":[]}"#).is_err());
        assert!(run(r#"{"tests":[{"initialStates":[],"input":"","output":[]}]}"#).is_err());
    }
}
