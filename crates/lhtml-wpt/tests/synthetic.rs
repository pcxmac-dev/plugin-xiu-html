mod cases;

use std::path::Path;

use lhtml_engine::DocumentInput;
use lhtml_image::{BuiltinDecoder, ImageDecoder};
use lhtml_wpt::compare::Image;
use lhtml_wpt::resolve::WptResolver;
use lhtml_wpt::run::{Raster, Rasterizer, load_and_draw};

struct TinySkia;

impl Rasterizer for TinySkia {
    fn rasterize(
        &mut self,
        input: &DocumentInput,
        viewport: (u32, u32),
        resolver: &WptResolver,
    ) -> Result<Raster, String> {
        load_and_draw(
            lhtml_cli::engine(true),
            input,
            viewport,
            resolver,
            |text, session, list| {
                if input.base_url.path() == "/below-viewport.html" {
                    assert!(session.rendered().display_list.size.height > list.viewport.height);
                    assert_eq!(list.size, list.viewport, "draw target must be the viewport");
                    assert_eq!(list.validate(), Ok(()));
                }
                let decoder = BuiltinDecoder::default();
                let (image, notes) = lhtml_cli::rasterize(list, 1., text.as_mut(), &mut |desc| {
                    decoder.decode(&session.image(&desc.url)?.bytes).ok()
                })
                .map_err(|e| format!("error:draw:{e}"))?;
                let mut issues = Vec::new();
                if !notes.missing_images.is_empty() {
                    issues.push("unsupported:image-format".into());
                }
                if !notes.font_mismatches.is_empty() {
                    issues.push("unsupported:font-mismatch".into());
                }
                Ok((
                    Image {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels,
                    },
                    issues,
                ))
            },
        )
    }
}

#[test]
fn synthetic_pages_on_tiny_skia() {
    cases::exercise(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/synthetic"),
        &mut TinySkia,
        false,
    );
}

#[test]
fn a_panicking_page_is_an_error_and_its_references_are_cached_by_viewport() {
    use lhtml_wpt::run::Runner;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Probe {
        resets: usize,
        draws: BTreeMap<(String, (u32, u32)), usize>,
    }
    impl Rasterizer for Probe {
        fn rasterize(
            &mut self,
            input: &DocumentInput,
            viewport: (u32, u32),
            _: &WptResolver,
        ) -> Result<Raster, String> {
            let path = input.base_url.path();
            *self.draws.entry((path.to_owned(), viewport)).or_default() += 1;
            assert_ne!(path, "/exact-match.html", "synthetic draw panic");
            Ok(Raster {
                image: Image {
                    width: 1,
                    height: 1,
                    pixels: vec![255; 4],
                },
                notes: Vec::new(),
                ahem_glyphs: false,
            })
        }

        fn reset_after_panic(&mut self) {
            self.resets += 1;
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/synthetic");
    let mut probe = Probe::default();
    let mut runner = Runner::new(&root, &mut probe);
    let panic = runner.run("/exact-match.html").unwrap().row;
    assert_eq!(panic.status, "error");
    assert!(panic.reason.contains("synthetic draw panic"));
    for path in ["/transparent-canvas.html", "/below-viewport.html"] {
        assert_eq!(runner.run(path).unwrap().row.status, "pass");
    }
    assert_eq!(probe.resets, 1);
    assert_eq!(probe.draws[&("/reference/white.html".into(), (32, 32))], 1);
    assert_eq!(probe.draws[&("/reference/white.html".into(), (800, 600))], 1);
}
