use std::time::Duration;

use ureq::Agent;
use ureq::config::ConfigBuilder;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::typestate::AgentScope;

/// Shared HTTP agent: rustls with the system's own certificate checks, a 30 s global
/// timeout, and statuses left to callers (`http_status_as_error(false)`).
pub fn agent() -> Agent {
    base_config()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

/// For tens of megabytes on slow links: gives up when connecting or waiting
/// for an answer takes long, or when nothing comes in for a while. A steady
/// download gets an hour, so that one that only drips ends too.
pub fn large_download_agent(max_redirects: u32) -> Agent {
    large_download_config(max_redirects).build().into()
}

/// For what nobody waits for, and what must be able to stop soon: that can't be
/// done while it waits for the network.
pub fn impatient_agent(max_redirects: u32) -> Agent {
    impatient_config(max_redirects).build().into()
}

const IMPATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

fn impatient_config(max_redirects: u32) -> ConfigBuilder<AgentScope> {
    large_download_config(max_redirects)
        .timeout_resolve(Some(IMPATIENCE))
        .timeout_connect(Some(IMPATIENCE))
        .timeout_recv_response(Some(IMPATIENCE))
        .timeout_per_read(Some(IMPATIENCE))
}

fn large_download_config(max_redirects: u32) -> ConfigBuilder<AgentScope> {
    base_config()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(60 * 60)))
        .max_redirects(max_redirects)
        .max_redirects_will_error(false)
}

fn base_config() -> ConfigBuilder<AgentScope> {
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

#[cfg(test)]
mod tests {
    use httpmock::prelude::*;

    use super::*;

    #[test]
    fn an_insecure_address_is_never_asked() {
        let server = MockServer::start();
        let any = server.mock(|_, then| {
            then.status(200);
        });
        for agent in [agent(), large_download_agent(0), impatient_agent(10)] {
            let refused = agent.get(server.url("/")).call();
            assert!(matches!(refused, Err(ureq::Error::RequireHttpsOnly(_))));
        }
        any.assert_calls(0);
    }

    #[test]
    fn a_server_that_says_nothing_is_soon_given_up() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", server.local_addr().unwrap());
        // The pretend server has no certificate.
        let agent: Agent = impatient_config(0).https_only(false).build().into();
        let asked = std::time::Instant::now();
        assert!(agent.get(address).call().is_err());
        assert!(asked.elapsed() < IMPATIENCE * 5, "{:?}", asked.elapsed());
    }

    #[test]
    fn a_redirect_is_followed_only_when_allowed() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/old");
            then.status(302).header("location", "/new");
        });
        let new = server.mock(|when, then| {
            when.path("/new");
            then.status(200);
        });
        let status = |max_redirects| {
            // The pretend server has no certificate.
            let config = large_download_config(max_redirects).https_only(false);
            let agent: Agent = config.build().into();
            agent.get(server.url("/old")).call().unwrap().status()
        };
        assert_eq!(status(0), 302);
        new.assert_calls(0);
        assert_eq!(status(10), 200);
        new.assert_calls(1);
    }
}
