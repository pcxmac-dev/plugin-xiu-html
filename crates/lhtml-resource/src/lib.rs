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
//!   allows it.
//! - The first providers: [`LocalFileProvider`] (`file:` URLs inside one folder and never
//!   outside it; not in the browser build), [`MemoryResolver`] (resources held in memory:
//!   tests, pages bundled with an app) and `data:` URLs ([`decode_data_url`]).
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
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// The default policy: no network. `file:` and `data:` URLs are allowed (a file provider
/// still keeps to its own folder); every other scheme is denied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalOnly;

impl ResourcePolicy for LocalOnly {
    fn decide(&self, request: &ResourceRequest) -> Decision {
        match request.url.scheme() {
            "file" | "data" => Decision::Allow,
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

/// `file:` URLs inside one folder: anything that resolves outside it (`..`, a link out) is
/// denied. Not in the browser build, which has no files.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub struct LocalFileProvider {
    root: std::path::PathBuf,
    max_bytes: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl LocalFileProvider {
    /// The default size limit: 64 MiB per file.
    pub const DEFAULT_MAX_BYTES: u64 = 64 * 1024 * 1024;

    /// A provider for the files inside `root` (which must exist).
    pub fn new(root: impl AsRef<std::path::Path>) -> std::io::Result<LocalFileProvider> {
        Ok(LocalFileProvider {
            root: root.as_ref().canonicalize()?,
            max_bytes: Self::DEFAULT_MAX_BYTES,
        })
    }

    pub fn with_max_bytes(mut self, max_bytes: u64) -> LocalFileProvider {
        self.max_bytes = max_bytes;
        self
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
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
        let path = url
            .to_file_path()
            .map_err(|_| unavailable("not a path on this machine".to_string()))?;
        let path = path.canonicalize().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ResourceError::NotFound { url: url.clone() },
            _ => unavailable(e.to_string()),
        })?;
        if !path.starts_with(&self.root) {
            return Err(ResourceError::Denied {
                url: url.clone(),
                reason: "outside the folder this document may read".to_string(),
            });
        }
        let metadata = std::fs::metadata(&path).map_err(|e| unavailable(e.to_string()))?;
        if !metadata.is_file() {
            return Err(ResourceError::NotFound { url: url.clone() });
        }
        if metadata.len() > self.max_bytes {
            return Err(ResourceError::TooLarge {
                url: url.clone(),
                limit: self.max_bytes,
            });
        }
        let bytes = std::fs::read(&path).map_err(|e| unavailable(e.to_string()))?;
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

    #[test]
    fn the_network_is_denied_by_default() {
        let resolver = PolicyResolver::local_only(MemoryResolver::new());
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
    #[test]
    fn files_are_read_inside_the_root_only() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = LocalFileProvider::new(root).unwrap();
        let inside = Url::from_file_path(root.join("Cargo.toml")).unwrap();
        let resource = files.fetch(&ResourceRequest::new(inside, Destination::Other)).unwrap();
        assert!(String::from_utf8_lossy(&resource.bytes).contains("lhtml-resource"));
        let outside = Url::from_file_path(root.join("..").join("..").join("Cargo.toml")).unwrap();
        assert!(matches!(
            files.fetch(&ResourceRequest::new(outside, Destination::Other)),
            Err(ResourceError::Denied { .. })
        ));
        let missing = Url::from_file_path(root.join("nothing-here.css")).unwrap();
        assert!(matches!(
            files.fetch(&ResourceRequest::new(missing, Destination::Style)),
            Err(ResourceError::NotFound { .. })
        ));
        let small = LocalFileProvider::new(root).unwrap().with_max_bytes(1);
        let inside = Url::from_file_path(root.join("Cargo.toml")).unwrap();
        assert!(matches!(
            small.fetch(&ResourceRequest::new(inside, Destination::Other)),
            Err(ResourceError::TooLarge { .. })
        ));
        assert_eq!(media_type_for_extension("PNG"), Some("image/png"));
    }
}
