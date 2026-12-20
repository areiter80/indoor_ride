//! What can go wrong talking to intervals.icu or Strava, and whether trying again can help.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::http::{Response, Unreached};
use crate::secrets::SecretError;

/// Where a ride goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Service {
    Intervals,
    Strava,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Service::Intervals => "intervals.icu",
            Service::Strava => "Strava",
        }
    }
}

impl fmt::Display for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Why a request to intervals.icu or Strava didn't do its job. The messages never hold a
/// key or token.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SyncError {
    #[error("no {0} API key is saved; add it on the Uploads screen")]
    NoKey(Service),
    #[error("the Strava Client ID isn't set; add it on the Uploads screen")]
    NoClientId,
    #[error("the Strava client secret isn't saved; add it on the Uploads screen")]
    NoClientSecret,
    #[error("Strava isn't connected; connect it on the Uploads screen")]
    NotConnected,
    #[error("{}", refused_key(*.0))]
    KeyRefused(Service),
    #[error("couldn't use the keychain: {0}")]
    Keychain(SecretError),
    #[error("couldn't reach {0}: {1}")]
    Unreached(Service, String),
    #[error("{0} didn't answer in time")]
    TimedOut(Service),
    #[error("{0} has had too many requests; trying again later")]
    RateLimited(Service, Option<Duration>),
    #[error("{0} had a problem (HTTP {1})")]
    Server(Service, u16),
    #[error("{0} refused it: {1}")]
    Refused(Service, String),
    #[error("{0}'s answer couldn't be read ({1})")]
    Unreadable(Service, String),
    #[error("the ride file can't be read: {0}")]
    RideFile(String),
    #[error("{0}")]
    Connect(String),
    #[error("{0} is off; turn it on on the Uploads screen")]
    Off(Service),
    #[error("the request stopped before it finished")]
    Stopped,
}

fn refused_key(service: Service) -> &'static str {
    match service {
        Service::Intervals => "intervals.icu refused the API key; check it on the Uploads screen",
        Service::Strava => "Strava refused the connection; connect again on the Uploads screen",
    }
}

/// Whether an upload that failed this way is tried again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Retry {
    /// By itself, after a wait (at least this long, if given).
    Later(Option<Duration>),
    /// Once the rider fixes the setup (a key, the connection), or asks.
    WhenFixed,
    /// Not by itself: only if the rider asks.
    Never,
}

impl SyncError {
    pub fn retry(&self) -> Retry {
        match self {
            SyncError::NoKey(_)
            | SyncError::NoClientId
            | SyncError::NoClientSecret
            | SyncError::NotConnected
            | SyncError::KeyRefused(_)
            | SyncError::Keychain(_)
            | SyncError::Off(_) => Retry::WhenFixed,
            SyncError::RateLimited(_, wait) => Retry::Later(*wait),
            SyncError::Unreached(..)
            | SyncError::TimedOut(_)
            | SyncError::Server(..)
            | SyncError::Unreadable(..)
            | SyncError::Stopped => Retry::Later(None),
            SyncError::Refused(..) | SyncError::RideFile(_) | SyncError::Connect(_) => Retry::Never,
        }
    }
}

/// A request that got no response.
pub fn unreached(service: Service, why: Unreached) -> SyncError {
    match why {
        Unreached::TimedOut => SyncError::TimedOut(service),
        Unreached::Failed(why) => SyncError::Unreached(service, why),
    }
}

/// A response that isn't a success, as an error. Branches on the status, never on the
/// message, which is only shown.
pub fn status_error(service: Service, response: &Response) -> SyncError {
    let status = response.status;
    let json = serde_json::from_slice::<serde_json::Value>(&response.body).ok();
    match status {
        401 => SyncError::KeyRefused(service),
        // A JSON 403 is the API's; anything else is likely Cloudflare in front of it.
        403 if json.is_some() => SyncError::KeyRefused(service),
        403 | 408 | 500..=599 => SyncError::Server(service, status),
        429 => SyncError::RateLimited(service, response.retry_after),
        _ => SyncError::Refused(service, message(json.as_ref(), status)),
    }
}

/// The message in an error response, or its status.
pub fn response_message(response: &Response) -> String {
    let json = serde_json::from_slice::<serde_json::Value>(&response.body).ok();
    message(json.as_ref(), response.status)
}

/// The human message in an error body: intervals.icu's `error`, Strava's `message` and its
/// `errors`, or the status.
fn message(json: Option<&serde_json::Value>, status: u16) -> String {
    let text = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(|m| m.as_str())
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string)
    };
    let Some(json) = json else {
        return format!("HTTP {status}");
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(error) = text(json, "error").or_else(|| text(json, "message")) {
        parts.push(error);
    }
    if let Some(errors) = json.get("errors").and_then(|e| e.as_array()) {
        for e in errors {
            let fields: Vec<String> = ["resource", "field", "code"]
                .iter()
                .filter_map(|k| text(e, k))
                .collect();
            if !fields.is_empty() {
                parts.push(fields.join(" "));
            }
        }
    }
    if parts.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("{} (HTTP {status})", parts.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(status: u16, body: &str) -> Response {
        Response::new(status, body)
    }

    #[test]
    fn statuses_become_errors_by_code_not_message() {
        let service = Service::Intervals;
        assert_eq!(
            status_error(
                service,
                &response(401, r#"{"status":401,"error":"Unauthorized"}"#)
            ),
            SyncError::KeyRefused(service)
        );
        assert_eq!(
            status_error(service, &response(403, "<html>Just a moment...</html>")),
            SyncError::Server(service, 403)
        );
        assert_eq!(
            status_error(service, &response(503, "")),
            SyncError::Server(service, 503)
        );
        let mut busy = response(429, "{}");
        busy.retry_after = Some(Duration::from_secs(370));
        assert_eq!(
            status_error(service, &busy),
            SyncError::RateLimited(service, Some(Duration::from_secs(370)))
        );
        assert_eq!(
            status_error(service, &response(422, r#"{"error":"Invalid file"}"#)),
            SyncError::Refused(service, "Invalid file (HTTP 422)".to_string())
        );
        assert_eq!(
            status_error(
                Service::Strava,
                &response(
                    400,
                    r#"{"message":"Bad Request","errors":[{"resource":"Upload","field":"data","code":"empty"}]}"#
                )
            ),
            SyncError::Refused(
                Service::Strava,
                "Bad Request; Upload data empty (HTTP 400)".to_string()
            )
        );
    }

    #[test]
    fn setup_problems_wait_for_the_rider_and_refusals_are_final() {
        assert_eq!(
            SyncError::NoKey(Service::Intervals).retry(),
            Retry::WhenFixed
        );
        assert_eq!(
            SyncError::KeyRefused(Service::Strava).retry(),
            Retry::WhenFixed
        );
        assert_eq!(
            SyncError::TimedOut(Service::Strava).retry(),
            Retry::Later(None)
        );
        assert_eq!(
            SyncError::RateLimited(Service::Intervals, Some(Duration::from_secs(9))).retry(),
            Retry::Later(Some(Duration::from_secs(9)))
        );
        assert_eq!(
            SyncError::Refused(Service::Intervals, "x".into()).retry(),
            Retry::Never
        );
        assert_eq!(
            SyncError::KeyRefused(Service::Intervals).to_string(),
            "intervals.icu refused the API key; check it on the Uploads screen"
        );
    }
}
