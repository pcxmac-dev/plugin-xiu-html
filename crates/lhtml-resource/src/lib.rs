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
//!   trait, allowed by a policy the embedder picks (Liminal Net or HTTP: an open decision,
//!   DESIGN.md).
//! - Parse, decode or cache what it fetches: the engine and `lhtml-image` do.
//! - Start processes or listen on ports.

#![forbid(unsafe_code)]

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
        let decoded = percent_decode(path);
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
            ResourceError::TooLarge { url, limit } => write!(f, "{url}: larger than {limit} bytes"),
            ResourceError::Unavailable { url, reason } => write!(f, "{url}: {reason}"),
        }
    }
}

impl std::error::Error for ResourceError {}

/// What fetches resources.
pub trait ResourceResolver {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError>;
}

impl<R: ResourceResolver + ?Sized> ResourceResolver for &R {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
        (**self).fetch(request)
    }
}

impl<R: ResourceResolver + ?Sized> ResourceResolver for Box<R> {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
        (**self).fetch(request)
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
        if let Decision::Deny(reason) = self.policy.decide(request) {
            return Err(ResourceError::Denied {
                url: request.url.clone(),
                reason,
            });
        }
        if request.url.scheme() == "data" {
            return decode_data_url(&request.url);
        }
        self.resolver.fetch(request)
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
/// Only then is the path resolved, links followed, and a link that leads out of the folder is
/// denied too. A path outside the folder is denied whether or not it exists, so a document
/// cannot learn which files exist elsewhere.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub struct LocalFileProvider {
    /// The folder as the file system names it (canonical, on Windows with `\\?\`): a file's
    /// own resolved path must start with it.
    root: std::path::PathBuf,
    /// The same folder as a `file:` URL's path spells it (on Windows a drive path, without
    /// the `\\?\`): a request's path must start with it before the disk is touched.
    root_text: std::path::PathBuf,
    #[cfg(unix)]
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
            #[cfg(unix)]
            directory: std::sync::Arc::new(std::fs::File::open(&root)?),
            root,
            root_text,
            max_bytes: Self::DEFAULT_MAX_BYTES,
        })
    }

    pub fn with_max_bytes(mut self, max_bytes: u64) -> LocalFileProvider {
        self.max_bytes = max_bytes.min(MAX_FILE_BYTES);
        self
    }

    /// The folder, as the file system names it.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// Open an authored path relative to the provider's root. The resolver trait takes
    /// already-resolved URLs. Use this entry point when the caller has a path string.
    pub fn fetch_relative(&self, reference: &str, destination: Destination) -> Result<Resource, ResourceError> {
        let base = Url::from_directory_path(&self.root_text).expect("provider root is absolute");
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

    fn plain_name(name: &OsStr) -> Result<(), &'static str> {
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
        let file = self.open_file(&path).map_err(|e| match e.kind() {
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
        if metadata.len() > self.max_bytes {
            return Err(ResourceError::TooLarge {
                url: url.clone(),
                limit: self.max_bytes,
            });
        }
        use std::io::Read;
        let mut bytes = Vec::new();
        file.take(self.max_bytes + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| unavailable(e.to_string()))?;
        if bytes.len() as u64 > self.max_bytes {
            return Err(ResourceError::TooLarge {
                url: url.clone(),
                limit: self.max_bytes,
            });
        }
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
    let header = percent_decode(header);
    let header = String::from_utf8_lossy(&header);
    let header = header.trim();
    let (media_type, base64) = match header
        .strip_suffix(";base64")
        .or_else(|| header.strip_suffix(";BASE64"))
    {
        Some(media_type) => (media_type.trim(), true),
        None => (header, false),
    };
    let media_type = if media_type.is_empty() {
        "text/plain;charset=US-ASCII".to_string()
    } else {
        media_type.to_string()
    };
    let bytes = percent_decode(body);
    let bytes = if base64 {
        base64_decode(&bytes).ok_or_else(|| unavailable("bad base64 in a data: URL"))?
    } else {
        bytes
    };
    Ok(Resource {
        url: url.clone(),
        media_type: Some(media_type),
        bytes,
    })
}

fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = bytes.get(i + 1..i + 3)
            && let Ok(hex) = std::str::from_utf8(hex)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// Forgiving base64 (the Infra standard's): ASCII white space ignored, padding optional.
fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let mut data: Vec<u8> = input.iter().copied().filter(|c| !c.is_ascii_whitespace()).collect();
    if data.len().is_multiple_of(4) {
        while data.last() == Some(&b'=') {
            data.pop();
        }
    }
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for c in data {
        buffer = (buffer << 6) | value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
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

    #[cfg(any(windows, unix))]
    #[test]
    fn a_directory_link_cannot_escape_the_root() {
        let root = std::env::temp_dir().join(format!("lhtml-link-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let link = root.join("linked");
        let outside = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_dir(outside, &link) {
            std::fs::remove_dir(&root).unwrap();
            if e.raw_os_error() == Some(1314) {
                return;
            } // No symlink privilege on this account
            panic!("{e}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside, &link).unwrap();
        let files = LocalFileProvider::new(&root).unwrap();
        assert!(matches!(
            fetch_file(&files, &Url::from_file_path(link.join("Cargo.toml")).unwrap()),
            Err(ResourceError::Denied { .. })
        ));
        #[cfg(unix)]
        std::fs::remove_file(&link).unwrap();
        #[cfg(windows)]
        std::fs::remove_dir(&link).unwrap();
        std::fs::remove_dir(root).unwrap();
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

    /// The path checks, one case each, on the text alone.
    #[cfg(windows)]
    #[test]
    fn junction_out_of_the_folder_is_refused() {
        // CI creates this fixture with PowerShell. Tests never launch a process.
        let Some(root) = std::env::var_os("LHTML_JUNCTION_ROOT") else {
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
