//! Strava's API (developers.strava.com, checked 2026-12-15), with the rider's own Strava
//! API application: its Client ID in settings, its client secret and the connection's
//! tokens in the keychain.
//!
//! - Connecting: the browser opens `https://www.strava.com/oauth/authorize` asking for
//!   `activity:write`, and Strava sends the rider back to a one-off page on this computer
//!   (`localhost` is allowed as a redirect) with a code, exchanged at
//!   `POST https://www.strava.com/oauth/token` for an access token (six hours) and a
//!   refresh token.
//! - Refreshing: the same endpoint with `grant_type=refresh_token`. Each answer may carry a
//!   new refresh token and the old one stops working, so the new tokens are saved before
//!   they're used.
//! - Uploading: `POST https://www.strava.com/api/v3/uploads` (multipart: `file`,
//!   `data_type=fit`, `name`, `external_id`, `trainer=1`), then
//!   `GET /api/v3/uploads/{id}` about once a second until it has an `activity_id` or an
//!   `error`. A file Strava has already is an error "... duplicate of activity N".
//! - Disconnecting: `POST https://www.strava.com/oauth/revoke` (Basic auth with the Client
//!   ID and secret), then the tokens are removed from the keychain.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::error::{response_message, status_error, unreached, Service, SyncError};
use super::http::{Auth, Body, FilePart, FormValue, Request, Response, Transport};
use super::{read_secret, write_secret, RideUpload};
use crate::secrets::{Secret, SecretName, SecretStore};

pub const AUTHORIZE_URL: &str = "https://www.strava.com/oauth/authorize";
pub const TOKEN_URL: &str = "https://www.strava.com/oauth/token";
pub const REVOKE_URL: &str = "https://www.strava.com/oauth/revoke";
pub const UPLOADS_URL: &str = "https://www.strava.com/api/v3/uploads";
/// All the app asks for: uploading the rider's rides.
pub const SCOPE: &str = "activity:write";

const SERVICE: Service = Service::Strava;
/// Refresh the access token when it has less than this long left (seconds).
const REFRESH_MARGIN: i64 = 300;

/// The connection's tokens, as kept in the keychain (as JSON, in one item, so the access
/// and refresh tokens can't get out of step).
#[derive(Clone, PartialEq)]
pub struct Tokens {
    pub access: Secret,
    pub refresh: Secret,
    /// When the access token expires, in seconds since 1970.
    pub expires_at: i64,
    /// The scopes the rider granted.
    pub scope: String,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("expires_at", &self.expires_at)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize)]
struct StoredTokens {
    access_token: String,
    refresh_token: String,
    expires_at: i64,
    scope: String,
}

impl Tokens {
    pub(crate) fn to_secret(&self) -> Secret {
        let stored = StoredTokens {
            access_token: self.access.expose().to_string(),
            refresh_token: self.refresh.expose().to_string(),
            expires_at: self.expires_at,
            scope: self.scope.clone(),
        };
        Secret::new(serde_json::to_string(&stored).unwrap_or_default())
    }

    fn from_secret(secret: &Secret) -> Option<Tokens> {
        let stored: StoredTokens = serde_json::from_str(secret.expose()).ok()?;
        Some(Tokens {
            access: Secret::new(stored.access_token),
            refresh: Secret::new(stored.refresh_token),
            expires_at: stored.expires_at,
            scope: stored.scope,
        })
    }
}

/// Where an upload is.
#[derive(Debug, Clone, PartialEq)]
pub enum StravaUpload {
    /// Strava is still processing upload `id`.
    Processing(u64),
    /// The activity is ready.
    Ready(u64),
    /// Strava already had this ride, as this activity.
    Duplicate(u64),
    /// Strava couldn't make an activity from it: why.
    Failed(String),
}

/// Strava, as the app uses it.
pub struct Strava {
    transport: Arc<dyn Transport>,
    secrets: Arc<dyn SecretStore>,
    client_id: Option<u64>,
}

impl Strava {
    pub fn new(
        transport: Arc<dyn Transport>,
        secrets: Arc<dyn SecretStore>,
        client_id: Option<u64>,
    ) -> Self {
        Self {
            transport,
            secrets,
            client_id,
        }
    }

    /// The page that asks the rider to let the app upload, sending them back to
    /// `redirect_uri` with `state`.
    pub fn authorize_url(client_id: u64, redirect_uri: &str, state: &str) -> String {
        let mut url = reqwest::Url::parse(AUTHORIZE_URL).expect("a valid URL");
        url.query_pairs_mut()
            .append_pair("client_id", &client_id.to_string())
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("approval_prompt", "auto")
            .append_pair("scope", SCOPE)
            .append_pair("state", state);
        url.to_string()
    }

    async fn send(&self, request: Request) -> Result<Response, SyncError> {
        self.transport
            .send(request)
            .await
            .map_err(|why| unreached(SERVICE, why))
    }

    /// The Client ID and secret.
    async fn app(&self) -> Result<(u64, Secret), SyncError> {
        let client_id = self.client_id.ok_or(SyncError::NoClientId)?;
        let secret = read_secret(&self.secrets, SecretName::StravaClientSecret)
            .await?
            .ok_or(SyncError::NoClientSecret)?;
        Ok((client_id, secret))
    }

    /// The saved tokens, if Strava is connected.
    pub async fn tokens(&self) -> Result<Option<Tokens>, SyncError> {
        let saved = read_secret(&self.secrets, SecretName::StravaConnection).await?;
        Ok(saved.as_ref().and_then(Tokens::from_secret))
    }

    async fn token_request(&self, fields: Vec<(&str, FormValue)>) -> Result<Response, SyncError> {
        let (client_id, client_secret) = self.app().await?;
        let mut form = vec![
            (
                "client_id".to_string(),
                FormValue::Plain(client_id.to_string()),
            ),
            (
                "client_secret".to_string(),
                FormValue::Secret(client_secret),
            ),
        ];
        form.extend(fields.into_iter().map(|(n, v)| (n.to_string(), v)));
        self.send(Request::post(TOKEN_URL).body(Body::Form(form)))
            .await
    }

    /// Exchange the code Strava sent back for tokens, and save them. `granted` is the
    /// scope list the redirect carried.
    pub async fn connect(&self, code: &str, granted: &str) -> Result<(), SyncError> {
        if !has_scope(granted, SCOPE) {
            return Err(SyncError::Connect(
                "Strava wasn't allowed to take uploads: connect again and leave \"Upload your \
                 activities\" ticked"
                    .to_string(),
            ));
        }
        let response = self
            .token_request(vec![
                ("code", FormValue::Secret(Secret::new(code.to_string()))),
                (
                    "grant_type",
                    FormValue::Plain("authorization_code".to_string()),
                ),
            ])
            .await?;
        if !(200..300).contains(&response.status) {
            return Err(match response.status {
                400 | 401 | 403 => SyncError::Connect(format!(
                    "Strava refused the connection ({}); check the Client ID and client secret",
                    response_message(&response)
                )),
                _ => status_error(SERVICE, &response),
            });
        }
        let tokens = read_tokens(&response.body, Some(granted))?;
        write_secret(
            &self.secrets,
            SecretName::StravaConnection,
            Some(tokens.to_secret()),
        )
        .await
    }

    /// An access token good for a few minutes at least, refreshed (and the new tokens
    /// saved) if it's about to expire. `now` is seconds since 1970.
    pub async fn access_token(&self, now: i64) -> Result<Secret, SyncError> {
        let tokens = self.tokens().await?.ok_or(SyncError::NotConnected)?;
        if tokens.expires_at - now > REFRESH_MARGIN {
            return Ok(tokens.access);
        }
        let response = self
            .token_request(vec![
                ("grant_type", FormValue::Plain("refresh_token".to_string())),
                ("refresh_token", FormValue::Secret(tokens.refresh.clone())),
            ])
            .await?;
        if !(200..300).contains(&response.status) {
            return Err(match response.status {
                400 | 401 => SyncError::KeyRefused(SERVICE),
                _ => status_error(SERVICE, &response),
            });
        }
        let mut fresh = read_tokens(&response.body, None)?;
        if fresh.scope.is_empty() {
            fresh.scope = tokens.scope;
        }
        write_secret(
            &self.secrets,
            SecretName::StravaConnection,
            Some(fresh.to_secret()),
        )
        .await?;
        Ok(fresh.access)
    }

    /// Upload the ride's `.fit`.
    pub async fn upload(&self, ride: &RideUpload, now: i64) -> Result<StravaUpload, SyncError> {
        let token = self.access_token(now).await?;
        let request = Request::post(UPLOADS_URL)
            .auth(Auth::Bearer(token))
            .body(Body::Multipart {
                fields: vec![
                    ("data_type".to_string(), "fit".to_string()),
                    ("name".to_string(), ride.name.clone()),
                    ("external_id".to_string(), ride.external_id.clone()),
                    ("trainer".to_string(), "1".to_string()),
                ],
                file: FilePart {
                    field: "file".to_string(),
                    file_name: ride.file_name.clone(),
                    bytes: ride.fit.clone(),
                },
            });
        let response = self.send(request).await?;
        self.read_upload(&response)
    }

    /// Where upload `id` is.
    pub async fn check_upload(&self, id: u64, now: i64) -> Result<StravaUpload, SyncError> {
        let token = self.access_token(now).await?;
        let request = Request::get(format!("{UPLOADS_URL}/{id}")).auth(Auth::Bearer(token));
        let response = self.send(request).await?;
        self.read_upload(&response)
    }

    fn read_upload(&self, response: &Response) -> Result<StravaUpload, SyncError> {
        #[derive(Deserialize)]
        struct Upload {
            id: Option<u64>,
            id_str: Option<String>,
            error: Option<String>,
            status: Option<String>,
            activity_id: Option<u64>,
        }
        let upload = serde_json::from_slice::<Upload>(&response.body).ok();
        // A 400 can carry an upload with its error (a duplicate, a bad file).
        let upload = match (response.status, upload) {
            (200..=299, Some(upload)) => upload,
            (400, Some(upload)) if upload.error.is_some() => upload,
            (200..=299, None) => {
                return Err(SyncError::Unreadable(
                    SERVICE,
                    "the upload's status wasn't in it".to_string(),
                ))
            }
            _ => return Err(status_error(SERVICE, response)),
        };
        if let Some(activity) = upload.activity_id {
            return Ok(StravaUpload::Ready(activity));
        }
        if let Some(error) = upload.error.filter(|e| !e.trim().is_empty()) {
            return Ok(match duplicate_of(&error) {
                Some(activity) => StravaUpload::Duplicate(activity),
                None => StravaUpload::Failed(plain_text(&error)),
            });
        }
        let status = upload.status.unwrap_or_default();
        if status.contains("deleted") {
            return Ok(StravaUpload::Failed(
                "the activity was deleted on Strava".to_string(),
            ));
        }
        if status.contains("error") {
            return Ok(StravaUpload::Failed(plain_text(&status)));
        }
        upload
            .id
            .or_else(|| upload.id_str.and_then(|s| s.parse().ok()))
            .map(StravaUpload::Processing)
            .ok_or_else(|| SyncError::Unreadable(SERVICE, "the upload had no id".to_string()))
    }

    /// Revoke the connection on Strava and forget its tokens. The tokens are forgotten
    /// even if Strava can't be reached; then the warning says so.
    pub async fn disconnect(&self) -> Result<Option<String>, SyncError> {
        let Some(tokens) = self.tokens().await? else {
            return Ok(None);
        };
        let warning = match self.app().await {
            Ok((client_id, secret)) => {
                let request = Request::post(REVOKE_URL)
                    .auth(Auth::Basic {
                        user: client_id.to_string(),
                        password: secret,
                    })
                    .body(Body::Form(vec![
                        ("token".to_string(), FormValue::Secret(tokens.refresh)),
                        (
                            "token_type_hint".to_string(),
                            FormValue::Plain("refresh_token".to_string()),
                        ),
                    ]));
                match self.send(request).await {
                    Ok(response) if response.status == 200 => None,
                    Ok(response) => Some(status_error(SERVICE, &response).to_string()),
                    Err(e) => Some(e.to_string()),
                }
            }
            Err(e) => Some(e.to_string()),
        };
        write_secret(&self.secrets, SecretName::StravaConnection, None).await?;
        Ok(warning)
    }
}

/// A Strava client secret as pasted, trimmed, or why it can't be one.
pub fn check_client_secret(pasted: &str) -> Result<Secret, String> {
    let secret = pasted.trim();
    if secret.is_empty() {
        return Err("Paste the client secret first.".to_string());
    }
    if secret.len() < 20 || !secret.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(
            "That isn't a Strava client secret: copy the whole Client Secret from your API \
             application's page, with no spaces."
                .to_string(),
        );
    }
    Ok(Secret::new(secret))
}

/// A Client ID as typed, or why it can't be one.
pub fn check_client_id(typed: &str) -> Result<Option<u64>, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    match typed.parse::<u64>() {
        Ok(id) if id > 0 => Ok(Some(id)),
        _ => Err("The Client ID is the number on your API application's page.".to_string()),
    }
}

/// Whether the space- or comma-separated `list` has `scope`.
fn has_scope(list: &str, scope: &str) -> bool {
    list.split([' ', ',']).any(|s| s.trim() == scope)
}

/// Tokens from a token response.
fn read_tokens(body: &[u8], granted: Option<&str>) -> Result<Tokens, SyncError> {
    #[derive(Deserialize)]
    struct TokenResponse {
        access_token: String,
        refresh_token: String,
        expires_at: i64,
        scope: Option<String>,
    }
    let answer: TokenResponse = serde_json::from_slice(body)
        .map_err(|e| SyncError::Unreadable(SERVICE, format!("no tokens in it: {e}")))?;
    Ok(Tokens {
        access: Secret::new(answer.access_token),
        refresh: Secret::new(answer.refresh_token),
        expires_at: answer.expires_at,
        scope: answer
            .scope
            .or_else(|| granted.map(str::to_string))
            .unwrap_or_default(),
    })
}

/// The activity in an error like "Ride.fit duplicate of activity 21234316" (which may be
/// a link).
fn duplicate_of(error: &str) -> Option<u64> {
    let rest = &error[error.find("duplicate of")? + "duplicate of".len()..];
    let start = rest.find(|c: char| c.is_ascii_digit())?;
    let digits: String = rest[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Text with any HTML tags taken out.
fn plain_text(text: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemorySecrets;
    use crate::sync::http::fake::{json, status, FakeTransport};
    use crate::sync::http::{Method, Unreached};
    use chrono::NaiveDate;

    const NOW: i64 = 1_800_000_000;

    fn strava(
        answers: Vec<Result<Response, Unreached>>,
        expires_at: i64,
    ) -> (Strava, Arc<FakeTransport>, Arc<MemorySecrets>) {
        let transport = Arc::new(FakeTransport::answering(answers));
        let secrets = Arc::new(MemorySecrets::with(
            SecretName::StravaClientSecret,
            "client-secret",
        ));
        let tokens = Tokens {
            access: Secret::new("access-1"),
            refresh: Secret::new("refresh-1"),
            expires_at,
            scope: "activity:write".to_string(),
        };
        secrets
            .set(SecretName::StravaConnection, &tokens.to_secret())
            .unwrap();
        (
            Strava::new(transport.clone(), secrets.clone(), Some(12345)),
            transport,
            secrets,
        )
    }

    fn ride() -> RideUpload {
        RideUpload {
            name: "Sweet spot".to_string(),
            external_id: "indoor-ride-20261215T234741Z".to_string(),
            file_name: "ride.fit".to_string(),
            fit: vec![9; 10],
            paired_event_id: Some(4242),
            local_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
        }
    }

    fn form_value<'a>(request: &'a Request, name: &str) -> Option<&'a FormValue> {
        match &request.body {
            Body::Form(fields) => fields.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            _ => None,
        }
    }

    #[test]
    fn the_connect_page_asks_only_to_upload() {
        let url = Strava::authorize_url(12345, "http://127.0.0.1:50123/strava", "st4te");
        assert!(
            url.starts_with("https://www.strava.com/oauth/authorize?"),
            "{url}"
        );
        let parsed = reqwest::Url::parse(&url).unwrap();
        let pairs: Vec<(String, String)> = parsed
            .query_pairs()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("client_id"), Some("12345"));
        assert_eq!(get("redirect_uri"), Some("http://127.0.0.1:50123/strava"));
        assert_eq!(get("response_type"), Some("code"));
        assert_eq!(get("scope"), Some("activity:write"));
        assert_eq!(get("state"), Some("st4te"));
    }

    #[tokio::test]
    async fn a_fresh_token_uploads_the_file_as_a_trainer_ride() {
        let (strava, transport, _) = strava(
            vec![status(
                201,
                r#"{"id":123456,"id_str":"123456","external_id":"x.fit","error":null,"status":"Your activity is still being processed.","activity_id":null}"#,
            )],
            NOW + 3600,
        );

        let upload = strava.upload(&ride(), NOW).await.unwrap();

        assert_eq!(upload, StravaUpload::Processing(123456));
        let sent = transport.requests();
        assert_eq!(sent.len(), 1, "no refresh needed");
        assert_eq!(sent[0].url, UPLOADS_URL);
        assert_eq!(sent[0].auth, Auth::Bearer(Secret::new("access-1")));
        match &sent[0].body {
            Body::Multipart { fields, file } => {
                let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
                assert_eq!(get("data_type"), Some("fit"));
                assert_eq!(get("name"), Some("Sweet spot"));
                assert_eq!(get("external_id"), Some("indoor-ride-20261215T234741Z"));
                assert_eq!(get("trainer"), Some("1"));
                assert_eq!(file.field, "file");
                assert_eq!(file.bytes.len(), 10);
            }
            other => panic!("not multipart: {other:?}"),
        }
    }

    #[tokio::test]
    async fn an_expiring_token_is_refreshed_and_the_new_tokens_saved_first() {
        let (strava, transport, secrets) = strava(
            vec![
                json(
                    r#"{"token_type":"Bearer","access_token":"access-2","expires_at":1800021600,"expires_in":21600,"refresh_token":"refresh-2"}"#,
                ),
                status(
                    201,
                    r#"{"id":7,"error":null,"status":"Your activity is still being processed.","activity_id":null}"#,
                ),
            ],
            NOW + 60,
        );

        strava.upload(&ride(), NOW).await.unwrap();

        let sent = transport.requests();
        assert_eq!(sent[0].url, TOKEN_URL);
        assert_eq!(sent[0].method, Method::Post);
        assert_eq!(
            form_value(&sent[0], "grant_type"),
            Some(&FormValue::Plain("refresh_token".to_string()))
        );
        assert_eq!(
            form_value(&sent[0], "refresh_token"),
            Some(&FormValue::Secret(Secret::new("refresh-1")))
        );
        assert_eq!(
            form_value(&sent[0], "client_secret"),
            Some(&FormValue::Secret(Secret::new("client-secret")))
        );
        assert_eq!(sent[1].auth, Auth::Bearer(Secret::new("access-2")));
        let saved =
            Tokens::from_secret(&secrets.get(SecretName::StravaConnection).unwrap().unwrap())
                .unwrap();
        assert_eq!(saved.refresh, Secret::new("refresh-2"));
        assert_eq!(saved.expires_at, 1_800_021_600);
        assert_eq!(saved.scope, "activity:write", "kept from before");
    }

    #[tokio::test]
    async fn a_refused_refresh_means_connect_again() {
        let (strava, _, _) = strava(
            vec![status(
                400,
                r#"{"message":"Bad Request","errors":[{"resource":"RefreshToken","field":"refresh_token","code":"invalid"}]}"#,
            )],
            NOW - 10,
        );
        assert_eq!(
            strava.upload(&ride(), NOW).await,
            Err(SyncError::KeyRefused(Service::Strava))
        );
    }

    #[tokio::test]
    async fn processing_ends_ready_duplicate_or_failed() {
        let (strava, transport, _) = strava(
            vec![
                json(
                    r#"{"id":7,"error":null,"status":"Your activity is still being processed.","activity_id":null}"#,
                ),
                json(
                    r#"{"id":7,"error":null,"status":"Your activity is ready.","activity_id":153243126}"#,
                ),
                json(
                    r#"{"id":7,"error":"ride.fit duplicate of <a href='/activities/21234316' target='_blank'>activity 21234316</a>","status":"There was an error processing your activity.","activity_id":null}"#,
                ),
                json(
                    r#"{"id":7,"error":"<p>Improperly formatted data.</p>","status":"There was an error processing your activity.","activity_id":null}"#,
                ),
                status(
                    400,
                    r#"{"id":8,"error":"ride.fit duplicate of activity 99","status":"There was an error processing your activity.","activity_id":null}"#,
                ),
            ],
            NOW + 3600,
        );
        assert_eq!(
            strava.check_upload(7, NOW).await,
            Ok(StravaUpload::Processing(7))
        );
        assert_eq!(
            strava.check_upload(7, NOW).await,
            Ok(StravaUpload::Ready(153_243_126))
        );
        assert_eq!(
            strava.check_upload(7, NOW).await,
            Ok(StravaUpload::Duplicate(21_234_316))
        );
        assert_eq!(
            strava.check_upload(7, NOW).await,
            Ok(StravaUpload::Failed(
                "Improperly formatted data.".to_string()
            ))
        );
        assert_eq!(
            strava.upload(&ride(), NOW).await,
            Ok(StravaUpload::Duplicate(99))
        );
        assert_eq!(
            transport.requests()[0].url,
            "https://www.strava.com/api/v3/uploads/7"
        );
    }

    #[tokio::test]
    async fn not_connected_or_no_secret_sends_nothing() {
        let transport = Arc::new(FakeTransport::default());
        let secrets = Arc::new(MemorySecrets::default());
        let strava = Strava::new(transport.clone(), secrets.clone(), Some(1));
        assert_eq!(
            strava.upload(&ride(), NOW).await,
            Err(SyncError::NotConnected)
        );
        assert_eq!(
            strava.connect("code", "read,activity:write").await,
            Err(SyncError::NoClientSecret)
        );
        let no_id = Strava::new(transport.clone(), secrets, None);
        assert_eq!(
            no_id.connect("code", "activity:write").await,
            Err(SyncError::NoClientId)
        );
        assert!(transport.requests().is_empty());
    }

    #[tokio::test]
    async fn connecting_exchanges_the_code_and_keeps_the_tokens() {
        let transport = Arc::new(FakeTransport::answering(vec![json(
            r#"{"token_type":"Bearer","expires_at":1800021600,"expires_in":21600,"refresh_token":"r","access_token":"a","athlete":{"id":1}}"#,
        )]));
        let secrets = Arc::new(MemorySecrets::with(SecretName::StravaClientSecret, "s"));
        let strava = Strava::new(transport.clone(), secrets.clone(), Some(12345));

        strava
            .connect("the-code", "read,activity:write")
            .await
            .unwrap();

        let sent = &transport.requests()[0];
        assert_eq!(
            form_value(sent, "code"),
            Some(&FormValue::Secret(Secret::new("the-code")))
        );
        assert_eq!(
            form_value(sent, "grant_type"),
            Some(&FormValue::Plain("authorization_code".to_string()))
        );
        let tokens = strava.tokens().await.unwrap().unwrap();
        assert_eq!(tokens.access, Secret::new("a"));
        assert_eq!(tokens.scope, "read,activity:write");
        assert!(!format!("{tokens:?}").contains("\"a\""));
    }

    #[tokio::test]
    async fn a_connection_without_upload_permission_is_refused_before_any_request() {
        let transport = Arc::new(FakeTransport::default());
        let secrets = Arc::new(MemorySecrets::with(SecretName::StravaClientSecret, "s"));
        let strava = Strava::new(transport.clone(), secrets, Some(12345));
        let err = strava.connect("code", "read").await.unwrap_err();
        assert!(err.to_string().contains("Upload your activities"), "{err}");
        assert!(transport.requests().is_empty());
    }

    #[tokio::test]
    async fn disconnecting_revokes_and_forgets_even_offline() {
        let (strava, transport, secrets) = strava(
            vec![Err(Unreached::Failed("no connection".to_string()))],
            NOW + 3600,
        );
        let warning = strava.disconnect().await.unwrap();
        assert!(warning.unwrap().contains("no connection"));
        assert_eq!(secrets.get(SecretName::StravaConnection).unwrap(), None);
        let sent = &transport.requests()[0];
        assert_eq!(sent.url, REVOKE_URL);
        assert_eq!(
            sent.auth,
            Auth::Basic {
                user: "12345".to_string(),
                password: Secret::new("client-secret")
            }
        );
        assert_eq!(
            form_value(sent, "token"),
            Some(&FormValue::Secret(Secret::new("refresh-1")))
        );
    }

    #[test]
    fn a_pasted_client_secret_and_id_are_checked() {
        let secret = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(
            check_client_secret(&format!("  {secret}\n")).unwrap(),
            Secret::new(secret)
        );
        assert!(check_client_secret("").unwrap_err().contains("Paste"));
        assert!(check_client_secret("abc def")
            .unwrap_err()
            .contains("isn't a Strava"));
        assert_eq!(check_client_id(" 12345 "), Ok(Some(12345)));
        assert_eq!(check_client_id(""), Ok(None));
        assert!(check_client_id("0").is_err());
        assert!(check_client_id("12a").is_err());
    }
}
