//! Host-driven resource discovery. Sheet positions are assigned at discovery, before a
//! reply can arrive. Sorting the positions places imports before their importing sheet.
//!
//! What a page can make a load keep, and ask for, is bounded:
//! - requests: at most [`MAX_STYLE_SHEETS`] style sheets, one request per distinct `img`
//!   URL (at most [`MAX_IMAGES`]) and one per distinct image URL the style sheets name,
//!   whichever and however many sheets name it (at most [`MAX_STYLE_IMAGES`]); a sheet keeps
//!   at most [`lhtml_css::MAX_IMPORT_REFERENCES`] `@import`s, and none is discovered once the
//!   sheets are all placed;
//! - bytes: URL expansion, retained metadata and every reply count against [`MAX_LOAD_BYTES`],
//!   kept or refused. Once spent, outstanding and later requests are refused without a fetch.
//!   [`Engine::load`], and a host that fetches one request at a time (or keeps a byte bound
//!   on what is in flight) and checks [`Loading::is_pending`] before each fetch, reads at
//!   most the budget and the one reply that crossed it;
//! - memory: an image named only by a style sheet keeps no target, a sheet's image
//!   references are discovered once per sheet, and the diagnostics keep the first
//!   [`MAX_MISSING`] things not used and count the rest;
//! - bookkeeping: supplying a reply is O(log n) in the requests outstanding.
use super::*;
use resource::{Decision, ResourceError, ResourcePolicy};
use std::collections::{BTreeMap, HashSet};

fn over_budget() -> String {
    format!("the page's resources exceed {} MiB", MAX_LOAD_BYTES / (1024 * 1024))
}

/// Reserve before policy, deduplication or insertion, including denied requests.
/// At peak an image has the URL in the distinct set, cache key and value, resource
/// key and value, and the node's ImageInfo. Allow four more for a request
/// snapshot, layout box, fragment and display list. The same allowance covers
/// pending indexes, diagnostics and sheet bases. Count an initiator in the
/// shared request and one in a snapshot. CSS bindings share the initiator
/// with their sheet. Never refund on refusal or completion.
fn request_bytes(url: &Url, initiator: &Url) -> u64 {
    10 * url.as_str().len() as u64 + 2 * initiator.as_str().len() as u64
}

/// The synchronous caller's resolver makes its own policy decision inside fetch.
pub(super) struct ResolverPolicy;
impl ResourcePolicy for ResolverPolicy {
    fn decide(&self, _: &ResourceRequest) -> Decision {
        Decision::Allow
    }
}

pub enum Step {
    /// Outstanding requests, including any still in flight. Supply each exactly once.
    ///
    /// Fetch one request at a time, or keep a byte bound on what is in flight, and check
    /// [`Loading::is_pending`] before each fetch. A snapshot can name every outstanding image
    /// at once. The claim that a load reads at most the budget and the one reply that crossed
    /// it covers such a host and [`Engine::load`] only.
    More(Vec<ResourceRequest>),
    Done(Box<DocumentSession>),
    /// The caller already took the completed session.
    Finished,
}

#[derive(Clone)]
struct SheetSlot {
    path: Vec<usize>,
    ancestors: Vec<Arc<Url>>,
    media: Option<Arc<[ComponentValue]>>,
}

enum Target {
    Sheet(SheetSlot),
    Image(NodeId, Option<ImageFormat>),
    /// This binding is filled at discovery and never kept as a pending target.
    StyleImage(Arc<std::sync::OnceLock<usize>>),
}

#[derive(Clone)]
enum Asset {
    Sheet(Arc<StyleSheet>),
    Image(ImageInfo),
}

pub struct Loading<'p> {
    session: Option<DocumentSession>,
    policy: &'p (dyn ResourcePolicy + Sync),
    /// Outstanding requests in the order they were discovered, by sequence number.
    pending: BTreeMap<u64, Arc<ResourceRequest>>,
    /// Each outstanding request's sequence number and what its reply goes to.
    targets: HashMap<Arc<ResourceRequest>, (u64, Vec<Target>)>,
    /// The sequence numbers of the outstanding requests for each URL ([`Loading::supply`]).
    pending_by_url: HashMap<Url, Vec<u64>>,
    /// How many outstanding requests are for style sheets ([`Loading::styles_ready`]).
    pending_styles: usize,
    next_request: u64,
    /// A host supplies a policy at discovery. In a synchronous load only
    /// the resolver can authorize a fetch, including a data URL.
    host_policy: bool,
    cache: HashMap<ResourceRequest, Result<Asset, String>>,
    sheets: BTreeMap<Vec<usize>, SheetEntry>,
    sheet_count: usize,
    image_urls: HashSet<Url>,
    /// Count even refused URLs. Bind only after approval.
    style_image_urls: HashMap<Url, Option<(usize, Arc<Url>)>>,
    /// Bind only the approved request's reply. A different initiator may
    /// have its own request for the same URL with a different policy result.
    style_replies: HashMap<u64, usize>,
    /// The sheets whose image references were discovered, by their address (each is held by
    /// `cache` or `sheets` for the load's life, so an address is never reused).
    sheets_with_images: HashSet<usize>,
    /// Bytes left for reply payloads and URL metadata.
    budget: u64,
    /// Stop expanding references after the first reservation that cannot fit.
    /// Already approved requests may still use the remaining reply bytes.
    urls_full: bool,
    /// The most bytes one reply may bring ([`resource::MAX_FILE_BYTES`]).
    max_resource: u64,
    dirty: bool,
}

impl<'p> Loading<'p> {
    pub(super) fn new(
        session: DocumentSession,
        policy: &'p (dyn ResourcePolicy + Sync),
        document_bytes: u64,
        decode_data: bool,
    ) -> Self {
        let mut load = Self {
            session: Some(session),
            policy,
            pending: BTreeMap::new(),
            targets: HashMap::new(),
            pending_by_url: HashMap::new(),
            pending_styles: 0,
            next_request: 0,
            host_policy: decode_data,
            cache: HashMap::new(),
            sheets: BTreeMap::new(),
            sheet_count: 0,
            image_urls: HashSet::new(),
            style_image_urls: HashMap::new(),
            style_replies: HashMap::new(),
            sheets_with_images: HashSet::new(),
            budget: MAX_LOAD_BYTES.saturating_sub(document_bytes),
            urls_full: false,
            max_resource: resource::MAX_FILE_BYTES,
            dirty: true,
        };
        let doc = &load.session.as_ref().unwrap().document;
        let base = doc.base_url().clone();
        let initiator = Arc::new(doc.url().clone());
        let nodes: Vec<_> = doc.descendants(NodeId::DOCUMENT).collect();
        for (index, node) in nodes.into_iter().enumerate() {
            let doc = &load.session.as_ref().unwrap().document;
            let slot = || SheetSlot {
                path: vec![index],
                ancestors: Vec::new(),
                media: doc.attr(node, "media").map(|s| parse_component_values(s).into()),
            };
            if doc.is_html_element(node, "style") {
                let kind = doc.attr(node, "type").unwrap_or("").trim();
                if kind.is_empty() || kind.eq_ignore_ascii_case("text/css") {
                    if load.sheet_count == MAX_STYLE_SHEETS {
                        if load.reserve_urls(base.as_str().len() as u64) {
                            load.missing(base.as_str(), "too many style sheets");
                        }
                        continue;
                    }
                    let slot = slot();
                    // Inline sheet base plus the two possible import diagnostics.
                    if !load.reserve_urls(3 * base.as_str().len() as u64) {
                        continue;
                    }
                    let doc = &load.session.as_ref().unwrap().document;
                    let sheet = StyleSheet::parse_with_url_budget(
                        &doc.text_content(node),
                        Origin::Author,
                        Some(base.clone()),
                        doc.quirks_mode(),
                        &mut load.budget,
                    );
                    load.sheet_count += 1;
                    load.add_sheet(slot, Arc::new(sheet), &initiator);
                }
            } else {
                let (reference, target) = if doc.is_html_element(node, "link") {
                    let rel = doc.attr(node, "rel").unwrap_or("");
                    if !rel
                        .split_ascii_whitespace()
                        .any(|x| x.eq_ignore_ascii_case("stylesheet"))
                        || rel
                            .split_ascii_whitespace()
                            .any(|x| x.eq_ignore_ascii_case("alternate"))
                    {
                        continue;
                    }
                    (doc.attr(node, "href"), Target::Sheet(slot()))
                } else if doc.is_html_element(node, "img") {
                    (
                        doc.attr(node, "src").filter(|s| !s.trim().is_empty()),
                        Target::Image(node, None),
                    )
                } else if doc.is_html_element(node, "object")
                    && let Some(format) = doc.attr(node, "type").and_then(ImageFormat::from_media_type)
                    && format != ImageFormat::Svg
                {
                    // Raster images only. Never instantiate an embedded
                    // document or a plug-in, and retain fallback on failure.
                    (
                        doc.attr(node, "data").filter(|s| !s.trim().is_empty()),
                        Target::Image(node, Some(format)),
                    )
                } else {
                    continue;
                };
                if let Some(reference) = reference {
                    if reference.len() > MAX_URL_BYTES {
                        load.missing("", "resource reference too long");
                        continue;
                    }
                    let reference = reference.to_owned();
                    load.discover(&base, &reference, target, &initiator);
                }
            }
        }
        if load.budget == 0 {
            load.refuse_pending();
        }
        load
    }

    fn reserve_urls(&mut self, bytes: u64) -> bool {
        if self.urls_full || bytes > self.budget {
            self.urls_full = true;
            self.missing("", &over_budget());
            return false;
        }
        self.budget -= bytes;
        true
    }

    fn missing(&mut self, url: &str, reason: &str) {
        missing(&mut self.session.as_mut().unwrap().rendered.diagnostics, url, reason);
    }

    pub fn document(&self) -> Option<&Document> {
        self.session.as_ref().map(|s| &s.document)
    }

    /// Install host data (including the remembered theme) before the first paint.
    pub fn set_element_data(&mut self, node: NodeId, data: crate::elements::ElementData) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let changed = session.elements.set(&mut session.document, node, data);
        self.dirty |= changed;
        changed
    }

    fn discover(&mut self, base: &Url, reference: &str, target: Target, initiator: &Arc<Url>) {
        // Even a refused or normalized-short address can require copying the base.
        if !self.reserve_urls(base.as_str().len() as u64) {
            return;
        }
        let url = match resource::resolve_reference(base, reference) {
            Ok(url) => url,
            Err(e) => {
                // A local refusal may embed the expanded address in its reason.
                if e.len() > MAX_URL_BYTES {
                    self.missing("", "resolved URL too long");
                } else if self.reserve_urls(reference.len() as u64 + e.len() as u64) {
                    self.missing(reference, &e);
                }
                return;
            }
        };
        if url.as_str().len() > MAX_URL_BYTES {
            self.missing("", "resolved URL too long");
            return;
        }
        if !self.reserve_urls(request_bytes(&url, initiator)) {
            return;
        }
        let destination = match &target {
            Target::Sheet(slot) => {
                if slot.ancestors.iter().any(|u| **u == url) {
                    return;
                }
                if self.sheet_count >= MAX_STYLE_SHEETS || slot.path.len() > MAX_IMPORT_DEPTH + 1 {
                    self.missing(url.as_str(), "too many style sheets, or @imports nested too deep");
                    return;
                }
                self.sheet_count += 1;
                Destination::Style
            }
            Target::Image(..) => {
                if self.image_urls.len() >= MAX_IMAGES && !self.image_urls.contains(&url) {
                    self.missing(url.as_str(), "too many images");
                    return;
                }
                self.image_urls.insert(url.clone());
                Destination::Image
            }
            Target::StyleImage(_) => {
                if self.style_image_urls.len() >= MAX_STYLE_IMAGES && !self.style_image_urls.contains_key(&url) {
                    self.missing(url.as_str(), "too many images");
                    return;
                }
                self.style_image_urls.entry(url.clone()).or_default();
                Destination::Image
            }
        };
        let request = ResourceRequest {
            url,
            destination,
            initiator: Some(initiator.as_ref().clone()),
        };
        if let Decision::Deny(reason) = self.policy.decide(&request) {
            self.missing(request.url.as_str(), &format!("denied: {reason}"));
            return;
        }
        if let Target::StyleImage(binding) = &target {
            let entry = self.style_image_urls.get_mut(&request.url).unwrap();
            if let Some((index, source)) = entry {
                // A resolver's earlier approval covers only the same initiator.
                // Leave other aliases unbound without scheduling another fetch.
                if self.host_policy || source == initiator {
                    let _ = binding.set(*index);
                }
                return;
            }
            let images = &mut self.session.as_mut().unwrap().backgrounds;
            let index = images.len();
            images.push(None);
            *entry = Some((index, initiator.clone()));
            let _ = binding.set(index);
        }
        if let Some(asset) = self.cache.get(&request).cloned() {
            self.apply(&request, target, &asset);
        } else if let Some((seq, targets)) = self.targets.get_mut(&request) {
            match target {
                Target::StyleImage(binding) => {
                    self.style_replies.insert(*seq, *binding.get().unwrap());
                }
                target => targets.push(target),
            }
        } else if self.budget == 0 {
            self.missing(request.url.as_str(), &over_budget());
        } else {
            let seq = self.next_request;
            self.next_request += 1;
            let targets = match target {
                Target::StyleImage(binding) => {
                    self.style_replies.insert(seq, *binding.get().unwrap());
                    Vec::new()
                }
                target => vec![target],
            };
            let request = Arc::new(request);
            self.targets.insert(request.clone(), (seq, targets));
            self.pending_by_url.entry(request.url.clone()).or_default().push(seq);
            self.pending_styles += usize::from(request.destination == Destination::Style);
            self.pending.insert(seq, request.clone());
            // a `data:` URL is its own reply: decoded here, never sent to the host
            if self.host_policy && request.url.scheme() == "data" {
                let reply = resource::decode_data_url_limited(&request.url, self.reply_limit());
                self.supply_request(&request, reply);
            }
        }
    }

    /// Takes `request` off the outstanding ones: its sequence number and targets, or `None`
    /// when it is not outstanding.
    fn take_pending(&mut self, request: &ResourceRequest) -> Option<Vec<Target>> {
        let (seq, targets) = self.targets.remove(request)?;
        self.pending.remove(&seq);
        self.pending_styles -= usize::from(request.destination == Destination::Style);
        if let Some(seqs) = self.pending_by_url.get_mut(&request.url) {
            seqs.retain(|&s| s != seq);
            if seqs.is_empty() {
                self.pending_by_url.remove(&request.url);
            }
        }
        Some(targets)
    }

    pub(super) fn fetch_pending(&mut self, resolver: &dyn ResourceResolver) {
        for request in self.requests() {
            if self.is_pending(&request) {
                let reply = resolver.fetch_with_limit(&request, self.reply_limit());
                self.supply_request(&request, reply);
            }
        }
    }

    /// Maximum payload for the next reply. Pass this to `ResourceResolver::fetch_with_limit`
    /// immediately before fetching each pending request in a host-driven load.
    ///
    /// ```
    /// # use lhtml_engine::{Loading, resource::ResourceResolver};
    /// fn fetch_pending(load: &mut Loading<'_>, provider: &dyn ResourceResolver) {
    ///     for request in load.requests() {
    ///         if load.is_pending(&request) {
    ///             let reply = provider.fetch_with_limit(&request, load.reply_limit());
    ///             load.supply_request(&request, reply);
    ///         }
    ///     }
    /// }
    /// ```
    pub fn reply_limit(&self) -> u64 {
        self.budget.min(self.max_resource)
    }

    /// Whether `request` still waits for its reply (false once the budget is spent: the
    /// synchronous load asks its resolver only for these).
    pub fn is_pending(&self, request: &ResourceRequest) -> bool {
        self.targets.contains_key(request)
    }

    /// The budget is spent: every outstanding request is refused, in discovery order.
    fn refuse_pending(&mut self) {
        self.style_replies.clear();
        let refused: Result<Asset, String> = Err(over_budget());
        let requests: Vec<_> = std::mem::take(&mut self.pending).into_values().collect();
        for request in requests {
            let targets = self.take_pending(&request).unwrap_or_default();
            self.cache.insert(request.as_ref().clone(), refused.clone());
            if targets.is_empty() {
                self.missing(request.url.as_str(), &over_budget());
            }
            for target in targets {
                self.apply(&request, target, &refused);
            }
        }
    }

    fn add_sheet(&mut self, mut slot: SheetSlot, sheet: Arc<StyleSheet>, initiator: &Arc<Url>) {
        let base = sheet.base_url.as_ref().unwrap();
        for (index, reference) in sheet.import_references.iter().enumerate() {
            if self.sheet_count >= MAX_STYLE_SHEETS {
                // every slot is taken: the rest are counted once, not discovered
                let rest = sheet.import_references.len() - index;
                self.missing(
                    base.as_str(),
                    &format!("{rest} @imports not loaded: too many style sheets"),
                );
                break;
            }
            let mut child = slot.clone();
            child.path.push(index);
            self.discover(base, reference, Target::Sheet(child), initiator);
        }
        // a sheet linked many times names its images once
        if self.sheets_with_images.insert(Arc::as_ptr(&sheet) as usize) {
            if sheet.import_references_dropped > 0 {
                let dropped = sheet.import_references_dropped;
                let reason = if sheet.import_references.len() == lhtml_css::MAX_IMPORT_REFERENCES {
                    format!(
                        "{dropped} @imports past the first {} not loaded",
                        lhtml_css::MAX_IMPORT_REFERENCES
                    )
                } else {
                    format!("{dropped} @imports not loaded: URL limit")
                };
                self.missing(base.as_str(), &reason);
            }
            for (reference, slot) in sheet.image_references.iter().zip(&sheet.image_slots) {
                self.discover(base, reference, Target::StyleImage(slot.clone()), initiator);
            }
        }
        slot.path.push(usize::MAX);
        self.sheets.insert(
            slot.path,
            SheetEntry {
                sheet,
                media: slot.media,
            },
        );
    }

    /// A snapshot of unfulfilled, policy-approved requests, stylesheets first.
    pub fn requests(&self) -> Vec<ResourceRequest> {
        let mut requests: Vec<_> = self.pending.values().map(|r| r.as_ref().clone()).collect();
        requests.sort_by_key(|request| request.destination != Destination::Style);
        requests
    }

    /// Whether every style sheet requested so far has its reply. A host that paints before
    /// this paints the page unstyled (a browser waits for the head's sheets); images may still
    /// be outstanding.
    pub fn styles_ready(&self) -> bool {
        self.pending_styles == 0
    }

    /// Supply by URL when it identifies a single request. Use supply_request when one
    /// URL has multiple destinations or initiators. Stale and unsolicited replies return false.
    pub fn supply(&mut self, url: &Url, reply: Result<Resource, ResourceError>) -> bool {
        let request = match self.pending_by_url.get(url).map(Vec::as_slice) {
            Some(&[seq]) => self.pending[&seq].clone(),
            _ => return false,
        };
        self.supply_request(&request, reply)
    }

    pub fn supply_request(&mut self, request: &ResourceRequest, reply: Result<Resource, ResourceError>) -> bool {
        let slot = self
            .targets
            .get(request)
            .and_then(|(seq, _)| self.style_replies.remove(seq));
        let Some(targets) = self.take_pending(request) else {
            return false;
        };
        let (max_resource, budget) = (self.max_resource, self.budget);
        let session = self.session.as_mut().unwrap();
        // A metadata refusal reads no payload. A bounded read can consume one
        // lookahead byte even though the provider does not return its buffer.
        let mut spent = match &reply {
            Err(ResourceError::TooLarge { bytes_read, .. }) => (*bytes_read).min(budget),
            _ => 0,
        };
        let asset = reply.map_err(|e| e.to_string()).and_then(|resource| {
            let size = resource.bytes.len() as u64;
            // the bytes were read whether they are kept or not
            spent = size.min(budget);
            // a host may drop the fragment before it fetches
            if !same_resource(&resource.url, &request.url) {
                return Err("unexpected resource URL".into());
            }
            if size > max_resource {
                return Err(format!("resource exceeds {} MiB", max_resource / (1024 * 1024)));
            }
            if size > budget {
                return Err(over_budget());
            }
            if request.destination == Destination::Style {
                let mut remaining = budget - spent;
                let sheet = StyleSheet::parse_with_url_budget(
                    &css_text(&resource.bytes),
                    Origin::Author,
                    Some(request.url.clone()),
                    session.document.quirks_mode(),
                    &mut remaining,
                );
                spent = budget - remaining;
                return Ok(Asset::Sheet(Arc::new(sheet)));
            }
            let size = intrinsic_size(&resource.bytes).ok_or_else(|| match sniff(&resource.bytes) {
                Some(format) => format!("a {} image whose size could not be read", format.media_type()),
                None => "not an image format this engine reads".to_string(),
            })?;
            if session
                .image_resources
                .get(request.url.as_str())
                .is_some_and(|old| old.bytes != resource.bytes)
            {
                return Err("conflicting image bytes for one session URL".into());
            }
            let info = ImageInfo {
                url: request.url.to_string(),
                width: size.width as f32,
                height: size.height as f32,
                media_type: sniff(&resource.bytes)
                    .map(|f: ImageFormat| f.media_type().to_string())
                    .or_else(|| resource.media_type.clone()),
                fingerprint: Some(lhtml_display_list::Fingerprint::of(&resource.bytes).0),
            };
            session.image_resources.insert(info.url.clone(), resource);
            Ok(Asset::Image(info))
        });
        self.budget -= spent;
        if let Some(index) = slot
            && let Ok(Asset::Image(info)) = &asset
        {
            session.backgrounds[index] = Some(info.clone());
        }
        self.cache.insert(request.clone(), asset.clone());
        if let Err(reason) = &asset
            && targets.is_empty()
        {
            // a style sheet's image: reported once, here
            self.missing(request.url.as_str(), reason);
        }
        for target in targets {
            self.apply(request, target, &asset);
        }
        if self.budget == 0 {
            self.refuse_pending();
        }
        self.dirty = true;
        true
    }

    fn apply(&mut self, request: &ResourceRequest, target: Target, asset: &Result<Asset, String>) {
        match (target, asset) {
            (_, Err(reason)) => self.missing(request.url.as_str(), reason),
            (Target::Sheet(mut slot), Ok(Asset::Sheet(sheet))) => {
                let initiator = Arc::new(request.url.clone());
                slot.ancestors.push(initiator.clone());
                self.add_sheet(slot, sheet.clone(), &initiator);
            }
            (Target::Image(node, expected), Ok(Asset::Image(info))) => {
                if expected.is_none() || expected == info.media_type.as_deref().and_then(ImageFormat::from_media_type) {
                    self.session.as_mut().unwrap().images.0.insert(node, info.clone());
                }
            }
            (Target::StyleImage(binding), Ok(Asset::Image(info))) => {
                self.session.as_mut().unwrap().backgrounds[*binding.get().unwrap()] = Some(info.clone());
            }
            _ => {}
        }
    }

    /// Paint using every reply received so far, even while requests remain in flight. Before
    /// [`Loading::styles_ready`] the page is drawn without the sheets still to come.
    pub fn paint<T: TextSystem + Send>(&mut self, engine: &mut Engine<T>) -> Option<&Rendered> {
        let session = self.session.as_mut()?;
        if self.dirty {
            session.sheets = self.sheets.values().cloned().collect();
            let diagnostics = &mut session.rendered.diagnostics;
            diagnostics.style_sheets = session.sheets.len();
            diagnostics.images = session.images.0.len();
            diagnostics.unknown_properties.clear();
            for entry in &session.sheets {
                for name in &entry.sheet.unknown_properties {
                    if !diagnostics.unknown_properties.contains(name) {
                        diagnostics.unknown_properties.push(name.clone())
                    }
                }
            }
            on_engine_stack(|| engine.restyle_and_render(session));
            self.dirty = false;
        }
        Some(&session.rendered)
    }

    pub fn step<T: TextSystem + Send>(&mut self, engine: &mut Engine<T>) -> Step {
        if !self.pending.is_empty() {
            return Step::More(self.requests());
        }
        self.paint(engine);
        self.session.take().map_or(Step::Finished, |s| Step::Done(Box::new(s)))
    }
}

fn same_resource(a: &Url, b: &Url) -> bool {
    a.as_str().split('#').next() == b.as_str().split('#').next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lhtml_display_list::DisplayItem;
    use lhtml_resource::MemoryResolver;

    fn url(path: &str) -> Url {
        Url::parse(&format!("file:///site/{path}")).unwrap()
    }

    fn begin<'p>(engine: &Engine<lhtml_text::FixedTextSystem>, html: &str) -> Loading<'p> {
        engine
            .begin(
                &DocumentInput::html(html.to_string(), url("index.html")),
                Viewport::new(100., 100.),
            )
            .unwrap()
    }

    fn missing_count(load: &Loading) -> usize {
        load.session.as_ref().unwrap().rendered.diagnostics.missing.len()
    }

    #[test]
    fn inline_sheet_resolves_against_base_but_keeps_document_initiator() {
        let engine = Engine::with_fixed_font();
        let load = begin(
            &engine,
            "<base href='assets/'><style>body{background:url(a.png)}</style>",
        );
        let requests = load.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url, url("assets/a.png"));
        assert_eq!(requests[0].initiator, Some(url("index.html")));
    }

    #[test]
    fn expanded_addresses_share_the_load_budget_even_when_denied() {
        let engine = Engine::with_fixed_font();
        for (root, allowed) in [("file:///site/", true), ("https://example.test/", false)] {
            let base = Url::parse(&format!("{root}{}/", "a".repeat(4096))).unwrap();
            let expanded = base.join("a").unwrap();
            let mut load = begin(&engine, "");
            let cost = base.as_str().len() as u64 + request_bytes(&expanded, &base);
            load.budget = 2 * cost + 1;
            for name in ["a", "b", "c", "d", "e"] {
                let target = if name == "a" {
                    Target::Sheet(SheetSlot {
                        path: vec![0],
                        ancestors: vec![],
                        media: None,
                    })
                } else {
                    Target::StyleImage(Arc::default())
                };
                load.discover(&base, name, target, &Arc::new(base.clone()));
            }
            let diagnostics = &load.session.as_ref().unwrap().rendered.diagnostics;
            let pending_bytes: usize = load.pending.values().map(|request| request.url.as_str().len()).sum();
            let denied_bytes: usize = diagnostics.missing.iter().map(|m| m.url.len()).sum();
            assert_eq!(pending_bytes + denied_bytes, 2 * expanded.as_str().len());
            assert_eq!(load.requests().len(), if allowed { 2 } else { 0 });
            assert_eq!(load.style_image_urls.len(), 1);
            assert_eq!(load.reply_limit(), 1);
            assert_eq!(diagnostics.missing.iter().filter(|m| m.url.is_empty()).count(), 3);
        }
    }

    #[test]
    fn oversized_bases_do_not_multiply_or_hide_inline_styles() {
        let engine = Engine::with_fixed_font();
        let long = "x".repeat(MAX_URL_BYTES);
        let input = DocumentInput::html("", url(&long));
        assert!(matches!(
            engine.begin(&input, Viewport::new(100., 100.)),
            Err(RenderError::DocumentTooLarge)
        ));
        // The authored spelling fits, the expanded base does not.
        let html = format!("<base href='{long}'><style>p {{ color:red }}</style><img src=x>");
        let load = begin(&engine, &html);
        assert_eq!(load.document().unwrap().base_url(), &url("index.html"));
        assert_eq!(load.sheets.len(), 1);
        assert_eq!(load.requests()[0].url, url("x"));
        let missing = &load.session.as_ref().unwrap().rendered.diagnostics.missing;
        assert_eq!(missing.len(), 1);
        assert!(missing[0].url.is_empty());
    }

    #[test]
    fn import_slots_share_their_media_tokens() {
        let engine = Engine::with_fixed_font();
        let html = format!("<style media='{}'>@import 'a'; @import 'b';</style>", "x".repeat(4096));
        let load = begin(&engine, &html);
        let shared = load.sheets.values().next().unwrap().media.as_ref().unwrap();
        assert_eq!(load.targets.len(), 2);
        for (_, targets) in load.targets.values() {
            let [Target::Sheet(slot)] = targets.as_slice() else {
                panic!("expected one import")
            };
            assert!(Arc::ptr_eq(shared, slot.media.as_ref().unwrap()));
        }
    }

    #[test]
    fn a_long_base_can_cross_the_individual_url_limit() {
        let engine = Engine::with_fixed_font();
        let prefix = url("").as_str().len();
        let base = "a".repeat(MAX_URL_BYTES - prefix - 2);
        let html = format!("<base href='{base}/'><img src=x><img src=xx>");
        let load = begin(&engine, &html);
        assert_eq!(load.image_urls.len(), 1);
        assert_eq!(load.pending[&0].url.as_str().len(), MAX_URL_BYTES);
        let diagnostics = &load.session.as_ref().unwrap().rendered.diagnostics;
        assert_eq!(diagnostics.missing.len(), 1);
        assert!(diagnostics.missing[0].url.is_empty());
    }

    /// B2: one sheet of twenty thousand references, linked 256 times. 0.2.0's first build
    /// kept a target per reference per link and a diagnostic per refused one per link
    /// (436 MiB for 200 links; 4,000,000 diagnostics with a refused URL).
    #[test]
    fn a_sheet_linked_many_times_keeps_its_images_bounded() {
        let engine = Engine::with_fixed_font();
        let mut css = String::new();
        for i in 0..20_000 {
            css.push_str(&format!("p{i}{{background:url(a.png)}}"));
        }
        css.push_str("q{background:url(/refused.png)}");
        let html = "<link rel=stylesheet href=big.css>".repeat(MAX_STYLE_SHEETS);
        let mut load = begin(&engine, &html);
        let requests = load.requests();
        assert_eq!(requests.len(), 1);
        let mut site = MemoryResolver::new();
        site.insert(&url("big.css"), Some("text/css"), css.as_str());
        assert!(load.supply(&requests[0].url, site.fetch(&requests[0])));
        // the sheet applies 256 times, its two images are discovered once
        assert_eq!(load.sheets.len(), MAX_STYLE_SHEETS);
        let requests = load.requests();
        assert_eq!(requests.len(), 1, "{requests:?}");
        assert_eq!(requests[0].url, url("a.png"));
        let targets: usize = load.targets.values().map(|(_, t)| t.len()).sum();
        assert_eq!(targets, 0);
        // the refused one is reported once
        assert_eq!(missing_count(&load), 1);
    }

    /// B2: the diagnostics keep the first MAX_MISSING and count the rest.
    #[test]
    fn diagnostics_are_capped_and_counted() {
        let engine = Engine::with_fixed_font();
        let html: String = (0..MAX_MISSING + 500).map(|i| format!("<img src=/x{i}.png>")).collect();
        let load = begin(&engine, &html);
        let diagnostics = &load.session.as_ref().unwrap().rendered.diagnostics;
        assert_eq!(diagnostics.missing.len(), MAX_MISSING);
        assert_eq!(diagnostics.missing_dropped, 500);
    }

    /// m6: a style sheet's images have their own budget and cannot spend the `<img>`s'.
    #[test]
    fn style_images_cannot_spend_the_img_budget() {
        let engine = Engine::with_fixed_font();
        let mut css = String::new();
        for i in 0..MAX_IMAGES + 10 {
            css.push_str(&format!("p{i}{{background:url(s{i}.png)}}"));
        }
        let html = format!(
            "<style>{css}</style><style>{}</style><img src=photo.png>",
            css.replace(".png", "b.png")
        );
        let load = begin(&engine, &html);
        let requests = load.requests();
        assert!(requests.iter().any(|r| r.url == url("photo.png")));
        assert_eq!(requests.len(), MAX_STYLE_IMAGES + 1);
    }

    /// Q6: every reply counts against the load's byte budget, kept or refused; one reply may
    /// bring at most the per-resource limit; once the budget is spent the rest are refused
    /// without being asked for (the limits are lowered here; their values are checked below).
    #[test]
    fn replies_count_against_the_resource_and_load_limits() {
        assert_eq!(resource::MAX_FILE_BYTES, 64 * 1024 * 1024);
        assert_eq!(MAX_LOAD_BYTES, 256 * 1024 * 1024);
        let mut engine = Engine::with_fixed_font();
        let mut load = begin(
            &engine,
            "<link rel=stylesheet href=a.css><link rel=stylesheet href=b.css>\
             <link rel=stylesheet href=c.css><link rel=stylesheet href=d.css>",
        );
        load.max_resource = 10;
        load.budget = 25;
        let reply = |name: &str, bytes: &str| {
            Ok(Resource {
                url: url(name),
                media_type: Some("text/css".into()),
                bytes: bytes.as_bytes().to_vec(),
            })
        };
        // kept: 16 left
        assert!(load.supply(&url("a.css"), reply("a.css", "p{x:1}   ")));
        // over the per-resource limit, refused, and its 11 bytes were read all the same: 5 left
        assert!(load.supply(&url("b.css"), reply("b.css", "p{x:1}     ")));
        // over what is left: refused, and the budget is spent
        assert!(load.supply(&url("c.css"), reply("c.css", "p{x:1}   ")));
        // so d.css is no longer asked for
        let d = load.requests().into_iter().find(|r| r.url == url("d.css"));
        assert!(d.is_none(), "{d:?}");
        assert!(!load.supply(&url("d.css"), reply("d.css", "p{x:1}")));
        let Step::Done(session) = load.step(&mut engine) else {
            panic!("still waiting")
        };
        let reasons: Vec<_> = session
            .rendered()
            .diagnostics
            .missing
            .iter()
            .map(|m| (m.url.rsplit('/').next().unwrap().to_string(), m.reason.as_str()))
            .collect();
        assert_eq!(reasons.len(), 3, "{reasons:?}");
        assert!(
            reasons[0].0 == "b.css" && reasons[0].1.contains("resource exceeds"),
            "{reasons:?}"
        );
        for (i, name) in [(1, "c.css"), (2, "d.css")] {
            assert!(
                reasons[i].0 == name && reasons[i].1.contains("the page's resources exceed"),
                "{reasons:?}"
            );
        }
        assert_eq!(session.rendered().diagnostics.style_sheets, 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn host_driven_local_read_preserves_budget_on_metadata_refusal() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let provider = resource::LocalFileProvider::new(root).unwrap();
        let base = Url::from_file_path(root.join("index.html")).unwrap();
        let mut engine = Engine::with_fixed_font();
        let input = DocumentInput::html(
            "<link rel=stylesheet href=Cargo.toml><link rel=stylesheet href=next.css>",
            base,
        );
        let mut load = engine.begin(&input, Viewport::new(100., 100.)).unwrap();
        load.budget = 8;
        let Step::More(requests) = load.step(&mut engine) else {
            panic!("expected requests")
        };
        let request = &requests[0];
        let reply = provider.fetch_with_limit(request, load.reply_limit());
        assert!(matches!(reply, Err(ResourceError::TooLarge { limit: 8, .. })));
        assert!(load.supply_request(request, reply));
        assert_eq!(load.reply_limit(), 8);
        assert!(load.is_pending(&requests[1]));

        // A provider with its own two-byte cap reads one extra byte to detect growth.
        let next = &requests[1];
        let overflow = ResourceError::TooLarge {
            url: next.url.clone(),
            limit: 2,
            bytes_read: 3,
        };
        assert!(load.supply_request(next, Err(overflow)));
        assert_eq!(load.reply_limit(), 5);
    }

    #[test]
    fn inline_decoders_receive_the_remaining_budget_in_both_load_modes() {
        let engine = Engine::with_fixed_font();
        let input = DocumentInput::html("<link rel=stylesheet href=a.css>", url("index.html"));
        let css = "@import 'data:;base64,YWJjZA==';";
        // The sheet keeps both spellings, then discovery joins and reserves the request.
        let data = Url::parse("data:;base64,YWJjZA==").unwrap();
        let base = url("a.css");
        let metadata = 2 * data.as_str().len() as u64 + base.as_str().len() as u64 + request_bytes(&data, &base);
        for decode_data in [false, true] {
            for remaining in [3, 4] {
                let mut load = engine
                    .begin_loading(&input, Viewport::new(100., 100.), &resource::LocalOnly, decode_data)
                    .unwrap();
                load.budget = css.len() as u64 + metadata + remaining;
                let mut site = MemoryResolver::new();
                site.insert(&url("a.css"), Some("text/css"), css);
                let resolver: Box<dyn ResourceResolver> = Box::new(resource::PolicyResolver::local_only(site));
                load.fetch_pending(&&resolver);
                if !decode_data {
                    load.fetch_pending(&&resolver);
                }
                assert_eq!(load.budget, 0);
                let diagnostics = &load.session.as_ref().unwrap().rendered.diagnostics;
                if remaining == 3 {
                    assert_eq!(diagnostics.missing.len(), 1);
                    assert!(diagnostics.missing[0].reason.contains("larger than 3 bytes"));
                } else {
                    assert!(diagnostics.missing.is_empty());
                    assert_eq!(load.sheets.len(), 2);
                }
            }
        }
    }

    /// A resolver that counts what it is asked and the bytes it hands back: `s.css?k` names
    /// `big.gif?0` to `big.gif?255`; each image is `image_bytes` long.
    struct Counting {
        sheet: String,
        image_bytes: usize,
        sheet_requests: std::sync::atomic::AtomicUsize,
        image_requests: std::sync::atomic::AtomicUsize,
        image_urls: std::sync::Mutex<HashSet<String>>,
        bytes: std::sync::atomic::AtomicU64,
    }

    impl Counting {
        fn new(image_bytes: usize) -> Counting {
            Counting {
                sheet: (0..256)
                    .map(|i| format!("p{i}{{background:url(big.gif?{i})}}"))
                    .collect(),
                image_bytes,
                sheet_requests: Default::default(),
                image_requests: Default::default(),
                image_urls: Default::default(),
                bytes: Default::default(),
            }
        }
    }

    impl resource::ResourceResolver for Counting {
        fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
            use std::sync::atomic::Ordering::Relaxed;
            let bytes = match request.url.path() {
                "/site/s.css" => {
                    self.sheet_requests.fetch_add(1, Relaxed);
                    self.sheet.clone().into_bytes()
                }
                "/site/big.gif" => {
                    self.image_requests.fetch_add(1, Relaxed);
                    self.image_urls.lock().unwrap().insert(request.url.to_string());
                    // a 1x1 GIF's header when small, nothing an engine can read when large
                    let mut image = if self.image_bytes < 1024 {
                        b"GIF89a\x01\x00\x01\x00".to_vec()
                    } else {
                        Vec::new()
                    };
                    image.resize(self.image_bytes, 0);
                    image
                }
                _ => {
                    return Err(ResourceError::NotFound {
                        url: request.url.clone(),
                    });
                }
            };
            self.bytes.fetch_add(bytes.len() as u64, Relaxed);
            Ok(Resource {
                url: request.url.clone(),
                media_type: None,
                bytes,
            })
        }
    }

    /// The T32 verification's page (V1): 256 links to 256 sheet URLs (`s.css?k`), each the
    /// same sheet naming the same 256 images. It used to ask for 65,536 images, each sheet's
    /// own; an image the sheets name is asked for once, whichever sheets name it.
    fn many_sheets_naming_the_same_images() -> DocumentInput {
        let html: String = (0..MAX_STYLE_SHEETS)
            .map(|k| format!("<link rel=stylesheet href='s.css?{k}'>"))
            .collect();
        DocumentInput::html(html, url("index.html"))
    }

    #[test]
    fn an_image_the_sheets_name_is_requested_once() {
        use std::sync::atomic::Ordering::Relaxed;
        let mut engine = Engine::with_fixed_font();
        let site = Counting::new(64);
        let session = engine
            .load(&many_sheets_naming_the_same_images(), Viewport::new(100., 100.), &site)
            .unwrap();
        assert_eq!(site.sheet_requests.load(Relaxed), MAX_STYLE_SHEETS);
        let distinct = site.image_urls.lock().unwrap().len();
        assert_eq!(distinct, 256);
        assert_eq!(site.image_requests.load(Relaxed), distinct);
        assert_eq!(session.rendered().diagnostics.missing, []);
    }

    /// V1: once the budget is spent the resolver is not asked again. Each image here is 2 MiB
    /// (and not one the engine can size, so nothing is kept): 512 MiB if every one were
    /// read. At most the budget and the one reply that crossed it are read.
    #[test]
    fn a_spent_budget_stops_the_asking() {
        use std::sync::atomic::Ordering::Relaxed;
        const IMAGE: usize = 2 * 1024 * 1024;
        let mut engine = Engine::with_fixed_font();
        let site = Counting::new(IMAGE);
        let session = engine
            .load(&many_sheets_naming_the_same_images(), Viewport::new(100., 100.), &site)
            .unwrap();
        let read = site.bytes.load(Relaxed);
        assert!(read <= MAX_LOAD_BYTES + IMAGE as u64, "{read} bytes read");
        let asked = site.image_requests.load(Relaxed);
        assert!(asked < 256 && asked > 100, "{asked} images asked for");
        let diagnostics = &session.rendered().diagnostics;
        let over = diagnostics
            .missing
            .iter()
            .filter(|m| m.reason.contains("the page's resources exceed"))
            .count();
        // the image that crossed the budget and every one not asked for
        assert_eq!(over, 256 - asked + 1, "{diagnostics:?}");
    }

    /// V2: once every style sheet slot is taken, a sheet's `@import`s are counted once each
    /// time the sheet is placed, not discovered one by one (a sheet of 100,000 linked 255
    /// times was 25 million refused discoveries); past 256 in one sheet they are not kept.
    #[test]
    fn imports_past_the_sheet_limit_are_counted_not_discovered() {
        let mut engine = Engine::with_fixed_font();
        let css: String = (0..300).map(|i| format!("@import 'i{i}.css';")).collect();
        let mut site = MemoryResolver::new();
        site.insert(&url("big.css"), Some("text/css"), css.as_str());
        let html = "<link rel=stylesheet href=big.css>".repeat(MAX_STYLE_SHEETS);
        let session = engine
            .load(
                &DocumentInput::html(html, url("index.html")),
                Viewport::new(100., 100.),
                &site,
            )
            .unwrap();
        let diagnostics = &session.rendered().diagnostics;
        let reported = diagnostics.missing.len() + diagnostics.missing_dropped;
        // one for the 44 past 256 in the sheet, one for each of the 256 places it fills
        assert_eq!(reported, 1 + MAX_STYLE_SHEETS, "{:?}", &diagnostics.missing[..3]);
        let said = |text: &str| diagnostics.missing.iter().filter(|m| m.reason.contains(text)).count();
        assert_eq!(said("44 @imports past the first 256"), 1);
        assert_eq!(said("256 @imports not loaded"), MAX_STYLE_SHEETS);
    }

    /// V6: the synchronous load leaves `data:` URLs to its resolver, whose policy decides.
    #[test]
    fn the_synchronous_load_asks_its_resolver_for_data_urls() {
        struct Refusing(std::sync::Mutex<Vec<String>>);
        impl resource::ResourceResolver for Refusing {
            fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
                self.0.lock().unwrap().push(request.url.to_string());
                Err(ResourceError::Denied {
                    url: request.url.clone(),
                    reason: "no data: here".into(),
                })
            }
        }
        let mut engine = Engine::with_fixed_font();
        let site = Refusing(Default::default());
        let session = engine
            .load(
                &DocumentInput::html(
                    "<link rel=stylesheet href='data:text/css,div%7Bheight:5px%7D'>",
                    url("index.html"),
                ),
                Viewport::new(100., 100.),
                &site,
            )
            .unwrap();
        assert_eq!(site.0.lock().unwrap().len(), 1);
        assert_eq!(session.rendered().diagnostics.style_sheets, 0);
    }

    /// M10, m8: a reply for another URL is refused; one without the request's fragment is
    /// the same resource.
    #[test]
    fn replies_must_be_for_the_requested_url_fragment_aside() {
        let mut engine = Engine::with_fixed_font();
        let mut load = begin(
            &engine,
            "<link rel=stylesheet href='a.css#x'><link rel=stylesheet href=b.css>",
        );
        let css = |name: &str| {
            Ok(Resource {
                url: url(name),
                media_type: None,
                bytes: b"div{height:3px}".to_vec(),
            })
        };
        assert!(load.supply(&url("a.css#x"), css("a.css")));
        assert!(load.supply(&url("b.css"), css("other.css")));
        let Step::Done(session) = load.step(&mut engine) else {
            panic!("still waiting")
        };
        let missing = &session.rendered().diagnostics.missing;
        assert_eq!(missing.len(), 1, "{missing:?}");
        assert_eq!(missing[0].url, url("b.css").as_str());
        assert!(missing[0].reason.contains("unexpected resource URL"));
        assert_eq!(session.rendered().diagnostics.style_sheets, 1);
    }

    /// m9: a `data:` URL never reaches the host; it is decoded where it is found.
    #[test]
    fn data_urls_are_decoded_inside_the_load() {
        let mut engine = Engine::with_fixed_font();
        let mut load = begin(
            &engine,
            "<link rel=stylesheet href='data:text/css,div%7Bheight:5px;background-color:%23ff0000%7D'><div></div>",
        );
        assert!(load.requests().is_empty());
        assert!(load.styles_ready());
        let Step::Done(session) = load.step(&mut engine) else {
            panic!("a data: URL was left to the host")
        };
        assert_eq!(session.rendered().diagnostics.style_sheets, 1);
        assert!(
            session
                .rendered()
                .display_list
                .items
                .iter()
                .any(|i| matches!(i, DisplayItem::Rect { color, .. } if (color.r, color.g, color.b) == (255, 0, 0)))
        );
    }

    /// M10: an import comes before the sheet that imports it, whatever order the replies
    /// arrive in, so the importer's rules win.
    #[test]
    fn imports_cascade_before_their_importer() {
        let mut engine = Engine::with_fixed_font();
        let mut load = begin(&engine, "<link rel=stylesheet href=main.css><div></div>");
        let mut site = MemoryResolver::new();
        site.insert(
            &url("main.css"),
            None,
            "@import 'theme.css'; div{height:4px;background-color:#ff0000}",
        );
        site.insert(&url("theme.css"), None, "div{background-color:#00ff00}");
        assert!(!load.styles_ready());
        let session = loop {
            match load.step(&mut engine) {
                Step::More(requests) => {
                    // the import's reply last
                    for request in requests.iter().rev() {
                        assert!(load.supply_request(request, site.fetch(request)));
                    }
                }
                Step::Done(session) => break session,
                Step::Finished => unreachable!(),
            }
        };
        let colours: Vec<_> = session
            .rendered()
            .display_list
            .items
            .iter()
            .filter_map(|i| match i {
                DisplayItem::Rect { color, .. } => Some((color.r, color.g, color.b)),
                _ => None,
            })
            .collect();
        assert_eq!(colours, [(255, 0, 0)]);
        assert_eq!(session.rendered().diagnostics.style_sheets, 2);
    }

    /// N2: one URL that is both a style sheet and an image. `supply` by URL refuses while
    /// both requests are outstanding; `supply_request` takes each, a second supply of the
    /// same request is stale, and the one left is then supplied by URL.
    #[test]
    fn one_url_as_a_sheet_and_an_image_is_refused_by_url() {
        let mut engine = Engine::with_fixed_font();
        let mut load = begin(&engine, "<link rel=stylesheet href=two.gif><img src=two.gif>");
        let requests = load.requests();
        assert_eq!(requests.len(), 2, "{requests:?}");
        assert_eq!(requests[0].url, requests[1].url);
        assert_eq!(requests[0].destination, Destination::Style);
        assert_eq!(requests[1].destination, Destination::Image);
        let shared = requests[0].url.clone();
        let reply = |bytes: &[u8]| {
            Ok(Resource {
                url: shared.clone(),
                media_type: None,
                bytes: bytes.to_vec(),
            })
        };
        assert!(!load.supply(&shared, reply(b"div{height:1px}")));
        assert!(load.is_pending(&requests[0]));
        assert!(load.is_pending(&requests[1]));
        assert!(load.supply_request(&requests[0], reply(b"div{height:1px}")));
        assert!(!load.supply_request(&requests[0], reply(b"div{height:1px}")));
        assert!(!load.is_pending(&requests[0]));
        assert!(load.is_pending(&requests[1]));
        assert!(load.supply(&shared, reply(b"GIF89a\x01\x00\x01\x00")));
        assert!(!load.is_pending(&requests[1]));
        let Step::Done(session) = load.step(&mut engine) else {
            panic!("still waiting")
        };
        assert_eq!(session.rendered().diagnostics.style_sheets, 1);
        assert!(session.image(shared.as_str()).is_some());
    }

    /// m20: an image the engine cannot size says why.
    #[test]
    fn unusable_images_say_why() {
        let mut engine = Engine::with_fixed_font();
        let mut load = begin(&engine, "<img src=a.png><img src=b.png>");
        let reply = |name: &str, bytes: &[u8]| {
            Ok(Resource {
                url: url(name),
                media_type: None,
                bytes: bytes.to_vec(),
            })
        };
        assert!(load.supply(&url("a.png"), reply("a.png", b"\x89PNG\r\n\x1a\n")));
        assert!(load.supply(&url("b.png"), reply("b.png", b"plain text")));
        let Step::Done(session) = load.step(&mut engine) else {
            panic!("still waiting")
        };
        let reasons: Vec<_> = session
            .rendered()
            .diagnostics
            .missing
            .iter()
            .map(|m| m.reason.clone())
            .collect();
        assert_eq!(
            reasons,
            [
                "a image/png image whose size could not be read",
                "not an image format this engine reads"
            ]
        );
    }

    /// m18: a load can move to a fetching thread.
    #[test]
    fn a_load_can_move_between_threads() {
        fn send<T: Send>(_: &T) {}
        let engine = Engine::with_fixed_font();
        let load = begin(&engine, "<p>x");
        send(&load);
    }
}
