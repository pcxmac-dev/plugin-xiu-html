//! The engine: a document, a viewport and a resource resolver in; a display list and the
//! document's size out (D19).
//!
//! # What this crate owns
//!
//! - The pipeline, in separate stages: load (parse; fetch the style sheets and images it
//!   names through the resolver; read the images' sizes), style (the cascade for the
//!   viewport's media), layout (the box tree and the fragment tree) and paint (the display
//!   list).
//! - [`DocumentSession`]: a loaded document kept between renders, and the incremental
//!   relayout hook, [`Engine::set_viewport`]: a new viewport restyles (media queries),
//!   relays out and repaints, without parsing or fetching again.
//! - [`render`]: the pipeline in one call.
//! - [`Diagnostics`]: what could not be fetched or used, parse errors counted, properties
//!   not understood.
//! - The stack the tree walks run on ([`on_engine_stack`], [`ENGINE_STACK_SIZE`]): styling
//!   is iterative, but the box tree builder, layout and paint recurse once per level of the
//!   box tree. The parser nests no deeper than `lhtml_parse::MAX_TREE_DEPTH` and the box
//!   tree builder flattens past `lhtml_layout::MAX_BOX_DEPTH`; [`Engine::load`] and
//!   [`Engine::set_viewport`] run those stages on a thread of their own with a stack sized
//!   for that depth, so a deep page cannot overflow the embedder's thread (Xiu's, or the
//!   CLI's), which would abort the whole process.
//!
//! # What it must not do
//!
//! - Reach anything except through the resolver it is given, so never the network unless
//!   that resolver's policy allows it.
//! - Run script: there is no script engine (D13).
//! - Draw: Xiu draws the display list (the CLI's rasterizer is a test tool).
//! - Start processes or listen on ports.

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lhtml_css::media::{ColorScheme, MediaContext};
use lhtml_css::syntax::{ComponentValue, parse_component_values};
use lhtml_css::{Origin, StyleMap, StyleSheet, Stylist};
use lhtml_display_list::{DisplayList, Size};
use lhtml_dom::{Document, NodeId};
use lhtml_image::{ImageFormat, intrinsic_size, sniff};
use lhtml_layout::{BoxTree, FragmentTree, ImageInfo, IntrinsicSizes, build_box_tree, layout};
use lhtml_parse::ParseOptions;
use lhtml_resource::{Destination, Resource, ResourceRequest, ResourceResolver};
use lhtml_text::{FixedTextSystem, TextSystem};
use url::Url;

pub use lhtml_display_list as display_list;
pub use lhtml_resource as resource;

/// The most style sheets one document loads (`<style>`, `<link>` and `@import` together).
pub const MAX_STYLE_SHEETS: usize = 256;
/// How deep `@import`s nest.
pub const MAX_IMPORT_DEPTH: usize = 8;
/// The most images one document loads.
pub const MAX_IMAGES: usize = 1024;

/// The stack the box tree builder, layout and paint run on ([`on_engine_stack`]).
///
/// Measured on 2026-12-03 (0.1.0, Windows, Rust 1.99) on the deepest trees the limits let
/// through, ten thousand nested elements cut to 512 levels by the parser: `inline-block`s
/// need about 2.7 MiB in a debug build and 0.8 MiB in a release build; `div`s, tables and
/// bordered boxes 1.6 and 1.0 MiB; `span`s 1.0 and 0.3 MiB. This is twelve times the most a
/// debug build needed, room for the layouts still to come (tables, flex, grid, floats). It
/// is reserved, not committed: a page uses what its depth needs. In the browser build the
/// engine runs on the WASM module's own stack, which its linker sets (8 MiB is eight times
/// the most a release build needed).
pub const ENGINE_STACK_SIZE: usize = 32 * 1024 * 1024;

/// Runs `work` on a thread of its own with [`ENGINE_STACK_SIZE`] of stack and waits for it,
/// so the caller's thread (1 MiB on Windows' main thread) never holds the engine's tree
/// walks. A panic in `work` is raised again on the caller's thread. Where no thread can be
/// made (the browser build has none; a system out of threads), `work` runs on the caller's
/// thread, whose stack must then be as large (a WASM module's is set when it is linked).
pub fn on_engine_stack<R: Send>(work: impl FnOnce() -> R + Send) -> R {
    let mut work = Some(work);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let outcome = std::thread::scope(|scope| {
            let slot = &mut work;
            std::thread::Builder::new()
                .name("plugin-xiu-html engine".to_string())
                .stack_size(ENGINE_STACK_SIZE)
                .spawn_scoped(scope, move || slot.take().map(|work| work()))
                .map(|thread| thread.join())
        });
        match outcome {
            Ok(Ok(Some(value))) => return value,
            Ok(Err(panic)) => std::panic::resume_unwind(panic),
            // no thread was made, so `work` was not taken
            Ok(Ok(None)) | Err(_) => log::warn!("no thread for the engine: it runs on the caller's stack"),
        }
    }
    match work.take() {
        Some(work) => work(),
        None => unreachable!("the engine's work ran on its thread"),
    }
}

/// A document to render: its bytes, its media type (`text/html; charset=utf-8`; the
/// `charset` is the transport layer's encoding) and its URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentInput {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub base_url: Url,
}

impl DocumentInput {
    /// An HTML document.
    pub fn html(bytes: impl Into<Vec<u8>>, base_url: Url) -> DocumentInput {
        DocumentInput {
            bytes: bytes.into(),
            media_type: "text/html".to_string(),
            base_url,
        }
    }
}

/// The viewport a document is rendered for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// In CSS px.
    pub width: f32,
    pub height: f32,
    /// Device pixels per CSS px (Xiu's scale factor), for media queries.
    pub device_pixel_ratio: f32,
    pub color_scheme: ColorScheme,
}

impl Viewport {
    /// A light viewport of this size at scale 1.
    pub fn new(width: f32, height: f32) -> Viewport {
        Viewport {
            width,
            height,
            device_pixel_ratio: 1.0,
            color_scheme: ColorScheme::Light,
        }
    }

    fn media(&self) -> MediaContext {
        MediaContext {
            width: self.width,
            height: self.height,
            color_scheme: self.color_scheme,
            device_pixel_ratio: self.device_pixel_ratio,
        }
    }
}

/// Something the document named that could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub url: String,
    pub reason: String,
}

/// What a render learned on the way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics {
    pub parse_errors: usize,
    /// The encoding the document was decoded with.
    pub encoding: String,
    /// `NoQuirks`, `LimitedQuirks` or `Quirks`.
    pub quirks_mode: String,
    pub style_sheets: usize,
    pub images: usize,
    pub missing: Vec<Missing>,
    /// Properties the author's style sheets use that the registry does not have yet.
    pub unknown_properties: Vec<String>,
    /// The display list limits the last render reached (`lhtml_paint::LimitReached`): what
    /// was not drawn, or drawn opaque.
    pub limits: Vec<String>,
}

/// A rendered document.
#[derive(Clone, Debug)]
pub struct Rendered {
    pub display_list: DisplayList,
    /// The document's scrollable size, at least the viewport's.
    pub document_size: Size,
    pub diagnostics: Diagnostics,
}

/// Why a document could not be rendered at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderError {
    /// Not HTML (XML documents and images as documents are not handled yet).
    UnsupportedMediaType(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::UnsupportedMediaType(t) => write!(f, "cannot render a {t} document"),
        }
    }
}

impl std::error::Error for RenderError {}

/// A style sheet and the `media` it applies to.
#[derive(Clone, Debug)]
struct SheetEntry {
    sheet: Arc<StyleSheet>,
    media: Option<Vec<ComponentValue>>,
}

/// The images a document's `img` elements show.
#[derive(Clone, Debug, Default)]
struct Images(HashMap<NodeId, ImageInfo>);

impl IntrinsicSizes for Images {
    fn image(&self, element: NodeId) -> Option<ImageInfo> {
        self.0.get(&element).cloned()
    }
}

/// A loaded document, kept between renders.
#[derive(Clone, Debug)]
pub struct DocumentSession {
    document: Document,
    sheets: Vec<SheetEntry>,
    images: Images,
    image_resources: HashMap<String, Resource>,
    viewport: Viewport,
    styles: StyleMap,
    boxes: BoxTree,
    fragments: FragmentTree,
    rendered: Rendered,
}

impl DocumentSession {
    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn styles(&self) -> &StyleMap {
        &self.styles
    }

    pub fn box_tree(&self) -> &BoxTree {
        &self.boxes
    }

    pub fn fragments(&self) -> &FragmentTree {
        &self.fragments
    }

    pub fn rendered(&self) -> &Rendered {
        &self.rendered
    }

    pub fn into_rendered(self) -> Rendered {
        self.rendered
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    /// An image the document loaded, by the URL in the display list's image table.
    pub fn image(&self, url: &str) -> Option<&Resource> {
        self.image_resources.get(url)
    }

    /// The author's style sheets in cascade order, with whether each applies now.
    pub fn style_sheets(&self) -> Vec<(Arc<StyleSheet>, bool)> {
        let media = self.viewport.media();
        self.sheets
            .iter()
            .map(|e| (e.sheet.clone(), applies(e, &media)))
            .collect()
    }
}

fn applies(entry: &SheetEntry, media: &MediaContext) -> bool {
    entry
        .media
        .as_ref()
        .is_none_or(|m| lhtml_css::media::evaluate(m, media))
}

/// The engine: it keeps a text system (its fonts) between documents.
pub struct Engine<T: TextSystem> {
    text: T,
}

impl<T: TextSystem> std::fmt::Debug for Engine<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine").finish_non_exhaustive()
    }
}

#[cfg(feature = "system-fonts")]
impl Engine<lhtml_text::CosmicTextSystem> {
    /// An engine with the operating system's fonts (loading them takes a while: keep it).
    pub fn with_system_fonts() -> Self {
        Engine::new(lhtml_text::CosmicTextSystem::with_system_fonts())
    }
}

impl Engine<FixedTextSystem> {
    /// An engine whose every glyph is a 1em box: results that do not depend on fonts.
    pub fn with_fixed_font() -> Self {
        Engine::new(FixedTextSystem::new())
    }
}

impl<T: TextSystem> Engine<T> {
    pub fn new(text: T) -> Engine<T> {
        Engine { text }
    }

    pub fn text(&self) -> &T {
        &self.text
    }

    pub fn text_mut(&mut self) -> &mut T {
        &mut self.text
    }

    pub fn into_text(self) -> T {
        self.text
    }
}

impl<T: TextSystem + Send> Engine<T> {
    /// Loads a document: parses it, fetches what it names through `resolver` (on the
    /// caller's thread), and renders it for `viewport` (styled, laid out and painted on the
    /// engine's own stack, [`on_engine_stack`]).
    pub fn load(
        &mut self,
        input: &DocumentInput,
        viewport: Viewport,
        resolver: &dyn ResourceResolver,
    ) -> Result<DocumentSession, RenderError> {
        let essence = input
            .media_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !matches!(essence.as_str(), "" | "text/html") {
            return Err(RenderError::UnsupportedMediaType(essence));
        }
        let parsed = lhtml_parse::parse(
            &input.bytes,
            &input.media_type,
            input.base_url.clone(),
            &ParseOptions::default(),
        );
        let document = parsed.document;
        let mut diagnostics = Diagnostics {
            parse_errors: parsed.errors.len() + parsed.errors_dropped,
            encoding: parsed.encoding.name().to_string(),
            quirks_mode: format!("{:?}", document.quirks_mode()),
            ..Diagnostics::default()
        };
        let sheets = load_style_sheets(&document, resolver, &mut diagnostics);
        let (images, image_resources) = load_images(&document, resolver, &mut diagnostics);
        diagnostics.style_sheets = sheets.len();
        diagnostics.images = images.0.len();
        for entry in &sheets {
            for property in &entry.sheet.unknown_properties {
                if !diagnostics.unknown_properties.contains(property) {
                    diagnostics.unknown_properties.push(property.clone());
                }
            }
        }
        let mut session = DocumentSession {
            document,
            sheets,
            images,
            image_resources,
            viewport,
            styles: StyleMap::default(),
            boxes: BoxTree::default(),
            fragments: FragmentTree {
                root: None,
                viewport: lhtml_layout::Size::default(),
                scrollable: lhtml_layout::Size::default(),
                canvas_background: lhtml_css::Rgba::TRANSPARENT,
                canvas_background_node: None,
            },
            rendered: Rendered {
                display_list: DisplayList::new(Size::default()),
                document_size: Size::default(),
                diagnostics,
            },
        };
        on_engine_stack(|| self.restyle_and_render(&mut session));
        Ok(session)
    }

    /// The incremental relayout hook: renders a loaded document for a new viewport without
    /// parsing or fetching again. In 0.1.0 it restyles (media queries may change), rebuilds
    /// the boxes, relays out and repaints, on the engine's own stack; what is reused will
    /// grow behind this call.
    pub fn set_viewport<'s>(&mut self, session: &'s mut DocumentSession, viewport: Viewport) -> &'s Rendered {
        if session.viewport != viewport {
            session.viewport = viewport;
            on_engine_stack(|| self.restyle_and_render(session));
        }
        &session.rendered
    }

    fn restyle_and_render(&mut self, session: &mut DocumentSession) {
        let media = session.viewport.media();
        let mut stylist = Stylist::new(media);
        for entry in session.sheets.iter().filter(|e| applies(e, &media)) {
            stylist.add_stylesheet(entry.sheet.clone());
        }
        session.styles = stylist.style_document(&session.document);
        session.boxes = build_box_tree(&session.document, &session.styles, &session.images);
        let viewport = lhtml_layout::Viewport {
            width: session.viewport.width,
            height: session.viewport.height,
        };
        session.fragments = layout(&session.boxes, viewport, &mut self.text);
        let (display_list, limits) = lhtml_paint::paint_noting(&session.fragments, &self.text);
        session.rendered.diagnostics.limits = limits.iter().map(|l| format!("{l:?}")).collect();
        session.rendered.document_size = display_list.size;
        session.rendered.display_list = display_list;
    }
}

/// Renders a document in one call. With the `system-fonts` feature (the default) it loads
/// the operating system's fonts each time: keep an [`Engine`] to render more than once.
pub fn render(
    input: &DocumentInput,
    viewport: Viewport,
    resolver: &dyn ResourceResolver,
) -> Result<Rendered, RenderError> {
    #[cfg(feature = "system-fonts")]
    let mut engine = Engine::with_system_fonts();
    #[cfg(not(feature = "system-fonts"))]
    let mut engine = Engine::with_fixed_font();
    Ok(engine.load(input, viewport, resolver)?.into_rendered())
}

fn missing(diagnostics: &mut Diagnostics, url: impl Into<String>, reason: impl Into<String>) {
    let (url, reason) = (url.into(), reason.into());
    log::debug!("not used: {url}: {reason}");
    diagnostics.missing.push(Missing { url, reason });
}

/// A style sheet's bytes as text: a BOM decides, otherwise UTF-8 (CSS Syntax 3, 3.2, with
/// the referring document's encoding not consulted yet).
fn css_text(bytes: &[u8]) -> String {
    let (text, _, _) = match encoding_from_bom(bytes) {
        Some(encoding) => encoding.decode(bytes),
        None => encoding_rs::UTF_8.decode(bytes),
    };
    text.into_owned()
}

fn encoding_from_bom(bytes: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    encoding_rs::Encoding::for_bom(bytes).map(|(encoding, _)| encoding)
}

/// The document's style sheets in tree order (`<style>`, `<link rel=stylesheet>`), each
/// after the sheets it `@import`s.
fn load_style_sheets(
    doc: &Document,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Diagnostics,
) -> Vec<SheetEntry> {
    let mut sheets = Vec::new();
    let mut seen = HashSet::new();
    let quirks = doc.quirks_mode();
    for node in doc.descendants(NodeId::DOCUMENT) {
        let media = doc.attr(node, "media").map(parse_component_values);
        if doc.is_html_element(node, "style") {
            let kind = doc.attr(node, "type").unwrap_or("text/css").trim().to_ascii_lowercase();
            if !(kind.is_empty() || kind == "text/css") {
                continue;
            }
            let sheet = StyleSheet::parse(
                &doc.text_content(node),
                Origin::Author,
                Some(doc.base_url().clone()),
                quirks,
            );
            add_sheet(sheet, media, 0, doc, resolver, &mut seen, &mut sheets, diagnostics);
        } else if doc.is_html_element(node, "link") {
            let rel = doc.attr(node, "rel").unwrap_or("").to_ascii_lowercase();
            let rel: Vec<&str> = rel.split_ascii_whitespace().collect();
            if !rel.contains(&"stylesheet") || rel.contains(&"alternate") {
                continue;
            }
            let Some(href) = doc.attr(node, "href") else {
                continue;
            };
            let Ok(url) = doc.base_url().join(href.trim()) else {
                missing(diagnostics, href, "not a URL");
                continue;
            };
            if let Some(sheet) = fetch_sheet(&url, doc.url(), resolver, quirks, &mut seen, diagnostics) {
                add_sheet(sheet, media, 0, doc, resolver, &mut seen, &mut sheets, diagnostics);
            }
        }
    }
    sheets
}

fn fetch_sheet(
    url: &Url,
    initiator: &Url,
    resolver: &dyn ResourceResolver,
    quirks: lhtml_dom::QuirksMode,
    seen: &mut HashSet<String>,
    diagnostics: &mut Diagnostics,
) -> Option<StyleSheet> {
    if !seen.insert(url.to_string()) {
        // fetched already: an @import cycle, or the same sheet twice
        return None;
    }
    let request = ResourceRequest {
        url: url.clone(),
        destination: Destination::Style,
        initiator: Some(initiator.clone()),
    };
    match resolver.fetch(&request) {
        Ok(resource) => Some(StyleSheet::parse(
            &css_text(&resource.bytes),
            Origin::Author,
            Some(url.clone()),
            quirks,
        )),
        Err(e) => {
            missing(diagnostics, url.as_str(), e.to_string());
            None
        }
    }
}

/// Adds a sheet after the sheets it imports.
#[allow(clippy::too_many_arguments)]
fn add_sheet(
    sheet: StyleSheet,
    media: Option<Vec<ComponentValue>>,
    depth: usize,
    doc: &Document,
    resolver: &dyn ResourceResolver,
    seen: &mut HashSet<String>,
    sheets: &mut Vec<SheetEntry>,
    diagnostics: &mut Diagnostics,
) {
    let base = sheet.base_url.clone().unwrap_or_else(|| doc.base_url().clone());
    for import in sheet.imports() {
        if sheets.len() >= MAX_STYLE_SHEETS || depth >= MAX_IMPORT_DEPTH {
            missing(
                diagnostics,
                import,
                "too many style sheets, or @imports nested too deep",
            );
            continue;
        }
        let Ok(url) = base.join(import) else {
            missing(diagnostics, import, "not a URL");
            continue;
        };
        if let Some(imported) = fetch_sheet(&url, &base, resolver, doc.quirks_mode(), seen, diagnostics) {
            add_sheet(
                imported,
                media.clone(),
                depth + 1,
                doc,
                resolver,
                seen,
                sheets,
                diagnostics,
            );
        }
    }
    if sheets.len() < MAX_STYLE_SHEETS {
        sheets.push(SheetEntry {
            sheet: Arc::new(sheet),
            media,
        });
    }
}

/// The `img` elements' images: fetched, sniffed and sized (decoding is the drawer's).
fn load_images(
    doc: &Document,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Diagnostics,
) -> (Images, HashMap<String, Resource>) {
    let mut images = Images::default();
    let mut resources: HashMap<String, Resource> = HashMap::new();
    for node in doc.descendants(NodeId::DOCUMENT) {
        if !doc.is_html_element(node, "img") {
            continue;
        }
        let Some(src) = doc.attr(node, "src").map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Ok(url) = doc.base_url().join(src) else {
            missing(diagnostics, src, "not a URL");
            continue;
        };
        let key = url.to_string();
        if !resources.contains_key(&key) {
            if resources.len() >= MAX_IMAGES {
                missing(diagnostics, key, "too many images");
                continue;
            }
            let request = ResourceRequest {
                url: url.clone(),
                destination: Destination::Image,
                initiator: Some(doc.url().clone()),
            };
            match resolver.fetch(&request) {
                Ok(resource) => {
                    resources.insert(key.clone(), resource);
                }
                Err(e) => {
                    missing(diagnostics, key, e.to_string());
                    continue;
                }
            }
        }
        let resource = &resources[&key];
        let format = sniff(&resource.bytes);
        let Some(size) = intrinsic_size(&resource.bytes) else {
            let why = match format {
                Some(f) => format!("{}: its size is not read yet", f.media_type()),
                None => "not an image format recognised".to_string(),
            };
            missing(diagnostics, key, why);
            continue;
        };
        images.0.insert(
            node,
            ImageInfo {
                url: key,
                media_type: format
                    .map(|f: ImageFormat| f.media_type().to_string())
                    .or_else(|| resource.media_type.clone()),
                width: size.width as f32,
                height: size.height as f32,
                fingerprint: Some(lhtml_display_list::Fingerprint::of(&resource.bytes).0),
            },
        );
    }
    (images, resources)
}

#[cfg(test)]
mod tests {
    use lhtml_display_list::DisplayItem;
    use lhtml_resource::{MemoryResolver, PolicyResolver};

    use super::*;

    fn url(path: &str) -> Url {
        Url::parse(&format!("file:///site/{path}")).unwrap()
    }

    fn site() -> MemoryResolver {
        let mut site = MemoryResolver::new();
        site.insert(&url("base.css"), Some("text/css"), "div { height: 10px }");
        site.insert(
            &url("main.css"),
            Some("text/css"),
            "@import 'base.css'; .wide { background-color: #ff0000 } @media (max-width: 500px) { .wide { background-color: #0000ff } }",
        );
        // a 3x2 GIF header: sized, not decoded
        site.insert(&url("a.gif"), Some("image/gif"), &b"GIF89a\x03\x00\x02\x00"[..]);
        site
    }

    const PAGE: &str = "<!doctype html><html><head><link rel=stylesheet href=main.css>\
        <style>body { margin: 0 }</style></head>\
        <body><div class=wide></div><img src=a.gif><img src=missing.png>\
        <link rel=stylesheet href='https://example.com/x.css'></body></html>";

    fn colours(list: &DisplayList) -> Vec<(u8, u8, u8)> {
        list.items
            .iter()
            .filter_map(|i| match i {
                DisplayItem::Rect { color, .. } => Some((color.r, color.g, color.b)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_page_loads_its_sheets_and_images_through_the_resolver_only() {
        let site = site();
        let resolver = PolicyResolver::local_only(&site);
        let mut engine = Engine::with_fixed_font();
        let input = DocumentInput::html(PAGE, url("index.html"));
        let session = engine.load(&input, Viewport::new(800.0, 600.0), &resolver).unwrap();
        let rendered = session.rendered();
        let d = &rendered.diagnostics;
        assert_eq!((d.style_sheets, d.images), (3, 1));
        assert_eq!(d.quirks_mode, "NoQuirks");
        let missing: Vec<&str> = d.missing.iter().map(|m| m.url.as_str()).collect();
        assert_eq!(missing, vec!["https://example.com/x.css", "file:///site/missing.png"]);
        assert!(d.missing[0].reason.contains("denied"));
        assert_eq!(colours(&rendered.display_list), vec![(255, 0, 0)]);
        assert_eq!(rendered.display_list.images.len(), 1);
        assert_eq!(rendered.display_list.images[0].width, 3);
        assert!(session.image("file:///site/a.gif").is_some());
        assert_eq!(rendered.display_list.validate(), Ok(()));
    }

    #[test]
    fn a_new_viewport_restyles_without_loading_again() {
        let site = site();
        let resolver = PolicyResolver::local_only(&site);
        let mut engine = Engine::with_fixed_font();
        let input = DocumentInput::html(PAGE, url("index.html"));
        let mut session = engine.load(&input, Viewport::new(800.0, 600.0), &resolver).unwrap();
        let narrow = engine.set_viewport(&mut session, Viewport::new(400.0, 600.0));
        assert_eq!(colours(&narrow.display_list), vec![(0, 0, 255)]);
        assert_eq!(narrow.display_list.viewport.width, 400.0);
        assert_eq!(session.viewport().width, 400.0);
    }

    /// A resolver that records every request the policy lets through to it.
    #[derive(Default)]
    struct Recording(std::cell::RefCell<Vec<String>>);

    impl ResourceResolver for Recording {
        fn fetch(&self, request: &ResourceRequest) -> Result<Resource, lhtml_resource::ResourceError> {
            self.0.borrow_mut().push(request.url.to_string());
            Err(lhtml_resource::ResourceError::NotFound {
                url: request.url.clone(),
            })
        }
    }

    /// A `file:` page's references to other machines (`//host/share/...`, which resolve to
    /// `file://host/share/...`), named pipes and administrative shares never reach the
    /// resolver behind the default policy: on Windows each would be opened over the network
    /// or as a device.
    #[test]
    fn a_file_page_reaches_no_other_machine() {
        let recording = Recording::default();
        let resolver = PolicyResolver::local_only(&recording);
        let page = "<!doctype html><link rel=stylesheet href='//attacker.invalid/share/a.css'>\
            <style>@import '//attacker.invalid/share/c.css';</style>\
            <img src='//attacker.invalid/share/b.png'><img src='file://./pipe/liminal-net'>\
            <img src='file://127.0.0.1/c$/x.png'><img src='local.png'>";
        let input = DocumentInput::html(page, Url::parse("file:///C:/site/index.html").unwrap());
        let session = Engine::with_fixed_font()
            .load(&input, Viewport::new(100.0, 100.0), &resolver)
            .unwrap();
        // only the page's own folder was asked for
        assert_eq!(*recording.0.borrow(), vec!["file:///C:/site/local.png".to_string()]);
        let missing = &session.rendered().diagnostics.missing;
        let denied: Vec<&str> = missing
            .iter()
            .filter(|m| m.reason.contains("denied"))
            .map(|m| m.url.as_str())
            .collect();
        assert_eq!(
            denied,
            vec![
                "file://attacker.invalid/share/a.css",
                "file://attacker.invalid/share/c.css",
                "file://attacker.invalid/share/b.png",
                "file://./pipe/liminal-net",
                "file://127.0.0.1/c$/x.png",
            ],
            "{missing:?}"
        );
    }

    /// Thousands of nested elements of every kind that recurses in layout and paint: the
    /// parser stops nesting at its limit, the engine lays out and paints on its own stack,
    /// and the session is relaid out and dropped on the test thread's (2 MiB) stack. Before
    /// the limits, 350 nested `div`s aborted a debug build's 1 MiB main thread.
    #[test]
    fn ten_thousand_nested_elements_render() {
        // ten thousand of the reviewer's case; the rest only need to pass the limit (each
        // start tag makes the parser search its open elements, so ten thousand of each
        // would cost seconds)
        let cases = [
            ("<div>", "</div>", 10_000),
            ("<span>", "</span>", 2_000),
            ("<div style='display:inline-block'>", "</div>", 2_000),
            ("<table><tr><td>", "</td></tr></table>", 600),
            ("<div>x<span style='display:inline-block'>y", "</span></div>", 2_000),
            (
                "<div style='padding:1px;border:1px solid;opacity:0.9'>x",
                "</div>",
                2_000,
            ),
        ];
        let mut engine = Engine::with_fixed_font();
        for (open, close, n) in cases {
            let html = format!("<!doctype html><body>{}z{}", open.repeat(n), close.repeat(n));
            let input = DocumentInput::html(html, url("deep.html"));
            let mut session = engine
                .load(&input, Viewport::new(800.0, 600.0), &MemoryResolver::new())
                .unwrap();
            assert!(
                session.box_tree().depth() <= lhtml_parse::MAX_TREE_DEPTH + 2,
                "{open}: {}",
                session.box_tree().depth()
            );
            assert_eq!(session.rendered().display_list.validate(), Ok(()), "{open}");
            let narrow = engine.set_viewport(&mut session, Viewport::new(300.0, 600.0));
            assert_eq!(narrow.display_list.validate(), Ok(()), "{open}");
            drop(session);
        }
    }

    /// The engine's stack is a thread of its own: a panic there reaches the caller.
    #[test]
    fn a_panic_on_the_engine_stack_reaches_the_caller() {
        let caught = std::panic::catch_unwind(|| on_engine_stack(|| panic!("inside")));
        assert!(caught.is_err());
        assert_eq!(on_engine_stack(|| 6 * 7), 42);
    }

    #[test]
    fn only_html_is_rendered() {
        let input = DocumentInput {
            bytes: Vec::new(),
            media_type: "image/png".into(),
            base_url: url("a.png"),
        };
        let mut engine = Engine::with_fixed_font();
        assert_eq!(
            engine
                .load(&input, Viewport::new(10.0, 10.0), &MemoryResolver::new())
                .err(),
            Some(RenderError::UnsupportedMediaType("image/png".into()))
        );
    }

    #[test]
    fn the_document_size_covers_the_content() {
        let mut engine = Engine::with_fixed_font();
        let input = DocumentInput::html(
            "<body style='margin:0'><div style='height:2000px'></div>",
            url("tall.html"),
        );
        let session = engine
            .load(&input, Viewport::new(300.0, 200.0), &MemoryResolver::new())
            .unwrap();
        assert_eq!(
            session.rendered().document_size,
            Size {
                width: 300.0,
                height: 2000.0
            }
        );
    }

    /// Lengths saturate at lhtml_css::MAX_LENGTH and font sizes at MAX_FONT_SIZE, so even
    /// absurd numbers make a list that validates (two nested `padding: 2e38px` boxes used to
    /// make an infinite document).
    #[test]
    fn absurd_lengths_saturate_and_the_list_validates() {
        let pages = [
            "<div style='padding:2e38px'><div style='padding:2e38px'>x</div></div>",
            "<div style='margin-left:-3e38px;width:1e39px;border:3e38px solid'>x</div>",
            "<div style='font-size:1e30px'>x<span style='font-size:1e30em'>y</span></div>",
            "<div style='width:1e30%'><div style='width:1e30%'><div style='width:1e30%'>x</div></div></div>",
            "<div style='line-height:1e30'>x</div><div style='line-height:1e30%'>y</div>",
            "<div style='height:1e38vh;border-radius:1e38px;background-color:red'>x</div>",
        ];
        let mut engine = Engine::with_fixed_font();
        for (i, page) in pages.into_iter().enumerate() {
            let input = DocumentInput::html(format!("<body>{page}"), url("absurd.html"));
            let rendered = engine
                .load(&input, Viewport::new(800.0, 600.0), &MemoryResolver::new())
                .unwrap()
                .into_rendered();
            let list = &rendered.display_list;
            assert_eq!(list.validate(), Ok(()), "page {i}");
            assert_eq!(DisplayList::from_bytes(&list.to_bytes()).as_ref(), Ok(list), "page {i}");
            let size = rendered.document_size;
            assert!(
                size.width <= lhtml_css::MAX_LENGTH && size.height <= lhtml_css::MAX_LENGTH,
                "page {i}"
            );
            for item in &list.items {
                if let DisplayItem::Text(run) = item {
                    assert!(run.size <= lhtml_css::MAX_FONT_SIZE, "page {i}");
                }
            }
        }
        let rendered = engine
            .load(
                &DocumentInput::html("x", url("v.html")),
                Viewport::new(f32::INFINITY, f32::NAN),
                &MemoryResolver::new(),
            )
            .unwrap()
            .into_rendered();
        assert_eq!(rendered.display_list.validate(), Ok(()));
    }
}
