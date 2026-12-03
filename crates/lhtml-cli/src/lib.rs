//! `xiu-html`'s commands, as a library: a local page's DOM, computed styles, box tree,
//! fragment tree and display list as text, and a display list rasterized to PNG. The
//! reftest runner (T34) calls these functions in its own process.
//!
//! # What this crate owns
//!
//! - Loading a local page ([`load_page`]): the page and everything it names are read inside
//!   one folder, through `lhtml-resource`'s file provider with the network denied.
//! - The dumps ([`dump_dom`], [`dump_styles`], [`dump_boxes`], [`dump_fragments`],
//!   [`display_list_json`]).
//! - The test rasterizer ([`rasterize`], over tiny-skia) and PNG output ([`encode_png`]).
//!
//! # What it must not do
//!
//! - Reach the network, start processes or listen on ports.
//! - Stand in for Xiu: the rasterizer is a test tool (see [`raster`]).

#![forbid(unsafe_code)]

pub mod raster;

use std::fmt::Write as _;
use std::path::Path;

use lhtml_css::ComputedValues;
use lhtml_display_list::ImageDescriptor;
use lhtml_dom::NodeId;
use lhtml_engine::{DocumentInput, DocumentSession, Engine, RenderError, Viewport};
use lhtml_image::{BuiltinDecoder, DecodedImage, ImageDecoder};
use lhtml_resource::{
    Destination, LocalFileProvider, PolicyResolver, ResourceError, ResourceRequest, ResourceResolver,
    media_type_for_extension,
};
use lhtml_text::{CosmicTextSystem, FixedTextSystem, GlyphRasterizer, TextSystem};
use url::Url;

pub use raster::{RasterImage, RasterNotes, rasterize};

/// A text system that also rasterizes glyphs: what the CLI renders and draws with. It is
/// `Send`, since the engine lays out on a thread of its own (`lhtml_engine::on_engine_stack`).
pub trait Glyphs: TextSystem + GlyphRasterizer + Send {}

impl<T: TextSystem + GlyphRasterizer + Send> Glyphs for T {}

/// The CLI's engine.
pub type CliEngine = Engine<Box<dyn Glyphs>>;

/// An engine with the machine's fonts, or with every glyph a 1em box (`fixed`).
pub fn engine(fixed: bool) -> CliEngine {
    let text: Box<dyn Glyphs> = if fixed {
        Box::new(FixedTextSystem::new())
    } else {
        Box::new(CosmicTextSystem::with_system_fonts())
    };
    Engine::new(text)
}

/// What went wrong.
#[derive(Debug)]
pub enum CliError {
    Io(String),
    Resource(ResourceError),
    Render(RenderError),
    Format(lhtml_display_list::FormatError),
    Raster(String),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Io(why) | CliError::Raster(why) => f.write_str(why),
            CliError::Resource(e) => write!(f, "{e}"),
            CliError::Render(e) => write!(f, "{e}"),
            CliError::Format(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CliError {}

/// The resolver for a folder: its files, `data:` URLs, and no network (no other machine's
/// shares either: `lhtml-resource`'s `LocalOnly` policy and file provider).
pub fn folder_resolver(root: &Path) -> Result<PolicyResolver<LocalFileProvider>, CliError> {
    let files = LocalFileProvider::new(root).map_err(|e| CliError::Io(format!("{}: {e}", root.display())))?;
    Ok(PolicyResolver::local_only(files))
}

/// The pixels of the images a display list names, read inside `root` through
/// [`folder_resolver`] and decoded: what [`rasterize`] asks for. A display list read from a
/// file is untrusted, so its image URLs get no more than a page's would. `None` for an image
/// that is denied, missing or not decoded.
pub fn folder_images(root: &Path) -> Result<impl FnMut(&ImageDescriptor) -> Option<DecodedImage> + use<>, CliError> {
    let resolver = folder_resolver(root)?;
    let decoder = BuiltinDecoder::default();
    Ok(move |image: &ImageDescriptor| {
        let url = Url::parse(&image.url).ok()?;
        let resource = resolver.fetch(&ResourceRequest::new(url, Destination::Image)).ok()?;
        decoder.decode(&resource.bytes).ok()
    })
}

/// Loads a local page. Everything is read inside `root` (the page's own folder when
/// `None`), the page included; nothing goes over the network.
pub fn load_page(
    engine: &mut CliEngine,
    page: &Path,
    root: Option<&Path>,
    viewport: Viewport,
) -> Result<DocumentSession, CliError> {
    let page = page
        .canonicalize()
        .map_err(|e| CliError::Io(format!("{}: {e}", page.display())))?;
    let root = match root {
        Some(root) => root.to_path_buf(),
        None => page
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| CliError::Io(format!("{}: no folder", page.display())))?,
    };
    let resolver = folder_resolver(&root)?;
    let url = Url::from_file_path(&page).map_err(|_| CliError::Io(format!("{}: not a file URL", page.display())))?;
    let resource = resolver
        .fetch(&ResourceRequest::new(url.clone(), Destination::Document))
        .map_err(CliError::Resource)?;
    let media_type = resource
        .media_type
        .clone()
        .or_else(|| {
            page.extension()
                .and_then(|e| e.to_str())
                .and_then(media_type_for_extension)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "text/html".to_string());
    let input = DocumentInput {
        bytes: resource.bytes,
        media_type,
        base_url: url,
    };
    engine.load(&input, viewport, &resolver).map_err(CliError::Render)
}

/// The DOM in the html5lib-tests tree format.
pub fn dump_dom(session: &DocumentSession) -> String {
    session.document().dump()
}

/// Each element's computed values that differ from the initial ones, indented by depth;
/// custom properties where they differ from the parent's.
pub fn dump_styles(session: &DocumentSession) -> String {
    let doc = session.document();
    let mut initial = ComputedValues::initial();
    initial.finish();
    let mut out = String::new();
    for node in doc.descendants(NodeId::DOCUMENT) {
        let (Some(name), Some(style)) = (doc.local_name(node), session.styles().get(node)) else {
            continue;
        };
        let parent = doc.parent(node).and_then(|p| session.styles().get(p));
        let depth = doc.ancestors(node).count().saturating_sub(1);
        let _ = writeln!(
            out,
            "{:indent$}<{name}> {}",
            "",
            style_differences(style, &initial, parent.map(|p| &**p)),
            indent = depth * 2
        );
    }
    out
}

fn style_differences(style: &ComputedValues, initial: &ComputedValues, parent: Option<&ComputedValues>) -> String {
    let mut parts: Vec<String> = Vec::new();
    macro_rules! differ {
        ($($field:ident),* $(,)?) => {
            $(if style.$field != initial.$field {
                parts.push(format!("{}: {:?}", stringify!($field).replace('_', "-"), style.$field));
            })*
        };
    }
    differ!(
        display,
        width,
        height,
        min_width,
        min_height,
        max_width,
        max_height,
        box_sizing,
        margin_top,
        margin_right,
        margin_bottom,
        margin_left,
        padding_top,
        padding_right,
        padding_bottom,
        padding_left,
        border_top_width,
        border_right_width,
        border_bottom_width,
        border_left_width,
        border_top_style,
        border_right_style,
        border_bottom_style,
        border_left_style,
        border_top_color,
        border_right_color,
        border_bottom_color,
        border_left_color,
        border_top_left_radius,
        border_top_right_radius,
        border_bottom_right_radius,
        border_bottom_left_radius,
        color,
        background_color,
        font_family,
        font_size,
        font_weight,
        font_style,
        line_height,
        text_align,
        white_space,
        visibility,
        opacity,
    );
    let inherited_custom =
        parent.is_some_and(|p| std::sync::Arc::ptr_eq(&p.custom, &style.custom) || p.custom == style.custom);
    if !style.custom.is_empty() && !inherited_custom {
        let names: Vec<&str> = style.custom.keys().map(String::as_str).collect();
        parts.push(format!("custom properties: {}", names.join(", ")));
    }
    if parts.is_empty() {
        "(initial)".to_string()
    } else {
        parts.join("; ")
    }
}

pub fn dump_boxes(session: &DocumentSession) -> String {
    session.box_tree().dump(session.document())
}

pub fn dump_fragments(session: &DocumentSession) -> String {
    session.fragments().dump(session.document())
}

pub fn display_list_json(session: &DocumentSession) -> String {
    session.rendered().display_list.to_json()
}

/// What a render noticed, as text: the diagnostics, one fact a line.
pub fn dump_diagnostics(session: &DocumentSession) -> String {
    let d = &session.rendered().diagnostics;
    let mut out = format!(
        "encoding {}, {}, {} parse errors, {} style sheets, {} images\n",
        d.encoding, d.quirks_mode, d.parse_errors, d.style_sheets, d.images
    );
    for m in &d.missing {
        let _ = writeln!(out, "missing {}: {}", m.url, m.reason);
    }
    if !d.unknown_properties.is_empty() {
        let _ = writeln!(out, "properties not supported yet: {}", d.unknown_properties.join(", "));
    }
    out
}

/// A rasterized image as PNG.
pub fn encode_png(image: &RasterImage) -> Result<Vec<u8>, CliError> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| CliError::Io(e.to_string()))?;
        writer
            .write_image_data(&image.pixels)
            .map_err(|e| CliError::Io(e.to_string()))?;
        writer.finish().map_err(|e| CliError::Io(e.to_string()))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use lhtml_display_list::DisplayList;
    use lhtml_image::{BuiltinDecoder, ImageDecoder};
    use lhtml_resource::MemoryResolver;

    use super::*;

    fn render(html: &str, width: f32, height: f32) -> DisplayList {
        let mut engine = Engine::with_fixed_font();
        let input = DocumentInput::html(html, Url::parse("file:///t/index.html").unwrap());
        let session = engine
            .load(
                &input,
                Viewport::new(width, height),
                &PolicyResolver::local_only(MemoryResolver::new()),
            )
            .unwrap();
        session.into_rendered().display_list
    }

    fn raster(list: &DisplayList) -> RasterImage {
        let mut text: Box<dyn Glyphs> = Box::new(FixedTextSystem::new());
        rasterize(list, 1.0, &mut *text, &mut |_| None).unwrap().0
    }

    #[test]
    fn boxes_and_the_canvas_are_drawn() {
        let list = render(
            "<!doctype html><body style='margin:0;background-color:#00ff00'>\
             <div style='width:10px;height:10px;background-color:#ff0000'></div>",
            20.0,
            20.0,
        );
        let image = raster(&list);
        assert_eq!((image.width, image.height), (20, 20));
        assert_eq!(image.pixel(5, 5), Some([255, 0, 0, 255]));
        assert_eq!(image.pixel(15, 15), Some([0, 255, 0, 255]));
    }

    #[test]
    fn text_draws_with_the_fixed_font() {
        // a 10px "X" is a 10px square from the line's top (ascent 8px)
        let list = render(
            "<!doctype html><body style='margin:0;font-size:10px;color:#0000ff'>X",
            20.0,
            20.0,
        );
        let image = raster(&list);
        assert_eq!(image.pixel(0, 0), Some([0, 0, 255, 255]));
        assert_eq!(image.pixel(9, 9), Some([0, 0, 255, 255]));
        assert_eq!(image.pixel(10, 5), Some([255, 255, 255, 255]));
    }

    #[test]
    fn opacity_groups_and_borders() {
        let list = render(
            "<!doctype html><body style='margin:0'>\
             <div style='opacity:0.5;background-color:#ff0000;height:10px'></div>\
             <div style='border:2px solid #000000;height:6px'></div>",
            20.0,
            20.0,
        );
        let image = raster(&list);
        let half = image.pixel(5, 5).unwrap();
        assert_eq!(half[0], 255);
        assert!((126..=129).contains(&half[1]), "{half:?}");
        // the border box is y 10 to 20: 2px sides around a white inside
        assert_eq!(image.pixel(0, 15), Some([0, 0, 0, 255]));
        assert_eq!(image.pixel(5, 14), Some([255, 255, 255, 255]));
        assert_eq!(image.pixel(10, 19), Some([0, 0, 0, 255]));
    }

    #[test]
    fn a_png_round_trips() {
        let image = raster(&render("<body style='margin:0;background-color:#123456'>", 4.0, 3.0));
        let png = encode_png(&image).unwrap();
        let decoded = BuiltinDecoder::default().decode(&png).unwrap();
        assert_eq!((decoded.width, decoded.height), (4, 3));
        assert_eq!(decoded.pixels, image.pixels);
        assert_eq!(&decoded.pixels[..4], &[0x12, 0x34, 0x56, 255]);
    }

    #[test]
    fn a_local_page_loads_inside_its_folder() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let mut engine: CliEngine = Engine::new(Box::new(FixedTextSystem::new()));
        let session = load_page(
            &mut engine,
            &fixtures.join("hello.html"),
            None,
            Viewport::new(320.0, 240.0),
        )
        .unwrap();
        assert!(dump_dom(&session).contains("<p>"));
        let styles = dump_styles(&session);
        assert!(styles.contains("<h1> display: Block"), "{styles}");
        assert!(dump_boxes(&session).contains("Text \"Hello\""));
        assert!(dump_fragments(&session).contains("Line"));
        let diagnostics = dump_diagnostics(&session);
        assert!(diagnostics.contains("1 style sheets"), "{diagnostics}");
        assert!(
            diagnostics.contains("missing https://example.com/tracker.css"),
            "{diagnostics}"
        );
        let list = DisplayList::from_json(&display_list_json(&session)).unwrap();
        assert_eq!(list, session.rendered().display_list);
    }

    /// Every dump of a page nested ten thousand deep, on the test thread's stack: the dumps
    /// walk with stacks of their own, and the engine lays out on its own thread.
    #[test]
    fn a_deep_page_dumps_and_draws() {
        let html = format!(
            "<!doctype html><body>{}z{}",
            "<div>".repeat(10_000),
            "</div>".repeat(10_000)
        );
        let mut engine: CliEngine = Engine::new(Box::new(FixedTextSystem::new()));
        let input = DocumentInput::html(html, Url::parse("file:///t/deep.html").unwrap());
        let session = engine
            .load(
                &input,
                Viewport::new(200.0, 100.0),
                &PolicyResolver::local_only(MemoryResolver::new()),
            )
            .unwrap();
        assert_eq!(dump_dom(&session).matches("<div>").count(), 10_000);
        assert_eq!(dump_styles(&session).matches("<div>").count(), 10_000);
        assert!(dump_boxes(&session).contains("Text \"z\""));
        assert!(dump_fragments(&session).contains("Text \"z\""));
        let list = DisplayList::from_json(&display_list_json(&session)).unwrap();
        assert_eq!(raster(&list).width, 200);
    }

    /// A display list read from a file is untrusted: the images it names are read through the
    /// folder's resolver, which reaches no other machine and no device.
    #[test]
    fn a_display_list_reaches_no_other_machine() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let resolver = folder_resolver(&fixtures).unwrap();
        let mut images = folder_images(&fixtures).unwrap();
        for url in [
            "file://attacker.invalid/share/x.png",
            "file://./pipe/liminal-net",
            "file://127.0.0.1/c$/x.png",
        ] {
            let request = ResourceRequest::new(Url::parse(url).unwrap(), Destination::Image);
            assert!(
                matches!(resolver.fetch(&request), Err(ResourceError::Denied { .. })),
                "{url}"
            );
            let image = lhtml_display_list::ImageDescriptor {
                url: url.to_string(),
                media_type: None,
                width: 1,
                height: 1,
                fingerprint: None,
            };
            assert!(images(&image).is_none(), "{url}");
        }
    }
}
