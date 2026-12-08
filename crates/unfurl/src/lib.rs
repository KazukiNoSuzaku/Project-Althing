//! Link previews: fetch a page someone linked to and read its title,
//! description and image, without letting a link reach inside our network.
//!
//! The server fetches URLs that users choose, which is the setup for
//! server-side request forgery (SSRF): a link to `http://169.254.169.254/`
//! or `http://localhost:6379/` would have the server make requests that no
//! outsider should. Every request is checked at each step:
//!
//! 1. **The URL:** `http`/`https` only, default ports only, no credentials,
//!    and an IP literal host must be public ([`net::is_public`]).
//! 2. **DNS:** names are resolved by our own resolver, which drops every
//!    non-public address and fails if none is left. The connection goes to
//!    an address that resolver returned, so a name can't pass a check with
//!    one address and connect to another (DNS rebinding).
//! 3. **Redirects** are followed by hand, at most [`MAX_REDIRECTS`], each
//!    target checked like the first URL.
//! 4. **The response:** a size cap, a timeout, and the expected content type.
//!
//! No proxy from the environment is used (it would bypass step 2).

pub mod meta;
pub mod net;

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use reqwest::{
    StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    header,
};
pub use url::Url;

pub use meta::PageMeta;

/// Most redirects followed for one fetch.
pub const MAX_REDIRECTS: usize = 3;
/// HTML read per page (metadata is at the top).
const MAX_PAGE_BYTES: usize = 1024 * 1024;
/// Largest preview image downloaded.
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("not a link we can preview: {0}")]
    InvalidUrl(&'static str),
    #[error("refusing to connect to a non-public address")]
    Blocked,
    #[error("too many redirects")]
    TooManyRedirects,
    #[error("the server answered {0}")]
    Status(StatusCode),
    #[error("unexpected content type {0:?}")]
    ContentType(String),
    #[error("response larger than {0} bytes")]
    TooLarge(usize),
    #[error("request failed: {0}")]
    Http(#[from] reqwest::Error),
}

/// Settings for [`Fetcher`].
#[derive(Debug, Clone)]
pub struct FetchConfig {
    /// Total time for one request (connect, headers and body).
    pub timeout: Duration,
    /// Allow loopback/private addresses and any port. Only for tests that
    /// fetch from a local server: never in production.
    pub allow_private: bool,
}

impl Default for FetchConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(5),
            allow_private: false,
        }
    }
}

/// An HTTP client that only talks to the public internet.
#[derive(Clone)]
pub struct Fetcher {
    client: reqwest::Client,
    allow_private: bool,
}

impl Fetcher {
    pub fn new(config: &FetchConfig) -> Result<Self, FetchError> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(PublicOnlyResolver {
                allow_private: config.allow_private,
            }))
            .timeout(config.timeout)
            .connect_timeout(config.timeout.min(Duration::from_secs(3)))
            .user_agent(concat!(
                "Mozilla/5.0 (compatible; AlthingBot/",
                env!("CARGO_PKG_VERSION"),
                "; link previews)"
            ))
            .build()?;
        Ok(Self {
            client,
            allow_private: config.allow_private,
        })
    }

    /// Checks `url` could be fetched (step 1 above), without fetching it.
    pub fn check(&self, url: &Url) -> Result<(), FetchError> {
        check_url(url, self.allow_private)
    }

    /// The page at `url`, read for its preview metadata.
    pub async fn page(&self, url: &Url) -> Result<PageMeta, FetchError> {
        let (final_url, response) = self
            .get(url, "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1")
            .await?;
        let content_type = content_type(&response);
        if !(content_type.starts_with("text/html") || content_type.starts_with("application/xhtml"))
        {
            return Err(FetchError::ContentType(content_type));
        }
        // Metadata is near the top; a page bigger than the cap is cut, not
        // rejected.
        let body = read_capped(response, MAX_PAGE_BYTES, false).await?;
        let html = String::from_utf8_lossy(&body);
        Ok(meta::parse(&html, &final_url))
    }

    /// The image at `url` (raw bytes, at most [`MAX_IMAGE_BYTES`]).
    pub async fn image(&self, url: &Url) -> Result<Vec<u8>, FetchError> {
        let (_, response) = self
            .get(
                url,
                "image/avif,image/webp,image/png,image/jpeg,image/*;q=0.8",
            )
            .await?;
        let content_type = content_type(&response);
        if !content_type.starts_with("image/") {
            return Err(FetchError::ContentType(content_type));
        }
        read_capped(response, MAX_IMAGE_BYTES, true).await
    }

    /// GETs `url`, following redirects by hand. Returns the final URL and
    /// the (successful) response.
    async fn get(&self, url: &Url, accept: &str) -> Result<(Url, reqwest::Response), FetchError> {
        let mut current = url.clone();
        for _ in 0..=MAX_REDIRECTS {
            check_url(&current, self.allow_private)?;
            let response = self
                .client
                .get(current.clone())
                .header(header::ACCEPT, accept)
                .send()
                .await
                .map_err(|error| {
                    if is_blocked(&error) {
                        FetchError::Blocked
                    } else {
                        error.into()
                    }
                })?;
            let status = response.status();
            if status.is_redirection() {
                let location = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or(FetchError::Status(status))?;
                current = current
                    .join(location)
                    .map_err(|_| FetchError::InvalidUrl("bad redirect"))?;
                continue;
            }
            if !status.is_success() {
                return Err(FetchError::Status(status));
            }
            return Ok((current, response));
        }
        Err(FetchError::TooManyRedirects)
    }
}

/// Step 1: the URL itself.
fn check_url(url: &Url, allow_private: bool) -> Result<(), FetchError> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(FetchError::InvalidUrl("only http and https links"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FetchError::InvalidUrl("links with credentials"));
    }
    if allow_private {
        return Ok(());
    }
    // `port()` is None for the scheme's default port.
    if url.port().is_some() {
        return Err(FetchError::InvalidUrl("only default ports"));
    }
    match url.host() {
        None => Err(FetchError::InvalidUrl("no host")),
        // The URL parser has already normalized odd spellings
        // (`http://2130706433/`, `http://0x7f.1/`) to dotted IPv4.
        Some(url::Host::Ipv4(ip)) if !net::is_public(IpAddr::V4(ip)) => Err(FetchError::Blocked),
        Some(url::Host::Ipv6(ip)) if !net::is_public(IpAddr::V6(ip)) => Err(FetchError::Blocked),
        Some(_) => Ok(()),
    }
}

/// Step 2: resolves names, keeping only public addresses.
struct PublicOnlyResolver {
    allow_private: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("{0} has no public address")]
struct NoPublicAddress(String);

impl Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let allow_private = self.allow_private;
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|addr| allow_private || net::is_public(addr.ip()))
                .collect();
            if found.is_empty() {
                return Err(
                    Box::new(NoPublicAddress(host)) as Box<dyn std::error::Error + Send + Sync>
                );
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Whether a request failed because our resolver refused every address.
fn is_blocked(error: &reqwest::Error) -> bool {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(current) = source {
        if current.is::<NoPublicAddress>() {
            return true;
        }
        source = current.source();
    }
    false
}

fn content_type(response: &reqwest::Response) -> String {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The body, at most `cap` bytes: an error past it when `strict`, else cut.
async fn read_capped(
    mut response: reqwest::Response,
    cap: usize,
    strict: bool,
) -> Result<Vec<u8>, FetchError> {
    if strict
        && response
            .content_length()
            .is_some_and(|length| length > cap as u64)
    {
        return Err(FetchError::TooLarge(cap));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > cap {
            if strict {
                return Err(FetchError::TooLarge(cap));
            }
            body.extend_from_slice(&chunk[..cap - body.len()]);
            break;
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).expect("url")
    }

    #[test]
    fn checks_urls_before_connecting() {
        let ok = |s: &str| check_url(&url(s), false).is_ok();
        assert!(ok("https://example.com/a?b=c"));
        assert!(ok("http://example.com:80/")); // default port is normalized away
        assert!(ok("https://93.184.216.34/"));
        for bad in [
            "ftp://example.com/",
            "file:///etc/passwd",
            "gopher://example.com/",
            "https://user:pass@example.com/",
            "http://example.com:8080/",
            "http://127.0.0.1/",
            "http://[::1]/",
            "http://169.254.169.254/latest/meta-data/",
            "http://2130706433/",   // 127.0.0.1 as one number
            "http://0x7f.0.0.1/",   // hex
            "http://017700000001/", // octal
            "http://10.1/",         // short form of 10.0.0.1
            "http://[::ffff:127.0.0.1]/",
        ] {
            assert!(!ok(bad), "{bad} should be refused");
        }
    }

    #[tokio::test]
    async fn refuses_names_that_resolve_to_private_addresses() {
        let fetcher = Fetcher::new(&FetchConfig::default()).expect("client");
        // "localhost" passes the URL check (it's a name) but resolves to
        // loopback, so the resolver refuses it before any connection.
        let error = fetcher
            .page(&url("http://localhost/"))
            .await
            .expect_err("blocked");
        assert!(matches!(error, FetchError::Blocked), "{error:?}");
        let error = fetcher
            .page(&url("http://127.0.0.1/"))
            .await
            .expect_err("blocked");
        assert!(matches!(error, FetchError::Blocked), "{error:?}");
    }
}
