use lhtml_css::{MediaContext, Stylist};
use lhtml_layout::{Fragment, NoImages, TextFragment, Viewport, build_box_tree, layout};
use lhtml_text::{
    FaceInfo, FixedTextSystem, FontId, FontMetrics, FontQuery, FontSynthesis, FontVariation, Script, ShapeRequest,
    ShapedRun, TextSystem,
};
use url::Url;

#[derive(Default)]
struct RecordedRuns {
    runs: Vec<(String, Option<Script>, Option<String>)>,
}

impl TextSystem for RecordedRuns {
    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun {
        self.runs.push((
            request.text.to_owned(),
            request.script,
            request.language.map(str::to_owned),
        ));
        FixedTextSystem::new().shape(request)
    }

    fn match_font(&mut self, _: &FontQuery) -> Option<FontId> {
        None
    }
    fn face(&self, _: FontId) -> Option<&FaceInfo> {
        None
    }
    fn metrics(&mut self, _: FontId) -> Option<FontMetrics> {
        None
    }
    fn add_font_data(&mut self, _: Vec<u8>) -> Vec<FontId> {
        Vec::new()
    }
    fn instance(&mut self, _: FontId, _: &[FontVariation], _: FontSynthesis) -> Option<FontId> {
        None
    }
}

fn text_fragments(html: &str, text: &mut dyn TextSystem) -> Vec<TextFragment> {
    let doc = lhtml_parse::parse_document(
        html.as_bytes(),
        "text/html;charset=utf-8",
        Url::parse("file:///t.html").unwrap(),
    );
    let styles = Stylist::new(MediaContext::screen(800.0, 600.0)).style_document(&doc);
    let tree = build_box_tree(&doc, &styles, &NoImages);
    let mut fragments = layout(
        &tree,
        Viewport {
            width: 800.0,
            height: 600.0,
        },
        text,
    );
    fn collect(children: Vec<Fragment>, out: &mut Vec<TextFragment>) {
        for child in children {
            match child {
                Fragment::Box(b) => collect(b.children, out),
                Fragment::Line(l) => collect(l.children, out),
                Fragment::Text(t) => out.push(t),
            }
        }
    }
    let mut out = Vec::new();
    collect(fragments.root.take().unwrap().children, &mut out);
    out
}

#[test]
fn shaping_gets_the_content_language_and_script_of_each_run() {
    let mut recorder = RecordedRuns::default();
    let fragments = text_fragments(
        "<!doctype html><html lang=sr><body><span>abβγ</span><i lang=tr>x</i><b lang=''>y</b>\
         <svg lang='de' xml:lang='fr'><text>z</text></svg></body>",
        &mut recorder,
    );
    let mut runs: Vec<_> = recorder
        .runs
        .iter()
        .map(|(s, script, lang)| (s.as_str(), script.as_ref().map(Script::as_str), lang.as_deref()))
        .collect();
    runs.sort_unstable();
    assert_eq!(
        runs,
        [
            ("ab", Some("Latn"), Some("sr")),
            ("x", Some("Latn"), Some("tr")),
            ("y", Some("Latn"), None),
            ("z", Some("Latn"), Some("fr")),
            ("βγ", Some("Grek"), Some("sr")),
        ]
    );
    let glyphs = &fragments[0].glyphs;
    assert_eq!(glyphs.iter().map(|g| g.cluster).collect::<Vec<_>>(), [0, 1, 2, 4]);
    assert_eq!(glyphs[2].x, glyphs[0].advance + glyphs[1].advance);
}

#[test]
fn word_spacing_moves_glyphs_and_resolves_inherited_percentages_at_the_used_font_size() {
    let fragments = text_fragments(
        "<!doctype html><body style='font-size:20px;word-spacing:50%'>\
        <span style='font-size:10px'>a  b&nbsp;c</span><span style='word-spacing:-3px'>d e</span>\
        <span style='word-spacing:normal'>f g</span>\
        <span style='letter-spacing:2px;word-spacing:3px'>h i</span>\
        <span style='font-size:10px;word-spacing:10px'>a b</span>\
        <span style='font-size:10px;word-spacing:10px'>a\u{103D0}b</span>\
        <span style='font-size:10px;word-spacing:10px'>a\u{1091F}b</span></body>",
        &mut FixedTextSystem::new(),
    );
    let positions = |index: usize| fragments[index].glyphs.iter().map(|g| g.x).collect::<Vec<_>>();
    assert_eq!(positions(0), [0.0, 10.0, 25.0, 35.0, 50.0]);
    assert_eq!(fragments[0].rect.width, 60.0);
    assert_eq!(positions(1), [0.0, 20.0, 37.0]);
    assert_eq!(positions(2), [0.0, 20.0, 40.0]);
    assert_eq!(positions(3), [0.0, 22.0, 47.0]);
    // 10px advance plus 10px word-spacing. U+103D0 and U+1091F match U+0020.
    assert_eq!(positions(4), [0.0, 10.0, 30.0]);
    assert_eq!(positions(5), positions(4));
    assert_eq!(positions(6), positions(4));
}
