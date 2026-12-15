//! The Claude Messages API: the request body, reading the reply, and what each error means
//! to the rider. Written from the current API docs (version 2026-10-21): no sampling
//! settings, effort and structured output in `output_config`, adaptive thinking left at
//! its default, and the stop reason checked before the text is used.

use std::time::Duration;

use serde_json::{json, Value};
use thiserror::Error;

use crate::secrets::SecretError;

pub const API_URL: &str = "https://api.anthropic.com/v1/messages";
pub const API_VERSION: &str = "2026-10-21";

/// How hard the model thinks before answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    Low,
    Medium,
}

impl Effort {
    fn key(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
        }
    }
}

/// One request to the Messages API.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub max_tokens: u32,
    pub system: String,
    /// The conversation, ending with a user turn. An assistant turn is Claude's `content`
    /// passed back unchanged, thinking blocks included.
    pub messages: Vec<Value>,
    pub effort: Effort,
    /// A JSON schema the answer must follow, or None for plain text.
    pub schema: Option<Value>,
}

impl Request {
    /// The JSON body for `model`.
    pub fn body(&self, model: &str) -> Value {
        let mut output = json!({ "effort": self.effort.key() });
        if let Some(schema) = &self.schema {
            output["format"] = json!({ "type": "json_schema", "schema": schema });
        }
        json!({
            "model": model,
            "max_tokens": self.max_tokens,
            "system": self.system,
            "messages": self.messages,
            "output_config": output,
        })
    }
}

/// A user turn with one text block.
pub fn user_turn(text: &str) -> Value {
    json!({ "role": "user", "content": [{ "type": "text", "text": text }] })
}

/// Claude's turn, passed back unchanged.
pub fn assistant_turn(content: &[Value]) -> Value {
    json!({ "role": "assistant", "content": content })
}

/// Claude's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// Every content block as it came, to pass back in a follow-up turn.
    pub content: Vec<Value>,
    /// The text blocks, joined. Thinking blocks are left out.
    pub text: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// Why a request didn't give a usable answer, in words for the rider.
#[derive(Debug, Clone, Error, PartialEq)]
pub enum AiError {
    #[error("No Claude API key is saved. Add one in Settings.")]
    NoKey,
    #[error("Couldn't read the Claude API key: {0}")]
    Keychain(SecretError),
    #[error(
        "Claude didn't accept the API key. Check it in Settings, or make a new one in the \
         Claude Console."
    )]
    BadKey,
    #[error("The Claude account is out of credit. Add credit in the Claude Console.")]
    Billing,
    #[error("The Claude account's spend limit is reached. Raise it in the Claude Console.")]
    SpendLimit,
    #[error("The API key isn't allowed to do this: {0}")]
    NotAllowed(String),
    #[error("Claude doesn't know the model \"{0}\". Check ai.model in settings.toml.")]
    UnknownModel(String),
    #[error("Too many requests to Claude just now. Try again in a minute.")]
    RateLimited,
    #[error("Claude is busy just now. Try again in a few minutes.")]
    Overloaded,
    #[error("Claude had a problem on its side (HTTP {0}). Try again later.")]
    Server(u16),
    #[error("Claude couldn't take the request: {0}")]
    BadRequest(String),
    #[error("Couldn't reach Claude: {0}")]
    Network(String),
    #[error("Claude declined this request{}.", category_text(.0))]
    Refused(Option<String>),
    #[error("Claude's answer was cut off before it finished. Try a shorter request.")]
    CutOff,
    #[error("Claude's answer couldn't be used: {0}")]
    Unreadable(String),
}

fn category_text(category: &Option<String>) -> String {
    match category {
        Some(category) => format!(" (its safety check: {category})"),
        None => String::new(),
    }
}

/// What to do after an HTTP response that wasn't a success.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// Worth trying again: after `retry-after` if the API gave one.
    Retry(AiError, Option<Duration>),
    /// Final.
    Stop(AiError),
}

/// Read a response: the answer, or why there's none. `retry_after` is the response's
/// `retry-after` header in seconds.
pub fn read_response(
    status: u16,
    retry_after: Option<Duration>,
    body: &[u8],
    model: &str,
) -> Result<Reply, Failure> {
    if status == 200 {
        return read_reply(body).map_err(Failure::Stop);
    }
    let error: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let kind = error["error"]["type"].as_str().unwrap_or("");
    let message = error["error"]["message"]
        .as_str()
        .unwrap_or("no details")
        .to_string();
    // Branch on the status and the error type, never the message.
    let stop = |error| Err(Failure::Stop(error));
    let retry = |error| Err(Failure::Retry(error, retry_after));
    match (status, kind) {
        (401, _) | (_, "authentication_error") => stop(AiError::BadKey),
        (402, _) | (_, "billing_error") => stop(AiError::Billing),
        (403, _) | (_, "permission_error") => stop(AiError::NotAllowed(message)),
        (404, _) | (_, "not_found_error") => stop(AiError::UnknownModel(model.to_string())),
        (429, _) | (_, "rate_limit_error") => {
            if error["error"]["details"]["error_code"] == "enforced_spend_limit_reached" {
                stop(AiError::SpendLimit)
            } else {
                retry(AiError::RateLimited)
            }
        }
        (529, _) | (_, "overloaded_error") => retry(AiError::Overloaded),
        (500..=599, _) | (_, "api_error" | "timeout_error") => retry(AiError::Server(status)),
        (413, _) | (_, "request_too_large") => stop(AiError::BadRequest(
            "the request is too large; shorten the text".to_string(),
        )),
        _ => stop(AiError::BadRequest(message)),
    }
}

/// Read a 200 response's body.
fn read_reply(body: &[u8]) -> Result<Reply, AiError> {
    let message: Value = serde_json::from_slice(body)
        .map_err(|e| AiError::Unreadable(format!("the response isn't JSON ({e})")))?;
    match message["stop_reason"].as_str() {
        Some("end_turn" | "stop_sequence") => {}
        Some("max_tokens" | "model_context_window_exceeded") => return Err(AiError::CutOff),
        Some("refusal") => {
            let category = message["stop_details"]["category"]
                .as_str()
                .map(str::to_string);
            return Err(AiError::Refused(category));
        }
        Some(other) => {
            return Err(AiError::Unreadable(format!(
                "it stopped for a reason the app doesn't expect ({other})"
            )))
        }
        None => return Err(AiError::Unreadable("it has no stop reason".to_string())),
    }
    let content = message["content"]
        .as_array()
        .cloned()
        .ok_or_else(|| AiError::Unreadable("it has no content".to_string()))?;
    // Blocks are read by type: thinking blocks can come before the text.
    let text: String = content
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect();
    if text.trim().is_empty() {
        return Err(AiError::Unreadable("it has no text".to_string()));
    }
    Ok(Reply {
        content,
        text,
        input_tokens: message["usage"]["input_tokens"].as_u64().unwrap_or(0),
        output_tokens: message["usage"]["output_tokens"].as_u64().unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = "claude-haiku-5-5";

    fn body(value: Value) -> Vec<u8> {
        serde_json::to_vec(&value).unwrap()
    }

    fn ok(content: Value, stop_reason: &str) -> Vec<u8> {
        body(json!({
            "id": "msg_1", "type": "message", "role": "assistant", "model": MODEL,
            "content": content, "stop_reason": stop_reason, "stop_details": null,
            "usage": { "input_tokens": 120, "output_tokens": 45 }
        }))
    }

    fn error(kind: &str, message: &str) -> Vec<u8> {
        body(json!({
            "type": "error", "error": { "type": kind, "message": message },
            "request_id": "req_1"
        }))
    }

    #[test]
    fn the_body_has_no_sampling_settings_and_puts_effort_and_schema_in_output_config() {
        let request = Request {
            max_tokens: 16000,
            system: "You write workouts.".to_string(),
            messages: vec![user_turn("3x10 at threshold")],
            effort: Effort::Medium,
            schema: Some(json!({ "type": "object" })),
        };
        let body = request.body(MODEL);
        assert_eq!(
            body,
            json!({
                "model": MODEL,
                "max_tokens": 16000,
                "system": "You write workouts.",
                "messages": [{ "role": "user", "content": [
                    { "type": "text", "text": "3x10 at threshold" }
                ]}],
                "output_config": {
                    "effort": "medium",
                    "format": { "type": "json_schema", "schema": { "type": "object" } }
                }
            })
        );
        for absent in ["temperature", "top_p", "top_k", "thinking"] {
            assert!(body.get(absent).is_none(), "{absent}");
        }
        let plain = Request {
            schema: None,
            effort: Effort::Low,
            ..request
        };
        assert_eq!(
            plain.body(MODEL)["output_config"],
            json!({ "effort": "low" })
        );
    }

    #[test]
    fn the_text_is_read_past_thinking_blocks() {
        let reply = read_response(
            200,
            None,
            &ok(
                json!([
                    { "type": "thinking", "thinking": "", "signature": "abc" },
                    { "type": "text", "text": "Well done" },
                    { "type": "text", "text": " today." }
                ]),
                "end_turn",
            ),
            MODEL,
        )
        .unwrap();
        assert_eq!(reply.text, "Well done today.");
        assert_eq!(reply.content.len(), 3, "kept whole, to pass back");
        assert_eq!(reply.content[0]["signature"], "abc");
        assert_eq!((reply.input_tokens, reply.output_tokens), (120, 45));
    }

    #[test]
    fn the_stop_reason_is_checked_before_the_text_is_used() {
        let text = json!([{ "type": "text", "text": "partial" }]);
        let stopped = |reason: &str| read_response(200, None, &ok(text.clone(), reason), MODEL);
        assert_eq!(stopped("max_tokens"), Err(Failure::Stop(AiError::CutOff)));
        assert_eq!(
            stopped("model_context_window_exceeded"),
            Err(Failure::Stop(AiError::CutOff))
        );
        assert!(matches!(
            stopped("tool_use"),
            Err(Failure::Stop(AiError::Unreadable(_)))
        ));
        assert!(stopped("stop_sequence").is_ok());

        let refusal = body(json!({
            "content": [], "stop_reason": "refusal",
            "stop_details": { "type": "refusal", "category": "general_harms", "explanation": "x" }
        }));
        let refused = read_response(200, None, &refusal, MODEL);
        assert_eq!(
            refused,
            Err(Failure::Stop(AiError::Refused(Some(
                "general_harms".to_string()
            ))))
        );
        let shown = AiError::Refused(None).to_string();
        assert_eq!(shown, "Claude declined this request.");

        let empty = read_response(200, None, &ok(json!([]), "end_turn"), MODEL);
        assert!(matches!(empty, Err(Failure::Stop(AiError::Unreadable(_)))));
        let garbage = read_response(200, None, b"<html>", MODEL);
        assert!(matches!(
            garbage,
            Err(Failure::Stop(AiError::Unreadable(_)))
        ));
    }

    #[test]
    fn errors_are_told_apart_by_status_and_type_not_message() {
        let after = Some(Duration::from_secs(7));
        let read = |status, body: Vec<u8>| read_response(status, after, &body, MODEL);
        assert_eq!(
            read(401, error("authentication_error", "invalid x-api-key")),
            Err(Failure::Stop(AiError::BadKey))
        );
        assert_eq!(
            read(402, error("billing_error", "")),
            Err(Failure::Stop(AiError::Billing))
        );
        assert_eq!(
            read(404, error("not_found_error", "model: nope")),
            Err(Failure::Stop(AiError::UnknownModel(MODEL.to_string())))
        );
        assert_eq!(
            read(429, error("rate_limit_error", "slow down")),
            Err(Failure::Retry(AiError::RateLimited, after))
        );
        let spend = body(json!({ "type": "error", "error": {
            "type": "rate_limit_error", "message": "limit",
            "details": { "error_code": "enforced_spend_limit_reached" }
        }}));
        assert_eq!(read(429, spend), Err(Failure::Stop(AiError::SpendLimit)));
        assert_eq!(
            read(529, error("overloaded_error", "")),
            Err(Failure::Retry(AiError::Overloaded, after))
        );
        assert_eq!(
            read(500, error("api_error", "")),
            Err(Failure::Retry(AiError::Server(500), after))
        );
        assert_eq!(
            read(502, b"Bad Gateway".to_vec()),
            Err(Failure::Retry(AiError::Server(502), after))
        );
        assert_eq!(
            read(400, error("invalid_request_error", "max_tokens: too large")),
            Err(Failure::Stop(AiError::BadRequest(
                "max_tokens: too large".to_string()
            )))
        );
        // A message that mentions another error is still the type it says it is.
        assert_eq!(
            read(
                400,
                error("invalid_request_error", "overloaded_error rate_limit")
            ),
            Err(Failure::Stop(AiError::BadRequest(
                "overloaded_error rate_limit".to_string()
            )))
        );
    }
}
