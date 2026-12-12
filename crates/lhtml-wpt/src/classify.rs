//! File classification in manifest order. Counts of generated items are estimates.

use crate::meta::Fields;
use crate::{resolve, xht};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classification {
    pub kind: &'static str,
    pub reference: bool,
    pub flags: Vec<&'static str>,
    pub method: &'static str,
    pub relations: usize,
    pub items: usize,
}

struct Name<'a> {
    dir: &'a str,
    file: &'a str,
    stem: &'a str,
    ext: &'a str,
    type_flag: &'a str,
    meta_flags: Vec<&'a str>,
}

impl<'a> Name<'a> {
    fn new(id: &'a str) -> Self {
        let path = id.trim_start_matches('/');
        let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
        let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
        // sourcefile.py:236-247: type and meta flags come from the last hyphenated part.
        let (type_flag, meta) = match stem.rsplit_once('-') {
            Some((_, last)) => last.split_once('.').unwrap_or((last, "")),
            None => ("", stem.split_once('.').map_or("", |(_, s)| s)),
        };
        Self {
            dir,
            file,
            stem,
            ext,
            type_flag,
            meta_flags: meta.split('.').filter(|s| !s.is_empty()).collect(),
        }
    }
    fn in_dir(&self, name: &str) -> bool {
        self.dir.split('/').any(|d| d == name)
    }
    fn reference(&self) -> bool {
        // sourcefile.py:47, 420-424: (^|[-_])(not)?ref[0-9]*([-_]|$)
        self.in_dir("reference")
            || self.stem.split(['-', '_']).any(|part| {
                part.strip_prefix("notref")
                    .or_else(|| part.strip_prefix("ref"))
                    .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
            })
    }
    fn markup(&self) -> bool {
        matches!(self.ext, "html" | "htm" | "svg" | "xht" | "xml" | "xhtml")
    }
    fn js_flag(&self, flag: &str) -> bool {
        self.ext == "js" && self.meta_flags.contains(&flag)
    }
    fn name_flags(&self) -> Vec<&'static str> {
        ["sub", "https", "h2", "www", "tentative", "optional"]
            .into_iter()
            .filter(|f| self.meta_flags.contains(f) || (*f == "tentative" && self.in_dir("tentative")))
            .collect()
    }
    fn by_name(&self) -> Option<&'static str> {
        let under = |dir: &str| self.dir == dir || self.dir.strip_prefix(dir).is_some_and(|s| s.starts_with('/'));
        // sourcefile.py:323-445 and manifest_items:995-1106. "Non-test" files
        // become support items; a reference name is not a type.
        if self.dir.is_empty()
            || self.file.starts_with('.')
            || self.file.starts_with("MANIFEST")
            || matches!(self.file, "META.yml" | "WEB_FEATURES.yml")
            || matches!(self.ext, "headers" | "ini")
            || under("common")
            || under("css21/archive")
            || under("css/CSS2/archive")
            || under("css/common")
            || ["resources", "support", "tools"].into_iter().any(|d| self.in_dir(d))
        {
            return Some("support");
        }
        if self.type_flag == "manual" {
            return Some("manual");
        }
        if under("conformance-checkers") {
            // These literals are those in sourcefile.py:351-359 at the pin.
            return Some(if matches!(self.type_flag, "is-valid" | "no-valid") {
                "conformancechecker"
            } else {
                "support"
            });
        }
        let py = self.ext == "py" && !matches!(self.file, "__init__.py" | "conftest.py");
        if py && (under("webdriver") || under("infrastructure/webdriver")) {
            return Some("wdspec");
        }
        if py && self.in_dir("aamtests") {
            return Some("aamtest");
        }
        if self.type_flag == "visual" {
            return Some("visual");
        }
        if self.markup() && (self.type_flag == "crash" || self.in_dir("crashtests")) {
            return Some("crashtest");
        }
        if self.markup() && (self.type_flag == "print" || self.in_dir("print")) {
            return Some("print-reftest");
        }
        if ["any", "worker", "window", "extension"]
            .into_iter()
            .any(|flag| self.js_flag(flag))
        {
            return Some("testharness");
        }
        if self.markup() || (self.ext == "js" && self.in_dir("test262")) {
            None
        } else {
            Some("support")
        }
    }
}

/// Whether the classifier needs the file's contents. Binaries and support assets
/// can be inventoried from their names without opening them.
pub fn needs_bytes(path: &str) -> bool {
    matches!(Name::new(path).by_name(), None | Some("print-reftest" | "testharness"))
}

fn script_items(n: &Name<'_>, bytes: &[u8]) -> usize {
    // sourcefile.py:60-171, 737-770, 1090-1167. Only a leading run of META lines
    // participates. The inventory reports this separately from the file count.
    let mut variants = 0;
    let mut global = None;
    let source = String::from_utf8_lossy(bytes);
    for line in source.lines() {
        let Some((key, value)) = line
            .strip_prefix("//")
            .and_then(|s| s.trim_start().strip_prefix("META:"))
            .and_then(|s| s.trim_start().split_once('='))
        else {
            break;
        };
        if key == "variant" {
            variants += 1
        }
        if key == "global" && global.is_none() {
            global = Some(value.trim())
        }
    }
    if !n.js_flag("any") {
        return variants.max(1);
    }
    let mut scopes = BTreeSet::new();
    let default = "window,dedicatedworker";
    for scope in global
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .split(',')
        .map(str::trim)
    {
        match scope {
            "worker" => scopes.extend(["serviceworker", "dedicatedworker", "sharedworker"]),
            "shadowrealm" => scopes.extend([
                "shadowrealm-in-window",
                "shadowrealm-in-shadowrealm",
                "shadowrealm-in-dedicatedworker",
                "shadowrealm-in-sharedworker",
                "shadowrealm-in-serviceworker",
                "shadowrealm-in-audioworklet",
            ]),
            "window"
            | "window-module"
            | "serviceworker"
            | "serviceworker-module"
            | "sharedworker"
            | "sharedworker-module"
            | "dedicatedworker"
            | "dedicatedworker-module"
            | "worker-module"
            | "jsshell"
            | "shadowrealm-in-window"
            | "shadowrealm-in-shadowrealm"
            | "shadowrealm-in-dedicatedworker"
            | "shadowrealm-in-sharedworker"
            | "shadowrealm-in-serviceworker"
            | "shadowrealm-in-audioworklet" => {
                scopes.insert(scope);
            }
            _ => {}
        }
    }
    variants.max(1) * scopes.len()
}

/// Classify a root-relative WPT file. No filesystem or environment access.
pub fn classify(path: &str, bytes: &[u8]) -> Result<Classification, String> {
    let n = Name::new(path);
    let by_name = n.by_name();
    let mut c = Classification {
        kind: by_name.unwrap_or("support"),
        reference: n.reference(),
        flags: n.name_flags(),
        method: "name",
        relations: 0,
        items: 1,
    };
    if by_name == Some("testharness") {
        c.items = script_items(&n, bytes);
        return Ok(c);
    }
    if by_name.is_some() && by_name != Some("print-reftest") {
        return Ok(c);
    }
    if n.ext == "js" {
        // sourcefile.py:1167-1203 and test262.py:61-87. Only frontmatter presence
        // is used to recognise the file. We do not validate YAML or expand it.
        let src = String::from_utf8_lossy(bytes);
        let header = src
            .split_once("/*---")
            .is_some_and(|(_, suffix)| suffix.contains("---*/"));
        c.kind = if !n.file.ends_with("_FIXTURE.js") && header {
            "test262"
        } else {
            "support"
        };
        c.method = "test262-frontmatter";
        return Ok(c);
    }
    let url = resolve::document_url(path).map_err(|e| e.to_string())?;
    // sourcefile.py:186-205 dispatches XHTML/XML and SVG to an XML parser.
    // Use the same eligibility decision as the runner for the XHT subset.
    let (doc, method) = if matches!(n.ext, "xht" | "xhtml") {
        match xht::prepare(path, bytes, &url) {
            Ok(p) => (p.document, p.mode),
            Err(_) => (lhtml_parse::parse_document(bytes, "text/html", url), "approx"),
        }
    } else {
        let method = if matches!(n.ext, "svg" | "xml") {
            "approx"
        } else {
            "html"
        };
        let parsed = lhtml_parse::parse(bytes, "text/html", url, &Default::default());
        let method = if parsed.tree_limit.is_some() { "approx" } else { method };
        (parsed.document, method)
    };
    let m = Fields::read(&doc);
    c.method = method;
    // sourcefile.py:1199-1258. CSS manual precedes testharness, testharness
    // precedes reference links, and CSS visual comes after both.
    c.kind = if by_name == Some("print-reftest") {
        "print-reftest"
    } else if !c.reference
        && [
            "animated",
            "font",
            "history",
            "interact",
            "paged",
            "speech",
            "userstyle",
        ]
        .iter()
        .any(|f| m.flags.contains(*f))
    {
        "manual"
    } else if m.testharness {
        "testharness"
    } else if !m.references.is_empty() {
        "reftest"
    } else if m.spec && !c.reference {
        "visual"
    } else if m.spec {
        "spec"
    } else {
        "support"
    };
    if matches!(c.kind, "reftest" | "print-reftest") {
        c.relations = m.references.len()
    }
    if matches!(c.kind, "testharness" | "reftest") {
        c.items = m.variants.max(1)
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINKS: &[u8] = b"<link rel=match href=a>";
    #[test]
    fn name_order_and_reference_attribute() {
        for id in [
            "/x/__dir__.headers",
            "/x/y.ini",
            "/x/META.yml",
            "/x/WEB_FEATURES.yml",
            "/x/MANIFEST.local",
            "/x/.hidden",
            "/x/support/x-manual.html",
            "/css/CSS2/archive/y.html",
        ] {
            assert_eq!(classify(id, LINKS).unwrap().kind, "support", "{id}");
        }
        for (id, kind) in [
            ("/x/print/x-manual.html", "manual"),
            ("/webdriver/y.py", "wdspec"),
            ("/x/aamtests/t.py", "aamtest"),
            ("/x/crashtests/x-visual.html", "visual"),
            ("/x/print/x-crash.html", "crashtest"),
            ("/x/y-print.html", "print-reftest"),
            ("/x/y.window.js", "testharness"),
        ] {
            assert_eq!(classify(id, LINKS).unwrap().kind, kind, "{id}");
        }
        let r = classify("/x/reference/x.html", LINKS).unwrap();
        assert!(r.reference && r.kind == "reftest");
        for (id, is_ref) in [
            ("/x/y-notref2.html", true),
            ("/x/y_ref-1.html", true),
            ("/x/preferred.html", false),
        ] {
            assert_eq!(classify(id, LINKS).unwrap().reference, is_ref);
        }
        assert_eq!(
            classify("/x/tentative/t.www.optional.sub.html", LINKS).unwrap().flags,
            ["sub", "www", "tentative", "optional"]
        );
    }
    #[test]
    fn content_order_and_unvalidated_items() {
        let input = "<script src=/resources/testharness.js></script><link rel=match href=a>";
        assert_eq!(classify("/x/t.html", input.as_bytes()).unwrap().kind, "testharness");
        assert_eq!(
            classify(
                "/x/t.html",
                format!("<meta name=flags content=paged>{input}").as_bytes()
            )
            .unwrap()
            .kind,
            "manual"
        );
        assert_eq!(classify("/x/t.html", b"<link rel=help href=x>").unwrap().kind, "visual");
        assert_eq!(
            classify("/x/t-ref.html", b"<link rel=help href=x>").unwrap().kind,
            "spec"
        );
        assert_eq!(
            classify(
                "/x/t.any.js",
                b"// META: global=worker,window\n// META: variant=?a\n// META: variant=?b\n"
            )
            .unwrap()
            .items,
            8
        );
        assert_eq!(classify("/x/t.any.js", b"").unwrap().items, 2);
        assert_eq!(classify("/x/t.svg", b"<svg/>").unwrap().method, "approx");
    }
}
