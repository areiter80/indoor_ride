//! Sending a request to Claude: the API key from the keychain, HTTPS through a
//! [`Transport`] (reqwest in the app, a fake in tests), and a few tries when the API is
//! busy. There is no official Anthropic SDK for Rust, so retries are done here.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderValue};

use super::api::{read_response, AiError, Failure, Reply, Request, API_URL, API_VERSION};
use crate::secrets::{Secret, SecretError, SecretName, SecretStore};

/// Tries per request, the first included.
const ATTEMPTS: u32 = 3;
/// The longest wait before trying again; an API that asks for longer gets the error.
const LONGEST_WAIT: Duration = Duration::from_secs(20);

/// An HTTP response.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    /// The `retry-after` header, if it gave whole seconds.
    pub retry_after: Option<Duration>,
    pub body: Vec<u8>,
}

/// Why no HTTP response came back.
#[derive(Debug, Clone, PartialEq)]
pub enum Unreached {
    /// No answer in time. Not tried again: it already took minutes.
    TimedOut,
    /// No connection, or it broke. Tried again.
    Failed(String),
}

/// Posts a request body to the Messages API.
#[async_trait]
pub trait Transport: Send + Sync {
    async fn post(&self, key: &Secret, body: Vec<u8>) -> Result<HttpResponse, Unreached>;
}

/// HTTPS with reqwest and rustls, checking certificates the way the OS does.
pub struct Https {
    client: reqwest::Client,
}

impl Https {
    pub fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(150))
            .user_agent(concat!("indoor-ride/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("the HTTPS client couldn't start ({e})"))?;
        Ok(Self { client })
    }
}

#[async_trait]
impl Transport for Https {
    async fn post(&self, key: &Secret, body: Vec<u8>) -> Result<HttpResponse, Unreached> {
        let mut key_header = HeaderValue::from_str(key.expose()).map_err(|_| {
            Unreached::Failed("the saved API key has characters a key can't have".to_string())
        })?;
        // Kept out of reqwest's debug output.
        key_header.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", key_header);
        headers.insert("anthropic-version", HeaderValue::from_static(API_VERSION));
        headers.insert("content-type", HeaderValue::from_static("application/json"));

        let unreached = |e: reqwest::Error| {
            if e.is_timeout() {
                Unreached::TimedOut
            } else if e.is_connect() {
                Unreached::Failed(
                    "no connection to api.anthropic.com; check the internet connection".to_string(),
                )
            } else {
                Unreached::Failed(e.without_url().to_string())
            }
        };
        let response = self
            .client
            .post(API_URL)
            .headers(headers)
            .body(body)
            .send()
            .await
            .map_err(unreached)?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let body = response.bytes().await.map_err(unreached)?.to_vec();
        Ok(HttpResponse {
            status,
            retry_after,
            body,
        })
    }
}

/// Claude, as the app asks it.
pub struct Claude {
    transport: Arc<dyn Transport>,
    secrets: Arc<dyn SecretStore>,
    model: String,
}

impl Claude {
    pub fn new(
        transport: Arc<dyn Transport>,
        secrets: Arc<dyn SecretStore>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            transport,
            secrets,
            model: model.into(),
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// Send `request` and read the answer, trying again a couple of times while the API
    /// is busy.
    pub async fn send(&self, request: &Request) -> Result<Reply, AiError> {
        let key = self.key().await?;
        let body = serde_json::to_vec(&request.body(&self.model))
            .map_err(|e| AiError::Unreadable(format!("the request couldn't be written ({e})")))?;
        let mut attempt = 1;
        loop {
            let failure = match self.transport.post(&key, body.clone()).await {
                Ok(response) => match read_response(
                    response.status,
                    response.retry_after,
                    &response.body,
                    &self.model,
                ) {
                    Ok(reply) => {
                        tracing::info!(
                            "Claude answered: {} tokens in, {} out",
                            reply.input_tokens,
                            reply.output_tokens
                        );
                        return Ok(reply);
                    }
                    Err(failure) => failure,
                },
                Err(Unreached::TimedOut) => Failure::Stop(AiError::Network(
                    "Claude took too long to answer".to_string(),
                )),
                Err(Unreached::Failed(why)) => Failure::Retry(AiError::Network(why), None),
            };
            match failure {
                Failure::Retry(error, after) if attempt < ATTEMPTS => {
                    let wait = after.unwrap_or(Duration::from_secs(2u64.pow(attempt)));
                    if wait > LONGEST_WAIT {
                        return Err(error);
                    }
                    tracing::warn!("Claude request failed ({error}); trying again in {wait:?}");
                    tokio::time::sleep(wait).await;
                    attempt += 1;
                }
                Failure::Retry(error, _) | Failure::Stop(error) => {
                    tracing::warn!("Claude request failed: {error}");
                    return Err(error);
                }
            }
        }
    }

    /// The API key, read off the async threads: the keychain can block, or ask the user.
    async fn key(&self) -> Result<Secret, AiError> {
        let secrets = Arc::clone(&self.secrets);
        let read = tokio::task::spawn_blocking(move || secrets.get(SecretName::ClaudeApiKey))
            .await
            .map_err(|_| {
                AiError::Keychain(SecretError::Keychain("reading it stopped".to_string()))
            })?;
        match read {
            Ok(Some(key)) => Ok(key),
            Ok(None) => Err(AiError::NoKey),
            Err(e) => Err(AiError::Keychain(e)),
        }
    }
}

/// A transport that answers from a script, for tests.
#[cfg(test)]
pub mod fake {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use serde_json::{json, Value};

    use super::*;

    #[derive(Default)]
    pub struct FakeTransport {
        answers: Mutex<VecDeque<Result<HttpResponse, Unreached>>>,
        /// Each request: the key it carried and its body.
        pub sent: Mutex<Vec<(String, Value)>>,
    }

    impl FakeTransport {
        pub fn answering(answers: Vec<Result<HttpResponse, Unreached>>) -> Arc<Self> {
            Arc::new(Self {
                answers: Mutex::new(answers.into()),
                sent: Mutex::default(),
            })
        }

        pub fn bodies(&self) -> Vec<Value> {
            self.sent
                .lock()
                .unwrap()
                .iter()
                .map(|(_, b)| b.clone())
                .collect()
        }
    }

    #[async_trait]
    impl Transport for FakeTransport {
        async fn post(&self, key: &Secret, body: Vec<u8>) -> Result<HttpResponse, Unreached> {
            let body = serde_json::from_slice(&body).expect("the body is JSON");
            self.sent
                .lock()
                .unwrap()
                .push((key.expose().to_string(), body));
            self.answers
                .lock()
                .unwrap()
                .pop_front()
                .expect("a scripted answer")
        }
    }

    /// A 200 with these content blocks.
    pub fn answer(content: Value) -> Result<HttpResponse, Unreached> {
        Ok(HttpResponse {
            status: 200,
            retry_after: None,
            body: serde_json::to_vec(&json!({
                "type": "message", "role": "assistant", "content": content,
                "stop_reason": "end_turn", "stop_details": null,
                "usage": { "input_tokens": 10, "output_tokens": 5 }
            }))
            .unwrap(),
        })
    }

    /// A 200 with a thinking block and then `text`.
    pub fn text(text: &str) -> Result<HttpResponse, Unreached> {
        answer(json!([
            { "type": "thinking", "thinking": "", "signature": "sig" },
            { "type": "text", "text": text }
        ]))
    }

    /// An API error.
    pub fn status(
        status: u16,
        kind: &str,
        retry_after: Option<u64>,
    ) -> Result<HttpResponse, Unreached> {
        Ok(HttpResponse {
            status,
            retry_after: retry_after.map(Duration::from_secs),
            body: serde_json::to_vec(&json!({
                "type": "error", "error": { "type": kind, "message": "from the test" }
            }))
            .unwrap(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;
    use crate::ai::api::{user_turn, Effort};
    use crate::secrets::MemorySecrets;

    const KEY: &str = "sk-ant-test-key";

    fn request() -> Request {
        Request {
            max_tokens: 1000,
            system: "Be brief.".to_string(),
            messages: vec![user_turn("Hello")],
            effort: Effort::Low,
            schema: None,
        }
    }

    fn claude(transport: &Arc<FakeTransport>) -> Claude {
        Claude::new(
            transport.clone(),
            Arc::new(MemorySecrets::with(SecretName::ClaudeApiKey, KEY)),
            "claude-haiku-5-5",
        )
    }

    #[tokio::test]
    async fn the_key_goes_in_the_header_not_the_body() {
        let transport = FakeTransport::answering(vec![text("Hi.")]);
        let reply = claude(&transport).send(&request()).await.unwrap();
        assert_eq!(reply.text, "Hi.");
        let sent = transport.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, KEY);
        assert!(!sent[0].1.to_string().contains(KEY));
        assert_eq!(sent[0].1["model"], "claude-haiku-5-5");
    }

    #[tokio::test]
    async fn no_saved_key_sends_nothing() {
        let transport = FakeTransport::answering(vec![]);
        let claude = Claude::new(
            transport.clone(),
            Arc::new(MemorySecrets::default()),
            "claude-haiku-5-5",
        );
        assert_eq!(claude.send(&request()).await, Err(AiError::NoKey));
        assert!(transport.sent.lock().unwrap().is_empty());

        let broken = MemorySecrets::default();
        *broken.fail.lock().unwrap() = Some(SecretError::Unavailable);
        let claude = Claude::new(transport.clone(), Arc::new(broken), "claude-haiku-5-5");
        assert_eq!(
            claude.send(&request()).await,
            Err(AiError::Keychain(SecretError::Unavailable))
        );
        assert!(transport.sent.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn busy_answers_are_tried_again_then_given_up() {
        let started = tokio::time::Instant::now();
        let transport = FakeTransport::answering(vec![
            status(529, "overloaded_error", None),
            status(429, "rate_limit_error", Some(5)),
            text("Done."),
        ]);
        let reply = claude(&transport).send(&request()).await.unwrap();
        assert_eq!(reply.text, "Done.");
        assert_eq!(transport.bodies().len(), 3);
        // 2 s after the first, then the 5 s the API asked for.
        assert_eq!(started.elapsed(), Duration::from_secs(7));

        let transport = FakeTransport::answering(vec![
            status(500, "api_error", None),
            Err(Unreached::Failed("reset".to_string())),
            status(529, "overloaded_error", None),
        ]);
        assert_eq!(
            claude(&transport).send(&request()).await,
            Err(AiError::Overloaded)
        );
        assert_eq!(transport.bodies().len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn final_errors_and_long_waits_are_not_tried_again() {
        for (answer, error) in [
            (status(401, "authentication_error", None), AiError::BadKey),
            (
                status(429, "rate_limit_error", Some(60)),
                AiError::RateLimited,
            ),
            (
                Err(Unreached::TimedOut),
                AiError::Network("Claude took too long to answer".to_string()),
            ),
        ] {
            let transport = FakeTransport::answering(vec![answer]);
            assert_eq!(claude(&transport).send(&request()).await, Err(error));
            assert_eq!(transport.bodies().len(), 1);
        }
    }

    #[test]
    fn the_https_client_starts() {
        assert!(Https::new().is_ok());
    }
}
