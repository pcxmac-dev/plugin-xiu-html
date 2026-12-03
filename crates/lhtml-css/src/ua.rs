// Third-party text: UA_STYLESHEET and QUIRKS_STYLESHEET below are copied, in part and adapted, from the WHATWG HTML
// Standard's Rendering section (15.3, 15.4). Copyright © WHATWG (Apple, Google, Mozilla, Microsoft); these portions
// are under the BSD 3-Clause License, whose notice is in this repository's LICENSE.md. The rest of the file is 0BSD.

//! The user agent style sheet: the HTML standard's Rendering section (15), as far as the
//! registry's properties reach.
//!
//! The standard writes it with logical properties (`margin-block`, `padding-inline-start`);
//! until writing modes come, they are written here as the physical properties they are in
//! horizontal, left-to-right text. Rules for properties the registry does not have yet
//! (lists' markers, tables' spacing, form controls, ruby) are added with those properties.

use std::sync::OnceLock;

use lhtml_dom::QuirksMode;

use crate::stylesheet::{Origin, StyleSheet};

/// The HTML standard's UA style sheet (15.3 and 15.4), the subset the registry can say.
pub const UA_STYLESHEET: &str = r#"
@namespace url(http://www.w3.org/1999/xhtml);

/* 15.3.1 Hidden elements */
area, base, basefont, datalist, head, link, meta, noembed,
noframes, param, rp, script, style, template, title {
  display: none;
}
[hidden]:not([hidden=until-found i]) { display: none; }
embed[hidden] { display: inline; height: 0; width: 0; }
input[type=hidden i] { display: none !important; }

/* 15.3.2 The page */
html, body { display: block; }

/* 15.3.3 Flow content */
address, blockquote, center, dialog, div, figure, figcaption, footer, form,
header, hr, legend, listing, main, p, plaintext, pre, search, xmp {
  display: block;
}
blockquote, figure, listing, p, plaintext, pre, xmp {
  margin-top: 1em; margin-bottom: 1em;
}
blockquote, figure { margin-left: 40px; margin-right: 40px; }
address { font-style: italic; }
listing, plaintext, pre, xmp {
  font-family: monospace; white-space: pre;
}
dialog:not([open]) { display: none; }
dialog {
  border-style: solid; border-width: 1px; padding: 1em;
  background-color: white; color: black;
}
center { text-align: center; }

/* 15.3.4 Phrasing content */
cite, dfn, em, i, var { font-style: italic; }
b, strong { font-weight: bolder; }
code, kbd, samp, tt { font-family: monospace; }
big { font-size: larger; }
small { font-size: smaller; }
:link { color: #0000EE; }
:visited { color: #551A8B; }
mark { background-color: yellow; color: black; }
nobr { white-space: nowrap; }
wbr { display: inline; }

/* 15.3.6 Sections and headings */
article, aside, h1, h2, h3, h4, h5, h6, hgroup, nav, section {
  display: block;
}
h1 { margin-top: 0.67em; margin-bottom: 0.67em; font-size: 2.00em; font-weight: bold; }
h2 { margin-top: 0.83em; margin-bottom: 0.83em; font-size: 1.50em; font-weight: bold; }
h3 { margin-top: 1.00em; margin-bottom: 1.00em; font-size: 1.17em; font-weight: bold; }
h4 { margin-top: 1.33em; margin-bottom: 1.33em; font-size: 1.00em; font-weight: bold; }
h5 { margin-top: 1.67em; margin-bottom: 1.67em; font-size: 0.83em; font-weight: bold; }
h6 { margin-top: 2.33em; margin-bottom: 2.33em; font-size: 0.67em; font-weight: bold; }

/* 15.3.7 Lists */
dir, dd, dl, dt, menu, ol, ul { display: block; }
li { display: list-item; text-align: match-parent; }
ol, ul, menu, dir { list-style-type: disc; }
ol { list-style-type: decimal; }
dir, dl, menu, ol, ul { margin-top: 1em; margin-bottom: 1em; }
:is(dir, dl, menu, ol, ul) :is(dir, dl, menu, ol, ul) { margin-top: 0; margin-bottom: 0; }
dd { margin-left: 40px; }
dir, menu, ol, ul { padding-left: 40px; }

/* 15.3.8 Tables */
table { display: table; }
caption { display: table-caption; }
colgroup, colgroup[hidden] { display: table-column-group; }
col, col[hidden] { display: table-column; }
thead, thead[hidden] { display: table-header-group; }
tbody, tbody[hidden] { display: table-row-group; }
tfoot, tfoot[hidden] { display: table-footer-group; }
tr, tr[hidden] { display: table-row; }
td, th { display: table-cell; }
table { box-sizing: border-box; border-spacing: 2px; border-collapse: separate; text-indent: initial; }
td, th { padding: 1px; }
th { font-weight: bold; }
caption { text-align: center; }
thead, tbody, tfoot, table > tr { vertical-align: middle; }
tr, td, th { vertical-align: inherit; }
table, td, th { border-color: gray; }

/* 15.3.10 Form controls (the rest comes with the controls) */
input, select, button, textarea { display: inline-block; }

/* 15.3.11 The hr element */
hr {
  color: gray;
  border-style: inset;
  border-width: 1px;
  margin: 0.5em auto;
  overflow: hidden;
}

/* 15.3.12 The fieldset and legend elements */
fieldset {
  display: block;
  margin-left: 2px; margin-right: 2px;
  border: groove 2px gray; /* ThreeDFace in the standard: system colours come with forms */
  padding: 0.35em 0.75em 0.625em;
}
legend { padding-left: 2px; padding-right: 2px; }

/* 15.4 Replaced elements */
iframe { border: 2px inset; }
video { object-fit: contain; }

body { margin: 8px; }
"#;

/// The rules the standard adds in quirks mode (15.3.3, 15.3.8).
pub const QUIRKS_STYLESHEET: &str = r#"
form { margin-bottom: 1em; }
table {
  font-weight: initial;
  font-style: initial;
  font-size: initial;
  line-height: initial;
  white-space: initial;
  text-align: initial;
}
"#;

/// The UA style sheet, parsed once.
pub fn ua_stylesheet() -> &'static StyleSheet {
    static SHEET: OnceLock<StyleSheet> = OnceLock::new();
    SHEET.get_or_init(|| StyleSheet::parse(UA_STYLESHEET, Origin::UserAgent, None, QuirksMode::NoQuirks))
}

/// The quirks-mode additions, parsed once.
pub fn quirks_stylesheet() -> &'static StyleSheet {
    static SHEET: OnceLock<StyleSheet> = OnceLock::new();
    SHEET.get_or_init(|| StyleSheet::parse(QUIRKS_STYLESHEET, Origin::UserAgent, None, QuirksMode::Quirks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ua_sheet_parses_with_every_rule_kept() {
        let sheet = ua_stylesheet();
        assert_eq!(sheet.dropped_rules, 0, "a UA rule's selector did not parse");
        // the properties the registry does not have yet are the known gaps, listed here so
        // a new property removes its name
        let unknown: Vec<&str> = sheet.unknown_properties.iter().map(String::as_str).collect();
        assert_eq!(
            unknown,
            vec![
                "list-style-type",
                "border-spacing",
                "border-collapse",
                "text-indent",
                "vertical-align",
                "overflow",
                "object-fit",
            ]
        );
        assert_eq!(quirks_stylesheet().dropped_rules, 0);
    }
}
