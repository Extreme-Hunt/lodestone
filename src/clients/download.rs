//! Plain HTTPS downloads for the parts Lodestone checks itself.

use std::io::Read;

use sha2::{Digest, Sha256};
use url::Url;

use super::ahead::Stopper;

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("network error: {0}")]
    Http(String),
    #[error("HTTP 404 from {0}")]
    NotFound(String),
    #[error("not a secure web address: {0}")]
    BadUrl(String),
    #[error("the download is larger than expected")]
    TooLarge,
    #[error("stopped")]
    Stopped,
}

#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

pub trait Web: Send + Sync {
    /// The whole body, refused when longer than `limit`. `received` is called
    /// with the number of bytes so far.
    fn get(&self, url: &Url, limit: u64, received: &dyn Fn(u64)) -> Result<Reply, DownloadError>;
    /// The headers only: `body` is empty.
    fn head(&self, url: &Url) -> Result<Reply, DownloadError>;
}

pub fn sha256_hex(data: &[u8]) -> String {
    crate::hex(&Sha256::digest(data))
}

pub struct HttpWeb {
    agent: ureq::Agent,
    /// For what is downloaded ahead of time.
    impatient: ureq::Agent,
    stopper: Stopper,
}

impl HttpWeb {
    pub fn new() -> Self {
        Self::with_redirects(10)
    }

    /// Answers only from the address asked for: a redirect is an error.
    pub fn without_redirects() -> Self {
        Self::with_redirects(0)
    }

    fn with_redirects(max: u32) -> Self {
        Self {
            agent: crate::http::large_download_agent(max),
            impatient: crate::http::impatient_agent(max),
            stopper: Stopper::default(),
        }
    }

    fn agent(&self) -> Result<&ureq::Agent, DownloadError> {
        if self.stopper.asked().is_some() {
            return Err(DownloadError::Stopped);
        }
        Ok(match self.stopper.is_busy() {
            true => &self.impatient,
            false => &self.agent,
        })
    }

    pub fn stopped_by(self, stopper: &Stopper) -> Self {
        let stopper = stopper.clone();
        Self { stopper, ..self }
    }
}

impl Default for HttpWeb {
    fn default() -> Self {
        Self::new()
    }
}

fn http_error(e: impl std::fmt::Display) -> DownloadError {
    DownloadError::Http(e.to_string())
}

fn check(url: &Url, status: ureq::http::StatusCode) -> Result<(), DownloadError> {
    let host = || url.host_str().unwrap_or_default().to_owned();
    match status.as_u16() {
        200 => Ok(()),
        404 => Err(DownloadError::NotFound(host())),
        _ => {
            let text = format!("HTTP {status} from {}", host());
            Err(DownloadError::Http(text))
        }
    }
}

fn https_only(url: &Url) -> Result<(), DownloadError> {
    if url.scheme() == "https" {
        Ok(())
    } else {
        Err(DownloadError::BadUrl(url.to_string()))
    }
}

fn reply(headers: &ureq::http::HeaderMap) -> Reply {
    let text = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    Reply {
        body: Vec::new(),
        etag: text("etag"),
        last_modified: text("last-modified"),
    }
}

/// Reads to the end in chunks, so progress moves and `limit` holds whatever
/// length the server announced.
fn read_limited(
    mut from: impl Read,
    limit: u64,
    stopper: &Stopper,
    received: &dyn Fn(u64),
) -> Result<Vec<u8>, DownloadError> {
    let mut body = Vec::new();
    let mut chunk = vec![0; 256 * 1024];
    loop {
        if stopper.asked().is_some() {
            return Err(DownloadError::Stopped);
        }
        let n = from.read(&mut chunk).map_err(http_error)?;
        if n == 0 {
            return Ok(body);
        }
        if (body.len() + n) as u64 > limit {
            return Err(DownloadError::TooLarge);
        }
        body.extend_from_slice(&chunk[..n]);
        received(body.len() as u64);
    }
}

impl Web for HttpWeb {
    fn get(&self, url: &Url, limit: u64, received: &dyn Fn(u64)) -> Result<Reply, DownloadError> {
        https_only(url)?;
        let resp = self.agent()?.get(url.as_str()).call().map_err(http_error)?;
        check(url, resp.status())?;
        let head = reply(resp.headers());
        let body = read_limited(
            resp.into_body().into_reader(),
            limit,
            &self.stopper,
            received,
        )?;
        Ok(Reply { body, ..head })
    }

    fn head(&self, url: &Url) -> Result<Reply, DownloadError> {
        https_only(url)?;
        let resp = self
            .agent()?
            .head(url.as_str())
            .call()
            .map_err(http_error)?;
        check(url, resp.status())?;
        Ok(reply(resp.headers()))
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;
    use crate::clients::Client;

    /// Answers from memory and remembers what was asked.
    #[derive(Default)]
    pub struct FakeWeb {
        pub replies: Mutex<HashMap<String, Reply>>,
        pub calls: Mutex<Vec<String>>,
    }

    impl FakeWeb {
        pub fn set(&self, url: &str, body: impl Into<Vec<u8>>) {
            let reply = Reply {
                body: body.into(),
                ..Reply::default()
            };
            self.replies.lock().unwrap().insert(url.into(), reply);
        }

        pub fn go_offline(&self) {
            self.replies.lock().unwrap().clear();
        }

        pub fn take_calls(&self) -> Vec<String> {
            std::mem::take(&mut self.calls.lock().unwrap())
        }

        fn answer(&self, url: &Url) -> Result<Reply, DownloadError> {
            self.calls.lock().unwrap().push(url.to_string());
            self.replies
                .lock()
                .unwrap()
                .get(url.as_str())
                .cloned()
                .ok_or_else(|| DownloadError::Http("404".into()))
        }
    }

    /// For what keeps its web in a box.
    impl Web for std::sync::Arc<FakeWeb> {
        fn get(
            &self,
            url: &Url,
            limit: u64,
            received: &dyn Fn(u64),
        ) -> Result<Reply, DownloadError> {
            (**self).get(url, limit, received)
        }

        fn head(&self, url: &Url) -> Result<Reply, DownloadError> {
            (**self).head(url)
        }
    }

    impl Web for FakeWeb {
        fn get(
            &self,
            url: &Url,
            limit: u64,
            received: &dyn Fn(u64),
        ) -> Result<Reply, DownloadError> {
            let reply = self.answer(url)?;
            read_limited(reply.body.as_slice(), limit, &Stopper::default(), received)?;
            Ok(reply)
        }

        fn head(&self, url: &Url) -> Result<Reply, DownloadError> {
            let reply = self.answer(url)?;
            Ok(Reply {
                body: Vec::new(),
                ..reply
            })
        }
    }

    #[test]
    fn body_is_capped_and_progress_ends_at_its_length() {
        let data = vec![7; 600_000];
        let seen = RefCell::new(Vec::new());
        let free = Stopper::default();
        let see = |n| seen.borrow_mut().push(n);
        let got = read_limited(data.as_slice(), 600_000, &free, &see).unwrap();
        assert_eq!(got, data);
        assert!(seen.borrow().is_sorted());
        assert_eq!(seen.borrow().last(), Some(&600_000));
        assert!(matches!(
            read_limited(data.as_slice(), 599_999, &free, &|_| {}),
            Err(DownloadError::TooLarge)
        ));
    }

    #[test]
    fn a_download_ahead_of_time_stops_halfway() {
        let stopper = Stopper::default();
        let data = vec![7; 600_000];
        let stop = |_| stopper.pause(Client::RuneLite);
        // Any other download goes on.
        assert!(read_limited(data.as_slice(), 600_000, &stopper, &stop).is_ok());
        stopper.begin(Client::RuneLite);
        let seen = RefCell::new(0);
        let result = read_limited(data.as_slice(), 600_000, &stopper, &|n| {
            *seen.borrow_mut() = n;
            stop(n);
        });
        assert!(matches!(result, Err(DownloadError::Stopped)));
        assert!(*seen.borrow() < 600_000);
        let web = HttpWeb::new().stopped_by(&stopper);
        let url = Url::parse("https://a.example/x").unwrap();
        let result = web.get(&url, 10, &|_| {});
        assert!(matches!(result, Err(DownloadError::Stopped)));
        assert!(matches!(web.head(&url), Err(DownloadError::Stopped)));
    }

    #[test]
    fn plain_http_is_refused_before_connecting() {
        let url = Url::parse("http://example.com/x").unwrap();
        let web = HttpWeb::new();
        assert!(matches!(
            web.get(&url, 10, &|_| {}),
            Err(DownloadError::BadUrl(_))
        ));
        assert!(matches!(web.head(&url), Err(DownloadError::BadUrl(_))));
    }

    #[test]
    fn only_the_address_asked_for_may_answer() {
        let allowed = |web: HttpWeb| web.agent.config().max_redirects();
        assert_eq!(allowed(HttpWeb::without_redirects()), 0);
        assert!(allowed(HttpWeb::new()) > 0);
        // So a redirect is an answer, and refused as one.
        let url = Url::parse("https://a.example/x").unwrap();
        let refused = check(&url, ureq::http::StatusCode::FOUND);
        assert!(matches!(refused, Err(DownloadError::Http(_))));
    }

    #[test]
    fn sha256_of_known_text() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
