mod support;

use std::path::{Path, PathBuf};

use lhtml_display_list::ImageIndex;
use lhtml_engine::{DocumentSession, Viewport};
use lhtml_image::{BuiltinDecoder, ImageDecoder};
use sha2::{Digest, Sha256};
use xiu_draw::{Drawer, GlyphCache, Rgba8Image, Skipped, headless_device};

struct Page {
    name: &'static str,
    html: &'static str,
    width: f32,
    height: f32,
}

const PAGES: [Page; 2] = [
    Page {
        name: "hello",
        html: "../lhtml-cli/fixtures/hello.html",
        width: 320.,
        height: 240.,
    },
    Page {
        name: "login",
        html: "../../examples/login.html",
        width: 460.,
        height: 300.,
    },
];

fn crate_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

impl Page {
    fn load(&self) -> DocumentSession {
        lhtml_cli::load_page(
            &mut lhtml_cli::engine(true),
            &crate_path(self.html),
            None,
            Viewport::new(self.width, self.height),
        )
        .unwrap()
    }
}

#[test]
fn engine_lists_match_the_drawer_fixtures() {
    const BUMP: &str =
        "the engine's output moved; the goldens need the bump order in DESIGN.md, Reftests through Xiu's drawer";
    for page in PAGES {
        let mut list = page.load().into_rendered().display_list;
        if page.name == "hello" {
            // The engine resolves URLs against the local page. The portable fixture uses the filename.
            let [marker] = list.images.as_mut_slice() else {
                panic!("hello: {BUMP} (expected exactly one image)")
            };
            assert!(
                marker.url.ends_with("/marker.png"),
                "hello: {BUMP} (expected a /marker.png URL)"
            );
            marker.url = "marker.png".into();
        }
        let fixture = std::fs::read(crate_path(&format!("tests/fixtures/{}.lhdl", page.name))).unwrap();
        assert!(list.to_bytes() == fixture, "{}: {BUMP}", page.name);
    }
}

#[test]
fn copied_goldens_and_fixtures_match_the_pinned_revision() {
    for (file, sha256) in [
        (
            "goldens/hello.png",
            "c8539a467b60b9f330e833cc31d3411fe19654c8aa6820873a6a5f4dc473efb9",
        ),
        (
            "goldens/login.png",
            "1b90af287150aab0827af74aeb5045ce679bfcf87ef4d5b87b339c332089d0c7",
        ),
        (
            "fixtures/hello.lhdl",
            "ee996c0575033bc191c771c1ed8d8bf2308b7e5295bf6abb721155da498d4921",
        ),
        (
            "fixtures/login.lhdl",
            "8e6856d431cf0420e63e042648acef43819933fec151e7feaec28dcb1be9ebbc",
        ),
    ] {
        let bytes = std::fs::read(crate_path("tests").join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes)),
            sha256,
            "{file}: these files are copied from liminal-xiu at a rev bump, never edited here"
        );
    }
}

#[test]
fn pages_match_the_drawer_goldens_and_tiny_skia_oracles() {
    let Some(gpu) = headless_device() else { return };
    let decoder = BuiltinDecoder::default();
    for page in PAGES {
        let session = page.load();
        let list = &session.rendered().display_list;
        let mut images = |index: ImageIndex| {
            let descriptor = list.images.get(index.0 as usize)?;
            let decoded = decoder.decode(&session.image(&descriptor.url)?.bytes).ok()?;
            Some(Rgba8Image {
                width: decoded.width,
                height: decoded.height,
                pixels: decoded.pixels,
            })
        };
        let mut drawer = Drawer::new(&gpu.device, &gpu.queue);
        let mut cache = GlyphCache::for_renderer(&gpu.device, &gpu.queue);
        let (actual, report) = drawer
            .render_offscreen(list, 1., &mut cache, &mut (), &mut images)
            .unwrap();
        assert_eq!(report.skipped, Skipped::default(), "{} skips", page.name);
        assert!(
            report.atlas_misses > 0,
            "{} did not populate the glyph atlas",
            page.name
        );
        support::compare_page(
            &gpu,
            page.name,
            list,
            &actual,
            &crate_path(page.html).with_extension("png"),
        );
    }
}
