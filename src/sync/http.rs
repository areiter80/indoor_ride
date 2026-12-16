//! HTTPS for the uploads: a request described as data, sent by a [`Transport`] (reqwest in
//! the app, a fake in tests). Keys and tokens travel as [`Secret`]s, so a request's `Debug`
//! never shows them, and a file's bytes show only as their count.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::HeaderValue;

use crate::secrets::Secret;

/// GET or POST: all the uploads need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// How a request proves who it's from.
#[derive(Debug, Clone, PartialEq)]
pub enum Auth {
    None,
    /// HTTP Basic, e.g. intervals.icu's `API_KEY` and the key.
    Basic {
        user: String,
        password: Secret,
    },
    /// `Authorization: Bearer`, e.g. a Strava access token.
    Bearer(Secret),
}

/// A form field's value: plain, or a secret that must never be printed.
#[derive(Debug, Clone, PartialEq)]
pub enum FormValue {
    Plain(String),
    Secret(Secret),
}

impl FormValue {
    fn expose(&self) -> &str {
        match self {
            FormValue::Plain(text) => text,
            FormValue::Secret(secret) => secret.expose(),
        }
    }
}

/// A file sent as one part of a multipart form.
#[derive(Clone, PartialEq)]
pub struct FilePart {
    pub field: String,
    pub file_name: String,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for FilePart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilePart")
            .field("field", &self.field)
            .field("file_name", &self.file_name)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// What a request carries.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Empty,
    /// `application/x-www-form-urlencoded`.
    Form(Vec<(String, FormValue)>),
    /// `multipart/form-data`: text fields and one file.
    Multipart {
        fields: Vec<(String, String)>,
        file: FilePart,
    },
    /// `application/json`.
    Json(String),
}

/// One HTTPS request.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: Method,
    /// Without the query.
    pub url: String,
    pub query: Vec<(String, String)>,
    pub auth: Auth,
    pub body: Body,
}

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            query: Vec::new(),
            auth: Auth::None,
            body: Body::Empty,
        }
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self {
            method: Method::Post,
            ..Self::get(url)
        }
    }

    pub fn query(mut self, name: &str, value: impl Into<String>) -> Self {
        self.query.push((name.to_string(), value.into()));
        self
    }

    pub fn auth(mut self, auth: Auth) -> Self {
        self.auth = auth;
        self
    }

    pub fn body(mut self, body: Body) -> Self {
        self.body = body;
        self
    }

    /// The value of query parameter `name`, for tests.
    pub fn query_value(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// An HTTP response.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub status: u16,
    /// The `retry-after` header, if it gave whole seconds.
    pub retry_after: Option<Duration>,
    pub body: Vec<u8>,
}

impl Response {
    /// A response with a JSON or text body, for tests.
    pub fn new(status: u16, body: &str) -> Self {
        Self {
            status,
            retry_after: None,
            body: body.as_bytes().to_vec(),
        }
    }
}

/// Why no response came back.
#[derive(Debug, Clone, PartialEq)]
pub enum Unreached {
    /// No answer in time.
    TimedOut,
    /// No connection, or it broke.
    Failed(String),
}

/// Sends requests.
#[async_trait]
pub trait Transport: Send + Sync {
    async fn send(&self, request: Request) -> Result<Response, Unreached>;
}

/// HTTPS with reqwest and rustls, checking certificates the way the OS does.
pub struct Https {
    client: reqwest::Client,
}

impl Https {
    pub fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .user_agent(concat!("indoor-ride/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("the HTTPS client couldn't start ({e})"))?;
        Ok(Self { client })
    }
}

#[async_trait]
impl Transport for Https {
    async fn send(&self, request: Request) -> Result<Response, Unreached> {
        let host = reqwest::Url::parse(&request.url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_string))
            .unwrap_or_else(|| "the server".to_string());
        let unreached = |e: reqwest::Error| {
            if e.is_timeout() {
                Unreached::TimedOut
            } else if e.is_connect() {
                Unreached::Failed(format!(
                    "no connection to {host}; check the internet connection"
                ))
            } else {
                Unreached::Failed(e.without_url().to_string())
            }
        };
        let mut builder = match request.method {
            Method::Get => self.client.get(&request.url),
            Method::Post => self.client.post(&request.url),
        };
        if !request.query.is_empty() {
            let mut url = reqwest::Url::parse(&request.url)
                .map_err(|e| Unreached::Failed(format!("a bad address ({e})")))?;
            url.query_pairs_mut().extend_pairs(&request.query);
            builder = match request.method {
                Method::Get => self.client.get(url),
                Method::Post => self.client.post(url),
            };
        }
        match &request.auth {
            Auth::None => {}
            Auth::Basic { user, password } => {
                builder = builder.basic_auth(user, Some(password.expose()));
            }
            Auth::Bearer(token) => {
                let mut value = HeaderValue::from_str(&format!("Bearer {}", token.expose()))
                    .map_err(|_| {
                        Unreached::Failed(
                            "the saved token has characters a token can't have".to_string(),
                        )
                    })?;
                // Kept out of reqwest's debug output.
                value.set_sensitive(true);
                builder = builder.header(reqwest::header::AUTHORIZATION, value);
            }
        }
        builder = match request.body {
            Body::Empty => builder,
            Body::Form(fields) => {
                let pairs: Vec<(String, String)> = fields
                    .iter()
                    .map(|(name, value)| (name.clone(), value.expose().to_string()))
                    .collect();
                builder.form(&pairs)
            }
            Body::Multipart { fields, file } => {
                let mut form = reqwest::multipart::Form::new();
                for (name, value) in fields {
                    form = form.text(name, value);
                }
                let part = reqwest::multipart::Part::bytes(file.bytes)
                    .file_name(file.file_name)
                    .mime_str("application/octet-stream")
                    .map_err(|e| Unreached::Failed(e.without_url().to_string()))?;
                builder.multipart(form.part(file.field, part))
            }
            Body::Json(text) => builder
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(text),
        };
        let response = builder.send().await.map_err(unreached)?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let body = response.bytes().await.map_err(unreached)?.to_vec();
        Ok(Response {
            status,
            retry_after,
            body,
        })
    }
}

/// A transport that answers from a script and keeps what was sent, for tests.
#[cfg(test)]
pub mod fake {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    pub struct FakeTransport {
        answers: Mutex<VecDeque<Result<Response, Unreached>>>,
        pub sent: Mutex<Vec<Request>>,
    }

    impl FakeTransport {
        pub fn answering(answers: Vec<Result<Response, Unreached>>) -> Self {
            Self {
                answers: Mutex::new(answers.into()),
                sent: Mutex::new(Vec::new()),
            }
        }

        /// Add answers to the end of the script.
        pub fn then(&self, answers: Vec<Result<Response, Unreached>>) {
            self.answers.lock().unwrap().extend(answers);
        }

        pub fn requests(&self) -> Vec<Request> {
            self.sent.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl Transport for FakeTransport {
        async fn send(&self, request: Request) -> Result<Response, Unreached> {
            let url = request.url.clone();
            self.sent.lock().unwrap().push(request);
            self.answers
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| panic!("no answer scripted for {url}"))
        }
    }

    /// A 200 with a JSON body.
    pub fn json(body: &str) -> Result<Response, Unreached> {
        Ok(Response::new(200, body))
    }

    /// A response with this status and body.
    pub fn status(code: u16, body: &str) -> Result<Response, Unreached> {
        Ok(Response::new(code, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_never_prints_its_secrets_or_file() {
        let request = Request::post("https://example.com/upload")
            .auth(Auth::Basic {
                user: "API_KEY".to_string(),
                password: Secret::new("the-real-key"),
            })
            .body(Body::Multipart {
                fields: vec![("name".to_string(), "Sweet spot".to_string())],
                file: FilePart {
                    field: "file".to_string(),
                    file_name: "ride.fit".to_string(),
                    bytes: vec![7; 5000],
                },
            });
        let printed = format!("{request:?}");
        assert!(!printed.contains("the-real-key"), "{printed}");
        assert!(printed.contains("bytes: 5000"), "{printed}");

        let form = Request::post("https://example.com/token").body(Body::Form(vec![(
            "refresh_token".to_string(),
            FormValue::Secret(Secret::new("refresh-me")),
        )]));
        assert!(!format!("{form:?}").contains("refresh-me"));
        let bearer =
            Request::get("https://example.com").auth(Auth::Bearer(Secret::new("a-token-value")));
        assert!(!format!("{bearer:?}").contains("a-token-value"));
    }

    #[test]
    fn query_values_are_found_by_name() {
        let request = Request::get("https://example.com")
            .query("oldest", "2026-12-14")
            .query("newest", "2026-12-16");
        assert_eq!(request.query_value("newest"), Some("2026-12-16"));
        assert_eq!(request.query_value("limit"), None);
    }
}
