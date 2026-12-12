//! The HTML parser: the WHATWG HTML Living Standard's parsing algorithm, one parser for every
//! version of HTML from 2.0 to the Living Standard (D13).
//!
//! # What this crate owns
//!
//! - Turning a document's bytes, its media type and its URL into an `lhtml-dom`
//!   [`Document`]: the encoding sniffing algorithm ([`encoding`]: BOM, the transport
//!   layer's `charset`, the `<meta>` prescan, a default), decoding with `encoding_rs`,
//!   input preprocessing ([`input`]), the tokenizer ([`tokenizer`]) and tree construction
//!   ([`tree_builder`]).
//! - The document's quirks mode, chosen from its DOCTYPE ([`quirks`]): there is no parser
//!   per HTML version, so a page written to HTML 3.2 and one written to the Living Standard
//!   go through the same code, and the DOCTYPE picks quirks, limited-quirks or no-quirks.
//! - Parse errors, collected and returned with the document ([`ParseError`]); a parse
//!   error never stops a parse, as the standard says.
//!
//! # What it must not do
//!
//! - Run or keep script: there is no script engine (D13), so the scripting flag is always
//!   off ([`SCRIPTING`]): `<script>` contents are kept as text and never run, and
//!   `<noscript>` contents are parsed as markup, as in a browser with scripting turned off.
//! - Fetch anything (that is the engine's, through `lhtml-resource`), or style, lay out or
//!   paint.
//!
//! # State of this crate (0.1.0)
//!
//! The interfaces are the standard's: every tokenizer state ([`tokenizer::TokenizerState`]),
//! every insertion mode ([`tree_builder::InsertionMode`]) and every named parse error
//! ([`ParseErrorCode`]); documents ([`parse`]) and fragments ([`parse_fragment`], for
//! html5lib-tests' `#document-fragment` cases). Encoding sniffing, "change the encoding"
//! for a `<meta>` the prescan did not reach, and the quirks-mode choice are implemented.
//! The tokenizer and tree builder are a working stub for well-formed pages (implied `html`,
//! `head`, `body` and `tbody`, `p` and list items closed as the standard closes them, raw
//! text elements, SVG and MathML namespaces and their CDATA sections, a small character
//! reference table); the full algorithms, checked against html5lib-tests, are the next step
//! (O14, T32).

#![forbid(unsafe_code)]

mod checked_export;
pub use checked_export::CheckedHtml;

pub mod encoding;
mod entities;
mod errors;
pub mod input;
pub mod quirks;
pub mod tokenizer;
pub mod tree_builder;

pub use encoding::{Confidence, EncodingDecision, EncodingSniffer, EncodingSource, WhatwgSniffer};
pub use errors::{ParseError, ParseErrorCode, SourcePosition};
pub use lhtml_dom::{Document, NodeId, QualName, QuirksMode, TreeLimits};
pub use tree_builder::MAX_TREE_DEPTH;

use encoding_rs::Encoding;
use url::Url;

use crate::tokenizer::{Token, Tokenizer};
use crate::tree_builder::{TreeBuilder, TreeBuilderOptions, fragment_tokenizer_state};

/// The parser's scripting flag. plugin-xiu-html has no script engine (D13), so it is always
/// off: `<noscript>` is parsed as markup and rendered, `<script>` is kept as text.
pub const SCRIPTING: bool = false;

/// How to parse.
#[derive(Clone, Debug)]
pub struct ParseOptions {
    /// The encoding used when neither a BOM, the transport layer nor the `<meta>` prescan
    /// names one: HTML's "implementation-defined or user-specified default". windows-1252
    /// (the standard's suggestion for most locales, and what pages from HTML's first
    /// versions were mostly written in) unless the caller knows better.
    pub default_encoding: &'static Encoding,
    /// An encoding the user chose, used whatever the document says (a BOM still wins, as
    /// the standard has it).
    pub override_encoding: Option<&'static Encoding>,
    /// Whether the document is an `iframe` `srcdoc` document, which is never in quirks mode.
    pub iframe_srcdoc: bool,
    /// The most parse errors kept; the rest are only counted ([`Parsed::errors_dropped`]).
    pub max_errors: usize,
    /// Arena limits enforced during tree construction.
    pub tree_limits: TreeLimits,
}

/// The first insertion the parser could not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeLimit {
    Nodes,
    TextBytes,
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions {
            default_encoding: encoding_rs::WINDOWS_1252,
            override_encoding: None,
            iframe_srcdoc: false,
            max_errors: 1000,
            tree_limits: TreeLimits::default(),
        }
    }
}

/// A parsed document and what the parse learned on the way.
#[derive(Clone, Debug)]
pub struct Parsed {
    pub document: Document,
    /// The parse errors, in the order they were found (at most
    /// [`ParseOptions::max_errors`]).
    pub errors: Vec<ParseError>,
    /// How many more parse errors were found than were kept.
    pub errors_dropped: usize,
    /// Why tree construction stopped early, independent of the parse error retention limit.
    pub tree_limit: Option<TreeLimit>,
    /// The encoding the bytes were decoded with.
    pub encoding: &'static Encoding,
    /// How sure the parser was of it.
    pub confidence: Confidence,
}

/// Parses a document's bytes, given its media type (`text/html; charset=utf-8`; the
/// `charset` parameter is the transport layer's encoding) and its URL, which is its base URL
/// until a `<base href>` says otherwise. Parse errors are dropped; [`parse`] keeps them.
pub fn parse_document(bytes: &[u8], content_type: &str, base_url: Url) -> Document {
    parse(bytes, content_type, base_url, &ParseOptions::default()).document
}

/// Parses a document's bytes, keeping the parse errors and the encoding decision.
///
/// When the encoding was a guess (the prescan's or the default: a tentative confidence) and
/// a `<meta>` the prescan did not reach names another, the standard's "change the encoding"
/// applies: the bytes are parsed again with that encoding, now certain.
pub fn parse(bytes: &[u8], content_type: &str, base_url: Url, options: &ParseOptions) -> Parsed {
    let transport = encoding::charset_from_content_type(content_type);
    let sniffer = WhatwgSniffer {
        default: options.default_encoding,
        override_encoding: options.override_encoding,
    };
    let decision = sniffer.sniff(bytes, transport.as_deref());
    let text = input::decode(bytes, decision.encoding);
    let (mut parsed, request) = parse_text(&text, base_url.clone(), options);
    parsed.encoding = decision.encoding;
    parsed.confidence = decision.confidence;
    let utf16 = decision.encoding == encoding_rs::UTF_16BE || decision.encoding == encoding_rs::UTF_16LE;
    if decision.confidence == Confidence::Tentative && !utf16 {
        match request {
            Some(new) if new != decision.encoding => {
                let text = input::decode(bytes, new);
                parsed = parse_text(&text, base_url, options).0;
                parsed.encoding = new;
                parsed.confidence = Confidence::Certain;
            }
            // the same encoding: now certain
            Some(_) => parsed.confidence = Confidence::Certain,
            None => {}
        }
    }
    let name = parsed.encoding.name();
    parsed.document.set_encoding(name);
    parsed
}

/// Parses text that is already decoded (the encoding is then irrelevant).
pub fn parse_str(text: &str, base_url: Url, options: &ParseOptions) -> Parsed {
    parse_text(text, base_url, options).0
}

/// A parsed fragment ([`parse_fragment`]).
#[derive(Clone, Debug)]
pub struct ParsedFragment {
    /// The document the fragment was parsed into: its root `html` element holds the
    /// fragment.
    pub document: Document,
    /// The fragment's parent (the fragment is its children). If its scaffold exceeds the
    /// node limit, this is the empty document node.
    pub root: NodeId,
    pub errors: Vec<ParseError>,
    pub errors_dropped: usize,
    /// Why tree construction stopped early, independent of the parse error retention limit.
    pub tree_limit: Option<TreeLimit>,
}

/// Parses text as the contents of a `context` element (the HTML fragment parsing
/// algorithm, 13.4; html5lib-tests' `#document-fragment` cases): the tokenizer starts in
/// the context's state (RCDATA in `title`, RAWTEXT in `style`, ...), the insertion mode is
/// reset from it (running the table and template modes in fragments), and the result is the
/// root element's children. The context is a detached element in no-quirks mode; a `form`
/// context sets the parser's form pointer, while any other context is parsed outside any
/// `form`.
pub fn parse_fragment(context: QualName, text: &str, base_url: Url, options: &ParseOptions) -> ParsedFragment {
    parse_fragment_in_context(context, Vec::new(), false, text, Document::new(base_url), options)
}

fn parse_fragment_in_context(
    context: QualName,
    attrs: Vec<lhtml_dom::Attribute>,
    in_form: bool,
    text: &str,
    document: Document,
    options: &ParseOptions,
) -> ParsedFragment {
    let state = fragment_tokenizer_state(&context);
    let builder_options = TreeBuilderOptions {
        iframe_srcdoc: options.iframe_srcdoc,
        limits: options.tree_limits,
    };
    let builder = TreeBuilder::fragment_in_context(document, builder_options, context, attrs, in_form);
    let root = builder.fragment_root().unwrap_or(NodeId::DOCUMENT);
    let (parsed, _) = run(builder, text, state, options);
    ParsedFragment {
        document: parsed.document,
        root,
        errors: parsed.errors,
        errors_dropped: parsed.errors_dropped,
        tree_limit: parsed.tree_limit,
    }
}

/// A document from text, and the encoding a `<meta>` asked for.
fn parse_text(text: &str, base_url: Url, options: &ParseOptions) -> (Parsed, Option<&'static Encoding>) {
    let builder_options = TreeBuilderOptions {
        iframe_srcdoc: options.iframe_srcdoc,
        limits: options.tree_limits,
    };
    let builder = TreeBuilder::new(Document::new(base_url), builder_options);
    run(builder, text, tokenizer::TokenizerState::Data, options)
}

/// The tokenizer feeding the tree builder, one token at a time, each answer (a state, the
/// CDATA hook) applied before the next token is read.
fn run(
    mut builder: TreeBuilder,
    text: &str,
    state: tokenizer::TokenizerState,
    options: &ParseOptions,
) -> (Parsed, Option<&'static Encoding>) {
    let preprocessed = input::preprocess(text);
    let mut tokenizer = Tokenizer::new(&preprocessed);
    tokenizer.set_state(state);
    tokenizer.errors.set_limit(options.max_errors);
    builder.errors.set_limit(options.max_errors);
    while builder.limit_reached().is_none() {
        tokenizer.set_cdata_allowed(builder.adjusted_current_node_is_foreign());
        let token = tokenizer.next_token();
        let at_end = token == Token::Eof;
        if let Some(state) = builder.process(token, tokenizer.position()) {
            tokenizer.set_state(state);
        }
        if at_end {
            break;
        }
    }
    let request = builder.encoding_request();
    let tree_limit = builder.limit_reached();
    let dropped = tokenizer.errors.dropped + builder.errors.dropped;
    let (document, mut errors) = builder.finish();
    let mut all = tokenizer.take_errors();
    all.append(&mut errors);
    all.sort_by_key(|e| e.position);
    let errors_dropped = dropped + all.len().saturating_sub(options.max_errors);
    all.truncate(options.max_errors);
    let parsed = Parsed {
        document,
        errors: all,
        errors_dropped,
        tree_limit,
        encoding: encoding_rs::UTF_8,
        confidence: Confidence::Irrelevant,
    };
    (parsed, request)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url() -> Url {
        Url::parse("file:///page.html").unwrap()
    }

    #[test]
    fn retained_errors_keep_the_sorted_prefix_and_count_both_producers() {
        let input = "<p>x\u{b}</z><p a='\0'>\u{ffff}";
        let full = parse_str(input, url(), &ParseOptions::default());
        assert!(
            full.errors
                .iter()
                .any(|e| e.code == ParseErrorCode::UnexpectedNullCharacter)
        );
        assert!(
            full.errors
                .iter()
                .any(|e| matches!(e.code, ParseErrorCode::TreeConstruction(_)))
        );
        for max_errors in 0..=full.errors.len() {
            let limited = parse_str(
                input,
                url(),
                &ParseOptions {
                    max_errors,
                    ..Default::default()
                },
            );
            assert_eq!(limited.errors, full.errors[..max_errors]);
            assert_eq!(limited.errors_dropped, full.errors.len() - max_errors);
        }
        let mut t = Tokenizer::new(&"\u{80}".repeat(4096));
        t.errors.set_limit(2);
        t.next_token();
        assert_eq!(t.take_errors().len(), 2);
        assert_eq!(t.errors.dropped, 4094);
    }

    #[test]
    fn flat_documents_stop_at_the_node_limit() {
        let options = ParseOptions {
            tree_limits: TreeLimits {
                max_nodes: 12,
                max_text_bytes: 0,
            },
            ..Default::default()
        };
        for (count, limited) in [(8, false), (256, true)] {
            let parsed = parse_str(&"<br>".repeat(count), url(), &options);
            assert_eq!(parsed.document.len(), 12);
            assert_eq!(parsed.document.descendants(NodeId::DOCUMENT).count(), 11);
            assert_eq!(
                parsed
                    .errors
                    .iter()
                    .any(|e| matches!(&e.code, ParseErrorCode::TreeConstruction(s) if s.contains("node limit"))),
                limited
            );
        }
    }

    #[test]
    fn tree_text_budget_counts_utf8_across_insertions() {
        let options = ParseOptions {
            tree_limits: TreeLimits {
                max_nodes: 16,
                max_text_bytes: 3,
            },
            ..Default::default()
        };
        for (html, limited) in [("<p>é<b>x", false), ("<p>é<b>x<i>z<br>", true)] {
            let parsed = parse_str(html, url(), &options);
            assert_eq!(parsed.document.text_content(NodeId::DOCUMENT), "éx");
            assert_eq!(
                parsed
                    .errors
                    .iter()
                    .any(|e| matches!(&e.code, ParseErrorCode::TreeConstruction(s) if s.contains("text byte limit"))),
                limited
            );
        }
    }

    #[test]
    fn implied_elements_and_template_fragments_share_the_arena_limit() {
        for html in ["", "<table><td>x", "<template><p>x", "<!doctype html><!--x--><p>y"] {
            let exact = parse_str(html, url(), &Default::default()).document;
            for cap in 1..=exact.len() {
                let options = ParseOptions {
                    tree_limits: TreeLimits {
                        max_nodes: cap,
                        ..Default::default()
                    },
                    max_errors: 0,
                    ..Default::default()
                };
                let parsed = parse_str(html, url(), &options);
                assert!(parsed.document.len() <= cap, "{html}, {cap}");
                if cap == exact.len() {
                    assert_eq!(parsed.tree_limit, None);
                    assert_eq!(parsed.document.dump(), exact.dump());
                } else {
                    assert_eq!(parsed.tree_limit, Some(TreeLimit::Nodes));
                }
            }
        }
    }

    #[test]
    fn fragment_context_and_merged_text_count_toward_limits() {
        // The detached template context has contents of its own. The fragment also
        // needs the document and html root, then a single text node for both insertions.
        for cap in 1..=5 {
            let options = ParseOptions {
                tree_limits: TreeLimits {
                    max_nodes: cap,
                    max_text_bytes: 2,
                },
                ..Default::default()
            };
            let fragment = parse_fragment(QualName::html("template"), "a</nonexistent>b", url(), &options);
            assert!(fragment.document.len() <= cap);
            assert_eq!(fragment.tree_limit, (cap < 5).then_some(TreeLimit::Nodes));
            if cap == 5 {
                assert_eq!(fragment.document.text_content(fragment.root), "ab");
            }
        }
        let options = ParseOptions {
            tree_limits: TreeLimits {
                max_text_bytes: 3,
                ..Default::default()
            },
            ..Default::default()
        };
        let parsed = parse_str("<!--é--><p>a</nonexistent>b<br>", url(), &options);
        assert_eq!(parsed.tree_limit, Some(TreeLimit::TextBytes));
        assert_eq!(parsed.document.text_content(NodeId::DOCUMENT), "a");
        assert_eq!(parsed.document.len(), 7);
    }

    #[test]
    fn checked_export_round_trips_an_ordinary_document() {
        let html = "<!doctype html><title>A &amp; B</title><!--note--><p>x &lt; y<style>p{color:red}</style>";
        let doc = parse_str(html, url(), &Default::default()).document;
        let exported = doc.to_html_checked(NodeId::DOCUMENT).unwrap();
        assert_eq!(exported, doc.to_html(NodeId::DOCUMENT));
        assert_eq!(
            parse_str(&exported, url(), &Default::default()).document.dump(),
            doc.dump()
        );
    }

    #[test]
    fn a_small_page_has_its_implied_elements() {
        let doc = parse_document(b"<!DOCTYPE html><title>T</title><p>Hello<p>World", "text/html", url());
        let expected = "\
| <!DOCTYPE html>
| <html>
|   <head>
|     <title>
|       \"T\"
|   <body>
|     <p>
|       \"Hello\"
|     <p>
|       \"World\"
";
        assert_eq!(doc.dump(), expected);
        assert_eq!(doc.quirks_mode(), QuirksMode::NoQuirks);
    }

    #[test]
    fn the_doctype_picks_the_mode() {
        let quirks = parse_document(b"<p>no doctype", "text/html", url());
        assert_eq!(quirks.quirks_mode(), QuirksMode::Quirks);
        let html32 = parse_document(
            b"<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 3.2 Final//EN\"><p>x",
            "text/html",
            url(),
        );
        assert_eq!(html32.quirks_mode(), QuirksMode::Quirks);
        let transitional = parse_document(
            b"<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\" \
              \"http://www.w3.org/TR/html4/loose.dtd\"><p>x",
            "text/html",
            url(),
        );
        assert_eq!(transitional.quirks_mode(), QuirksMode::LimitedQuirks);
    }

    #[test]
    fn the_meta_charset_is_found_by_the_prescan() {
        let parsed = parse(
            "<meta charset=\"utf-8\"><p>caf\u{e9}".as_bytes(),
            "text/html",
            url(),
            &ParseOptions::default(),
        );
        assert_eq!(parsed.encoding, encoding_rs::UTF_8);
        // the prescan's guess, then confirmed by the tree builder's meta: certain
        assert_eq!(parsed.confidence, Confidence::Certain);
        let body = parsed.document.body().unwrap();
        assert_eq!(parsed.document.text_content(body), "caf\u{e9}");
        let guessed = parse(b"<p>x", "text/html", url(), &ParseOptions::default());
        assert_eq!(guessed.confidence, Confidence::Tentative);
    }

    #[test]
    fn initial_doctype_validates_the_identifiers_independently_of_quirks() {
        for (doctype, errors) in [
            ("<!DOCTYPE html>", 0),
            ("<!DOCTYPE html SYSTEM 'about:legacy-compat'>", 0),
            ("<!DOCTYPE html SYSTEM 'about:LEGACY-COMPAT'>", 1),
            ("<!DOCTYPE html PUBLIC ''>", 1),
            ("<!DOCTYPE root>", 1),
        ] {
            let parsed = parse_str(doctype, url(), &ParseOptions::default());
            assert_eq!(parsed.errors.len(), errors, "{doctype}");
        }
    }

    #[test]
    fn errors_are_collected_not_thrown() {
        let parsed = parse(b"<p>a</q>b", "text/html", url(), &ParseOptions::default());
        let body = parsed.document.body().unwrap();
        assert_eq!(parsed.document.text_content(body), "ab");
        assert!(!parsed.errors.is_empty());
    }

    #[test]
    fn base_href_sets_the_base_url_once() {
        let doc = parse_document(
            b"<base href=\"https://example.org/dir/\"><base href=\"/other/\"><p>x",
            "text/html",
            url(),
        );
        assert_eq!(doc.base_url().as_str(), "https://example.org/dir/");
        assert_eq!(doc.url().as_str(), "file:///page.html");
    }

    /// A `<meta charset>` past the prescan's 1,024 bytes changes a guessed encoding: the
    /// page is parsed again with it, now certain.
    #[test]
    fn a_late_meta_changes_a_guessed_encoding() {
        let mut page = format!("<title>{}</title>", "x".repeat(1100)).into_bytes();
        page.extend_from_slice("<meta charset=\"utf-8\"><p>caf\u{e9}".as_bytes());
        let parsed = parse(&page, "text/html", url(), &ParseOptions::default());
        assert_eq!(parsed.encoding, encoding_rs::UTF_8);
        assert_eq!(parsed.confidence, Confidence::Certain);
        let body = parsed.document.body().unwrap();
        assert_eq!(parsed.document.text_content(body), "caf\u{e9}");
        // the transport's charset is certain: the meta changes nothing
        let parsed = parse(
            &page,
            "text/html; charset=windows-1252",
            url(),
            &ParseOptions::default(),
        );
        assert_eq!(parsed.encoding, encoding_rs::WINDOWS_1252);
        let body = parsed.document.body().unwrap();
        assert_eq!(parsed.document.text_content(body), "caf\u{c3}\u{a9}");
        // an http-equiv pragma too; UTF-16 is read as UTF-8
        let mut page = format!("<title>{}</title>", "x".repeat(1100)).into_bytes();
        page.extend_from_slice(b"<meta http-equiv=content-type content='text/html; charset=utf-16le'><p>x");
        let parsed = parse(&page, "text/html", url(), &ParseOptions::default());
        assert_eq!(
            (parsed.encoding, parsed.confidence),
            (encoding_rs::UTF_8, Confidence::Certain)
        );
    }

    /// The fragment case: the context's tokenizer state and insertion mode, the fragment
    /// as the root's children (html5lib-tests' #document-fragment output).
    #[test]
    fn fragments_parse_in_their_context() {
        let fragment = |context: QualName, text: &str| {
            let parsed = parse_fragment(context, text, url(), &ParseOptions::default());
            parsed.document.dump_children(parsed.root)
        };
        assert_eq!(fragment(QualName::html("td"), "<p>x"), "| <p>\n|   \"x\"\n");
        assert_eq!(fragment(QualName::html("title"), "a<b>&amp;"), "| \"a<b>&\"\n");
        assert_eq!(fragment(QualName::html("style"), "a<b>&amp;"), "| \"a<b>&amp;\"\n");
        assert_eq!(
            fragment(
                QualName::new(lhtml_dom::Namespace::Svg, "svg"),
                "<path/><![CDATA[<x>]]>"
            ),
            "| <svg path>\n| \"<x>\"\n"
        );
        // a start tag that breaks out of foreign content is HTML content, even while the
        // context (the adjusted current node) is SVG
        assert_eq!(
            fragment(QualName::new(lhtml_dom::Namespace::Svg, "svg"), "<p>x"),
            "| <p>\n|   \"x\"\n"
        );
        assert_eq!(
            fragment(QualName::html("html"), "<p>x"),
            "| <head>\n| <body>\n|   <p>\n|     \"x\"\n"
        );
    }

    /// CDATA sections are text in foreign content and bogus comments in HTML; U+0000 is
    /// dropped in HTML content and U+FFFD in foreign content; the text before a tag is
    /// built before the tag is read.
    #[test]
    fn cdata_and_nulls_follow_the_adjusted_current_node() {
        let doc = parse_document(
            "<div>a<![CDATA[x]]>b\u{0}c</div><svg>a<![CDATA[<b>]]>\u{0}</svg>".as_bytes(),
            "text/html",
            url(),
        );
        let expected = "\
| <html>
|   <head>
|   <body>
|     <div>
|       \"a\"
|       <!-- [CDATA[x]] -->
|       \"bc\"
|     <svg svg>
|       \"a<b>\u{fffd}\"
";
        assert_eq!(doc.dump(), expected);
    }

    #[test]
    fn noscript_is_markup_and_script_is_text() {
        let doc = parse_document(
            b"<body><noscript><p>shown</p></noscript><script>if (a < b) x()</script>",
            "text/html",
            url(),
        );
        let expected = "\
| <html>
|   <head>
|   <body>
|     <noscript>
|       <p>
|         \"shown\"
|     <script>
|       \"if (a < b) x()\"
";
        assert_eq!(doc.dump(), expected);
    }
}
