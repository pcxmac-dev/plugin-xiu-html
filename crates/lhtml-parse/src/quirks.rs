// Third-party text: the DOCTYPE public and system identifier lists below are copied from the WHATWG HTML Standard
// (13.2.6.4.1, the "initial" insertion mode). Copyright © WHATWG (Apple, Google, Mozilla, Microsoft); these portions
// are under the BSD 3-Clause License, whose notice is in this repository's LICENSE.md. The rest of the file is 0BSD.

//! The document's mode from its DOCTYPE: the "initial" insertion mode's lists (HTML 13.2.6.4.1).
//!
//! This is how one parser serves HTML 2.0 through the Living Standard (D13): pages written to
//! old DOCTYPEs, or to none, get quirks mode; XHTML 1.0 and HTML 4.01's transitional and
//! frameset DOCTYPEs get limited-quirks mode; `<!DOCTYPE html>` gets no-quirks mode.

use lhtml_dom::QuirksMode;

/// A DOCTYPE token as the tokenizer gives it: an identifier is `None` when the DOCTYPE did
/// not give one at all, which is not the same as an empty one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DoctypeInfo<'a> {
    pub name: Option<&'a str>,
    pub public_id: Option<&'a str>,
    pub system_id: Option<&'a str>,
    pub force_quirks: bool,
}

/// Public identifiers whose DOCTYPE puts a document in quirks mode, whatever follows them.
const QUIRKS_PUBLIC_PREFIXES: &[&str] = &[
    "+//silmaril//dtd html pro v0r11 19970101//",
    "-//as//dtd html 3.0 aswedit + extensions//",
    "-//advasoft ltd//dtd html 3.0 aswedit + extensions//",
    "-//ietf//dtd html 2.0 level 1//",
    "-//ietf//dtd html 2.0 level 2//",
    "-//ietf//dtd html 2.0 strict level 1//",
    "-//ietf//dtd html 2.0 strict level 2//",
    "-//ietf//dtd html 2.0 strict//",
    "-//ietf//dtd html 2.0//",
    "-//ietf//dtd html 2.1e//",
    "-//ietf//dtd html 3.0//",
    "-//ietf//dtd html 3.2 final//",
    "-//ietf//dtd html 3.2//",
    "-//ietf//dtd html 3//",
    "-//ietf//dtd html level 0//",
    "-//ietf//dtd html level 1//",
    "-//ietf//dtd html level 2//",
    "-//ietf//dtd html level 3//",
    "-//ietf//dtd html strict level 0//",
    "-//ietf//dtd html strict level 1//",
    "-//ietf//dtd html strict level 2//",
    "-//ietf//dtd html strict level 3//",
    "-//ietf//dtd html strict//",
    "-//ietf//dtd html//",
    "-//metrius//dtd metrius presentational//",
    "-//microsoft//dtd internet explorer 2.0 html strict//",
    "-//microsoft//dtd internet explorer 2.0 html//",
    "-//microsoft//dtd internet explorer 2.0 tables//",
    "-//microsoft//dtd internet explorer 3.0 html strict//",
    "-//microsoft//dtd internet explorer 3.0 html//",
    "-//microsoft//dtd internet explorer 3.0 tables//",
    "-//netscape comm. corp.//dtd html//",
    "-//netscape comm. corp.//dtd strict html//",
    "-//o'reilly and associates//dtd html 2.0//",
    "-//o'reilly and associates//dtd html extended 1.0//",
    "-//o'reilly and associates//dtd html extended relaxed 1.0//",
    "-//sq//dtd html 2.0 hotmetal + extensions//",
    "-//softquad software//dtd hotmetal pro 6.0::19990601::extensions to html 4.0//",
    "-//softquad//dtd hotmetal pro 4.0::19971010::extensions to html 4.0//",
    "-//spyglass//dtd html 2.0 extended//",
    "-//sun microsystems corp.//dtd hotjava html//",
    "-//sun microsystems corp.//dtd hotjava strict html//",
    "-//w3c//dtd html 3 1995-03-24//",
    "-//w3c//dtd html 3.2 draft//",
    "-//w3c//dtd html 3.2 final//",
    "-//w3c//dtd html 3.2//",
    "-//w3c//dtd html 3.2s draft//",
    "-//w3c//dtd html 4.0 frameset//",
    "-//w3c//dtd html 4.0 transitional//",
    "-//w3c//dtd html experimental 19960712//",
    "-//w3c//dtd html experimental 970421//",
    "-//w3c//dtd w3 html//",
    "-//w3o//dtd w3 html 3.0//",
    "-//webtechs//dtd mozilla html 2.0//",
    "-//webtechs//dtd mozilla html//",
];

/// Public identifiers that put a document in quirks mode only when they are the whole
/// identifier.
const QUIRKS_PUBLIC_EXACT: &[&str] = &[
    "-//w3o//dtd w3 html strict 3.0//en//",
    "-/w3c/dtd html 4.0 transitional/en",
    "html",
];

/// HTML 4.01's transitional and frameset identifiers: quirks without a system identifier,
/// limited quirks with one.
const HTML401_LOOSE_PREFIXES: &[&str] = &[
    "-//w3c//dtd html 4.01 frameset//",
    "-//w3c//dtd html 4.01 transitional//",
];

/// XHTML 1.0's transitional and frameset identifiers: limited quirks.
const XHTML_LIMITED_PREFIXES: &[&str] = &[
    "-//w3c//dtd xhtml 1.0 frameset//",
    "-//w3c//dtd xhtml 1.0 transitional//",
];

const QUIRKS_SYSTEM_EXACT: &str = "http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd";

/// The mode a DOCTYPE puts its document in. Every comparison is ASCII case-insensitive. An
/// `iframe` `srcdoc` document is never in quirks mode.
pub fn quirks_mode_for_doctype(doctype: &DoctypeInfo<'_>, iframe_srcdoc: bool) -> QuirksMode {
    if iframe_srcdoc {
        return QuirksMode::NoQuirks;
    }
    let public = doctype.public_id.map(str::to_ascii_lowercase);
    let system = doctype.system_id.map(str::to_ascii_lowercase);
    let public_starts = |prefixes: &[&str]| {
        public
            .as_deref()
            .is_some_and(|p| prefixes.iter().any(|prefix| p.starts_with(prefix)))
    };
    let quirks = doctype.force_quirks
        || doctype.name != Some("html")
        || public.as_deref().is_some_and(|p| QUIRKS_PUBLIC_EXACT.contains(&p))
        || system.as_deref() == Some(QUIRKS_SYSTEM_EXACT)
        || public_starts(QUIRKS_PUBLIC_PREFIXES)
        || (system.is_none() && public_starts(HTML401_LOOSE_PREFIXES));
    if quirks {
        return QuirksMode::Quirks;
    }
    if public_starts(XHTML_LIMITED_PREFIXES) || (system.is_some() && public_starts(HTML401_LOOSE_PREFIXES)) {
        return QuirksMode::LimitedQuirks;
    }
    QuirksMode::NoQuirks
}

/// The mode of a document that has no DOCTYPE at all ("anything else" in the initial
/// insertion mode).
pub fn quirks_mode_without_doctype(iframe_srcdoc: bool) -> QuirksMode {
    if iframe_srcdoc {
        QuirksMode::NoQuirks
    } else {
        QuirksMode::Quirks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(name: &str, public: Option<&str>, system: Option<&str>) -> QuirksMode {
        let doctype = DoctypeInfo {
            name: Some(name),
            public_id: public,
            system_id: system,
            force_quirks: false,
        };
        quirks_mode_for_doctype(&doctype, false)
    }

    #[test]
    fn the_living_standard_is_no_quirks() {
        assert_eq!(mode("html", None, None), QuirksMode::NoQuirks);
        assert_eq!(mode("html", None, Some("about:legacy-compat")), QuirksMode::NoQuirks);
        assert_eq!(
            mode(
                "html",
                Some("-//W3C//DTD HTML 4.01//EN"),
                Some("http://www.w3.org/TR/html4/strict.dtd")
            ),
            QuirksMode::NoQuirks
        );
    }

    #[test]
    fn html_2_and_3_2_are_quirks() {
        assert_eq!(
            mode("html", Some("-//IETF//DTD HTML 2.0//EN"), None),
            QuirksMode::Quirks
        );
        assert_eq!(
            mode("HTML", Some("-//W3C//DTD HTML 3.2 Final//EN"), None),
            QuirksMode::Quirks
        );
        assert_eq!(mode("html", Some("HTML"), None), QuirksMode::Quirks);
        assert_eq!(mode("svg", None, None), QuirksMode::Quirks);
    }

    #[test]
    fn html_4_01_transitional_depends_on_the_system_identifier() {
        let public = Some("-//W3C//DTD HTML 4.01 Transitional//EN");
        assert_eq!(mode("html", public, None), QuirksMode::Quirks);
        assert_eq!(
            mode("html", public, Some("http://www.w3.org/TR/html4/loose.dtd")),
            QuirksMode::LimitedQuirks
        );
    }

    #[test]
    fn xhtml_1_0_transitional_is_limited_quirks() {
        assert_eq!(
            mode("html", Some("-//W3C//DTD XHTML 1.0 Transitional//EN"), None),
            QuirksMode::LimitedQuirks
        );
    }

    #[test]
    fn force_quirks_and_srcdoc() {
        let forced = DoctypeInfo {
            name: Some("html"),
            force_quirks: true,
            ..DoctypeInfo::default()
        };
        assert_eq!(quirks_mode_for_doctype(&forced, false), QuirksMode::Quirks);
        assert_eq!(quirks_mode_for_doctype(&forced, true), QuirksMode::NoQuirks);
        assert_eq!(quirks_mode_without_doctype(false), QuirksMode::Quirks);
    }
}
