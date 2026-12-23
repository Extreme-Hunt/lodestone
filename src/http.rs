use std::time::Duration;

use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Shared HTTP agent: rustls with the system's own certificate checks, a 30 s global
/// timeout, and statuses left to callers (`http_status_as_error(false)`).
pub fn agent() -> Agent {
    build_agent(Duration::from_secs(30))
}

/// Same settings as [`agent`] but with a longer global timeout, for
/// multi-megabyte downloads on slow links.
pub fn download_agent() -> Agent {
    build_agent(Duration::from_secs(120))
}

/// For tens of megabytes on slow links: gives up when connecting or waiting
/// for an answer takes long, not when a steady download does.
pub fn large_download_agent(max_redirects: u32) -> Agent {
    let config = base_config()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(15 * 60)))
        .max_redirects(max_redirects)
        .max_redirects_will_error(false)
        .build();
    config.into()
}

fn build_agent(timeout: Duration) -> Agent {
    base_config().timeout_global(Some(timeout)).build().into()
}

fn base_config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .https_only(true)
        .user_agent(concat!("Lodestone/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
}
