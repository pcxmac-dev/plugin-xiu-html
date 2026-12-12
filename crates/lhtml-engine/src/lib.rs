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
//!   tree builder flattens past `lhtml_layout::MAX_BOX_DEPTH`; every call that styles, lays
//!   out or paints ([`Engine::load`], [`Engine::set_viewport`], [`Loading::paint`] and
//!   [`Loading::step`], [`Engine::set_element_data`], [`Engine::input`],
//!   [`Engine::navigate`], [`Engine::close_menus`]) runs those stages on a thread of its own
//!   with a stack sized for that depth, so a deep page cannot overflow the embedder's thread
//!   (Xiu's, or the CLI's), which would abort the whole process.
//! - The two-phase load ([`Engine::begin`], [`Loading`]) and the elements that replace
//!   scripts ([`elements`]: lm-theme, lm-tabs, lm-api-cards, lm-icon, lm-side, lm-menu).
//!
//! # What it must not do
//!
//! - Reach anything except through the resolver it is given, so never the network unless
//!   that resolver's policy allows it.
//! - Run script: there is no script engine (D13).
//! - Draw: Xiu draws the display list (the CLI's rasterizer is a test tool).
//! - Start processes or listen on ports.

#![forbid(unsafe_code)]

pub mod elements;
mod loading;
pub use loading::{Loading, Step};

use std::collections::HashMap;
use std::sync::Arc;

use lhtml_css::media::{ColorScheme, MediaContext};
use lhtml_css::stylesheet::MAX_URL_BYTES;
use lhtml_css::syntax::{ComponentValue, parse_component_values};
use lhtml_css::{Origin, StyleMap, StyleSheet, Stylist};
use lhtml_display_list::{DisplayList, Size};
use lhtml_dom::{Document, NodeId};
use lhtml_image::{ImageFormat, intrinsic_size, sniff};
use lhtml_layout::{BoxTree, FragmentTree, ImageInfo, IntrinsicSizes, build_box_tree, layout};
use lhtml_parse::ParseOptions;
pub use lhtml_parse::{CheckedHtml, TreeLimit, TreeLimits};
use lhtml_resource::{Destination, Resource, ResourceRequest, ResourceResolver};
use lhtml_text::{FixedTextSystem, TextSystem};
use url::Url;

pub use lhtml_display_list as display_list;
pub use lhtml_resource as resource;

/// The most style sheets one document loads (`<style>`, `<link>` and `@import` together).
pub const MAX_STYLE_SHEETS: usize = 256;
/// How deep `@import`s nest.
pub const MAX_IMPORT_DEPTH: usize = 8;
/// The most distinct images one document's `img` and image `object` elements load.
pub const MAX_IMAGES: usize = 1024;
/// Style-sheet images have their own budget so they cannot spend the `img`s'.
pub const MAX_STYLE_IMAGES: usize = 256;
/// The document, replies (even refused ones) and URL metadata share this byte limit.
/// Each file also has a separate 64 MiB ceiling.
pub const MAX_LOAD_BYTES: u64 = 256 * 1024 * 1024;
/// The most things not used that [`Diagnostics::missing`] lists; the rest are counted in
/// [`Diagnostics::missing_dropped`].
pub const MAX_MISSING: usize = 1000;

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
    /// The tree budget that stopped parsing, retained across repaints.
    pub tree_limit: Option<TreeLimit>,
    /// The encoding the document was decoded with.
    pub encoding: String,
    /// `NoQuirks`, `LimitedQuirks` or `Quirks`.
    pub quirks_mode: String,
    pub style_sheets: usize,
    pub images: usize,
    /// The first [`MAX_MISSING`] things not used.
    pub missing: Vec<Missing>,
    /// How many more were not listed.
    pub missing_dropped: usize,
    /// Properties the author's style sheets use that the registry does not have yet.
    pub unknown_properties: Vec<String>,
    /// Selector and layout truncation and display list limits reached by the last render.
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
    DocumentTooLarge,
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::DocumentTooLarge => f.write_str("document exceeds 64 MiB or its URL exceeds 1 MiB"),
            RenderError::UnsupportedMediaType(t) => write!(f, "cannot render a {t} document"),
        }
    }
}

impl std::error::Error for RenderError {}

/// A style sheet and the `media` it applies to.
#[derive(Clone, Debug)]
struct SheetEntry {
    sheet: Arc<StyleSheet>,
    media: Option<Arc<[ComponentValue]>>,
}

/// The images a document's `img` and image `object` elements show.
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
    elements: elements::Elements,
    measurements: lhtml_layout::BlockMeasurements,
    document: Document,
    sheets: Vec<SheetEntry>,
    images: Images,
    /// At most MAX_STYLE_IMAGES entries, shared by every use of a sheet image.
    backgrounds: Vec<Option<ImageInfo>>,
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

    /// The lm-menu whose popup is open (menu.js's `shown`).
    pub fn open_menu(&self) -> Option<NodeId> {
        self.elements.open_menu()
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
    tree_limits: TreeLimits,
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
        Engine {
            text,
            tree_limits: Default::default(),
        }
    }

    /// Set the parser's node and text budgets for subsequent loads.
    pub fn set_tree_limits(&mut self, limits: TreeLimits) {
        self.tree_limits = limits;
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
    /// engine's own stack, [`on_engine_stack`]). `data:` URLs go to the resolver too, so its
    /// policy decides them; once [`MAX_LOAD_BYTES`] is spent the resolver is not asked again.
    pub fn load(
        &mut self,
        input: &DocumentInput,
        viewport: Viewport,
        resolver: &dyn ResourceResolver,
    ) -> Result<DocumentSession, RenderError> {
        let mut loading = self.begin_loading(input, viewport, &loading::ResolverPolicy, false)?;
        loop {
            loading.fetch_pending(resolver);
            if let Step::Done(session) = loading.step(self) {
                return Ok(*session);
            }
        }
    }

    /// Starts a load with the default, local-only policy. No retrieval takes place here.
    pub fn begin(&self, input: &DocumentInput, viewport: Viewport) -> Result<Loading<'static>, RenderError> {
        self.begin_with_policy(input, viewport, &resource::LocalOnly)
    }

    pub fn begin_with_policy<'p>(
        &self,
        input: &DocumentInput,
        viewport: Viewport,
        policy: &'p (dyn resource::ResourcePolicy + Sync),
    ) -> Result<Loading<'p>, RenderError> {
        self.begin_loading(input, viewport, policy, true)
    }

    /// `decode_data`: whether `data:` URLs are decoded inside the load (a host's load) or
    /// asked of the resolver (the synchronous load, whose resolver holds the policy).
    fn begin_loading<'p>(
        &self,
        input: &DocumentInput,
        viewport: Viewport,
        policy: &'p (dyn resource::ResourcePolicy + Sync),
        decode_data: bool,
    ) -> Result<Loading<'p>, RenderError> {
        if input.bytes.len() as u64 > resource::MAX_FILE_BYTES || input.base_url.as_str().len() > MAX_URL_BYTES {
            return Err(RenderError::DocumentTooLarge);
        }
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
            &ParseOptions {
                tree_limits: self.tree_limits,
                ..Default::default()
            },
        );
        let mut document = parsed.document;
        let mut diagnostics = Diagnostics {
            tree_limit: parsed.tree_limit,
            parse_errors: parsed.errors.len() + parsed.errors_dropped,
            encoding: parsed.encoding.name().to_string(),
            quirks_mode: format!("{:?}", document.quirks_mode()),
            ..Diagnostics::default()
        };
        let mut document_bytes = input.bytes.len() as u64 + document.url().as_str().len() as u64;
        let href = document
            .descendants(NodeId::DOCUMENT)
            .filter(|&n| document.is_html_element(n, "base"))
            .find_map(|n| document.attr(n, "href"));
        if document.base_url().as_str().len() > MAX_URL_BYTES || href.is_some_and(|h| h.len() > MAX_URL_BYTES) {
            // As for any invalid base, keep styling and resolve against the
            // document address. Do not expand the oversized reference again.
            missing(&mut diagnostics, "", "base URL too long");
            document.set_base_url(input.base_url.clone());
        } else if let Some(href) = href
            && let Err(reason) = resource::resolve_reference(document.url(), href)
        {
            let bytes = href.len().saturating_add(reason.len());
            if bytes <= MAX_URL_BYTES {
                document_bytes += bytes as u64;
                missing(&mut diagnostics, href, reason);
            } else {
                diagnostics.missing_dropped += 1;
            }
            document.set_base_url(input.base_url.clone());
        }
        document_bytes += document.base_url().as_str().len() as u64;
        let elements = elements::Elements::discover(&mut document);
        let session = DocumentSession {
            elements,
            measurements: Default::default(),
            document,
            sheets: Vec::new(),
            images: Images::default(),
            backgrounds: Vec::new(),
            image_resources: HashMap::new(),
            viewport,
            styles: StyleMap::default(),
            boxes: BoxTree::default(),
            fragments: FragmentTree {
                truncated: false,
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
        Ok(Loading::new(session, policy, document_bytes, decode_data))
    }

    /// The incremental relayout hook: renders a loaded document for a new viewport without
    /// parsing or fetching again. In 0.1.0 it restyles (media queries may change), rebuilds
    /// the boxes, relays out and repaints, on the engine's own stack; what is reused will
    /// grow behind this call.
    pub fn set_viewport<'s>(&mut self, session: &'s mut DocumentSession, viewport: Viewport) -> &'s Rendered {
        if session.viewport != viewport {
            // a new size closes an open menu (menu.js:89)
            let _ = session.elements.resized(
                &mut session.document,
                session.viewport.width != viewport.width,
                session.viewport.height != viewport.height,
            );
            session.viewport = viewport;
            on_engine_stack(|| self.restyle_and_render(session));
        }
        &session.rendered
    }

    /// The host's scroll offset of the document, in CSS px (Xiu owns scrolling): an element's
    /// popup is kept inside the part of the document on screen. Call it after every scroll,
    /// by wheel, keyboard, scroll bar or link, before the input that follows. A new offset
    /// closes an open menu unless a finger is still down (menu.js:90 closes on any scroll)
    /// and cancels a touch press (touch.js:320, as a wheel does). An offset that is not
    /// finite is ignored. Only a closing lays out and paints; true when a menu closed.
    pub fn set_scroll(&mut self, session: &mut DocumentSession, x: f32, y: f32) -> bool {
        if !x.is_finite() || !y.is_finite() || session.elements.scroll == (x, y) {
            return false;
        }
        let finger = session.elements.finger_down();
        session.elements.scroll = (x, y);
        session.elements.cancel_press();
        !finger && self.close_menus(session)
    }

    /// Closes an open menu (menu.js's `close()`); false when none was open.
    pub fn close_menus(&mut self, session: &mut DocumentSession) -> bool {
        let mut change = elements::input::Change::default();
        session.elements.close(&mut session.document, &mut change);
        if change.dirty.is_empty() {
            return false;
        }
        on_engine_stack(|| self.update_layout(session, &change.dirty));
        true
    }

    /// Shows the tab an address names, in the platform's grammar (`#name` for a named
    /// lm-tabs' first tab, `#name/key` for another; the whole address decoded before it is
    /// split): what a host calls on load, Back and Forward. No [`elements::HostEvent`] is
    /// sent; false when no lm-tabs has that name or its tab is shown already.
    pub fn navigate(&mut self, session: &mut DocumentSession, address: &str) -> bool {
        let Some(node) = session.elements.navigate(&mut session.document, address) else {
            return false;
        };
        on_engine_stack(|| self.update_layout(session, &[node]));
        true
    }

    fn restyle_and_render(&mut self, session: &mut DocumentSession) {
        self.update_layout(session, &[]);
    }

    /// Apply a typed host update. Theme variables are document-wide. Other controls
    /// invalidate their own branch and re-place subsequent blocks in normal flow.
    pub fn set_element_data(
        &mut self,
        session: &mut DocumentSession,
        node: NodeId,
        data: elements::ElementData,
    ) -> bool {
        let theme = matches!(data, elements::ElementData::Theme(_));
        if !session.elements.set(&mut session.document, node, data) {
            return false;
        }
        on_engine_stack(|| self.update_layout(session, if theme { &[] } else { std::slice::from_ref(&node) }));
        true
    }

    /// Route a document-space input event. Host actions run on the caller's thread.
    pub fn input(
        &mut self,
        session: &mut DocumentSession,
        event: elements::Input,
        mut host: impl FnMut(elements::HostEvent),
    ) {
        let focus = session.elements.focus;
        let change = session.elements.input(
            &mut session.document,
            &session.rendered.display_list.accessibility,
            event,
        );
        if !change.dirty.is_empty() {
            on_engine_stack(|| self.update_layout(session, &change.dirty));
        } else if session.elements.focus != focus {
            on_engine_stack(|| self.paint_session(session));
        }
        if let Some(event) = change.event {
            host(event)
        }
    }

    fn update_layout(&mut self, session: &mut DocumentSession, changed: &[NodeId]) {
        let media = session.viewport.media();
        let mut stylist = Stylist::new(media);
        if !session.elements.is_empty() {
            stylist.add_stylesheet(Arc::new(StyleSheet::parse(
                elements::UA,
                Origin::UserAgent,
                None,
                session.document.quirks_mode(),
            )));
        }
        for entry in session.sheets.iter().filter(|e| applies(e, &media)) {
            stylist.add_stylesheet(entry.sheet.clone());
        }
        if !session.elements.theme_css.is_empty() {
            stylist.add_stylesheet(Arc::new(StyleSheet::parse(
                &session.elements.theme_css,
                Origin::Author,
                None,
                session.document.quirks_mode(),
            )));
        }
        let mut dirty = std::collections::HashSet::new();
        let mut font_metrics = |style: &lhtml_css::ComputedValues| {
            let metrics = self
                .text
                .match_font(&lhtml_layout::font_query(style))
                .and_then(|face| self.text.metrics(face));
            lhtml_css::values::FontUnitMetrics {
                x_height: metrics.map(|m| m.x_height),
                zero_advance: metrics.and_then(|m| m.zero_advance),
            }
        };
        if changed.is_empty() {
            session.styles = StyleMap::default();
            stylist.style_subtree_with_metrics(&session.document, NodeId::DOCUMENT, &mut session.styles, font_metrics);
        } else {
            for &n in changed {
                stylist.style_subtree_with_metrics(&session.document, n, &mut session.styles, &mut font_metrics);
                dirty.insert(n);
                dirty.extend(session.document.ancestors(n));
                dirty.extend(session.document.descendants(n));
            }
        }
        if changed.is_empty()
            || !changed.iter().all(|&node| {
                session
                    .boxes
                    .rebuild_contents(&session.document, &session.styles, &session.images, node)
            })
        {
            session.boxes = build_box_tree(&session.document, &session.styles, &session.images);
        }
        let viewport = lhtml_layout::Viewport {
            width: session.viewport.width,
            height: session.viewport.height,
        };
        session.fragments = if session.elements.is_empty() {
            layout(&session.boxes, viewport, &mut self.text)
        } else {
            lhtml_layout::layout_changed(
                &session.boxes,
                viewport,
                &mut self.text,
                &mut session.measurements,
                (!changed.is_empty()).then_some((&mut session.fragments, &dirty)),
            )
        };
        self.paint_session(session);
    }

    fn paint_session(&mut self, session: &mut DocumentSession) {
        let (display_list, limits) = elements::paint(
            &mut session.elements,
            &mut session.fragments,
            &self.text,
            &session.backgrounds,
        );
        session.rendered.diagnostics.limits = limits.iter().map(|l| format!("{l:?}")).collect();
        if session.styles.selectors_truncated() {
            session.rendered.diagnostics.limits.push("SelectorsTruncated".into());
        }
        if session.fragments.truncated {
            session.rendered.diagnostics.limits.push("LayoutTruncated".into());
        }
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
    if diagnostics.missing.len() >= MAX_MISSING {
        diagnostics.missing_dropped += 1;
        return;
    }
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
    fn image_objects_replace_fallback_only_after_a_matching_image_reply() {
        let input = DocumentInput::html(
            "<!doctype html><object type='image/gif' data='a.gif'>replaced</object>\
             <object type='image/png' data='a.gif'>wrong format</object>\
             <object type='text/html' data='page'>document fallback</object>",
            url("index.html"),
        );
        let mut engine = Engine::with_fixed_font();
        let mut load = engine.begin(&input, Viewport::new(800., 100.)).unwrap();
        let requests = load.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].destination, Destination::Image);
        assert!(load.supply_request(&requests[0], site().fetch(&requests[0])));
        let Step::Done(session) = load.step(&mut engine) else {
            panic!("unexpected request")
        };
        let boxes = session.box_tree().dump(session.document());
        assert_eq!(boxes.matches("Replaced <object>").count(), 1, "{boxes}");
        assert!(boxes.contains("wrong format"));
        assert!(boxes.contains("document fallback"));
        assert!(!boxes.contains("replaced"));
    }

    #[test]
    fn css_background_tiles_share_a_descriptor_and_obey_the_painting_area() {
        use lhtml_display_list::{ImageIndex, Rect};
        let input = DocumentInput::html(
            "<!doctype html><style>body{margin:0} div{border:1px solid blue;width:4px;height:2px;\
             background:green url(a.gif) -1px -1px} div + div{height:20px;border:0;\
             background:url('a.gif') no-repeat 0 1em}</style><div></div><div></div>",
            url("index.html"),
        );
        let session = Engine::with_fixed_font()
            .load(&input, Viewport::new(50., 50.), &site())
            .unwrap();
        let list = &session.rendered().display_list;
        assert_eq!(list.validate(), Ok(()));
        assert_eq!(list.images.len(), 1);
        assert_eq!(list.images[0].url, url("a.gif").as_str());
        let mut clips = Vec::new();
        let mut tiles = Vec::new();
        for item in &list.items {
            match item {
                DisplayItem::PushClip { rect, .. } => clips.push(*rect),
                DisplayItem::Image {
                    image: ImageIndex(0),
                    rect,
                    ..
                } => tiles.push((rect.x, rect.y)),
                _ => {}
            }
        }
        assert_eq!(clips, [Rect::new(0., 0., 6., 4.), Rect::new(0., 4., 4., 20.)]);
        assert_eq!(tiles, [(0., 0.), (3., 0.), (0., 2.), (3., 2.), (0., 20.)]);
        let border = list
            .items
            .iter()
            .position(|i| matches!(i, DisplayItem::Border { .. }))
            .unwrap();
        assert!(matches!(list.items[border - 1], DisplayItem::PopClip));
    }

    #[test]
    fn a_propagated_background_uses_the_root_origin_once() {
        for css in [
            "body{margin-top:15px;background:url(a.gif) no-repeat}",
            "html{margin-top:5px;background:url(a.gif) 0 -5px no-repeat}body{background:blue}",
        ] {
            let input = DocumentInput::html(format!("<!doctype html><style>{css}</style><p>test"), url("index.html"));
            let session = Engine::with_fixed_font()
                .load(&input, Viewport::new(200., 200.), &site())
                .unwrap();
            let list = &session.rendered().display_list;
            assert_eq!(list.background, lhtml_display_list::Color::TRANSPARENT);
            let origins: Vec<_> = list
                .items
                .iter()
                .filter_map(|item| match item {
                    DisplayItem::Image { rect, .. } => Some((rect.x, rect.y)),
                    _ => None,
                })
                .collect();
            assert_eq!(origins, [(0., 0.)]);
        }
    }

    #[test]
    fn immense_tiled_background_fails_before_emitting_the_layer() {
        let input = DocumentInput::html(
            "<!doctype html><style>div{width:1e20px;height:1e20px;background:url(a.gif)}</style><div></div>",
            url("index.html"),
        );
        let session = Engine::with_fixed_font()
            .load(&input, Viewport::new(80., 80.), &site())
            .unwrap();
        let rendered = session.rendered();
        assert_eq!(rendered.display_list.validate(), Ok(()));
        assert!(rendered.display_list.images.is_empty());
        assert_eq!(rendered.diagnostics.limits, ["Items"]);
    }

    #[test]
    fn a_denied_css_background_never_uses_an_allowed_img_reply() {
        struct ImagesFromDocumentOnly;
        impl resource::ResourcePolicy for ImagesFromDocumentOnly {
            fn decide(&self, request: &ResourceRequest) -> resource::Decision {
                if request.destination == Destination::Image && request.initiator.as_ref() != Some(&url("index.html")) {
                    resource::Decision::Deny("sheet images off".into())
                } else {
                    resource::Decision::Allow
                }
            }
        }
        let mut site = site();
        site.insert(
            &url("css/style.css"),
            None,
            "div{width:9px;height:6px;background:url(../a.gif)}",
        );
        let mut engine = Engine::with_fixed_font();
        let input = DocumentInput::html(
            "<!doctype html><link rel=stylesheet href=css/style.css><div></div><img src=a.gif>",
            url("index.html"),
        );
        let mut load = engine
            .begin_with_policy(&input, Viewport::new(80., 80.), &ImagesFromDocumentOnly)
            .unwrap();
        for request in load.requests().into_iter().rev() {
            assert!(load.supply_request(&request, site.fetch(&request)));
        }
        let Step::Done(session) = load.step(&mut engine) else {
            panic!("unexpected request")
        };
        assert_eq!(session.rendered().diagnostics.missing.len(), 1);
        let items = &session.rendered().display_list.items;
        assert_eq!(
            items.iter().filter(|i| matches!(i, DisplayItem::Image { .. })).count(),
            1
        );
    }

    #[test]
    fn css_background_bindings_require_each_sheets_permission() {
        struct SheetPolicy;
        impl resource::ResourcePolicy for SheetPolicy {
            fn decide(&self, request: &ResourceRequest) -> resource::Decision {
                if request.destination == Destination::Image && request.initiator.as_ref() == Some(&url("deny.css")) {
                    resource::Decision::Deny("denied sheet".into())
                } else {
                    resource::Decision::Allow
                }
            }
        }
        let mut site = site();
        site.insert(&url("ok.css"), None, "#ok{background:url(a.gif) no-repeat}");
        site.insert(&url("deny.css"), None, "#deny{background:url(a.gif) no-repeat}");
        let input = DocumentInput::html(
            "<!doctype html><link rel=stylesheet href=ok.css><link rel=stylesheet href=deny.css>\
             <div id=ok style='height:10px'></div><div id=deny style='height:10px'></div>",
            url("index.html"),
        );
        let origins = |session: &DocumentSession| {
            session
                .rendered()
                .display_list
                .items
                .iter()
                .filter_map(|item| match item {
                    DisplayItem::Image { rect, .. } => Some(rect.y),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut engine = Engine::with_fixed_font();
        let viewport = Viewport::new(80., 80.);
        for reverse in [true, false] {
            let mut load = engine.begin_with_policy(&input, viewport, &SheetPolicy).unwrap();
            let mut sheets = load.requests();
            if reverse {
                sheets.reverse();
            }
            for request in sheets {
                assert!(load.supply_request(&request, site.fetch(&request)));
            }
            let requests = load.requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].initiator, Some(url("ok.css")));
            assert!(load.supply_request(&requests[0], site.fetch(&requests[0])));
            let Step::Done(session) = load.step(&mut engine) else {
                panic!("unexpected request")
            };
            assert_eq!(origins(&session), [8.]);
        }
        // In the synchronous API only the resolver knows the policy.
        let session = engine
            .load(&input, viewport, &PolicyResolver::new(site, SheetPolicy))
            .unwrap();
        assert_eq!(origins(&session), [8.]);
    }

    #[test]
    fn partial_paints_and_out_of_order_replies_preserve_the_cascade() {
        let mut engine = Engine::with_fixed_font();
        let input = DocumentInput::html(
            "<!doctype html><link rel=stylesheet href=css/main.css>\
            <link rel=stylesheet href=last.css><img src=missing.png><img src=https://invalid.example/a>\
            <div style='height:12px'>first paint</div>",
            url("index.html"),
        );
        let mut loading = engine.begin(&input, Viewport::new(200., 80.)).unwrap();
        let mut site = site();
        site.insert(
            &url("css/main.css"),
            None,
            "@import 'theme.css'; div { background: red url('paper.gif') }",
        );
        site.insert(&url("last.css"), None, "div {background-color:blue}");
        site.insert(&url("css/theme.css"), None, "div {background-color:green}");
        site.insert(&url("css/paper.gif"), None, b"GIF89a\x03\x00\x02\x00");
        let paint = loading.paint(&mut engine).unwrap();
        assert!(
            paint
                .display_list
                .items
                .iter()
                .any(|i| matches!(i, DisplayItem::Text(_)))
        );
        assert!(paint.diagnostics.missing[0].reason.contains("denied"));
        let initial = loading.requests();
        assert_eq!(initial.len(), 3);
        for request in initial.iter().rev() {
            assert!(loading.supply(&request.url, site.fetch(request)));
        }
        let Step::More(next) = loading.step(&mut engine) else {
            panic!("missing sheet dependencies")
        };
        assert_eq!(
            next.iter().map(|r| r.url.path()).collect::<Vec<_>>(),
            ["/site/css/theme.css", "/site/css/paper.gif"]
        );
        assert_eq!(
            colours(&loading.paint(&mut engine).unwrap().display_list),
            [(0, 0, 255)]
        );
        for request in next {
            assert!(loading.supply(&request.url, site.fetch(&request)));
        }
        let Step::Done(session) = loading.step(&mut engine) else {
            panic!("still waiting")
        };
        assert_eq!(session.rendered().diagnostics.style_sheets, 3);
        assert_eq!(session.rendered().diagnostics.missing.len(), 2);
        assert!(session.image(url("css/paper.gif").as_str()).is_some());
        assert_eq!(
            session.rendered().display_list.images[0].url,
            url("css/paper.gif").as_str()
        );
        assert_eq!(colours(&session.rendered().display_list), [(0, 0, 255)]);
    }

    #[test]
    fn imported_resources_obey_the_host_policy_before_discovery() {
        struct StylesOnly;
        impl resource::ResourcePolicy for StylesOnly {
            fn decide(&self, r: &ResourceRequest) -> resource::Decision {
                if r.destination == Destination::Style {
                    resource::Decision::Allow
                } else {
                    resource::Decision::Deny("images off".into())
                }
            }
        }
        let mut engine = Engine::with_fixed_font();
        let mut site = MemoryResolver::new();
        site.insert(
            &url("main.css"),
            None,
            "@import 'main.css'; body{background-image:url(blocked.png)}",
        );
        let input = DocumentInput::html("<link rel=stylesheet href=main.css>", url("index.html"));
        let mut load = engine
            .begin_with_policy(&input, Viewport::new(20., 20.), &StylesOnly)
            .unwrap();
        let requests = load.requests();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert!(load.supply(&request.url, site.fetch(request)));
        assert!(!load.supply(&request.url, site.fetch(request)));
        assert!(load.requests().is_empty());
        let Step::Done(session) = load.step(&mut engine) else {
            panic!("an import cycle or a denied image was requested")
        };
        assert_eq!(session.rendered().diagnostics.style_sheets, 1);
        assert_eq!(session.rendered().diagnostics.missing.len(), 1);
        assert!(session.rendered().diagnostics.missing[0].reason.contains("images off"));
        assert!(matches!(load.step(&mut engine), Step::Finished));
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
    fn ex_and_ch_use_the_matched_faces_metrics() {
        let input = DocumentInput::html(
            "<!doctype html><body style='font-size:20px'><p style='font-size:2ex; padding:1ex 1ch'>x",
            url("index.html"),
        );
        let session = Engine::with_fixed_font()
            .load(&input, Viewport::new(300.0, 100.0), &MemoryResolver::new())
            .unwrap();
        let paragraph = session
            .document()
            .descendants(NodeId::DOCUMENT)
            .find(|&n| session.document().is_html_element(n, "p"))
            .unwrap();
        let style = session.styles().get(paragraph).unwrap();
        // The fixed face has a 0.8em x-height and a 1em zero advance.
        assert_eq!(style.font_size, 32.0);
        assert_eq!(style.padding_top.resolve(None), 25.6);
        assert_eq!(style.padding_left.resolve(None), 32.0);
    }

    #[test]
    fn a_truncated_render_keeps_its_diagnostics_and_a_valid_display_list() {
        let mut engine = Engine::with_fixed_font();
        let html = format!(
            "<!doctype html><style>pre{} {{ display: none }}</style><pre class=x><span>prefix{}",
            ".x".repeat(lhtml_css::selectors::MAX_SELECTOR_STEPS),
            "\n".repeat(lhtml_layout::MAX_FRAGMENTS_PER_NODE / 2 + 1),
        );
        let mut session = engine
            .load(
                &DocumentInput::html(html, url("limits.html")),
                Viewport::new(320., 100.),
                &MemoryResolver::new(),
            )
            .unwrap();
        assert!(session.fragments().truncated);
        for width in [320., 200.] {
            let rendered = engine.set_viewport(&mut session, Viewport::new(width, 100.));
            assert_eq!(rendered.diagnostics.limits, ["SelectorsTruncated", "LayoutTruncated"]);
            assert_eq!(rendered.display_list.validate(), Ok(()));
            assert!(
                rendered
                    .display_list
                    .items
                    .iter()
                    .any(|item| matches!(item, DisplayItem::Text(_)))
            );
        }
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
