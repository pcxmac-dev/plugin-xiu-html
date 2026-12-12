//! Compare each test to its immediate references, using the same loader on both backends.
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use lhtml_css::properties::FontFamily;
use lhtml_display_list::{BorderStyle, DisplayItem, DisplayList};
use lhtml_dom::NodeId;
use lhtml_engine::{DocumentInput, DocumentSession, Engine, Viewport};
use lhtml_text::TextSystem;
use url::Url;

use crate::compare::{Image, Screenshot, differences, equal_within, normalise, relation_passes};
use crate::meta::{self, Meta, Relation};
use crate::report::Row;
use crate::resolve::{WptResolver, document_url, test_gate};

pub const DEFAULT_VIEWPORT: (u32, u32) = (800, 600);

pub struct Raster {
    pub image: Image,
    pub notes: Vec<String>,
    pub ahem_glyphs: bool,
}

pub trait Rasterizer {
    fn rasterize(
        &mut self,
        input: &DocumentInput,
        viewport: (u32, u32),
        resolver: &WptResolver,
    ) -> Result<Raster, String>;
    /// Discard device-local frame state after a draw unwinds.
    fn reset_after_panic(&mut self) {}
}

fn panic_message(payload: &dyn Any) -> String {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("panic")
        .replace(['\n', '\r', '\t'], " ")
}

/// Each call owns a fresh engine. Engine::load resumes a worker's panic on this thread.
/// A draw panic propagates to Runner, which asks the backend to replace its drawer/cache.
pub fn load_and_draw<T: TextSystem + Send>(
    mut engine: Engine<T>,
    input: &DocumentInput,
    viewport: (u32, u32),
    resolver: &WptResolver,
    draw: impl FnOnce(&mut T, &DocumentSession, &DisplayList) -> Result<(Image, Vec<String>), String>,
) -> Result<Raster, String> {
    let session = catch_unwind(AssertUnwindSafe(|| {
        engine.load(input, Viewport::new(viewport.0 as f32, viewport.1 as f32), resolver)
    }))
    .map_err(|p| format!("error:engine:{}", panic_message(p.as_ref())))?
    .map_err(|e| format!("error:engine:{e}"))?;
    let rendered = session.rendered();
    let mut notes = Vec::new();
    if let Some(issue) = resolver.failure() {
        notes.push(issue);
    } else if let Some(missing) = rendered.diagnostics.missing.first() {
        if missing.reason.contains("image") {
            notes.push("unsupported:image-format".into());
        } else {
            notes.push(format!("error:engine:{}", missing.reason));
        }
    }
    if rendered.diagnostics.tree_limit.is_some() || !rendered.diagnostics.limits.is_empty() {
        notes.push("unsupported:engine-limit".into());
    }
    let mut list = rendered.display_list.clone();
    for item in &list.items {
        if let DisplayItem::Border { styles, .. } = item
            && let Some(style) = styles
                .to_array()
                .into_iter()
                .find(|s| !matches!(s, BorderStyle::None | BorderStyle::Hidden | BorderStyle::Solid))
        {
            notes.push(format!(
                "unsupported:border-style:{}",
                format!("{style:?}").to_ascii_lowercase()
            ));
            break;
        }
    }
    // DisplayList::validate (lib.rs:736-755) checks item geometry independently of size.
    // xiu-draw f171231 drawer/offscreen.rs:14-17 allocates the target from size × scale.
    list.size = list.viewport;
    let document = session.document();
    let ahem_glyphs = document.descendants(NodeId::DOCUMENT).any(|node| {
        document
            .text(node)
            .is_some_and(|s| s.chars().any(|c| c != 'X' && !c.is_ascii_whitespace()))
            && document
                .parent(node)
                .and_then(|p| session.styles().get(p))
                .is_some_and(|style| {
                    style
                        .font_family
                        .iter()
                        .any(|f| matches!(f, FontFamily::Named(s) if s.eq_ignore_ascii_case("ahem")))
                })
    });
    let (image, draw_notes) = draw(engine.text_mut(), &session, &list)?;
    notes.extend(draw_notes);
    Ok(Raster {
        image,
        notes,
        ahem_glyphs,
    })
}

struct Source {
    meta: Meta,
    mode: &'static str,
    /// XHTML inspection survives later gates and reference failures.
    xhtml: Option<String>,
    input: Option<DocumentInput>,
    issue: Option<String>,
}

fn read_source(resolver: &WptResolver, url: &Url) -> Result<Source, String> {
    let bytes = resolver.document(url)?;
    let path = url.path();
    if ![".html", ".htm", ".xht", ".xhtml"]
        .iter()
        .any(|ext| path.to_ascii_lowercase().ends_with(ext))
    {
        return Err("unsupported:document-format".into());
    }
    match crate::xht::prepare(path, &bytes, url) {
        Ok(prepared) => {
            let xhtml = (prepared.mode != "html").then(|| format!("eligible:{}", prepared.mode));
            let meta = meta::from_document(&prepared.document, url);
            let issue = meta.as_ref().err().map(|e| format!("error:metadata:{e}"));
            let input = DocumentInput {
                bytes: prepared.bytes,
                media_type: prepared.media_type,
                base_url: url.clone(),
            };
            Ok(Source {
                meta: meta.unwrap_or_default(),
                mode: prepared.mode,
                xhtml,
                input: issue.is_none().then_some(input),
                issue,
            })
        }
        Err(issue) => {
            // A blocked XHTML page may still name a missing reference, which has higher severity.
            let meta = meta::parse(&bytes, "text/html", url).unwrap_or_default();
            Ok(Source {
                meta,
                mode: "xht-ineligible",
                xhtml: issue
                    .strip_prefix("unsupported:xhtml-needs-xml-parser:")
                    .map(|reason| format!("ineligible:{reason}")),
                input: None,
                issue: Some(issue),
            })
        }
    }
}

fn requirements(meta: &Meta) -> Vec<String> {
    let mut notes = Vec::new();
    if meta.reftest_wait {
        notes.push("harness:reftest-wait".into());
    }
    if meta.script || meta.testharness || meta.flags.contains("dom") {
        notes.push("harness:script".into());
    }
    if meta.dpi.is_some_and(|v| v != 96.) {
        notes.push("unsupported:dpi".into());
    }
    for flag in [
        "paged",
        "interact",
        "animated",
        "history",
        "speech",
        "userstyle",
        "font",
        "nonHTML",
    ] {
        if meta.flags.contains(flag) {
            notes.push(format!("unsupported:flag:{flag}"));
        }
    }
    notes
}

fn rank(note: &str) -> u8 {
    match note.split(':').next().unwrap_or("") {
        "error" => 3,
        "harness" => 2,
        "unsupported" => 1,
        _ => 0,
    }
}

/// On ties preserve the first reason in document/request order.
fn record(issue: &mut Option<String>, note: String) {
    if issue.as_ref().is_none_or(|old| rank(&note) > rank(old)) {
        *issue = Some(note);
    }
}

#[derive(Clone, Default)]
struct Shot {
    image: Option<Rc<Screenshot>>,
    issue: Option<String>,
    ahem_glyphs: bool,
}

pub struct Case {
    pub row: Row,
    /// The pair that explains the verdict, when both pages produced pixels.
    pub images: Option<(Rc<Screenshot>, Rc<Screenshot>)>,
}

pub struct Runner<'a, R> {
    root: &'a Path,
    rasterizer: &'a mut R,
    sources: HashMap<Url, Rc<Source>>,
    shots: HashMap<(Url, (u32, u32)), Shot>,
}

impl<'a, R: Rasterizer> Runner<'a, R> {
    pub fn new(root: &'a Path, rasterizer: &'a mut R) -> Self {
        Self {
            root,
            rasterizer,
            sources: HashMap::new(),
            shots: HashMap::new(),
        }
    }

    fn source(&mut self, url: &Url) -> Rc<Source> {
        Rc::clone(self.sources.entry(url.clone()).or_insert_with(|| {
            let resolver = WptResolver::new(self.root).map_err(|_| "error:corpus-root".to_owned());
            let mut source = resolver
                .and_then(|r| read_source(&r, url))
                .unwrap_or_else(|issue| Source {
                    meta: Meta::default(),
                    mode: "-",
                    xhtml: None,
                    input: None,
                    issue: Some(issue),
                });
            if let Some(gate) = test_gate(url.path()) {
                record(&mut source.issue, gate.into());
            }
            Rc::new(source)
        }))
    }

    fn shot(&mut self, url: &Url, source: &Source, viewport: (u32, u32)) -> Shot {
        let key = (url.clone(), viewport);
        if let Some(shot) = self.shots.get(&key) {
            return shot.clone();
        }
        let mut shot = Shot {
            issue: source.issue.clone(),
            ..Default::default()
        };
        for note in requirements(&source.meta) {
            record(&mut shot.issue, note);
        }
        if let Some(input) = &source.input {
            let result = (|| {
                let resolver = WptResolver::new(self.root).map_err(|_| "error:corpus-root".to_owned())?;
                let result = catch_unwind(AssertUnwindSafe(|| {
                    self.rasterizer.rasterize(input, viewport, &resolver)
                }));
                if let Some(note) = resolver.failure() {
                    record(&mut shot.issue, note);
                }
                let raster = result.map_err(|p| {
                    self.rasterizer.reset_after_panic();
                    format!("error:engine:{}", panic_message(p.as_ref()))
                })??;
                for note in raster.notes {
                    record(&mut shot.issue, note);
                }
                shot.ahem_glyphs = raster.ahem_glyphs;
                normalise(raster.image, viewport)
            })();
            match result {
                Ok(image) => shot.image = Some(Rc::new(image)),
                Err(note) => record(&mut shot.issue, note),
            }
        }
        self.shots.insert(key, shot.clone());
        shot
    }

    pub fn run(&mut self, id: &str) -> Result<Case, String> {
        let start = Instant::now();
        let url = document_url(id).map_err(|e| e.to_string())?;
        let source = self.source(&url);
        let viewport = source.meta.viewport.unwrap_or(DEFAULT_VIEWPORT);
        let test = self.shot(&url, &source, viewport);
        let mut issue = test.issue.clone();
        let mut tags = BTreeSet::new();
        if url
            .path()
            .split('/')
            .next_back()
            .is_some_and(|s| s.split('.').any(|p| p == "optional"))
            || source.meta.flags.contains("may")
            || source.meta.flags.contains("should")
        {
            tags.insert("optional");
        }
        let ahem = source.meta.flags.contains("ahem");
        if ahem && test.ahem_glyphs {
            tags.insert("assumption:ahem-glyphs");
        }
        let mut comparisons = Vec::new();
        for reference in &source.meta.references {
            let other = self.source(&reference.url);
            let shot = self.shot(&reference.url, &other, viewport);
            if let Some(note) = shot.issue {
                record(&mut issue, note);
            }
            if (ahem || other.meta.flags.contains("ahem")) && shot.ahem_glyphs {
                tags.insert("assumption:ahem-glyphs");
            }
            if let (Some(left), Some(right)) = (&test.image, shot.image) {
                let stats = differences(left, &right);
                let passed = relation_passes(
                    reference.relation,
                    equal_within(source.meta.fuzzy_for(reference), stats),
                );
                comparisons.push((reference, passed, stats.unwrap_or_default(), right));
            }
        }
        if source.meta.references.is_empty() && issue.is_none() {
            issue = Some("error:no-references".into());
        }
        // reftests.md "Multiple References": any match (when present), all mismatches.
        // wpttest.py:583-661 creates leaf reference nodes. Never follow links in a reference.
        let mut matches = comparisons
            .iter()
            .filter(|(r, ..)| r.relation == Relation::Match)
            .peekable();
        let has_matches = matches.peek().is_some();
        let matched = matches.find(|(_, passed, ..)| *passed);
        let failed = comparisons
            .iter()
            .find(|(r, passed, ..)| r.relation == Relation::Mismatch && !passed)
            .or_else(|| {
                if has_matches && matched.is_none() {
                    comparisons.first()
                } else {
                    None
                }
            });
        let selected = failed.or(matched).or_else(|| comparisons.first());
        let (status, reason) = if let Some(issue) = issue {
            let (status, code) = issue.split_once(':').ok_or_else(|| format!("invalid issue: {issue}"))?;
            (
                status.to_owned(),
                if status == "harness" { issue } else { code.to_owned() },
            )
        } else if let Some((reference, ..)) = failed {
            (
                "fail".into(),
                format!("fail:{}{}", reference.relation.symbol(), reference.url.path()),
            )
        } else {
            ("pass".into(), "-".into())
        };
        let (max, pixels) = selected.map(|(_, _, stats, _)| *stats).unwrap_or_default();
        let images = selected.and_then(|(_, _, _, right)| Some((Rc::clone(test.image.as_ref()?), Rc::clone(right))));
        Ok(Case {
            row: Row {
                id: id.to_owned(),
                status,
                reason,
                max,
                pixels,
                mode: source.mode.into(),
                tags: tags.into_iter().collect::<Vec<_>>().join(","),
                ms: start.elapsed().as_millis(),
            },
            images,
        })
    }

    /// Each inspected document URL contributes once across tests and references,
    /// including a shared reference rendered at several viewport sizes.
    pub fn xhtml_counts(&self) -> BTreeMap<&str, usize> {
        let mut urls = BTreeSet::new();
        let mut counts = BTreeMap::new();
        for (url, source) in &self.sources {
            if let Some(label) = source.xhtml.as_deref()
                && urls.insert(&url[..url::Position::AfterQuery])
            {
                *counts.entry(label).or_default() += 1;
            }
        }
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct SinglePixel;

    impl Rasterizer for SinglePixel {
        fn rasterize(&mut self, _: &DocumentInput, _: (u32, u32), _: &WptResolver) -> Result<Raster, String> {
            Ok(Raster {
                image: Image {
                    width: 1,
                    height: 1,
                    pixels: vec![255; 4],
                },
                notes: vec![],
                ahem_glyphs: false,
            })
        }
    }

    #[test]
    fn xhtml_counts_include_tests_and_shared_references_once_before_gates() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/T34-scratch")
            .join(format!(
                "xhtml-counts-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("a.xht"),
            "<html><head><link rel='match' href='shared.xht#first'/></head><body></body></html>",
        )
        .unwrap();
        fs::write(
            root.join("b.html"),
            "<link rel='match' href='shared.xht#second'><link rel='mismatch' href='blocked.https.xht'>",
        )
        .unwrap();
        fs::write(
            root.join("shared.xht"),
            "<html><head><style><![CDATA[p {color:red}]]></style></head><body></body></html>",
        )
        .unwrap();
        fs::write(
            root.join("blocked.https.xht"),
            "<html><head></head><body><![CDATA[text]]></body></html>",
        )
        .unwrap();
        let mut raster = SinglePixel;
        let mut runner = Runner::new(&root, &mut raster);
        assert_eq!(runner.run("/a.xht").unwrap().row.status, "pass");
        assert_eq!(runner.run("/b.html").unwrap().row.status, "harness");
        assert_eq!(
            runner.xhtml_counts(),
            BTreeMap::from([
                ("eligible:xht-as-html", 1),
                ("eligible:xht-as-html+cdata", 1),
                ("ineligible:cdata", 1)
            ])
        );
        fs::remove_dir_all(root).unwrap();
    }
}
