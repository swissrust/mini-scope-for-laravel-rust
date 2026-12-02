//! Who may open the dashboard. The records hold what the application did for its users, so
//! nobody may unless they were let in on purpose.

use std::net::IpAddr;

use laravel::config::Section;
use laravel::http::{Next, Request, Response, middleware};

use crate::config::{MiniScopeConfig, SHORTEST_TOKEN};

/// Lets a request reach the dashboard's page when there is a way in at all: locally, or with a
/// token, from an allowed address. Anyone else gets a 404, which doesn't tell them that there is
/// a dashboard.
#[middleware]
pub async fn reach(
    config: Section<MiniScopeConfig>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if !is_reachable(&config, request.ip()) {
        laravel::abort!(404);
    }

    Ok(next.run(request).await)
}

/// Lets a request read the records when it presents `MINI_SCOPE_TOKEN` as a bearer token, or
/// while the application runs locally.
#[middleware]
pub async fn authorize(
    config: Section<MiniScopeConfig>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if !is_reachable(&config, request.ip()) {
        laravel::abort!(404);
    }

    let presented = match (token_of(&config), request.bearer_token()) {
        (Some(token), Some(presented)) => same(token, presented),
        _ => false,
    };
    if !presented && !(opens_without_a_token() && is_asked_locally(&request)) {
        tracing::warn!(target: "mini_scope", ip = %request.ip(), "refused");
        laravel::abort!(401);
    }

    Ok(next.run(request).await)
}

fn is_reachable(config: &MiniScopeConfig, ip: IpAddr) -> bool {
    (opens_without_a_token() || token_of(config).is_some())
        && config
            .allow
            .as_deref()
            .is_none_or(|allowed| is_within(ip, allowed))
}

/// The configured token, when it is long enough to be one.
pub(crate) fn token_of(config: &MiniScopeConfig) -> Option<&str> {
    config
        .token
        .as_deref()
        .map(str::trim)
        .filter(|token| token.len() >= SHORTEST_TOKEN)
}

/// Whether the application runs where only its developer reaches it: `APP_DEBUG` on, in the
/// `local` or `testing` environment. `APP_DEBUG` alone isn't enough, since it gets left on.
pub(crate) fn opens_without_a_token() -> bool {
    let app = &laravel::config::config().app;

    app.debug && matches!(app.env.as_str(), "local" | "testing")
}

/// Whether the request was made to the application under a name that is its own, and not by a
/// page on another site. Without a token, the browser is all that stands between the records
/// and a page on the internet, and such a page can point its own name at this machine (DNS
/// rebinding). The request still names the host it was made to.
fn is_asked_locally(request: &Request) -> bool {
    let host = request.host().to_ascii_lowercase();
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    let own = laravel::config::config().app.url.to_ascii_lowercase();
    let own = own.split_once("://").map_or(own.as_str(), |(_, rest)| rest);
    let own = own.split(['/', ':', '?', '#']).next().unwrap_or_default();

    let known = host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<IpAddr>().is_ok()
        || host == own;
    let from_another_site = request.header("sec-fetch-site") == Some("cross-site")
        || request
            .header("origin")
            .is_some_and(|origin| !origin.eq_ignore_ascii_case(&request.origin()));

    known && !from_another_site
}

/// Compares without telling, by how long it takes, where the tokens differ.
fn same(expected: &str, presented: &str) -> bool {
    expected.len() == presented.len()
        && expected
            .bytes()
            .zip(presented.bytes())
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0
}

/// Whether an address is one of the addresses or in one of the networks of a list. An entry
/// that can't be read allows nobody.
fn is_within(ip: IpAddr, allowed: &str) -> bool {
    allowed
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            let (network, prefix) = match entry.split_once('/') {
                Some((network, prefix)) => (network, prefix.parse::<u32>().ok()),
                None => (entry, Some(128)),
            };
            let (Ok(network), Some(prefix)) = (network.parse::<IpAddr>(), prefix) else {
                return false;
            };

            match (ip, network) {
                (IpAddr::V4(ip), IpAddr::V4(network)) => {
                    let prefix = prefix.min(32);
                    let mask = if prefix == 0 {
                        0
                    } else {
                        u32::MAX << (32 - prefix)
                    };
                    u32::from(ip) & mask == u32::from(network) & mask
                }
                (IpAddr::V6(ip), IpAddr::V6(network)) => {
                    let prefix = prefix.min(128);
                    let mask = if prefix == 0 {
                        0
                    } else {
                        u128::MAX << (128 - prefix)
                    };
                    u128::from(ip) & mask == u128::from(network) & mask
                }
                _ => false,
            }
        })
}

#[cfg(test)]
mod tests {
    use super::{is_within, same};

    #[test]
    fn addresses_are_matched_against_addresses_and_networks() {
        let ip = |text: &str| text.parse().expect("an address");

        assert!(is_within(ip("203.0.113.7"), "198.51.100.1, 203.0.113.7"));
        assert!(is_within(ip("10.1.2.3"), "10.0.0.0/8"));
        assert!(!is_within(ip("11.1.2.3"), "10.0.0.0/8"));
        assert!(is_within(ip("2001:db8::1"), "2001:db8::/32"));
        assert!(!is_within(ip("203.0.113.7"), "nonsense"));
        assert!(!is_within(ip("203.0.113.7"), ""));
    }

    #[test]
    fn tokens_are_compared_whole() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
    }
}
