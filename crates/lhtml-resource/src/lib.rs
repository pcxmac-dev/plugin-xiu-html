//! Resources for plugin-xiu-html: what the engine asks for beyond the document it was handed
//! (style sheets, images, fonts), who answers, and the policy that decides first.
//!
//! # What this crate owns
//!
//! - The request and its answer ([`ResourceRequest`], [`Resource`], [`ResourceError`]) and
//!   the resolver interface ([`ResourceResolver`]): the engine's only way out.
//! - The policy hook ([`ResourcePolicy`]) and [`PolicyResolver`], which asks the policy
//!   before anything is fetched. The default policy, [`LocalOnly`], denies the network:
//!   a document reaches nothing over the network unless its embedder chooses a policy that
//!   allows it. That includes `file:` URLs with a host, which Windows opens as network
//!   shares or devices ([`is_local_file_url`]).
//! - The first providers: [`LocalFileProvider`] (`file:` URLs inside one folder and never
//!   outside it, checked by their text before the disk is touched; not in the browser
//!   build), [`MemoryResolver`] (resources held in memory: tests, pages bundled with an
//!   app) and `data:` URLs ([`decode_data_url`]).
//! - Media types for file extensions ([`media_type_for_extension`]).
//!
//! # What it must not do
//!
//! - Open network connections: no provider here does. One would come behind the same
//!   trait, allowed by a policy the embedder picks (Liminal Net, proposed in DESIGN.md's
//!   "T31 choices taken by T32").
//! - Parse, decode or cache what it fetches: the engine and `lhtml-image` do.
//! - Start processes or listen on ports.

// One module may hold unsafe code: the Windows walk below the provider's folder
// (`folder::nt`, NtCreateFile relative to a handle), which no safe interface offers.
#![deny(unsafe_code)]

use std::collections::HashMap;
use std::fmt;

use url::Url;

#[cfg(not(target_arch = "wasm32"))]
mod folder;

/// Maximum bytes of a document or supplied subresource.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Resolve an authored reference before URL normalization can erase a parent segment
/// or turn an absolute filesystem path into an apparently valid in-root file URL.
pub fn resolve_reference(base: &Url, reference: &str) -> Result<Url, String> {
    let reference = reference.trim();
    let url = base.join(reference).map_err(|e| e.to_string())?;
    if is_local_file_url(&url) || (base.scheme() == "file" && (url.scheme().len() == 1 || reference.starts_with('\\')))
    {
        let path = reference.split(['?', '#']).next().unwrap_or("");
        let decoded: Vec<_> = percent_bytes(path).collect();
        let path = String::from_utf8_lossy(&decoded);
        if path.starts_with(['/', '\\'])
            || path.contains(['\\', '\n', '\r', '\t'])
            || path.split('/').any(|part| part == ".." || part.contains(':'))
        {
            return Err(format!(
                "{url}: denied: local references must be relative and inside the folder"
            ));
        }
    }
    Ok(url)
}

/// What a resource is for (a subset of the Fetch standard's request destinations).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    Document,
    Style,
    Image,
    Font,
    Other,
}

/// A request for a resource.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResourceRequest {
    pub url: Url,
    pub destination: Destination,
    /// The URL of the document (or style sheet) that asked.
    pub initiator: Option<Url>,
}

impl ResourceRequest {
    pub fn new(url: Url, destination: Destination) -> ResourceRequest {
        ResourceRequest {
            url,
            destination,
            initiator: None,
        }
    }
}

/// A fetched resource.
#[derive(Clone, PartialEq, Eq)]
pub struct Resource {
    /// The URL it came from.
    pub url: Url,
    /// Its media type as the provider knows it (a file's extension, a `data:` URL's type).
    pub media_type: Option<String>,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resource")
            .field("url", &self.url.as_str())
            .field("media_type", &self.media_type)
            .field("bytes", &format_args!("{} bytes", self.bytes.len()))
            .finish()
    }
}

/// Why a resource was not fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceError {
    /// The policy refused it.
    Denied {
        url: Url,
        reason: String,
    },
    /// No provider here serves the URL's scheme.
    Unsupported {
        url: Url,
    },
    NotFound {
        url: Url,
    },
    /// Bigger than the provider's limit, in bytes.
    TooLarge {
        url: Url,
        limit: u64,
        /// Payload bytes read or decoded, including the lookahead byte on overflow.
        bytes_read: u64,
    },
    /// The provider could not read it.
    Unavailable {
        url: Url,
        reason: String,
    },
}

impl ResourceError {
    pub fn url(&self) -> &Url {
        match self {
            ResourceError::Denied { url, .. }
            | ResourceError::Unsupported { url }
            | ResourceError::NotFound { url }
            | ResourceError::TooLarge { url, .. }
            | ResourceError::Unavailable { url, .. } => url,
        }
    }
}

impl fmt::Display for ResourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResourceError::Denied { url, reason } => write!(f, "{url}: denied: {reason}"),
            ResourceError::Unsupported { url } => write!(f, "{url}: no provider for {}: URLs", url.scheme()),
            ResourceError::NotFound { url } => write!(f, "{url}: not found"),
            ResourceError::TooLarge { url, limit, .. } => write!(f, "{url}: larger than {limit} bytes"),
            ResourceError::Unavailable { url, reason } => write!(f, "{url}: {reason}"),
        }
    }
}

impl std::error::Error for ResourceError {}

/// What fetches resources.
pub trait ResourceResolver {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError>;

    /// Remaining decoded bytes for this reply. Streaming providers can enforce the limit
    /// during retrieval. The load also checks every returned resource.
    fn fetch_with_limit(&self, request: &ResourceRequest, _limit: u64) -> Result<Resource, ResourceError> {
        self.fetch(request)
    }
}

impl<R: ResourceResolver + ?Sized> ResourceResolver for &R {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
        (**self).fetch(request)
    }

    fn fetch_with_limit(&self, request: &ResourceRequest, limit: u64) -> Result<Resource, ResourceError> {
        (**self).fetch_with_limit(request, limit)
    }
}

impl<R: ResourceResolver + ?Sized> ResourceResolver for Box<R> {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
        (**self).fetch(request)
    }

    fn fetch_with_limit(&self, request: &ResourceRequest, limit: u64) -> Result<Resource, ResourceError> {
        (**self).fetch_with_limit(request, limit)
    }
}

/// A policy's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(String),
}

/// The hook that decides, before anything is fetched, whether a request may go out.
pub trait ResourcePolicy {
    fn decide(&self, request: &ResourceRequest) -> Decision;
}

/// The default policy: no network. `data:` URLs are allowed, and `file:` URLs that name this
/// machine (a file provider still keeps to its own folder); every other URL is denied.
///
/// A `file:` URL with a host (`file://server/share/x.png`, which a `file:` page's
/// `//server/share/x.png` resolves to) names another machine: Windows would open it as an SMB
/// or WebDAV share and offer the user's credentials, `file://./pipe/name` is a named pipe, and
/// `file://127.0.0.1/c$/` an administrative share. So every host but `localhost` (which the
/// URL parser empties anyway) is denied here, whatever provider sits behind the policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalOnly;

/// Whether a URL is a `file:` URL naming this machine: no host, an empty one, or `localhost`.
pub fn is_local_file_url(url: &Url) -> bool {
    url.scheme() == "file"
        && url
            .host_str()
            .is_none_or(|h| h.is_empty() || h.eq_ignore_ascii_case("localhost"))
}

impl ResourcePolicy for LocalOnly {
    fn decide(&self, request: &ResourceRequest) -> Decision {
        match request.url.scheme() {
            "data" => Decision::Allow,
            "file" if is_local_file_url(&request.url) => Decision::Allow,
            "file" => Decision::Deny(format!(
                "file://{}/ names another machine (a network share or a device), which is off for this document",
                request.url.host_str().unwrap_or_default()
            )),
            scheme => Decision::Deny(format!(
                "{scheme}: URLs go over the network, which is off for this document"
            )),
        }
    }
}

/// A resolver behind a policy: the policy decides first, `data:` URLs are decoded here, and
/// everything else goes to the resolver inside.
#[derive(Clone, Debug)]
pub struct PolicyResolver<R, P = LocalOnly> {
    resolver: R,
    policy: P,
}

impl<R: ResourceResolver> PolicyResolver<R, LocalOnly> {
    /// The resolver with the network denied.
    pub fn local_only(resolver: R) -> PolicyResolver<R, LocalOnly> {
        PolicyResolver {
            resolver,
            policy: LocalOnly,
        }
    }
}

impl<R: ResourceResolver, P: ResourcePolicy> PolicyResolver<R, P> {
    pub fn new(resolver: R, policy: P) -> PolicyResolver<R, P> {
        PolicyResolver { resolver, policy }
    }

    pub fn policy(&self) -> &P {
        &self.policy
    }
}

impl<R: ResourceResolver, P: ResourcePolicy> ResourceResolver for PolicyResolver<R, P> {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
        self.fetch_with_limit(request, MAX_FILE_BYTES)
    }

    fn fetch_with_limit(&self, request: &ResourceRequest, limit: u64) -> Result<Resource, ResourceError> {
        if let Decision::Deny(reason) = self.policy.decide(request) {
            return Err(ResourceError::Denied {
                url: request.url.clone(),
                reason,
            });
        }
        if request.url.scheme() == "data" {
            return decode_data_url_limited(&request.url, limit);
        }
        self.resolver.fetch_with_limit(request, limit)
    }
}

/// Resources held in memory, by URL (fragments ignored).
#[derive(Clone, Debug, Default)]
pub struct MemoryResolver {
    entries: HashMap<String, (Option<String>, Vec<u8>)>,
}

fn without_fragment(url: &Url) -> String {
    let mut url = url.clone();
    url.set_fragment(None);
    url.into()
}

impl MemoryResolver {
    pub fn new() -> MemoryResolver {
        MemoryResolver::default()
    }

    pub fn insert(&mut self, url: &Url, media_type: Option<&str>, bytes: impl Into<Vec<u8>>) {
        self.entries
            .insert(without_fragment(url), (media_type.map(str::to_string), bytes.into()));
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl ResourceResolver for MemoryResolver {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
        let (media_type, bytes) =
            self.entries
                .get(&without_fragment(&request.url))
                .ok_or_else(|| ResourceError::NotFound {
                    url: request.url.clone(),
                })?;
        Ok(Resource {
            url: request.url.clone(),
            media_type: media_type.clone(),
            bytes: bytes.clone(),
        })
    }
}

/// `file:` URLs inside one folder, and nothing else. Not in the browser build, which has no
/// files.
///
/// A request is checked by its URL and its path's text before anything on disk is touched
/// ([`check_local_path`]): a URL with a host; a network (`\\server\share`), verbatim (`\\?\`)
/// or device (`\\.\`) path; a name Windows keeps for a device (`CON`, `NUL`, `COM1`, ...); an
/// alternate data stream (`name:stream`); a `..` segment (from an encoded separator); or a
/// path that does not start with the folder's own: each is denied without a file-system call.
/// Only then is the disk touched: each name is opened below the handle of the folder before it,
/// from the provider's folder down, never by a path from the top, so a folder renamed or made a
/// link meanwhile cannot redirect the walk. A link met on the way is resolved as text inside the
/// folder and the walk starts again from it (at most 32 links); a link that leads out is denied
/// without touching its target. A path outside the folder is denied whether or not it exists,
/// so a document cannot learn which files exist elsewhere.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub struct LocalFileProvider {
    /// The folder as the file system names it (canonical, on Windows with `\\?\`): a file's
    /// own resolved path must start with it.
    root: std::path::PathBuf,
    /// The same folder as a `file:` URL's path spells it (on Windows a drive path, without
    /// the `\\?\`): a request's path must start with it before the disk is touched.
    root_text: std::path::PathBuf,
    /// The folder, held open from `new` on: every open starts at this handle, never at a
    /// path.
    directory: std::sync::Arc<std::fs::File>,
    max_bytes: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl LocalFileProvider {
    /// The default size limit: 64 MiB per file.
    pub const DEFAULT_MAX_BYTES: u64 = MAX_FILE_BYTES;

    /// A provider for the files inside `root`, which must exist on one of this machine's
    /// drives (a folder on a network share is refused: what it holds is another machine's).
    pub fn new(root: impl AsRef<std::path::Path>) -> std::io::Result<LocalFileProvider> {
        let root = root.as_ref().canonicalize()?;
        let root_text = local_paths::plain_root(&root).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("{}: not a folder on this machine's drives", root.display()),
            )
        })?;
        if !root.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "root must be a folder",
            ));
        }
        Ok(LocalFileProvider {
            directory: std::sync::Arc::new(folder::open_root(&root)?),
            root,
            root_text,
            max_bytes: Self::DEFAULT_MAX_BYTES,
        })
    }

    /// A lower size limit per file; it cannot be raised above [`MAX_FILE_BYTES`].
    pub fn with_max_bytes(mut self, max_bytes: u64) -> LocalFileProvider {
        self.max_bytes = max_bytes.min(MAX_FILE_BYTES);
        self
    }

    /// The size limit per file.
    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    /// The folder, as the file system names it.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// Open an authored path relative to the provider's root. The resolver trait takes
    /// already-resolved URLs. Use this entry point when the caller has a path string.
    pub fn fetch_relative(&self, reference: &str, destination: Destination) -> Result<Resource, ResourceError> {
        // a folder whose name is not Unicode has no `file:` URL (it was a panic, m5)
        let base = Url::from_directory_path(&self.root_text).map_err(|()| ResourceError::Denied {
            url: Url::parse("file:///").expect("a constant URL"),
            reason: "the folder's name has no file: URL".to_string(),
        })?;
        let url = resolve_reference(&base, reference).map_err(|reason| ResourceError::Denied {
            url: base.clone(),
            reason,
        })?;
        self.fetch(&ResourceRequest::new(url, destination))
    }

    /// The path a request names, checked by its text alone: a `file:` URL for this machine,
    /// a plain local path ([`check_local_path`]) inside the folder. Nothing on disk is
    /// touched.
    pub fn path_for(&self, url: &Url) -> Result<std::path::PathBuf, String> {
        if url.scheme() != "file" {
            return Err(format!("{}: URLs are not files", url.scheme()));
        }
        if !is_local_file_url(url) {
            return Err("it names another machine (a network share or a device)".to_string());
        }
        let path = url
            .to_file_path()
            .map_err(|_| "not a path on this machine".to_string())?;
        check_local_path(&path)?;
        if !local_paths::starts_with_text(&path, &self.root_text) {
            return Err("outside the folder this document may read".to_string());
        }
        Ok(path)
    }
}

/// Checks a path by its text alone, touching nothing on disk: it must be absolute and plain,
/// on this machine (on Windows a drive letter and its root; never a network, verbatim or device
/// path), every segment after the root a name (no `..`), and no name one that Windows keeps for
/// a device, a stream or a wildcard.
#[cfg(not(target_arch = "wasm32"))]
pub fn check_local_path(path: &std::path::Path) -> Result<(), String> {
    local_paths::check_plain(path).map_err(str::to_string)
}

#[cfg(not(target_arch = "wasm32"))]
mod local_paths {
    use std::ffi::OsStr;
    use std::path::{Component, Path, PathBuf, Prefix};

    /// See [`super::check_local_path`].
    pub(crate) fn check_plain(path: &Path) -> Result<(), &'static str> {
        let mut components = path.components();
        match components.next() {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                // `C:`, followed by its root below
                Prefix::Disk(_) => {
                    if components.next() != Some(Component::RootDir) {
                        return Err("not an absolute path");
                    }
                }
                // \\server\share, \\?\..., \\?\UNC\..., \\.\...: another machine, or a device
                _ => return Err("a network, verbatim or device path"),
            },
            Some(Component::RootDir) if !cfg!(windows) => {}
            _ => return Err("not an absolute path on this machine"),
        }
        for component in components {
            match component {
                Component::Normal(name) => plain_name(name)?,
                Component::ParentDir | Component::CurDir => return Err("a `..` or `.` segment"),
                Component::Prefix(_) | Component::RootDir => return Err("not a plain path"),
            }
        }
        Ok(())
    }

    /// The names Windows keeps for devices in every folder.
    const DEVICES: &[&str] = &[
        "CON",
        "PRN",
        "AUX",
        "NUL",
        "CONIN$",
        "CONOUT$",
        "CLOCK$",
        "COM0",
        "COM1",
        "COM2",
        "COM3",
        "COM4",
        "COM5",
        "COM6",
        "COM7",
        "COM8",
        "COM9",
        "COM\u{b9}",
        "COM\u{b2}",
        "COM\u{b3}",
        "LPT0",
        "LPT1",
        "LPT2",
        "LPT3",
        "LPT4",
        "LPT5",
        "LPT6",
        "LPT7",
        "LPT8",
        "LPT9",
        "LPT\u{b9}",
        "LPT\u{b2}",
        "LPT\u{b3}",
    ];

    pub(crate) fn plain_name(name: &OsStr) -> Result<(), &'static str> {
        let Some(name) = name.to_str() else {
            return Err("a name that is not Unicode");
        };
        if name.contains('\0') {
            return Err("a name with a NUL in it");
        }
        if cfg!(windows) {
            if name
                .chars()
                .any(|c| c < ' ' || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\'))
            {
                return Err("a name with a character Windows keeps for streams, devices or wildcards");
            }
            if name.ends_with('.') || name.ends_with(' ') {
                return Err("a name Windows would shorten (a trailing dot or space)");
            }
            let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
            if DEVICES.iter().any(|d| d.eq_ignore_ascii_case(stem)) {
                return Err("a name Windows keeps for a device");
            }
        }
        Ok(())
    }

    /// A canonical folder as a `file:` URL's path spells it: on Windows `\\?\C:\a` becomes
    /// `C:\a`, and a folder that is not on a drive (`\\?\UNC\...`) has none.
    pub(crate) fn plain_root(canonical: &Path) -> Option<PathBuf> {
        let mut components = canonical.components();
        let Some(Component::Prefix(prefix)) = components.clone().next() else {
            return (!cfg!(windows)).then(|| canonical.to_path_buf());
        };
        components.next();
        let mut plain = match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => PathBuf::from(format!("{}:\\", letter as char)),
            _ => return None,
        };
        for component in components {
            match component {
                Component::RootDir => {}
                Component::Normal(name) => plain.push(name),
                _ => return None,
            }
        }
        Some(plain)
    }

    /// Whether `path` starts with every component of `root`, compared as text: on Windows
    /// without ASCII case (its drives' names do not keep case), elsewhere exactly. The check
    /// after the disk is resolved compares exactly.
    pub(crate) fn starts_with_text(path: &Path, root: &Path) -> bool {
        let mut path = path.components();
        root.components().all(|r| {
            path.next().is_some_and(|p| match (r, p) {
                (Component::Prefix(a), Component::Prefix(b)) => match (a.kind(), b.kind()) {
                    (Prefix::Disk(x), Prefix::Disk(y)) => x.eq_ignore_ascii_case(&y),
                    _ => false,
                },
                (Component::Normal(a), Component::Normal(b)) if cfg!(windows) => {
                    a == b
                        || a.to_str()
                            .zip(b.to_str())
                            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                }
                (a, b) => a == b,
            })
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ResourceResolver for LocalFileProvider {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
        self.fetch_with_limit(request, self.max_bytes)
    }

    fn fetch_with_limit(&self, request: &ResourceRequest, limit: u64) -> Result<Resource, ResourceError> {
        self.fetch_with_opener(request, limit, folder::open_component)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl LocalFileProvider {
    fn fetch_with_opener(
        &self,
        request: &ResourceRequest,
        limit: u64,
        open: impl FnMut(&std::fs::File, &std::ffi::OsStr, bool) -> std::io::Result<folder::Opened>,
    ) -> Result<Resource, ResourceError> {
        let limit = limit.min(self.max_bytes);
        let url = &request.url;
        if url.scheme() != "file" {
            return Err(ResourceError::Unsupported { url: url.clone() });
        }
        let unavailable = |reason: String| ResourceError::Unavailable {
            url: url.clone(),
            reason,
        };
        // the URL and the path's text first: nothing outside the folder is touched
        let path = self.path_for(url).map_err(|reason| ResourceError::Denied {
            url: url.clone(),
            reason,
        })?;
        let file = self.open_file(&path, open).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ResourceError::NotFound { url: url.clone() },
            std::io::ErrorKind::PermissionDenied => ResourceError::Denied {
                url: url.clone(),
                reason: e.to_string(),
            },
            _ => unavailable(e.to_string()),
        })?;
        let metadata = file.metadata().map_err(|e| unavailable(e.to_string()))?;
        if !metadata.is_file() {
            return Err(ResourceError::NotFound { url: url.clone() });
        }
        if metadata.len() > limit {
            return Err(ResourceError::TooLarge {
                url: url.clone(),
                limit,
                bytes_read: 0,
            });
        }
        // the file may have grown since its size was read
        #[cfg(test)]
        AFTER_SIZE_CHECK.with(|hook| {
            if let Some(hook) = hook.borrow_mut().as_mut() {
                hook(&path)
            }
        });
        let bytes = read_at_most(file, limit)
            .map_err(|e| unavailable(e.to_string()))?
            .ok_or_else(|| ResourceError::TooLarge {
                url: url.clone(),
                limit,
                bytes_read: limit + 1,
            })?;
        let media_type = path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(media_type_for_extension)
            .map(str::to_string);
        Ok(Resource {
            url: url.clone(),
            media_type,
            bytes,
        })
    }
}

/// The tests' hook: called by [`LocalFileProvider`]'s fetch after the file's size was checked,
/// before it is read, so a test can grow the file in between.
#[cfg(all(test, not(target_arch = "wasm32")))]
type AfterSizeCheck = Box<dyn FnMut(&std::path::Path)>;

#[cfg(all(test, not(target_arch = "wasm32")))]
thread_local! {
    static AFTER_SIZE_CHECK: std::cell::RefCell<Option<AfterSizeCheck>> = std::cell::RefCell::new(None);
}

/// Reads at most `max` bytes: `None` when there are more.
#[cfg(not(target_arch = "wasm32"))]
fn read_at_most(reader: impl std::io::Read, max: u64) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let bound = max.saturating_add(1);
    let mut reader = reader.take(bound);
    let mut chunk = [0; 8192];
    loop {
        let count = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => count,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let needed = bytes.len() + count;
        if needed > bytes.capacity() {
            let ceiling = usize::try_from(bound).unwrap_or(usize::MAX);
            let capacity = bytes.capacity().saturating_mul(2).max(needed).min(ceiling);
            bytes.reserve_exact(capacity - bytes.len());
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    Ok((bytes.len() as u64 <= max).then_some(bytes))
}

/// The media type usually meant by a file extension (ASCII case-insensitive).
pub fn media_type_for_extension(extension: &str) -> Option<&'static str> {
    Some(match extension.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html",
        "xhtml" | "xht" => "application/xhtml+xml",
        "css" => "text/css",
        "txt" => "text/plain",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => return None,
    })
}

/// Decodes a `data:` URL (RFC 2397, as the Fetch standard reads it): its media type
/// (`text/plain;charset=US-ASCII` when none is given) and its bytes, percent-decoded or
/// base64.
pub fn decode_data_url(url: &Url) -> Result<Resource, ResourceError> {
    decode_data_url_limited(url, MAX_FILE_BYTES)
}

/// Decodes at most the smaller of the remaining load budget and the per-file limit.
pub fn decode_data_url_limited(url: &Url, limit: u64) -> Result<Resource, ResourceError> {
    let unavailable = |reason: &str| ResourceError::Unavailable {
        url: url.clone(),
        reason: reason.to_string(),
    };
    let rest = url
        .as_str()
        .strip_prefix("data:")
        .ok_or_else(|| unavailable("not a data: URL"))?;
    let rest = rest.split('#').next().unwrap_or(rest);
    let (header, body) = rest
        .split_once(',')
        .ok_or_else(|| unavailable("a data: URL needs a comma"))?;
    // The media type is URL metadata, separate from the payload budget. Bound it by
    // the maximum input file size even when this decoder is called outside a load.
    if header.len() as u64 > MAX_FILE_BYTES {
        return Err(ResourceError::TooLarge {
            url: url.clone(),
            limit: MAX_FILE_BYTES,
            bytes_read: 0,
        });
    }
    let header = if header.contains('%') {
        std::borrow::Cow::Owned(percent_bytes(header).collect::<Vec<_>>())
    } else {
        std::borrow::Cow::Borrowed(header.as_bytes())
    };
    let header = String::from_utf8_lossy(&header);
    let header = header.trim();
    let (media_type, base64) = match header
        .strip_suffix(";base64")
        .or_else(|| header.strip_suffix(";BASE64"))
    {
        Some(media_type) => (media_type.trim(), true),
        None => (header, false),
    };
    let limit = limit.min(MAX_FILE_BYTES) as usize;
    let mut bytes = Vec::new();
    let mut emit = |byte| {
        if bytes.len() == limit {
            return Err(ResourceError::TooLarge {
                url: url.clone(),
                limit: limit as u64,
                bytes_read: limit as u64 + 1,
            });
        }
        if bytes.len() == bytes.capacity() {
            bytes.reserve_exact(bytes.len().max(8).min(limit - bytes.len()));
            #[cfg(test)]
            DECODED_CAPACITY.set(bytes.capacity());
        }
        bytes.push(byte);
        Ok(())
    };
    let decoded = percent_bytes(body);
    #[cfg(test)]
    let decoded = decoded.inspect(|_| BODY_BYTES_READ.set(BODY_BYTES_READ.get() + 1));
    if base64 {
        let mut buffer = 0u16;
        let mut bits = 0;
        let mut padding = 0usize;
        let mut length = 0usize;
        for c in decoded.filter(|c| !c.is_ascii_whitespace()) {
            length += 1;
            if c == b'=' {
                padding += 1;
                if padding > 2 {
                    return Err(unavailable("bad base64 in a data: URL"));
                }
                continue;
            }
            let value = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err(unavailable("bad base64 in a data: URL")),
            };
            if padding != 0 {
                return Err(unavailable("bad base64 in a data: URL"));
            }
            buffer = (buffer << 6) | u16::from(value);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                emit((buffer >> bits) as u8)?;
            }
        }
        if bits == 6 || (padding != 0 && !length.is_multiple_of(4)) {
            return Err(unavailable("bad base64 in a data: URL"));
        }
    } else {
        for byte in decoded {
            emit(byte)?;
        }
    }
    Ok(Resource {
        url: url.clone(),
        media_type: Some(
            if media_type.is_empty() {
                "text/plain;charset=US-ASCII"
            } else {
                media_type
            }
            .to_owned(),
        ),
        bytes,
    })
}

#[cfg(test)]
thread_local! {
    static BODY_BYTES_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static DECODED_CAPACITY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn percent_bytes(text: &str) -> impl Iterator<Item = u8> + '_ {
    let mut bytes = text.as_bytes().iter().copied();
    std::iter::from_fn(move || {
        let c = bytes.next()?;
        if c == b'%' {
            let mut next = bytes.clone();
            if let (Some(a), Some(b)) = (next.next(), next.next())
                && let Some(high) = (a as char).to_digit(16)
                && let Some(low) = (b as char).to_digit(16)
            {
                bytes = next;
                return Some((high * 16 + low) as u8);
            }
        }
        Some(c)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(url: &str) -> ResourceRequest {
        ResourceRequest::new(Url::parse(url).unwrap(), Destination::Style)
    }

    /// A resolver that records what reaches it: what the policy let through.
    #[derive(Default)]
    struct Recording(std::cell::RefCell<Vec<String>>);

    impl ResourceResolver for Recording {
        fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
            self.0.borrow_mut().push(request.url.to_string());
            Err(ResourceError::NotFound {
                url: request.url.clone(),
            })
        }
    }

    #[test]
    fn the_network_is_denied_by_default() {
        let recording = Recording::default();
        let resolver = PolicyResolver::local_only(&recording);
        for url in [
            "https://example.com/a.css",
            "http://localhost/a.css",
            "ftp://x/y",
            "ws://x/",
        ] {
            assert!(
                matches!(resolver.fetch(&request(url)), Err(ResourceError::Denied { .. })),
                "{url}"
            );
        }
        assert!(recording.0.borrow().is_empty());
    }

    /// Every `file:` URL with a host names another machine or a device (on Windows an SMB or
    /// WebDAV share, which is offered the user's credentials, or a named pipe): the policy
    /// denies it before any provider is asked.
    #[test]
    fn file_urls_with_a_host_are_denied_before_any_provider() {
        let recording = Recording::default();
        let resolver = PolicyResolver::local_only(&recording);
        let page = Url::parse("file:///C:/site/index.html").unwrap();
        let cases = [
            // a file: page's scheme-relative reference
            (
                "scheme-relative share",
                page.join("//attacker.invalid/share/x.png").unwrap(),
            ),
            ("a share", Url::parse("file://attacker.invalid/share/x.png").unwrap()),
            ("a named pipe", Url::parse("file://./pipe/liminal-net").unwrap()),
            (
                "an administrative share",
                Url::parse("file://127.0.0.1/c$/x.png").unwrap(),
            ),
            ("an IPv6 host", Url::parse("file://[::1]/c$/x.png").unwrap()),
        ];
        for (case, url) in cases {
            assert_eq!(url.scheme(), "file", "{case}");
            assert!(!is_local_file_url(&url), "{case}: {url}");
            let request = ResourceRequest::new(url.clone(), Destination::Image);
            assert!(
                matches!(resolver.fetch(&request), Err(ResourceError::Denied { .. })),
                "{case}: {url}"
            );
        }
        assert!(recording.0.borrow().is_empty(), "{:?}", recording.0.borrow());
        // this machine's files still go through: an empty host, or localhost (emptied)
        for url in [
            "file:///C:/site/a.css",
            "file://localhost/C:/site/a.css",
            "file:///site/a.css",
        ] {
            let url = Url::parse(url).unwrap();
            assert!(is_local_file_url(&url), "{url}");
            assert!(matches!(
                resolver.fetch(&ResourceRequest::new(url, Destination::Style)),
                Err(ResourceError::NotFound { .. })
            ));
        }
        assert_eq!(recording.0.borrow().len(), 3);
    }

    #[test]
    fn data_urls_decode() {
        let resolver = PolicyResolver::local_only(MemoryResolver::new());
        let css = resolver
            .fetch(&request("data:text/css,p%20%7B%20color:red%20%7D"))
            .unwrap();
        assert_eq!(css.media_type.as_deref(), Some("text/css"));
        assert_eq!(css.bytes, b"p { color:red }");
        let png = resolver.fetch(&request("data:image/png;base64,iVBORw0K")).unwrap();
        assert_eq!(png.bytes, b"\x89PNG\r\n");
        let plain = decode_data_url(&Url::parse("data:,hi").unwrap()).unwrap();
        assert_eq!(plain.media_type.as_deref(), Some("text/plain;charset=US-ASCII"));
        assert!(decode_data_url(&Url::parse("data:;base64,a").unwrap()).is_err());
    }

    #[test]
    fn forgiving_base64_rejects_excess_padding() {
        for body in ["====", "YWJj====", "YQ======", "Y=Q=", "YQ="] {
            let url = Url::parse(&format!("data:;base64,{body}")).unwrap();
            assert!(decode_data_url(&url).is_err(), "{body}");
        }
        for body in ["YQ", "YQ==", "YQ%3D%20%3D"] {
            let url = Url::parse(&format!("data:;base64,{body}")).unwrap();
            assert_eq!(decode_data_url(&url).unwrap().bytes, b"a");
        }
    }

    #[test]
    fn inline_byte_limit_bounds_percent_decoding() {
        check_inline_limit("%61%62%63", "%61%62%63%64", &"%61".repeat(4096));
    }

    #[test]
    fn inline_byte_limit_bounds_base64_decoding() {
        check_inline_limit(
            ";base64,YW%4A%6A",
            ";base64,YWJjZA==",
            &format!(";base64,{}", "YWJj".repeat(4096)),
        );
    }

    fn check_inline_limit(exact: &str, over: &str, long: &str) {
        for (body, fits) in [(exact, true), (over, false), (long, false)] {
            let separator = if body.starts_with(';') { "" } else { "," };
            let url = Url::parse(&format!("data:{separator}{body}")).unwrap();
            DECODED_CAPACITY.set(0);
            BODY_BYTES_READ.set(0);
            let result = decode_data_url_limited(&url, 3);
            if fits {
                assert_eq!(result.unwrap().bytes, b"abc");
            } else {
                assert!(matches!(result, Err(ResourceError::TooLarge { limit: 3, .. })));
            }
            assert_eq!(DECODED_CAPACITY.get(), 3, "decoder output capacity");
            let expected_read = match (body.starts_with(';'), fits) {
                (false, true) => 3,
                (false, false) | (true, true) => 4,
                (true, false) => 6,
            };
            assert_eq!(BODY_BYTES_READ.get(), expected_read, "percent-decoded bytes consumed");
        }
    }

    #[test]
    fn memory_holds_what_it_is_given() {
        let mut memory = MemoryResolver::new();
        let url = Url::parse("file:///app/style.css").unwrap();
        memory.insert(&url, Some("text/css"), "p {}");
        let resolver = PolicyResolver::local_only(&memory);
        assert_eq!(
            resolver.fetch(&request("file:///app/style.css#x")).unwrap().bytes,
            b"p {}"
        );
        assert!(matches!(
            resolver.fetch(&request("file:///app/other.css")),
            Err(ResourceError::NotFound { .. })
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fetch_file(files: &LocalFileProvider, url: &Url) -> Result<Resource, ResourceError> {
        files.fetch(&ResourceRequest::new(url.clone(), Destination::Other))
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn files_are_read_inside_the_root_only() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = LocalFileProvider::new(root).unwrap();
        let inside = Url::from_file_path(root.join("Cargo.toml")).unwrap();
        let resource = fetch_file(&files, &inside).unwrap();
        assert!(String::from_utf8_lossy(&resource.bytes).contains("lhtml-resource"));
        assert_eq!(
            files.fetch_relative("Cargo.toml", Destination::Other).unwrap(),
            resource
        );
        for reference in [
            inside.as_str(),
            "/Cargo.toml",
            "src/../Cargo.toml",
            "..%2fCargo.toml",
            r"C:\site\x",
            r"\\server\share\x",
        ] {
            assert!(
                matches!(
                    files.fetch_relative(reference, Destination::Other),
                    Err(ResourceError::Denied { .. })
                ),
                "{reference}"
            );
        }
        let missing = Url::from_file_path(root.join("nothing-here.css")).unwrap();
        assert!(matches!(
            fetch_file(&files, &missing),
            Err(ResourceError::NotFound { .. })
        ));
        let small = LocalFileProvider::new(root).unwrap().with_max_bytes(1);
        assert!(matches!(
            fetch_file(&small, &inside),
            Err(ResourceError::TooLarge { .. })
        ));
        assert_eq!(media_type_for_extension("PNG"), Some("image/png"));
    }

    #[test]
    fn local_references_are_checked_before_normalization_on_every_host() {
        let base = Url::parse("file:///site/index.html").unwrap();
        for value in [
            "dir/../x",
            "%2e%2e/x",
            "a%2f..%2fx",
            "/site/x",
            r"C:\site\x",
            "C:/site/x",
            r"\\.\pipe\x",
            r"..\x",
            "file:///site/x",
            "%2fsite/x",
        ] {
            assert!(resolve_reference(&base, value).is_err(), "{value}");
        }
        assert_eq!(
            resolve_reference(&base, "assets/a.png").unwrap().path(),
            "/site/assets/a.png"
        );
    }

    /// Symbolic links, out and in, absolute and relative (Windows needs the symlink privilege
    /// or developer mode for them: without it the test says it skipped, and fails under CI).
    #[cfg(any(windows, unix))]
    #[test]
    fn symbolic_links_out_are_refused_and_in_root_ones_followed() {
        use std::path::Path;
        type Link = fn(&Path, &Path) -> std::io::Result<()>;
        let scratch = Scratch::new("symlink");
        let (root, outside) = scratch.root_and_outside();
        std::fs::create_dir(root.join("real")).unwrap();
        std::fs::write(root.join("real").join("a.css"), "inside").unwrap();
        #[cfg(windows)]
        let (dir_link, file_link): (Link, Link) = (
            |t, l| std::os::windows::fs::symlink_dir(t, l),
            |t, l| std::os::windows::fs::symlink_file(t, l),
        );
        #[cfg(unix)]
        let (dir_link, file_link): (Link, Link) = (
            |t, l| std::os::unix::fs::symlink(t, l),
            |t, l| std::os::unix::fs::symlink(t, l),
        );
        if let Err(e) = dir_link(&outside, &root.join("out")) {
            if cfg!(windows) && e.raw_os_error() == Some(1314) && std::env::var_os("CI").is_none() {
                eprintln!("skipped: no symlink privilege on this account");
                return;
            }
            panic!("{e}");
        }
        dir_link(Path::new("real"), &root.join("in")).unwrap();
        file_link(
            &Path::new("..").join("real").join("a.css"),
            &root.join("real").join("up.css"),
        )
        .unwrap();
        file_link(&root.join("real").join("a.css"), &root.join("abs.css")).unwrap();
        file_link(
            &Path::new("..").join("outside").join("secret.txt"),
            &root.join("rel-out.css"),
        )
        .unwrap();
        file_link(&outside.join("missing.css"), &root.join("gone.css")).unwrap();
        let files = LocalFileProvider::new(&root).unwrap();
        let plain = scratch.plain_root();
        for refused in ["out/secret.txt", "rel-out.css", "gone.css"] {
            assert!(
                matches!(
                    fetch_file(&files, &file_url(&plain, refused)),
                    Err(ResourceError::Denied { .. })
                ),
                "{refused}"
            );
        }
        for allowed in ["in/a.css", "real/up.css", "abs.css"] {
            assert_eq!(
                fetch_file(&files, &file_url(&plain, allowed)).map(|r| r.bytes),
                Ok(b"inside".to_vec()),
                "{allowed}"
            );
        }
    }

    /// A scratch folder of the temp folder for one test: a new name each time, so a run that
    /// crashed leaves nothing in the next one's way; removed when dropped.
    #[cfg(not(target_arch = "wasm32"))]
    struct Scratch(std::path::PathBuf);

    #[cfg(not(target_arch = "wasm32"))]
    impl Scratch {
        fn new(name: &str) -> Scratch {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            // The temp folder as the file system names it: a short (8.3) name such as
            // `C:\Users\RUNNER~1` (GitHub's Windows runners) is another spelling of the same
            // folder, and the provider compares paths by their text, so it would refuse the
            // test's own files as outside the folder.
            let temp = std::env::temp_dir().canonicalize().unwrap();
            let temp = local_paths::plain_root(&temp).unwrap();
            let dir = temp.join(format!(
                "lhtml-{name}-{}-{nanos}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&dir).unwrap();
            Scratch(dir)
        }

        /// `root`, the provider's folder, and `outside` beside it with `secret.txt` in it.
        fn root_and_outside(&self) -> (std::path::PathBuf, std::path::PathBuf) {
            let (root, outside) = (self.0.join("root"), self.0.join("outside"));
            std::fs::create_dir(&root).unwrap();
            std::fs::create_dir(&outside).unwrap();
            std::fs::write(outside.join("secret.txt"), "OUTSIDE").unwrap();
            (root, outside)
        }

        /// The root as a `file:` URL spells it.
        fn plain_root(&self) -> std::path::PathBuf {
            local_paths::plain_root(&self.0.join("root").canonicalize().unwrap()).unwrap()
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl Drop for Scratch {
        fn drop(&mut self) {
            // links are removed, never followed
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn file_url(root: &std::path::Path, relative: &str) -> Url {
        Url::from_file_path(relative.split('/').fold(root.to_path_buf(), |p, n| p.join(n))).unwrap()
    }

    /// Sets the walk's hook for this thread until dropped.
    #[cfg(windows)]
    struct Hook;

    #[cfg(windows)]
    impl Hook {
        fn set(hook: impl FnMut(&[std::ffi::OsString]) + 'static) -> Hook {
            folder::AFTER_COMPONENT.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
            Hook
        }
    }

    #[cfg(windows)]
    impl Drop for Hook {
        fn drop(&mut self) {
            folder::AFTER_COMPONENT.with(|h| *h.borrow_mut() = None);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scratch_folders_never_collide() {
        let (a, b) = (Scratch::new("same"), Scratch::new("same"));
        assert_ne!(a.0, b.0);
        assert!(a.0.is_dir() && b.0.is_dir());
    }

    /// B1, the rename swap: the folder `a` is renamed away and a junction out put in its place
    /// after `a` was opened and checked, before `secret.txt` is opened. A walk that opens the
    /// next name by its full path goes through the junction (0.2.0's first build did, within
    /// a second of racing); this one opens it below `a`'s handle, the real folder.
    #[cfg(windows)]
    #[test]
    fn a_folder_swapped_for_a_junction_mid_walk_is_not_followed() {
        let scratch = Scratch::new("swap");
        let (root, outside) = scratch.root_and_outside();
        std::fs::create_dir(root.join("a")).unwrap();
        std::fs::write(root.join("a").join("secret.txt"), "inside").unwrap();
        let files = LocalFileProvider::new(&root).unwrap();
        let swapped = std::rc::Rc::new(std::cell::Cell::new(false));
        let hook = {
            let (root, swapped) = (root.clone(), swapped.clone());
            Hook::set(move |walked| {
                if walked.len() == 1 && !swapped.get() {
                    std::fs::rename(root.join("a"), root.join("a-real")).unwrap();
                    folder::nt::junction(&root.join("a"), &outside).unwrap();
                    swapped.set(true);
                }
            })
        };
        let got = fetch_file(&files, &file_url(&scratch.plain_root(), "a/secret.txt"));
        drop(hook);
        assert!(swapped.get());
        assert_eq!(got.map(|r| r.bytes), Ok(b"inside".to_vec()));
        // the junction itself, met at the start of a walk, is refused
        assert!(matches!(
            fetch_file(&files, &file_url(&scratch.plain_root(), "a/secret.txt")),
            Err(ResourceError::Denied { .. })
        ));
    }

    /// B1, the in-place conversion: the empty folder `a`, already opened and checked, is turned
    /// into a junction out through a handle with FILE_WRITE_ATTRIBUTES only, which no sharing
    /// refuses. Only an open below `a`'s handle keeps the walk inside.
    #[cfg(windows)]
    #[test]
    fn a_folder_turned_into_a_junction_mid_walk_is_not_followed() {
        let scratch = Scratch::new("convert");
        let (root, outside) = scratch.root_and_outside();
        std::fs::create_dir(root.join("a")).unwrap();
        let files = LocalFileProvider::new(&root).unwrap();
        let converted = std::rc::Rc::new(std::cell::Cell::new(false));
        let hook = {
            let (root, converted) = (root.clone(), converted.clone());
            Hook::set(move |walked| {
                if walked.len() == 1 && !converted.get() {
                    folder::nt::set_junction(&root.join("a"), &outside).unwrap();
                    converted.set(true);
                }
            })
        };
        let got = fetch_file(&files, &file_url(&scratch.plain_root(), "a/secret.txt"));
        drop(hook);
        assert!(converted.get());
        // the system will not resolve a link below a handle: refused
        assert!(matches!(got, Err(ResourceError::Denied { .. })), "{got:?}");
    }

    /// Junctions need no privilege, so these run on every Windows machine: one out is refused
    /// whether its target exists or not (a page cannot probe), one inside is followed, a chain
    /// longer than 32 links is refused.
    #[cfg(windows)]
    #[test]
    fn junctions_out_are_refused_and_in_root_ones_followed() {
        let scratch = Scratch::new("junctions");
        let (root, outside) = scratch.root_and_outside();
        std::fs::create_dir(root.join("real")).unwrap();
        std::fs::write(root.join("real").join("a.css"), "inside").unwrap();
        let canonical = root.canonicalize().unwrap();
        let real = canonical.join("real");
        folder::nt::junction(&root.join("out"), &outside).unwrap();
        folder::nt::junction(&root.join("nowhere"), &outside.join("missing")).unwrap();
        folder::nt::junction(&root.join("in"), &real).unwrap();
        // j0 -> j1 -> ... -> j33 -> real
        let last = folder::MAX_LINKS + 1;
        for i in (0..=last).rev() {
            let next = if i == last {
                real.clone()
            } else {
                canonical.join(format!("j{}", i + 1))
            };
            folder::nt::junction(&root.join(format!("j{i}")), &next).unwrap();
        }
        let files = LocalFileProvider::new(&root).unwrap();
        let plain = scratch.plain_root();
        // j0 is 34 links from the file, j1 33
        for refused in ["out/secret.txt", "nowhere/secret.txt", "j0/a.css", "j1/a.css"] {
            match fetch_file(&files, &file_url(&plain, refused)) {
                Err(ResourceError::Denied { .. }) => {}
                other => panic!("{refused}: {other:?}"),
            }
        }
        for allowed in ["in/a.css", "j2/a.css", "j33/a.css"] {
            assert_eq!(
                fetch_file(&files, &file_url(&plain, allowed)).map(|r| r.bytes),
                Ok(b"inside".to_vec()),
                "{allowed}"
            );
        }
    }

    /// A link's target is resolved as text inside the folder: `..` from the link's folder
    /// (refused on Windows before, m1), never above the folder, no other machine or drive.
    #[cfg(any(windows, unix))]
    #[test]
    fn link_targets_resolve_as_text_inside_the_folder() {
        use std::ffi::OsString;
        use std::path::Path;
        let root = Path::new(if cfg!(windows) { r"C:\site" } else { "/site" });
        let folder = [OsString::from("a"), OsString::from("b")];
        let names = |target: &str| {
            folder::resolve_link(root, &folder, Path::new(target))
                .map(|n| n.iter().map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>())
                .map_err(|e| e.kind())
        };
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            names(&format!("..{sep}c{sep}x.css")),
            Ok(vec!["a".into(), "c".into(), "x.css".into()])
        );
        assert_eq!(names(&format!(".{sep}..{sep}..{sep}x.css")), Ok(vec!["x.css".into()]));
        assert_eq!(names("x.css"), Ok(vec!["a".into(), "b".into(), "x.css".into()]));
        let inside = root.join("d").join("x.css");
        assert_eq!(names(inside.to_str().unwrap()), Ok(vec!["d".into(), "x.css".into()]));
        let mut refused = vec![format!("..{sep}..{sep}..{sep}x.css")];
        if cfg!(windows) {
            refused.extend(
                [
                    r"C:\other\x.css",
                    r"\x.css",
                    r"C:x.css",
                    r"\\host\share\x",
                    "CON",
                    "x:y",
                ]
                .map(String::from),
            );
        } else {
            refused.extend(["/other/x.css", "/site/../etc/x"].map(String::from));
        }
        for target in refused {
            assert_eq!(names(&target), Err(std::io::ErrorKind::PermissionDenied), "{target}");
        }
    }

    /// m2: no backup intent on any open (an elevated host holding the backup privilege would
    /// read past a file's ACL with it).
    #[cfg(windows)]
    #[test]
    fn no_open_asks_for_backup_intent() {
        for folder in [true, false] {
            assert_eq!(folder::nt::options(folder) & 0x4000, 0);
            assert_eq!(folder::nt::options(folder) & 0x0020_0000, 0x0020_0000);
        }
        assert_eq!(folder::nt::access(false) & 0x01, 0x01);
        assert_eq!(folder::nt::access(true) & 0x01, 0);
    }

    /// m5: a folder whose name is not Unicode has no `file:` URL: refused, not a panic.
    #[cfg(windows)]
    #[test]
    fn a_folder_named_without_unicode_is_refused_not_a_panic() {
        use std::os::windows::ffi::OsStringExt;
        let scratch = Scratch::new("surrogate");
        let root = scratch.0.join(std::ffi::OsString::from_wide(&[0xD800, b'x' as u16]));
        std::fs::create_dir(&root).unwrap();
        let files = LocalFileProvider::new(&root).unwrap();
        assert!(matches!(
            files.fetch_relative("a.css", Destination::Other),
            Err(ResourceError::Denied { .. })
        ));
    }

    /// m3: a FIFO inside the folder is never opened (an open for reading would release a
    /// writer waiting on it).
    #[cfg(target_os = "linux")]
    #[test]
    fn a_fifo_inside_the_folder_is_not_opened() {
        use std::os::unix::fs::OpenOptionsExt;
        let scratch = Scratch::new("fifo");
        let (root, _) = scratch.root_and_outside();
        let fifo = root.join("pipe.css");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            0,
        )
        .unwrap();
        let writer = {
            let fifo = fifo.clone();
            std::thread::spawn(move || std::fs::File::options().write(true).open(&fifo).is_ok())
        };
        std::thread::sleep(std::time::Duration::from_millis(200));
        let files = LocalFileProvider::new(&root).unwrap();
        assert!(matches!(
            files.fetch_relative("pipe.css", Destination::Other),
            Err(ResourceError::NotFound { .. })
        ));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let released = writer.is_finished();
        // release the writer
        let _reader = std::fs::File::options()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
            .open(&fifo)
            .unwrap();
        assert!(writer.join().unwrap());
        assert!(!released, "the fetch opened the FIFO");
    }

    /// The size limit: `with_max_bytes` lowers it and cannot raise it; the read stops past it
    /// even when the file grew after its size was read.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_size_limit_cannot_be_raised_and_holds_while_reading() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = LocalFileProvider::new(root).unwrap();
        assert_eq!(files.max_bytes(), MAX_FILE_BYTES);
        assert_eq!(files.clone().with_max_bytes(u64::MAX).max_bytes(), MAX_FILE_BYTES);
        assert_eq!(files.with_max_bytes(10).max_bytes(), 10);
        assert_eq!(
            read_at_most(&b"0123456789"[..], 10).unwrap(),
            Some(b"0123456789".to_vec())
        );
        assert_eq!(read_at_most(&b"0123456789x"[..], 10).unwrap(), None);
        let data = vec![0; 8193];
        let result = read_at_most(data.as_slice(), 8193).unwrap().unwrap();
        assert!(result.capacity() <= 8194);
        assert_eq!(result, data);
    }

    /// T32 verification V3: a file that grows after its size was checked is refused. The file
    /// grows by twenty bytes after fetch checked its size and before it reads.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_file_that_grows_after_its_size_was_checked_is_too_large() {
        let scratch = Scratch::new("grow");
        let (root, _) = scratch.root_and_outside();
        std::fs::write(root.join("grow.css"), "p{x:1}").unwrap();
        let files = LocalFileProvider::new(&root).unwrap().with_max_bytes(10);
        let url = file_url(&root, "grow.css");
        assert_eq!(fetch_file(&files, &url).unwrap().bytes, b"p{x:1}");
        AFTER_SIZE_CHECK.with(|h| {
            let opened_path = root.join("grow.css");
            *h.borrow_mut() = Some(Box::new(move |_| {
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new().append(true).open(&opened_path).unwrap();
                file.write_all(b"q{y:2}q{y:2}q{y:2}xx").unwrap();
            }))
        });
        // The fake opener gives fetch one handle. The hook above changes its size between
        // metadata and read. A second path-based open would read a different (absent) name.
        let request = ResourceRequest::new(file_url(&root, "alias.css"), Destination::Style);
        let grown = files.fetch_with_opener(&request, 10, |parent, name, last| {
            assert_eq!(name, "alias.css");
            folder::open_component(parent, "grow.css".as_ref(), last)
        });
        AFTER_SIZE_CHECK.with(|h| *h.borrow_mut() = None);
        assert!(
            matches!(
                grown,
                Err(ResourceError::TooLarge {
                    limit: 10,
                    bytes_read: 11,
                    ..
                })
            ),
            "{grown:?}"
        );
        // it did grow: the next fetch refuses it by its size
        assert_eq!(std::fs::metadata(root.join("grow.css")).unwrap().len(), 26);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fake_open_substituting_an_external_link_is_refused() {
        let scratch = Scratch::new("substituted");
        let (root, outside) = scratch.root_and_outside();
        let files = LocalFileProvider::new(&root).unwrap();
        let request = ResourceRequest::new(file_url(&root, "file.css"), Destination::Style);
        let mut opens = 0;
        let result = files.fetch_with_opener(&request, 10, |_, name, _| {
            opens += 1;
            assert_eq!(name, "file.css", "attempted to open the external target");
            Ok(folder::Opened::Link(outside.join("secret.txt")))
        });
        assert!(matches!(result, Err(ResourceError::Denied { .. })));
        assert_eq!(opens, 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn file_reads_honor_the_remaining_reply_limit() {
        let scratch = Scratch::new("reply-limit");
        let (root, _) = scratch.root_and_outside();
        std::fs::write(root.join("test.css"), b"1234").unwrap();
        let request = ResourceRequest::new(file_url(&root, "test.css"), Destination::Style);
        let files = LocalFileProvider::new(root).unwrap();
        assert_eq!(files.fetch_with_limit(&request, 4).unwrap().bytes, b"1234");
        assert!(matches!(
            files.fetch_with_limit(&request, 3),
            Err(ResourceError::TooLarge {
                limit: 3,
                bytes_read: 0,
                ..
            })
        ));
    }

    /// The read stops at the limit. An endless reader never reports the end, so a read of the
    /// whole stream would not return; `max + 1` bytes is the most this asks for.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_endless_reader_stops_at_the_limit() {
        struct Endless {
            given: u64,
        }
        impl std::io::Read for Endless {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                assert!(!buf.is_empty());
                self.given += buf.len() as u64;
                assert!(self.given <= 9, "read {} bytes, past the limit", self.given);
                buf.fill(b'x');
                Ok(buf.len())
            }
        }
        let mut reader = Endless { given: 0 };
        assert_eq!(read_at_most(&mut reader, 8).unwrap(), None);
        assert_eq!(reader.given, 9);
    }

    /// Outside the folder is denied by the path's text, before the disk is asked: a file that
    /// exists out there and one that does not get the same answer.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn outside_the_root_is_denied_whether_it_exists_or_not() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = LocalFileProvider::new(root).unwrap();
        let workspace = root.parent().unwrap().parent().unwrap();
        let exists = Url::from_file_path(workspace.join("Cargo.toml")).unwrap();
        let missing = Url::from_file_path(workspace.join("nothing-here.css")).unwrap();
        let dotted = Url::from_file_path(root.join("..").join("..").join("Cargo.toml")).unwrap();
        // an encoded separator that would bring a `..` back once the segment is decoded
        let separator = if cfg!(windows) { "%5C" } else { "%2F" };
        let encoded = Url::parse(&format!(
            "{}/a{separator}..{separator}..{separator}..{separator}Cargo.toml",
            Url::from_file_path(root).unwrap()
        ))
        .unwrap();
        for url in [&exists, &missing, &dotted, &encoded] {
            match fetch_file(&files, url) {
                Err(ResourceError::Denied { reason, .. }) => assert!(!reason.is_empty()),
                other => panic!("{url}: {other:?}"),
            }
        }
        // and a host is denied by the provider too, whatever policy is in front
        let share = Url::parse("file://attacker.invalid/share/x.png").unwrap();
        assert!(matches!(fetch_file(&files, &share), Err(ResourceError::Denied { .. })));
        assert!(files.path_for(&share).is_err());
    }

    /// CI's fixture, a junction made by PowerShell (tests never start a process). The same
    /// case runs everywhere in `junctions_out_are_refused_and_in_root_ones_followed`.
    #[cfg(windows)]
    #[test]
    fn junction_out_of_the_folder_is_refused() {
        let Some(root) = std::env::var_os("LHTML_JUNCTION_ROOT") else {
            if std::env::var_os("CI").is_some() {
                panic!("CI must set LHTML_JUNCTION_ROOT");
            }
            eprintln!("skipped: LHTML_JUNCTION_ROOT is not set (CI sets it)");
            return;
        };
        let root = std::path::PathBuf::from(root);
        let files = LocalFileProvider::new(&root).unwrap();
        let target = root.join("linked").join("Cargo.toml");
        assert!(target.is_file());
        assert!(matches!(
            fetch_file(&files, &Url::from_file_path(target).unwrap()),
            Err(ResourceError::Denied { .. })
        ));
    }

    /// The path checks, one case each, on the text alone.
    #[cfg(windows)]
    #[test]
    fn windows_paths_are_checked_by_their_text() {
        use std::path::Path;
        let refused = [
            ("a share", r"\\attacker.invalid\share\x.png"),
            ("a named pipe", r"\\.\pipe\liminal-net"),
            ("an administrative share", r"\\127.0.0.1\c$\x.png"),
            ("a verbatim path", r"\\?\C:\site\x.png"),
            ("a verbatim share", r"\\?\UNC\attacker.invalid\share\x.png"),
            ("a device path", r"\\.\C:\site\x.png"),
            ("a device name", r"C:\site\CON"),
            ("a device name with an extension", r"C:\site\nul.txt"),
            ("a serial port", r"C:\site\com1"),
            ("a stream", r"C:\site\x.png:secret"),
            ("a drive-relative path", r"C:site\x.png"),
            ("a parent segment", r"C:\site\..\x.png"),
            ("a trailing dot", r"C:\site\x.png."),
            ("a wildcard", r"C:\site\*.png"),
        ];
        for (case, path) in refused {
            assert!(check_local_path(Path::new(path)).is_err(), "{case}: {path}");
        }
        for path in [r"C:\site\x.png", r"c:\Site\a b\x.y.png", r"D:\console\x.png"] {
            assert_eq!(check_local_path(Path::new(path)), Ok(()), "{path}");
        }
        let root = Path::new(r"C:\Users\someone\site");
        assert!(local_paths::starts_with_text(
            Path::new(r"c:\users\SOMEONE\site\x.png"),
            root
        ));
        assert!(!local_paths::starts_with_text(
            Path::new(r"C:\Users\someone\site2\x.png"),
            root
        ));
        assert!(!local_paths::starts_with_text(
            Path::new(r"D:\Users\someone\site\x.png"),
            root
        ));
        assert!(!local_paths::starts_with_text(
            Path::new(r"\\host\share\site\x.png"),
            root
        ));
        assert_eq!(
            local_paths::plain_root(Path::new(r"\\?\C:\Users\someone\site")),
            Some(std::path::PathBuf::from(r"C:\Users\someone\site"))
        );
        assert_eq!(local_paths::plain_root(Path::new(r"\\?\UNC\host\share\site")), None);
        assert_eq!(local_paths::plain_root(Path::new(r"\\host\share\site")), None);
    }

    #[cfg(unix)]
    #[test]
    fn unix_paths_are_checked_by_their_text() {
        use std::path::Path;
        for (case, path) in [
            ("a relative path", "site/x.png"),
            ("a parent segment", "/site/../etc/passwd"),
        ] {
            assert!(check_local_path(Path::new(path)).is_err(), "{case}: {path}");
        }
        for path in ["/site/x.png", "/site/CON", "/site/a:b"] {
            assert_eq!(check_local_path(Path::new(path)), Ok(()), "{path}");
        }
        let root = Path::new("/home/someone/site");
        assert!(local_paths::starts_with_text(
            Path::new("/home/someone/site/x.png"),
            root
        ));
        assert!(!local_paths::starts_with_text(
            Path::new("/home/someone/Site/x.png"),
            root
        ));
        assert!(!local_paths::starts_with_text(
            Path::new("/home/someone/site2/x.png"),
            root
        ));
        // the URL conversion itself refuses a host here
        assert!(
            Url::parse("file://attacker.invalid/share/x.png")
                .unwrap()
                .to_file_path()
                .is_err()
        );
    }
}
