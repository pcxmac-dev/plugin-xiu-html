//! Map the single WPT origin onto a confined, read-only file provider.

use std::cell::RefCell;
use std::io;
use std::path::Path;

use lhtml_resource::{
    Destination, LocalFileProvider, MAX_FILE_BYTES, Resource, ResourceError, ResourceRequest, ResourceResolver,
    decode_data_url_limited, media_type_for_extension,
};
use url::Url;

pub const ORIGIN: &str = "http://web-platform.test:8000/";

pub fn document_url(id: &str) -> Result<Url, url::ParseError> {
    Url::parse(ORIGIN)?.join(id)
}

/// Filename-based requirements apply even when a page would make no requests.
pub fn test_gate(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let parts: Vec<_> = name.split('.').collect();
    let flags = parts.get(1..parts.len().saturating_sub(1)).unwrap_or_default();
    if flags.iter().any(|s| matches!(*s, "https" | "www")) {
        Some("harness:other-origin")
    } else if flags.iter().any(|s| matches!(*s, "sub" | "h2"))
        || (name.ends_with(".js")
            && flags
                .iter()
                .any(|s| matches!(*s, "any" | "window" | "worker" | "extension")))
    {
        Some("harness:wpt-serve")
    } else {
        None
    }
}

#[derive(Clone, Debug)]
pub struct RequestLog {
    pub url: Url,
    pub outcome: String,
}

pub struct WptResolver {
    files: LocalFileProvider,
    base: Url,
    requests: RefCell<Vec<RequestLog>>,
}

/// The offline runner has no HTTP cache. Ignore only cache directives and
/// declarations of the type already supplied by the local file provider.
fn inert_headers(bytes: &[u8], media_type: Option<&str>) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut saw_type = false;
    !text.is_empty()
        && text.lines().all(|line| {
            let Some((name, value)) = line.split_once(':') else {
                return false;
            };
            if value.bytes().any(|b| !matches!(b, b'\t' | b' '..=b'~')) {
                return false;
            }
            let value = value.trim();
            if name.eq_ignore_ascii_case("Cache-Control") {
                // Restrict the offline subset to comma-separated directives
                // with token arguments. Quoted fields require a real parser.
                let token = |s: &str| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
                };
                return value.split(',').all(|directive| {
                    let directive = directive.trim();
                    match directive.split_once('=') {
                        Some((name, arg)) => token(name) && token(arg),
                        None => token(directive),
                    }
                });
            }
            if saw_type || !name.eq_ignore_ascii_case("Content-Type") {
                return false;
            }
            saw_type = true;
            let mut parts = value.split(';');
            let mime = parts.next().unwrap().trim();
            if !media_type.is_some_and(|ty| ty.eq_ignore_ascii_case(mime)) {
                return false;
            }
            match parts.next() {
                None => true,
                Some(parameter) => {
                    parts.next().is_none()
                        && parameter.split_once('=').is_some_and(|(key, val)| {
                            key.trim().eq_ignore_ascii_case("charset") && val.trim().eq_ignore_ascii_case("utf-8")
                        })
                }
            }
        })
}

impl WptResolver {
    pub fn new(root: &Path) -> io::Result<Self> {
        let files = LocalFileProvider::new(root)?;
        let base = Url::from_directory_path(files.root())
            .map_err(|()| io::Error::new(io::ErrorKind::InvalidInput, "corpus has no local directory URL"))?;
        Ok(Self {
            files,
            base,
            requests: Default::default(),
        })
    }

    pub fn document(&self, url: &Url) -> Result<Vec<u8>, String> {
        self.fetch(&ResourceRequest::new(url.clone(), Destination::Document))
            .map(|r| r.bytes)
            .map_err(|_| {
                self.requests
                    .borrow()
                    .last()
                    .expect("fetch records every request")
                    .outcome
                    .clone()
            })
    }

    pub fn log(&self) -> Vec<RequestLog> {
        self.requests.borrow().clone()
    }

    pub fn failure(&self) -> Option<String> {
        let requests = self.requests.borrow();
        requests
            .iter()
            .find(|r| r.outcome.starts_with("error:"))
            .or_else(|| requests.iter().find(|r| r.outcome != "ok"))
            .map(|r| r.outcome.clone())
    }

    /// Both files must be inert. Read each through the confined provider
    /// with an independent 1 KiB limit, including its growth check.
    fn needs_headers(&self, file: &Path, media_type: Option<&str>) -> Result<bool, String> {
        let name = file.file_name().ok_or("resource has no filename")?;
        let mut sidecar = name.to_os_string();
        sidecar.push(".headers");
        for path in [file.with_file_name(sidecar), file.with_file_name("__dir__.headers")] {
            let url = Url::from_file_path(path).map_err(|()| "invalid headers URL")?;
            let request = ResourceRequest::new(url, Destination::Other);
            match self.files.fetch_with_limit(&request, 1024) {
                Ok(headers) if inert_headers(&headers.bytes, media_type) => {}
                Ok(_) | Err(ResourceError::TooLarge { .. }) => return Ok(true),
                Err(ResourceError::NotFound { .. }) => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(false)
    }

    fn serve(&self, url: &Url, destination: Destination, limit: u64) -> Result<Resource, ResourceError> {
        let deny = |reason: &str| ResourceError::Denied {
            url: url.clone(),
            reason: reason.into(),
        };
        if url.scheme() != "data"
            && (url.scheme() != "http" || url.host_str() != Some("web-platform.test") || url.port() != Some(8000))
        {
            return Err(deny("harness:other-origin"));
        }
        if url.query().is_some() {
            return Err(deny("harness:wpt-serve"));
        }
        let asset_error = |error| match error {
            ResourceError::NotFound { .. } => deny(&format!("error:missing-asset:{}", url.path())),
            // Keep the byte charge for the loader without exposing a file URL.
            ResourceError::TooLarge { limit, bytes_read, .. } => ResourceError::TooLarge {
                url: url.clone(),
                limit,
                bytes_read,
            },
            _ => deny(&format!("error:resource:{}", url.path())),
        };
        if url.scheme() == "data" {
            return decode_data_url_limited(url, limit).map_err(asset_error);
        }
        // Concatenate URL *paths*. Joining an untrusted relative URL could
        // replace the file URL's authority or drive. path_for and fetch then
        // apply the provider's own lexical and handle-relative checks.
        let mut file = self.base.clone();
        file.set_path(&format!("{}{}", self.base.path(), url.path().trim_start_matches('/')));
        let path = self
            .files
            .path_for(&file)
            .map_err(|_| deny(&format!("error:resource:{}", url.path())))?;
        let name = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
        if name.ends_with(".py") || name.ends_with(".asis") || name.contains(".sub.") || url.path().contains(".sub.") {
            return Err(deny("harness:wpt-serve"));
        }
        let request = ResourceRequest::new(file, destination);
        let media_type = path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(media_type_for_extension);
        if self
            .needs_headers(&path, media_type)
            .map_err(|_| deny(&format!("error:resource:{}", url.path())))?
        {
            // Preserve missing-asset precedence without reading a refused body.
            return match self.files.fetch_with_limit(&request, 0) {
                Ok(_) | Err(ResourceError::TooLarge { bytes_read: 0, .. }) => Err(deny("harness:headers")),
                Err(e) => Err(asset_error(e)),
            };
        }
        let mut resource = self.files.fetch_with_limit(&request, limit).map_err(asset_error)?;
        resource.url = url.clone();
        Ok(resource)
    }
}

impl ResourceResolver for WptResolver {
    fn fetch(&self, request: &ResourceRequest) -> Result<Resource, ResourceError> {
        self.fetch_with_limit(request, MAX_FILE_BYTES)
    }

    fn fetch_with_limit(&self, request: &ResourceRequest, limit: u64) -> Result<Resource, ResourceError> {
        let mut url = request.url.clone();
        url.set_fragment(None);
        let result = self.serve(&url, request.destination, limit);
        self.requests.borrow_mut().push(RequestLog {
            url: url.clone(),
            outcome: match &result {
                Ok(_) => "ok".into(),
                Err(ResourceError::Denied { reason, .. }) => reason.clone(),
                Err(_) => format!("error:resource:{}", url.path()),
            },
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn documents_and_assets_use_the_same_origin_and_confined_file_provider() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/T34-scratch")
            .join(format!(
                "resolver-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("test file"), b"inside").unwrap();
        fs::write(root.join("sub/test file"), b"wrong").unwrap();
        let resolver = WptResolver::new(&root).unwrap();
        for path in ["/sub/../test%20file#part", "/sub/%2e%2e/%2e%2e/test%20file"] {
            assert_eq!(resolver.document(&document_url(path).unwrap()).unwrap(), b"inside");
        }
        for url in [
            "file:///asset",
            "http://other.test:8000/file",
            "https://web-platform.test:8000/file",
            "http://web-platform.test/file",
        ] {
            assert_eq!(
                resolver.document(&Url::parse(url).unwrap()).unwrap_err(),
                "harness:other-origin"
            );
        }
        for path in ["/x?configuration", "/x.py", "/x.sub.css", "/x.asis", "/x%2epy"] {
            assert_eq!(
                resolver.document(&document_url(path).unwrap()).unwrap_err(),
                "harness:wpt-serve"
            );
        }
        fs::write(root.join("test file.headers"), b"").unwrap();
        assert_eq!(
            resolver.document(&document_url("/test%20file").unwrap()).unwrap_err(),
            "harness:headers"
        );
        fs::write(root.join("sub/__dir__.headers"), b"X-Example: value").unwrap();
        assert_eq!(
            resolver
                .document(&document_url("/sub/test%20file").unwrap())
                .unwrap_err(),
            "harness:headers"
        );
        assert_eq!(
            resolver.document(&document_url("/sub/missing").unwrap()).unwrap_err(),
            "error:missing-asset:/sub/missing"
        );
        assert_eq!(
            resolver.document(&document_url("/missing").unwrap()).unwrap_err(),
            "error:missing-asset:/missing"
        );
        assert_eq!(resolver.failure().as_deref(), Some("error:missing-asset:/sub/missing"));
        assert_eq!(
            resolver
                .document(&Url::parse("data:text/plain,local#part").unwrap())
                .unwrap(),
            b"local"
        );
        let log = resolver.log();
        assert!(log.iter().all(|entry| entry.url.fragment().is_none()));
        assert_eq!(log.len(), 16);
        let url = document_url("/test%20file").unwrap();
        for name in ["test file.headers", "__dir__.headers"] {
            let path = root.join(name);
            let mut bytes = b"Cache-Control: public".to_vec();
            bytes.resize(1024, b' ');
            fs::write(&path, &bytes).unwrap();
            assert_eq!(resolver.document(&url).unwrap(), b"inside");
            bytes.push(b' ');
            fs::write(&path, &bytes).unwrap();
            assert_eq!(resolver.document(&url).unwrap_err(), "harness:headers");
            fs::remove_file(path).unwrap();
        }
        drop(resolver);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_inert_sidecar_and_directory_headers_are_accepted() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/synthetic/headers");
        let resolver = WptResolver::new(&root).unwrap();
        let sheet = ResourceRequest::new(document_url("/plain.css").unwrap(), Destination::Style);
        let resource = resolver.fetch(&sheet).unwrap();
        assert_eq!(resource.media_type.as_deref(), Some("text/css"));
        assert_eq!(resolver.failure(), None);
        for path in ["/extra.css", "/mismatch.txt"] {
            assert_eq!(
                resolver.document(&document_url(path).unwrap()).unwrap_err(),
                "harness:headers",
                "{path}"
            );
        }
    }

    #[test]
    fn sidecar_refusal_precedes_payload_and_preserves_budget_errors() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/synthetic/headers");
        let resolver = WptResolver::new(&root).unwrap();
        let mismatch = ResourceRequest::new(document_url("/mismatch.txt").unwrap(), Destination::Document);
        assert!(matches!(
            resolver.fetch_with_limit(&mismatch, 0),
            Err(ResourceError::Denied { reason, .. }) if reason == "harness:headers"
        ));
        let data = ResourceRequest::new(Url::parse("data:,abcd").unwrap(), Destination::Other);
        assert!(matches!(
            resolver.fetch_with_limit(&data, 3),
            Err(ResourceError::TooLarge {
                bytes_read: 4,
                limit: 3,
                ..
            })
        ));
        let css = ResourceRequest::new(document_url("/plain.css").unwrap(), Destination::Style);
        assert!(matches!(
            resolver.fetch_with_limit(&css, 1),
            Err(ResourceError::TooLarge {
                bytes_read: 0,
                limit: 1,
                ..
            })
        ));
    }

    #[test]
    fn header_allowlist_rejects_malformed_or_changed_types() {
        assert!(inert_headers(
            b"cache-control: no-cache\r\nCONTENT-TYPE: text/CSS\r\n",
            Some("text/css")
        ));
        for value in [
            "",
            "Content-Type: text/html",
            "Content-Type: text/css;charset=latin1",
            "Content-Type: text/css;charset=utf-8;other=1",
            "Cache-Control:",
            "Cache-Control: max-age=",
            "Cache-Control: no cache",
            "Content-Type: text/css\nContent-Type: text/css",
            "Cache-Control: public\rX-Extra: foo",
            "Cache-Control: public\n\n",
            "Cache-Control no-cache",
        ] {
            assert!(!inert_headers(value.as_bytes(), Some("text/css")), "{value:?}");
        }
        assert!(!inert_headers(b"Content-Type: text/css", None));
        assert!(!inert_headers(b"Cache-Control: \xff", None));
    }

    #[test]
    fn server_name_flags() {
        for name in ["a.h2.xht", "b.sub.html", "c.any.js", "d.window.js"] {
            assert_eq!(test_gate(name), Some("harness:wpt-serve"));
        }
        for name in ["a.https.xht", "b.www.tentative.html"] {
            assert_eq!(test_gate(name), Some("harness:other-origin"));
        }
        assert_eq!(test_gate("/https.dir/a.optional.html"), None);
    }
}
