//! All WPT pages in the run share a single headless device, drawer and glyph cache.
#[path = "../../lhtml-wpt/tests/cases/mod.rs"]
mod cases;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use lhtml_display_list::ImageIndex;
use lhtml_engine::DocumentInput;
use lhtml_image::{BuiltinDecoder, ImageDecoder};
use lhtml_wpt::compare::{Image, Screenshot};
use lhtml_wpt::report::{self, Row};
use lhtml_wpt::resolve::WptResolver;
use lhtml_wpt::run::{Case, Raster, Rasterizer, Runner, load_and_draw};
use lhtml_wpt::{corpus, expect, inventory};
use xiu_draw::{DrawError, Drawer, GlyphCache, HeadlessDevice, Rgba8Image, Skipped, headless_device};

struct Gpu<'a> {
    gpu: &'a HeadlessDevice,
    drawer: Drawer,
    cache: GlyphCache,
}

impl<'a> Gpu<'a> {
    fn new(gpu: &'a HeadlessDevice) -> Self {
        Self {
            gpu,
            drawer: Drawer::new(&gpu.device, &gpu.queue),
            cache: GlyphCache::for_renderer(&gpu.device, &gpu.queue),
        }
    }
}

fn draw_error(error: DrawError) -> String {
    let code = match error {
        DrawError::InvalidList(_) => "InvalidList",
        DrawError::InvalidScale => "InvalidScale",
        DrawError::InvalidTarget => "InvalidTarget",
        DrawError::TargetTooLarge => "TargetTooLarge",
        DrawError::Budget(_) => "Budget",
        DrawError::Cache(_) => "Cache",
        DrawError::Readback(_) => "Readback",
    };
    format!("error:draw:{code}")
}

fn skipped(skipped: Skipped) -> Vec<String> {
    // Destructure all fields so a future drawer revision adding a skip fails the build.
    let Skipped {
        unknown_item,
        missing_face,
        missing_image,
        atlas_full,
        glyph_too_large,
        border_style_solid,
        image_limit,
    } = skipped;
    [
        ("unknown_item", unknown_item),
        ("missing_face", missing_face),
        ("missing_image", missing_image),
        ("atlas_full", atlas_full),
        ("glyph_too_large", glyph_too_large),
        ("border_style_solid", border_style_solid),
        ("image_limit", image_limit),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(kind, n)| format!("unsupported:drawer:{kind}={n}"))
    .collect()
}

impl Rasterizer for Gpu<'_> {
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
            |_, session, list| {
                let decoder = BuiltinDecoder::default();
                let mut images = |index: ImageIndex| {
                    let descriptor = list.images.get(index.0 as usize)?;
                    let image = decoder.decode(&session.image(&descriptor.url)?.bytes).ok()?;
                    Some(Rgba8Image {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels,
                    })
                };
                let (image, report) = self
                    .drawer
                    .render_offscreen(list, 1., &mut self.cache, &mut (), &mut images)
                    .map_err(draw_error)?;
                Ok((
                    Image {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels,
                    },
                    skipped(report.skipped),
                ))
            },
        )
    }

    fn reset_after_panic(&mut self) {
        *self = Gpu::new(self.gpu);
    }
}

fn png(path: &Path, image: &Screenshot, pixels: &[u8]) -> Result<(), String> {
    let mut encoder = png::Encoder::new(
        fs::File::create(path).map_err(|e| e.to_string())?,
        image.width,
        image.height,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fastest);
    encoder
        .write_header()
        .and_then(|mut writer| {
            writer.write_image_data(pixels)?;
            writer.finish()
        })
        .map_err(|e| e.to_string())
}

fn save_evidence(case: &Case) -> Result<(), String> {
    let id = case.row.id.trim_start_matches('/').replace(
        |c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '-' | '_'),
        "_",
    );
    let dir = report::output_dir().join("images").join(id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let Some((left, right)) = &case.images else {
        // Refusing a page can preclude a screenshot. Preserve the real reason in its place.
        return fs::write(dir.join("reason.txt"), &case.row.reason).map_err(|e| e.to_string());
    };
    let mut pixels = Vec::with_capacity(left.width as usize * left.height as usize * 4);
    for (name, image) in [("test.png", left), ("ref.png", right)] {
        for row in image.rows() {
            pixels.extend_from_slice(row);
        }
        png(&dir.join(name), image, &pixels)?;
        pixels.clear();
    }
    let mut previous = None;
    for (a, b) in left.rows().zip(right.rows()) {
        let key = (a.as_ptr(), b.as_ptr());
        if previous == Some(key) {
            pixels.extend_from_within(pixels.len() - a.len()..);
        } else {
            for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
                pixels.extend_from_slice(&[p[0].abs_diff(q[0]), p[1].abs_diff(q[1]), p[2].abs_diff(q[2]), 255]);
            }
        }
        previous = Some(key);
    }
    png(&dir.join("diff.png"), left, &pixels)
}

fn observe(
    gpu: &mut Gpu<'_>,
    root: &Path,
    ids: &[String],
    expected: &BTreeMap<String, (String, String)>,
) -> Result<(Vec<Row>, String), String> {
    let all_images = std::env::var("LHTML_WPT_IMAGES").as_deref() == Ok("all");
    let mut runner = Runner::new(root, gpu);
    let mut rows = Vec::with_capacity(ids.len());
    for id in ids {
        let case = runner.run(id)?;
        if expected
            .get(id)
            .is_none_or(|(status, reason)| *status != case.row.status || *reason != case.row.reason)
            || (all_images && case.row.status == "fail")
        {
            save_evidence(&case)?;
        }
        rows.push(case.row);
    }
    let counts = runner
        .xhtml_counts()
        .into_iter()
        .map(|(reason, count)| format!("{reason}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok((rows, counts))
}

#[test]
fn offline_box_model() -> Result<(), String> {
    let corpus = corpus::configured()?;
    if corpus.is_none() {
        corpus::report_unavailable("WPT corpus");
    }
    let Some(gpu) = headless_device() else {
        eprintln!("not run: no adapter");
        return Ok(());
    };
    let start = Instant::now();
    let mut rasterizer = Gpu::new(&gpu);
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lhtml-wpt/fixtures");
    cases::exercise(&fixtures.join("synthetic"), &mut rasterizer, true);
    let expected = expect::read(expect::BASELINE)?;
    let sample = fixtures.join("wpt-sample");
    let sample_ids = inventory::select(&sample)?;
    let (sample_rows, sample_xhtml) = observe(&mut rasterizer, &sample, &sample_ids, &expected)?;
    let available = expect::sample_ids();
    let sample_check = expect::check(expect::BASELINE, &sample_rows, Some(&available));
    let (rows, xhtml) = if let Some(root) = &corpus {
        let selected = inventory::select(root)?;
        observe(&mut rasterizer, root, &selected, &expected)?
    } else {
        (sample_rows, sample_xhtml)
    };
    let info = &gpu.adapter;
    let class = if info.device_type == wgpu::DeviceType::Cpu {
        "software"
    } else {
        "hardware"
    };
    let backend = format!("{:?}", info.backend).to_ascii_lowercase();
    let filename = format!("results-{}-{backend}-{class}.tsv", std::env::consts::OS);
    let summary = format!(
        "{} | {backend} | {:?} | {class} | {} rows | {:.2}s | unique XHTML URLs: {xhtml}",
        info.name,
        info.device_type,
        rows.len(),
        start.elapsed().as_secs_f64()
    );
    report::write_results(&report::output_dir().join(filename), &summary, &rows)?;
    eprintln!("{summary}");
    for note in sample_check? {
        eprintln!("{note}");
    }
    if corpus.is_some() {
        for note in expect::check(expect::BASELINE, &rows, None)? {
            eprintln!("{note}");
        }
    }
    Ok(())
}
