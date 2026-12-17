//! The internal listener is separate from /session. It is never routed through ingress.
use super::{Registry, Reply, Request};
use away_part::address::read_form;
use away_part::http::{answer, carried, Answer, Answers, Listener};
use away_part::{base64, json::Json, Part};
use away_secret::Secret;
use hyper::header::AUTHORIZATION;
use hyper::{Method, StatusCode};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// The server authenticates on a dedicated TLS connection.
#[derive(Clone)]
pub struct Settings {
    address: String,
    secret: Secret,
    cert: Option<Vec<u8>>,
    key: Option<Vec<u8>>,
}
impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings").field("address", &self.address).finish_non_exhaustive()
    }
}
impl Settings {
    pub(crate) fn read(
        variable: impl Fn(&str) -> Option<String>,
        file: impl Fn(&str) -> std::io::Result<Vec<u8>>,
    ) -> Result<Option<Self>, String> {
        let Some(address) = variable("AWAY_MCP_LISTEN") else { return Ok(None) };
        let read = |name| variable(name).map(|p| file(&p).map_err(|_| format!("Could not read {name}."))).transpose();
        let bytes = read("AWAY_MCP_GATEWAY_SECRET_FILE")?.ok_or("No MCP gateway secret.")?;
        let value = std::str::from_utf8(&bytes).unwrap_or_default().trim_end_matches(['\r', '\n']);
        if !(64..=512).contains(&value.len()) || !value.len().is_multiple_of(2) || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("The MCP gateway needs a shared secret of 32 to 256 random bytes as hex.".into());
        }
        Ok(Some(Self { address, secret: Secret::new(value), cert: read("AWAY_MCP_CERTIFICATE_FILE")?, key: read("AWAY_MCP_KEY_FILE")? }))
    }
    pub(crate) async fn bind(self, part: &Part, registry: Registry) -> std::io::Result<(Listener, Answers)> {
        let listener = part.listen("sharing", &self.address).await?;
        let listener = match (&self.cert, &self.key) {
            (Some(cert), Some(key)) => listener.secured_with(cert, key).map_err(std::io::Error::other)?,
            (None, None) if listener.address().ip().is_loopback() => listener,
            _ => return Err(std::io::Error::other("The private MCP listener requires a certificate and key.")),
        };
        let auth = base64::ordinary(format!("away-server:{}", self.secret.expose()).as_bytes());
        let expected = Sha256::digest(format!("Basic {auth}").as_bytes());
        let answers: Answers = Arc::new(move |request| {
            let registry = registry.clone();
            Box::pin(async move {
                let headers = request.headers();
                if request.method() != Method::POST
                    || request.uri().path() != "/internal/mcp"
                    || headers.get_all(AUTHORIZATION).iter().count() != 1
                    || headers.get(AUTHORIZATION).is_none_or(|h| Sha256::digest(h.as_bytes()) != expected)
                {
                    return response(Err("refused"));
                }
                let Some(call) = carried(request, 32 * 1024).await.and_then(|data| parse(&data)) else {
                    return response(Err("refused"));
                };
                response(registry.dispatch(call).await)
            })
        });
        Ok((listener, answers))
    }
}
fn parse(data: &[u8]) -> Option<Request> {
    let fields = read_form(std::str::from_utf8(data).ok()?)?;
    let value = |name: &str| fields.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    Some(Request {
        session: value("session")?,
        subject: value("subject")?,
        channel: value("channel")?,
        grant: value("grant")?,
        operation: value("operation")?,
        expires: value("expires")?.parse().ok()?,
        write: value("write")? == "1",
        control: value("control")? == "1",
        args: Json::read(&value("arguments")?).ok()?,
    })
}
fn response(result: Reply) -> Answer {
    let (status, value) = match result {
        Ok(value) => (StatusCode::OK, value),
        Err(e) => (
            match e {
                "refused" | "no-control" => StatusCode::FORBIDDEN,
                "ended" => StatusCode::NOT_FOUND,
                _ => StatusCode::CONFLICT,
            },
            Json::object([("error", e.into())]),
        ),
    };
    answer(status, "application/json", value.write())
}
