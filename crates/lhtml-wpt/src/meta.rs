//! Reftest metadata at WPT 4ab40887, read from the parsed document.

use std::collections::{BTreeMap, BTreeSet};

use lhtml_dom::{Document, Namespace, NodeId};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Relation {
    Match,
    Mismatch,
}

impl Relation {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Match => "==",
            Self::Mismatch => "!=",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub url: Url,
    pub relation: Relation,
}

/// Inclusive ranges for maxDifference and totalPixels, respectively.
pub type Fuzzy = ((u32, u32), (u32, u32));

#[derive(Debug, Default)]
pub struct Meta {
    pub references: Vec<Reference>,
    pub flags: BTreeSet<String>,
    pub script: bool,
    pub testharness: bool,
    pub reftest_wait: bool,
    pub viewport: Option<(u32, u32)>,
    pub dpi: Option<f64>,
    // The test URL is implicit in this document's table.
    fuzzy: BTreeMap<Option<Reference>, Fuzzy>,
}

impl Meta {
    /// wptrunner/executors/base.py:598-615. Source metadata has no ref-only override.
    pub fn fuzzy_for(&self, reference: &Reference) -> Option<Fuzzy> {
        self.fuzzy
            .get(&Some(reference.clone()))
            .or_else(|| self.fuzzy.get(&None))
            .copied()
    }
}

/// The manifest can classify a file independently of invalid numerical metadata.
#[derive(Default)]
pub(crate) struct Fields<'a> {
    pub references: Vec<(Relation, &'a str)>,
    pub flags: BTreeSet<String>,
    pub script: bool,
    pub testharness: bool,
    pub spec: bool,
    pub variants: usize,
    wait: bool,
    fuzzy: Vec<&'a str>,
    viewport: Option<&'a str>,
    dpi: Option<&'a str>,
    ratio: Option<&'a str>,
}

impl<'a> Fields<'a> {
    pub fn read(doc: &'a Document) -> Self {
        let mut fields = Self::default();
        for node in doc.descendants(NodeId::DOCUMENT) {
            let Some(el) = doc.element(node) else { continue };
            if el.name.local == "script" {
                fields.script = true;
            }
            if el.name.ns != Namespace::Html {
                continue;
            }
            match el.name.local.as_str() {
                "html" if Some(node) == doc.document_element() => {
                    fields.wait = el.classes().any(|c| c == "reftest-wait")
                }
                "script" => fields.testharness |= el.attr("src") == Some("/resources/testharness.js"),
                "link" => {
                    let Some(href) = el.attr("href") else { continue };
                    // sourcefile.py:834-855 uses attribute equality (also case-sensitive).
                    let relation = match el.attr("rel") {
                        Some("match") => Relation::Match,
                        Some("mismatch") => Relation::Mismatch,
                        Some("help") => {
                            fields.spec = true;
                            continue;
                        }
                        _ => continue,
                    };
                    fields
                        .references
                        .push((relation, href.trim_matches([' ', '\t', '\n', '\r', '\x0c'])));
                }
                "meta" => {
                    let content = el.attr("content");
                    match el.attr("name") {
                        Some("flags") => fields
                            .flags
                            .extend(content.unwrap_or("").split_whitespace().map(String::from)),
                        Some("fuzzy") => fields.fuzzy.push(content.unwrap_or("")),
                        Some("variant") if content.is_some() => fields.variants += 1,
                        Some("viewport-size") if fields.viewport.is_none() => fields.viewport = content,
                        Some("dpi") if fields.dpi.is_none() => fields.dpi = content,
                        Some("device-pixel-ratio") if fields.ratio.is_none() => fields.ratio = content,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        // sourcefile.py returns all matches in DOM order, then mismatches in DOM order.
        fields.references.sort_by_key(|(relation, _)| *relation);
        fields
    }
}

pub fn parse(bytes: &[u8], media_type: &str, url: &Url) -> Result<Meta, String> {
    let doc = lhtml_parse::parse_document(bytes, media_type, url.clone());
    from_document(&doc, url)
}

pub fn from_document(doc: &Document, url: &Url) -> Result<Meta, String> {
    let fields = Fields::read(doc);
    let references: Vec<_> = fields
        .references
        .into_iter()
        .map(|(relation, href)| {
            url.join(href)
                .map(|url| Reference { url, relation })
                .map_err(|e| format!("invalid reference {href}: {e}"))
        })
        .collect::<Result<_, _>>()?;
    let mut fuzzy = BTreeMap::new();
    // sourcefile.py:598-683: split at the last colon and derive the relation from
    // the first reference with this URL. Duplicate keys are errors.
    for value in fields.fuzzy {
        let (key, args) = if let Some((href, args)) = value.rsplit_once(':') {
            let joined = url.join(href).map_err(|e| format!("invalid fuzzy key {href}: {e}"))?;
            let reference = references
                .iter()
                .find(|r| r.url == joined)
                .ok_or_else(|| format!("fuzzy key {joined} does not name a reference"))?;
            (Some(reference.clone()), args)
        } else {
            (None, value)
        };
        if fuzzy.insert(key, fuzzy_value(args)?).is_some() {
            return Err(format!("duplicate fuzzy key in {value}"));
        }
    }
    let viewport = fields.viewport.map(|s| {
        let (w, h) = s.split_once('x')?;
        let pair = (w.trim().parse().ok()?, h.trim().parse().ok()?);
        (pair.0 > 0 && pair.1 > 0).then_some(pair)
    });
    let viewport = match viewport {
        None => None,
        Some(v) => Some(v.ok_or("invalid viewport-size")?),
    };
    let dpi = if let Some(value) = fields.dpi {
        Some(value.trim().parse::<f64>().map_err(|_| "invalid dpi")?)
    } else if let Some(value) = fields.ratio {
        Some(value.trim().parse::<f64>().map_err(|_| "invalid device-pixel-ratio")? * 96.)
    } else {
        None
    };
    Ok(Meta {
        references,
        flags: fields.flags,
        script: fields.script,
        testharness: fields.testharness,
        reftest_wait: fields.wait,
        viewport,
        dpi,
        fuzzy,
    })
}

fn fuzzy_value(value: &str) -> Result<Fuzzy, String> {
    let parts: Vec<_> = value.split(';').collect();
    if parts.len() != 2 {
        return Err(format!("expected two fuzzy arguments in {value}"));
    }
    let mut named = [None; 2];
    let mut positional = Vec::new();
    for part in parts {
        let (name, range) = part.split_once('=').map_or((None, part), |(n, r)| (Some(n.trim()), r));
        let (lo, hi) = range.split_once('-').unwrap_or((range, range));
        let number = |s: &str| s.trim().parse().map_err(|_| format!("invalid fuzzy range {range}"));
        let range = (number(lo)?, number(hi)?);
        let index = match name {
            Some("maxDifference") => 0,
            Some("totalPixels") => 1,
            Some(other) => return Err(format!("unknown fuzzy argument {other}")),
            None => {
                positional.push(range);
                continue;
            }
        };
        if named[index].replace(range).is_some() {
            return Err(format!("duplicate fuzzy argument in {value}"));
        }
    }
    let mut positional = positional.into_iter();
    let [max, pixels] = named.map(|arg| arg.or_else(|| positional.next()).expect("two arguments"));
    Ok((max, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(html: &str) -> Result<Meta, String> {
        parse(
            html.as_bytes(),
            "text/html",
            &Url::parse("http://web-platform.test:8000/css/test.html").unwrap(),
        )
    }

    #[test]
    fn exact_rel_order_and_key_precedence() {
        let m = read(r#"<link rel=mismatch href=b><link rel="Match" href=bad>
            <link rel="match next" href=bad><link rel=match href=" ../a ">
            <meta name=fuzzy content="1;2"><meta name=fuzzy content="http://web-platform.test:8000/a:totalPixels=3-4; 0-5">"#).unwrap();
        assert_eq!(m.references.len(), 2);
        assert_eq!(m.references[0].url.path(), "/a");
        assert_eq!(m.references[1].relation, Relation::Mismatch);
        assert_eq!(m.fuzzy_for(&m.references[0]), Some(((0, 5), (3, 4))));
        assert_eq!(m.fuzzy_for(&m.references[1]), Some(((1, 1), (2, 2))));
    }
    #[test]
    fn malformed_fuzzy_is_an_error() {
        for content in [
            "bad.html:1;2",
            "1",
            "1;2;3",
            "max=1;2",
            "0-1-2;3",
            "x;2",
            "totalPixels=1;totalPixels=2",
        ] {
            assert!(
                read(&format!("<meta name=fuzzy content='{content}'>")).is_err(),
                "{content}"
            );
        }
        assert!(read("<meta name=fuzzy content='1;2'><meta name=fuzzy content='3;4'>").is_err());
    }
    #[test]
    fn metadata_from_real_nodes() {
        let m = read(r#"<html class="one reftest-wait"><meta name=flags content="ahem may"><meta name=viewport-size content="400x300">
              <meta name=device-pixel-ratio content=2><script src=/resources/testharness.js></script>"#).unwrap();
        assert!(m.flags.contains("ahem") && m.flags.contains("may"));
        assert!(m.script && m.testharness && m.reftest_wait);
        assert_eq!(m.dpi, Some(192.0));
        assert_eq!(m.viewport, Some((400, 300)));
    }
}
