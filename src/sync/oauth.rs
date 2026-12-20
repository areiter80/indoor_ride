//! The one-off page Strava sends the rider back to after they allow the app: a listener on
//! this computer only (127.0.0.1, a port the OS picks), which waits for one visit to
//! `/strava`, checks it answers this request (`state`), shows a short page and closes.
//! Strava allows `localhost` and `127.0.0.1` as a redirect.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::error::SyncError;
use crate::secrets::Secret;

/// The path Strava sends the rider back to.
pub const CALLBACK_PATH: &str = "/strava";
/// The most of a request that's read.
const MAX_REQUEST: usize = 16 * 1024;

/// What Strava sent back when the rider allowed the app.
#[derive(Debug, Clone, PartialEq)]
pub struct Granted {
    /// The one-time code, exchanged for tokens.
    pub code: Secret,
    /// The scopes the rider left ticked.
    pub scope: String,
}

/// The listener, open until the visit or the wait ends.
pub struct Callback {
    listener: std::net::TcpListener,
    /// Where Strava sends the rider back to.
    pub redirect_uri: String,
}

impl Callback {
    /// Start listening on this computer. Synchronous, so the address is known before the
    /// browser is sent to Strava.
    pub fn open() -> Result<Self, SyncError> {
        let failed = |e: std::io::Error| {
            SyncError::Connect(format!("couldn't open the page for Strava ({e})"))
        };
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        Ok(Self {
            listener,
            redirect_uri: format!("http://127.0.0.1:{port}{CALLBACK_PATH}"),
        })
    }

    /// Wait up to `wait` for Strava to send the rider back with `state`.
    pub async fn wait(self, state: &str, wait: Duration) -> Result<Granted, SyncError> {
        tokio::time::timeout(wait, self.serve(state))
            .await
            .map_err(|_| {
                SyncError::Connect(format!(
                    "Strava didn't send the browser back within {} minutes; try again",
                    wait.as_secs() / 60
                ))
            })?
    }

    async fn serve(self, state: &str) -> Result<Granted, SyncError> {
        let listener = TcpListener::from_std(self.listener)
            .map_err(|e| SyncError::Connect(format!("couldn't open the page for Strava ({e})")))?;
        loop {
            let (mut stream, _) = listener
                .accept()
                .await
                .map_err(|e| SyncError::Connect(format!("the page for Strava stopped ({e})")))?;
            let Ok(Ok(target)) =
                tokio::time::timeout(Duration::from_secs(10), request_target(&mut stream)).await
            else {
                continue;
            };
            let Ok(url) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else {
                continue;
            };
            if url.path() != CALLBACK_PATH {
                respond(&mut stream, "404 Not Found", "Not found.").await;
                continue;
            }
            let get = |name: &str| {
                url.query_pairs()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.into_owned())
            };
            let outcome = if get("state").as_deref() != Some(state) {
                Err(SyncError::Connect(
                    "the answer from Strava wasn't for this request; try again".to_string(),
                ))
            } else if let Some(error) = get("error") {
                Err(SyncError::Connect(if error == "access_denied" {
                    "Strava wasn't allowed: Cancel was chosen on Strava's page".to_string()
                } else {
                    format!("Strava said: {error}")
                }))
            } else if let Some(code) = get("code").filter(|c| !c.is_empty()) {
                Ok(Granted {
                    code: Secret::new(code),
                    scope: get("scope").unwrap_or_default(),
                })
            } else {
                Err(SyncError::Connect(
                    "Strava sent no code; try again".to_string(),
                ))
            };
            let message = match &outcome {
                Ok(_) => "Strava answered. Go back to Indoor Ride to see the connection; you can \
                          close this tab."
                    .to_string(),
                Err(e) => format!("The connection didn't work: {e}. Go back to Indoor Ride."),
            };
            respond(&mut stream, "200 OK", &message).await;
            return outcome;
        }
    }
}

/// The request's target, e.g. `/strava?state=…`, from its first line.
async fn request_target(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 2048];
    while !buffer.windows(4).any(|w| w == b"\r\n\r\n") && buffer.len() < MAX_REQUEST {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let text = String::from_utf8_lossy(&buffer);
    let line = text.lines().next().unwrap_or_default();
    let mut parts = line.split_whitespace();
    match (parts.next(), parts.next()) {
        (Some("GET"), Some(target)) if target.starts_with('/') => Ok(target.to_string()),
        _ => Err(std::io::Error::other("not a GET request")),
    }
}

async fn respond(stream: &mut TcpStream, status: &str, message: &str) {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Indoor Ride</title></head>\
         <body style=\"font-family: sans-serif; margin: 3em\"><h1>Indoor Ride</h1><p>{}</p>\
         </body></html>",
        escape(message)
    );
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes()).await;
    let _ = stream.shutdown().await;
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Visit `target` on the callback's port and return the page.
    async fn visit(redirect_uri: &str, target: &str) -> String {
        let port = redirect_uri
            .trim_start_matches("http://127.0.0.1:")
            .split('/')
            .next()
            .unwrap()
            .to_string();
        let mut stream = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap();
        stream
            .write_all(format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut page = String::new();
        stream.read_to_string(&mut page).await.unwrap();
        page
    }

    #[tokio::test]
    async fn the_code_and_scope_come_back_with_the_right_state() {
        let callback = Callback::open().unwrap();
        let uri = callback.redirect_uri.clone();
        assert!(
            uri.starts_with("http://127.0.0.1:") && uri.ends_with("/strava"),
            "{uri}"
        );
        let waiting =
            tokio::spawn(async move { callback.wait("abc", Duration::from_secs(10)).await });

        let favicon = visit(&uri, "/favicon.ico").await;
        assert!(favicon.starts_with("HTTP/1.1 404"), "{favicon}");
        let page = visit(
            &uri,
            "/strava?state=abc&code=the-code&scope=read,activity:write",
        )
        .await;
        assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
        assert!(page.contains("Strava answered"), "{page}");

        let granted = waiting.await.unwrap().unwrap();
        assert_eq!(granted.code, Secret::new("the-code"));
        assert_eq!(granted.scope, "read,activity:write");
    }

    #[tokio::test]
    async fn a_wrong_state_or_cancel_is_an_error_shown_on_the_page() {
        for (target, expected) in [
            (
                "/strava?state=other&code=x&scope=activity:write",
                "wasn't for this request",
            ),
            ("/strava?state=abc&error=access_denied", "Cancel was chosen"),
            ("/strava?state=abc", "sent no code"),
        ] {
            let callback = Callback::open().unwrap();
            let uri = callback.redirect_uri.clone();
            let waiting =
                tokio::spawn(async move { callback.wait("abc", Duration::from_secs(10)).await });
            let page = visit(&uri, target).await;
            assert!(page.contains(expected), "{target}: {page}");
            let err = waiting.await.unwrap().unwrap_err();
            assert!(err.to_string().contains(expected), "{target}: {err}");
        }
    }

    #[tokio::test]
    async fn no_visit_in_time_is_an_error() {
        let callback = Callback::open().unwrap();
        let err = callback
            .wait("abc", Duration::from_millis(50))
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("didn't send the browser back"),
            "{err}"
        );
    }

    #[test]
    fn the_page_escapes_what_it_shows() {
        assert_eq!(
            escape("<b>\"x\" & y</b>"),
            "&lt;b&gt;&quot;x&quot; &amp; y&lt;/b&gt;"
        );
    }
}
