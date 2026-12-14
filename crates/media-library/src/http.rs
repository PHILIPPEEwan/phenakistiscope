//! HTTP, behind a trait, so that the tests replace the network with recorded
//! responses and never call a real API.

use std::io::Read;
use std::time::Duration;

/// Sent with every request, as MusicBrainz asks, so the services can tell who
/// calls them. See `docs/technical/external-apis.md`.
pub const USER_AGENT: &str = concat!(
    "Phenakistiscope/",
    env!("CARGO_PKG_VERSION"),
    " ( https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49 )"
);

/// The largest response read, so that a broken server can't fill the memory.
const MAX_BODY: u64 = 20 * 1024 * 1024;

/// What a server answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// The request never got an answer: no network, a DNS failure, a timeout.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct NetworkError(pub String);

/// Makes GET requests. Redirects are followed.
pub trait Http: Send + Sync {
    /// Gets `url`. With `bearer`, sends it as an `Authorization: Bearer`
    /// header, never in the URL, so that it doesn't end up in logs.
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse, NetworkError>;
}

/// HTTP over the network, with TLS.
pub struct NetworkHttp {
    agent: ureq::Agent,
}

impl NetworkHttp {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent(USER_AGENT)
            .http_status_as_error(false)
            .build()
            .into();
        Self { agent }
    }
}

impl Default for NetworkHttp {
    fn default() -> Self {
        Self::new()
    }
}

impl Http for NetworkHttp {
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse, NetworkError> {
        let mut request = self.agent.get(url).header("Accept", "application/json");
        if let Some(token) = bearer {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let mut response = request
            .call()
            .map_err(|error| NetworkError(error.to_string()))?;
        let status = response.status().as_u16();
        let mut body = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(MAX_BODY)
            .read_to_end(&mut body)
            .map_err(|error| NetworkError(error.to_string()))?;
        Ok(HttpResponse { status, body })
    }
}

/// Percent-encodes a query value.
pub(crate) fn encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_query_values() {
        assert_eq!(encode("Pioneer One"), "Pioneer%20One");
        assert_eq!(encode("Amélie & co"), "Am%C3%A9lie%20%26%20co");
        assert_eq!(encode("fr-FR"), "fr-FR");
    }
}
