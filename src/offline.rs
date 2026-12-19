//! Offline-mode detection: classify provider/network errors and track connectivity state.

use chrono::{DateTime, Utc};

use crate::providers::ProviderError;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OfflineState {
    pub is_offline: bool,
    pub reason: Option<String>,
    pub last_checked_at: Option<String>,
}

impl OfflineState {
    pub fn online() -> Self {
        Self::default()
    }

    pub fn mark_offline(&mut self, reason: impl Into<String>, at: DateTime<Utc>) {
        self.is_offline = true;
        self.reason = Some(reason.into());
        self.last_checked_at = Some(at.to_rfc3339());
    }

    pub fn mark_online(&mut self, at: DateTime<Utc>) {
        self.is_offline = false;
        self.reason = None;
        self.last_checked_at = Some(at.to_rfc3339());
    }

    pub fn observe_success(&mut self) {
        self.mark_online(Utc::now());
    }

    pub fn observe_error(&mut self, error: &str) {
        let at = Utc::now();
        if is_network_unreachable_error(error) {
            self.mark_offline(error, at);
        } else {
            // Auth, rate-limit, and parse failures mean the network was reachable.
            self.mark_online(at);
        }
    }

    pub fn banner_text(&self) -> String {
        match self
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(reason) => format!("Offline Mode — {reason}"),
            None => "Offline Mode — addon providers are unreachable.".to_string(),
        }
    }
}

pub fn is_auth_or_rate_limit_error(error: impl AsRef<str>) -> bool {
    let text = error.as_ref().to_ascii_lowercase();
    text.contains("unauthorized")
        || text.contains("http 401")
        || text.contains("http 403")
        || text.contains("401/403")
        || text.contains("http 429")
        || text.contains("rate limit")
        || text.contains("rate-limited")
        || text.contains("too many requests")
}

pub fn is_parse_or_client_error(error: impl AsRef<str>) -> bool {
    let text = error.as_ref().to_ascii_lowercase();
    text.contains("invalid provider response")
        || text.contains("invalid input")
        || text.contains("curseforge api key is missing")
        || text.contains("wago access key is missing")
        || text.contains("resource not found")
        || text.contains("http 404")
        || text.contains("http 4")
        || text.contains("http 5")
        || (text.contains("parse") && !text.contains("failed to lookup"))
}

pub fn is_network_unreachable_error(error: impl AsRef<str>) -> bool {
    let text = error.as_ref();
    if text.trim().is_empty() {
        return false;
    }
    if is_auth_or_rate_limit_error(text) || is_parse_or_client_error(text) {
        return false;
    }

    let haystack = text.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "dns error",
        "failed to lookup",
        "no such host",
        "name or service not known",
        "nodename nor servname",
        "temporary failure in name resolution",
        "getaddrinfo",
        "failed to resolve",
        "connection refused",
        "connection reset",
        "connection abort",
        "network is unreachable",
        "host is unreachable",
        "no route to host",
        "timed out",
        "timeout",
        "tcp connect",
        "connect error",
        "failed to connect",
        "could not connect",
        "error sending request",
        "network error",
        "os error 10060",
        "os error 10061",
        "os error 10065",
        "os error 10051",
        "os error 10050",
        "os error 11001",
        "os error 11004",
        "offline",
    ];
    MARKERS.iter().any(|marker| haystack.contains(marker))
}

pub fn is_offline_provider_error(err: &ProviderError) -> bool {
    match err {
        ProviderError::Network { context, message } => {
            is_network_unreachable_error(message)
                || is_network_unreachable_error(context)
                || is_network_unreachable_error(err.to_string())
        }
        ProviderError::Io(io) => is_network_unreachable_error(io.to_string()),
        ProviderError::Unauthorized
        | ProviderError::RateLimited { .. }
        | ProviderError::Parse { .. }
        | ProviderError::HttpStatus { .. }
        | ProviderError::MissingApiKey
        | ProviderError::MissingWagoKey
        | ProviderError::NotFound(_)
        | ProviderError::InvalidInput(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ProviderError, ProviderKind};
    use chrono::TimeZone;

    fn ts() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 0).unwrap()
    }

    #[test]
    fn classifies_dns_timeout_and_connect_errors_as_offline() {
        assert!(is_network_unreachable_error(
            "Network error (GET curseforge): dns error: failed to lookup address information"
        ));
        assert!(is_network_unreachable_error(
            "error sending request for url (https://api.github.com): connection refused"
        ));
        assert!(is_network_unreachable_error(
            "tcp connect error: os error 10061"
        ));
        assert!(is_network_unreachable_error("connection timed out"));
        assert!(is_network_unreachable_error(
            "Network error (WoWI filelist): timeout"
        ));
        assert!(is_network_unreachable_error("No such host is known"));
        assert!(is_network_unreachable_error(
            std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "connection refused")
                .to_string()
        ));
    }

    #[test]
    fn auth_rate_limit_and_parse_errors_are_not_offline() {
        assert!(!is_network_unreachable_error(
            ProviderError::Unauthorized.to_string()
        ));
        assert!(!is_network_unreachable_error(
            "Provider API key or authentication was rejected (HTTP 401/403)."
        ));
        assert!(!is_network_unreachable_error(
            ProviderError::rate_limited(ProviderKind::GitHub, Some(30)).to_string()
        ));
        assert!(!is_network_unreachable_error(
            "GitHub API rate limit exceeded. Retry after 30 seconds."
        ));
        assert!(!is_network_unreachable_error(
            "Invalid provider response (GET body): expected ident at line 1"
        ));
        assert!(!is_network_unreachable_error(
            "Provider API returned HTTP 404: Resource not found"
        ));
        assert!(!is_network_unreachable_error(
            "CurseForge API key is missing. Add it in Settings."
        ));
        assert!(!is_auth_or_rate_limit_error(
            "dns error: failed to lookup address information"
        ));
    }

    #[test]
    fn provider_error_enum_classification_matches_string_rules() {
        let dns = ProviderError::Network {
            context: "GET curseforge".to_string(),
            message: "dns error: failed to lookup address information".to_string(),
        };
        assert!(is_offline_provider_error(&dns));

        let timeout = ProviderError::Network {
            context: "GET github".to_string(),
            message: "connection timed out".to_string(),
        };
        assert!(is_offline_provider_error(&timeout));

        assert!(!is_offline_provider_error(&ProviderError::Unauthorized));
        assert!(!is_offline_provider_error(&ProviderError::rate_limited(
            ProviderKind::CurseForge,
            Some(8)
        )));
        assert!(!is_offline_provider_error(&ProviderError::Parse {
            context: "GET body".to_string(),
            message: "expected value".to_string(),
        }));
        assert!(!is_offline_provider_error(&ProviderError::HttpStatus {
            status: 403,
            message: "forbidden".to_string(),
        }));
        assert!(!is_offline_provider_error(&ProviderError::HttpStatus {
            status: 429,
            message: "too many requests".to_string(),
        }));
    }

    #[test]
    fn offline_state_transitions_on_success_and_failure() {
        let mut state = OfflineState::online();
        assert!(!state.is_offline);
        assert!(state.reason.is_none());

        state.mark_offline("dns error: failed to lookup address information", ts());
        assert!(state.is_offline);
        assert!(
            state
                .reason
                .as_deref()
                .unwrap()
                .contains("failed to lookup")
        );
        let expected = ts().to_rfc3339();
        assert_eq!(state.last_checked_at.as_deref(), Some(expected.as_str()));
        assert!(state.banner_text().starts_with("Offline Mode"));

        state.mark_online(ts());
        assert!(!state.is_offline);
        assert!(state.reason.is_none());

        state.observe_error("connection refused");
        assert!(state.is_offline);

        state.observe_error("Provider API key or authentication was rejected (HTTP 401/403).");
        assert!(
            !state.is_offline,
            "401 must clear offline (network reachable)"
        );

        state.observe_error("tcp connect error");
        assert!(state.is_offline);
        state.observe_success();
        assert!(!state.is_offline);
        assert!(state.reason.is_none());
    }
}
