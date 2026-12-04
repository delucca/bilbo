use std::net::IpAddr;
use std::time::Instant;

use bilbo_settings::edit::{self, Within};
use ureq::Proxy;
use ureq::ProxyProtocol;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Error};

use crate::fetch::{Body, Chain, Fault, Fetch, Head};
use crate::keys::FetchBounds;
use crate::origin;

const ACCEPT: &str = "text/html, application/xhtml+xml, text/markdown;q=0.9, text/plain;q=0.8, application/pdf;q=0.8, */*;q=0.1";

pub struct Ureq {
    bounds: FetchBounds,
    version: String,
}

impl Ureq {
    pub fn new(bounds: FetchBounds, version: &str) -> Self {
        Self {
            bounds,
            version: version.to_owned(),
        }
    }

    fn agent(&self, loopback: bool) -> Agent {
        let mut config = Config::builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .user_agent(format!("bilbo/{}", self.version))
            .accept(ACCEPT)
            .accept_encoding("identity")
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            );
        if loopback {
            config = config.proxy(None);
        }
        Agent::new_with_config(config.build())
    }
}

fn is_loopback(url: &str) -> bool {
    let Ok(uri) = url.parse::<Uri>() else {
        return false;
    };
    uri.host().is_some_and(|host| {
        host.trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
    })
}

fn may_leave(proxy: Option<&Proxy>, url: &str) -> Result<(), Fault> {
    let (Some(proxy), Ok(uri)) = (proxy, url.parse::<Uri>()) else {
        return Ok(());
    };
    let usable = matches!(proxy.protocol(), ProxyProtocol::Http | ProxyProtocol::Https);
    if usable || proxy.is_no_proxy(&uri) {
        Ok(())
    } else {
        Err(Fault::Route)
    }
}

fn fields(response: &ureq::http::Response<ureq::Body>, name: &str) -> Vec<Vec<u8>> {
    response
        .headers()
        .get_all(name)
        .iter()
        .map(|value| value.as_bytes().to_vec())
        .collect()
}

pub fn fault(error: &Error, https: bool) -> Fault {
    match error {
        Error::BadUri(_) | Error::Http(_) => Fault::NotAUrl,
        Error::HostNotFound => Fault::HostNotFound,
        Error::Timeout(_) => Fault::Timeout,
        Error::Tls(_) | Error::Rustls(_) | Error::Pem(_) | Error::TlsRequired => {
            Fault::Secure(error.to_string())
        }
        Error::Io(io) if https && io.kind() == std::io::ErrorKind::InvalidData => {
            Fault::Secure(io.get_ref().map_or_else(
                || bilbo_settings::fault::words(io),
                std::string::ToString::to_string,
            ))
        }
        Error::Io(io) => Fault::Connection(Some(bilbo_settings::fault::words(io))),
        Error::ConnectionFailed => Fault::Connection(None),
        _ => Fault::Request,
    }
}

struct Held {
    body: ureq::Body,
    https: bool,
    size: u64,
}

impl Body for Held {
    fn read(&mut self) -> Result<Vec<u8>, Fault> {
        match edit::take_within(self.body.as_reader(), self.size) {
            Ok(Within::Over) => Err(Fault::Over),
            Ok(Within::Bytes(bytes)) => Ok(bytes),
            Err(error) => {
                if let Some(inner) = error
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<Error>())
                {
                    return Err(match fault(inner, self.https) {
                        Fault::Request | Fault::Connection(_) => Fault::BrokeOff(inner.to_string()),
                        other => other,
                    });
                }
                if error.kind() == std::io::ErrorKind::TimedOut {
                    return Err(Fault::Timeout);
                }
                Err(Fault::BrokeOff(bilbo_settings::fault::words(&error)))
            }
        }
    }
}

struct Asking {
    agent: Agent,
    bounds: FetchBounds,
    began: Instant,
}

impl Chain for Asking {
    fn ask(&mut self, url: &str) -> Result<(Head, Box<dyn Body>), Fault> {
        let left = self
            .bounds
            .timeout
            .checked_sub(self.began.elapsed())
            .filter(|left| !left.is_zero())
            .ok_or(Fault::Timeout)?;
        let https = origin::is_https(url);
        may_leave(self.agent.config().proxy(), url)?;
        let response = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(left))
            .build()
            .call()
            .map_err(|error| fault(&error, https))?;
        let head = Head {
            status: response.status().as_u16(),
            locations: fields(&response, "location"),
            content_types: fields(&response, "content-type"),
            codings: fields(&response, "content-encoding"),
        };
        Ok((
            head,
            Box::new(Held {
                body: response.into_body(),
                https,
                size: self.bounds.size,
            }),
        ))
    }
}

impl Fetch for Ureq {
    fn begin(&self, url: &str) -> Box<dyn Chain> {
        let began = Instant::now();
        Box::new(Asking {
            agent: self.agent(is_loopback(url)),
            bounds: self.bounds.clone(),
            began,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use ureq::{Error, Timeout};

    use super::fault;
    use crate::fetch::Fault;

    #[test]
    fn each_error_of_the_crate_is_its_fault() {
        let wrapped = || {
            Error::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid peer certificate: UnknownIssuer",
            ))
        };
        assert_eq!(
            fault(&wrapped(), true),
            Fault::Secure("invalid peer certificate: UnknownIssuer".to_owned())
        );
        assert_eq!(
            fault(&wrapped(), false),
            Fault::Connection(Some("invalid peer certificate: UnknownIssuer".to_owned()))
        );
        let lookup = Error::Io(io::Error::other(
            "failed to lookup address information: no address",
        ));
        assert_eq!(
            fault(&lookup, true),
            Fault::Connection(Some(
                "failed to lookup address information: no address".to_owned()
            ))
        );
        assert_eq!(
            fault(&Error::Tls("bad handshake"), true),
            Fault::Secure("bad handshake".to_owned())
        );
        for (error, expected) in [
            (Error::BadUri("x".to_owned()), Fault::NotAUrl),
            (
                Error::Http(
                    "http://[::1"
                        .parse::<ureq::http::Uri>()
                        .expect_err("a URL the crate's parser refuses")
                        .into(),
                ),
                Fault::NotAUrl,
            ),
            (Error::HostNotFound, Fault::HostNotFound),
            (Error::TooManyRedirects, Fault::Request),
            (
                Error::TlsRequired,
                Fault::Secure("TLS required, but transport is unsecured".to_owned()),
            ),
            (Error::Timeout(Timeout::Global), Fault::Timeout),
            (Error::ConnectionFailed, Fault::Connection(None)),
            (Error::StatusCode(404), Fault::Request),
            (Error::RedirectFailed, Fault::Request),
        ] {
            assert_eq!(fault(&error, false), expected, "{error:?}");
        }
    }

    #[test]
    fn an_ask_leaves_by_the_route_the_crate_read_or_not_at_all() {
        use ureq::{Proxy, ProxyProtocol};

        use super::may_leave;

        let proxy = |protocol: ProxyProtocol, bypass: Option<&str>| {
            let mut builder = Proxy::builder(protocol)
                .host("proxy.example.org")
                .port(1080);
            if let Some(host) = bypass {
                builder = builder.no_proxy(host);
            }
            builder.build().expect("a proxy")
        };
        let url = "http://localhost:8080/a";
        assert_eq!(may_leave(None, url), Ok(()));
        for protocol in [ProxyProtocol::Http, ProxyProtocol::Https] {
            assert_eq!(may_leave(Some(&proxy(protocol, None)), url), Ok(()));
        }
        for protocol in [
            ProxyProtocol::Socks4,
            ProxyProtocol::Socks4A,
            ProxyProtocol::Socks5,
            ProxyProtocol::Socks5h,
        ] {
            assert_eq!(
                may_leave(Some(&proxy(protocol, None)), url),
                Err(Fault::Route),
                "{protocol:?}"
            );
            assert_eq!(
                may_leave(Some(&proxy(protocol, Some("localhost"))), url),
                Ok(())
            );
            assert_eq!(
                may_leave(Some(&proxy(protocol, None)), "http://[::1"),
                Ok(())
            );
        }
    }
}
