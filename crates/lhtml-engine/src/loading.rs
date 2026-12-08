//! Host-driven resource discovery. Sheet positions are assigned at discovery, before a
//! reply can arrive. Sorting the positions places imports before their importing sheet.
use super::*;
use resource::{Decision, ResourceError, ResourcePolicy};
use std::collections::{BTreeMap, HashSet};

/// The synchronous caller's resolver makes its own policy decision inside fetch.
pub(super) struct ResolverPolicy;
impl ResourcePolicy for ResolverPolicy {
    fn decide(&self, _: &ResourceRequest) -> Decision {
        Decision::Allow
    }
}

pub enum Step {
    /// Outstanding requests (including any still in flight). Supply each exactly once.
    More(Vec<ResourceRequest>),
    Done(Box<DocumentSession>),
    /// The caller already took the completed session.
    Finished,
}

#[derive(Clone)]
struct SheetSlot {
    path: Vec<usize>,
    ancestors: Vec<Url>,
    media: Option<Vec<ComponentValue>>,
}

enum Target {
    Sheet(SheetSlot),
    Image(Option<NodeId>),
}

struct Discovery {
    base: Url,
    reference: String,
    target: Target,
}

#[derive(Clone)]
enum Asset {
    Sheet(Arc<StyleSheet>),
    Image(ImageInfo),
}

pub struct Loading<'p> {
    session: Option<DocumentSession>,
    policy: &'p dyn ResourcePolicy,
    pending: Vec<ResourceRequest>,
    targets: HashMap<ResourceRequest, Vec<Target>>,
    cache: HashMap<ResourceRequest, Result<Asset, String>>,
    sheets: BTreeMap<Vec<usize>, SheetEntry>,
    sheet_count: usize,
    image_urls: HashSet<Url>,
    dirty: bool,
}

impl<'p> Loading<'p> {
    pub(super) fn new(session: DocumentSession, policy: &'p dyn ResourcePolicy) -> Self {
        let mut load = Self {
            session: Some(session),
            policy,
            pending: Vec::new(),
            targets: HashMap::new(),
            cache: HashMap::new(),
            sheets: BTreeMap::new(),
            sheet_count: 0,
            image_urls: HashSet::new(),
            dirty: true,
        };
        let doc = &load.session.as_ref().unwrap().document;
        let base = doc.base_url().clone();
        let nodes: Vec<_> = doc.descendants(NodeId::DOCUMENT).collect();
        for (index, node) in nodes.into_iter().enumerate() {
            let doc = &load.session.as_ref().unwrap().document;
            let slot = || SheetSlot {
                path: vec![index],
                ancestors: Vec::new(),
                media: doc.attr(node, "media").map(parse_component_values),
            };
            if doc.is_html_element(node, "style") {
                let kind = doc.attr(node, "type").unwrap_or("").trim();
                if kind.is_empty() || kind.eq_ignore_ascii_case("text/css") {
                    if load.sheet_count == MAX_STYLE_SHEETS {
                        load.missing(base.as_str(), "too many style sheets");
                        continue;
                    }
                    let slot = slot();
                    let sheet = StyleSheet::parse(
                        &doc.text_content(node),
                        Origin::Author,
                        Some(base.clone()),
                        doc.quirks_mode(),
                    );
                    load.sheet_count += 1;
                    load.add_sheet(slot, Arc::new(sheet));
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
                        Target::Image(Some(node)),
                    )
                } else {
                    continue;
                };
                if let Some(reference) = reference {
                    let d = Discovery {
                        base: base.clone(),
                        reference: reference.into(),
                        target,
                    };
                    load.discover(d, true);
                }
            }
        }
        load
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

    fn discover(&mut self, d: Discovery, from_document: bool) {
        let url = match resource::resolve_reference(&d.base, &d.reference) {
            Ok(url) => url,
            Err(e) => {
                self.missing(&d.reference, &e);
                return;
            }
        };
        let destination = match &d.target {
            Target::Sheet(slot) => {
                if slot.ancestors.contains(&url) {
                    return;
                }
                if self.sheet_count >= MAX_STYLE_SHEETS || slot.path.len() > MAX_IMPORT_DEPTH + 1 {
                    self.missing(url.as_str(), "too many style sheets, or @imports nested too deep");
                    return;
                }
                self.sheet_count += 1;
                Destination::Style
            }
            Target::Image(_) => {
                if self.image_urls.len() >= MAX_IMAGES && !self.image_urls.contains(&url) {
                    self.missing(url.as_str(), "too many images");
                    return;
                }
                self.image_urls.insert(url.clone());
                Destination::Image
            }
        };
        let initiator = if from_document {
            self.session.as_ref().unwrap().document.url().clone()
        } else {
            d.base
        };
        let request = ResourceRequest {
            url,
            destination,
            initiator: Some(initiator),
        };
        if let Decision::Deny(reason) = self.policy.decide(&request) {
            self.missing(request.url.as_str(), &format!("denied: {reason}"));
        } else if let Some(asset) = self.cache.get(&request).cloned() {
            self.apply(&request, d.target, &asset);
        } else {
            let targets = self.targets.entry(request.clone()).or_default();
            if targets.is_empty() {
                self.pending.push(request);
            }
            targets.push(d.target);
        }
    }

    fn add_sheet(&mut self, mut slot: SheetSlot, sheet: Arc<StyleSheet>) {
        let base = sheet.base_url.as_ref().unwrap();
        for (index, reference) in sheet.import_references.iter().enumerate() {
            let mut child = slot.clone();
            child.path.push(index);
            self.discover(
                Discovery {
                    base: base.clone(),
                    reference: reference.clone(),
                    target: Target::Sheet(child),
                },
                false,
            );
        }
        for reference in &sheet.image_references {
            self.discover(
                Discovery {
                    base: base.clone(),
                    reference: reference.clone(),
                    target: Target::Image(None),
                },
                false,
            );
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
        let mut requests = self.pending.clone();
        requests.sort_by_key(|request| request.destination != Destination::Style);
        requests
    }

    /// Supply by URL when it identifies a single request. Use supply_request when one
    /// URL has multiple destinations or initiators. Stale and unsolicited replies return false.
    pub fn supply(&mut self, url: &Url, reply: Result<Resource, ResourceError>) -> bool {
        let mut matches = self.pending.iter().filter(|r| &r.url == url);
        let Some(request) = matches.next().cloned() else {
            return false;
        };
        if matches.next().is_some() {
            return false;
        }
        self.supply_request(&request, reply)
    }

    pub fn supply_request(&mut self, request: &ResourceRequest, reply: Result<Resource, ResourceError>) -> bool {
        let Some(targets) = self.targets.remove(request) else {
            return false;
        };
        self.pending.retain(|r| r != request);
        let session = self.session.as_mut().unwrap();
        let asset = reply.map_err(|e| e.to_string()).and_then(|resource| {
            if resource.url != request.url {
                return Err("unexpected resource URL".into());
            }
            if resource.bytes.len() as u64 > resource::MAX_FILE_BYTES {
                return Err("resource exceeds 64 MiB".into());
            }
            if request.destination == Destination::Style {
                return Ok(Asset::Sheet(Arc::new(StyleSheet::parse(
                    &css_text(&resource.bytes),
                    Origin::Author,
                    Some(request.url.clone()),
                    session.document.quirks_mode(),
                ))));
            }
            let size = intrinsic_size(&resource.bytes).ok_or("not an image format with known dimensions")?;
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
        self.cache.insert(request.clone(), asset.clone());
        for target in targets {
            self.apply(request, target, &asset);
        }
        self.dirty = true;
        true
    }

    fn apply(&mut self, request: &ResourceRequest, target: Target, asset: &Result<Asset, String>) {
        match (target, asset) {
            (_, Err(reason)) => self.missing(request.url.as_str(), reason),
            (Target::Sheet(mut slot), Ok(Asset::Sheet(sheet))) => {
                slot.ancestors.push(request.url.clone());
                self.add_sheet(slot, sheet.clone());
            }
            (Target::Image(Some(node)), Ok(Asset::Image(info))) => {
                self.session.as_mut().unwrap().images.0.insert(node, info.clone());
            }
            _ => {}
        }
    }

    /// Paint using every reply received so far, even while requests remain in flight.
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
