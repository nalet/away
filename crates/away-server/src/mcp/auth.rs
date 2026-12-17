//! The authorisation server issues an access token to a named client for this
//! resource. A token is never sufficient to open, read or change a session.
use super::*;
use away_part::address::Address;
use away_part::token;
use away_secret::Secret;
use hyper::header::{AUTHORIZATION, WWW_AUTHENTICATE};

#[derive(Clone, Debug)]
pub(super) struct Rule {
    pub client: String,
    pub machine: String,
    pub channel: String,
    pub write: bool,
    pub open: bool,
}

/// The explicit list of delegates, their targets and the internal gateway.
/// The server exposes no MCP resource without these settings.
#[derive(Clone, Debug)]
pub struct Settings {
    pub(super) rules: Vec<Rule>,
    pub(super) standing: Option<standing::Standing>,
    pub(super) gateway: Address,
    pub(super) authorities: Option<Vec<u8>>,
    pub(super) secret: Secret,
}

impl Settings {
    /// Read the installation's explicit allow-list. No wildcard or implicit target.
    pub fn read(
        variable: impl Fn(&str) -> Option<String>,
        file: impl Fn(&str) -> std::io::Result<Vec<u8>>,
    ) -> Result<Option<Self>, String> {
        let Some(clients) = variable("AWAY_MCP_CLIENTS") else {
            if ["AWAY_MCP_STANDING", "AWAY_MCP_GATEWAY", "AWAY_MCP_GATEWAY_SECRET_FILE", "AWAY_MCP_GATEWAY_AUTHORITIES_FILE"]
                .iter()
                .any(|key| variable(key).is_some())
            {
                return Err("AWAY_MCP_CLIENTS is required when configuring the MCP gateway.".into());
            }
            return Ok(None);
        };
        let bad = || "AWAY_MCP_CLIENTS must list unique client, machine and channel rules with optional write and open flags.".to_string();
        let Some(Json::List(list)) = Json::read(&clients).ok() else { return Err(bad()) };
        if list.is_empty() || list.len() > 1024 {
            return Err(bad());
        }
        let mut rules = Vec::new();
        for item in list {
            if !closed(&item, &["client", "machine", "channel", "write", "open"]) {
                return Err(bad());
            }
            let text = |key| {
                item.text_of(key)
                    .filter(|s| !s.trim().is_empty() && !s.contains('*') && s.len() <= 256 && !s.chars().any(char::is_control))
                    .map(str::to_string)
                    .ok_or_else(bad)
            };
            let flag = |key| item.get(key).map_or(Ok(false), |v| v.flag().ok_or_else(bad));
            let rule = Rule {
                client: text("client")?,
                machine: text("machine")?,
                channel: text("channel")?,
                write: flag("write")?,
                open: flag("open")?,
            };
            if !matches!(rule.channel.as_str(), "rdp" | "vnc" | "remoteapp" | "kvm" | "serial")
                || (rule.open && !rule.write)
                || rules.iter().any(|r: &Rule| r.client == rule.client && r.machine == rule.machine && r.channel == rule.channel)
            {
                return Err(bad());
            }
            rules.push(rule);
        }
        let gateway = variable("AWAY_MCP_GATEWAY")
            .and_then(|v| Address::read(&v).ok())
            .filter(|a| a.path == "/internal/mcp")
            .ok_or("AWAY_MCP_GATEWAY must name the gateway's /internal/mcp endpoint over HTTPS (HTTP for loopback only).")?;
        let read = |key: &str| variable(key).map(|p| file(&p).map_err(|_| format!("Could not read the file named by {key}."))).transpose();
        let authorities = read("AWAY_MCP_GATEWAY_AUTHORITIES_FILE")?;
        let value = read("AWAY_MCP_GATEWAY_SECRET_FILE")?.ok_or("AWAY_MCP_GATEWAY_SECRET_FILE is required.")?;
        let text = std::str::from_utf8(&value).unwrap_or_default().trim_end_matches(['\r', '\n']);
        if !(64..=512).contains(&text.len()) || !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("AWAY_MCP_GATEWAY_SECRET_FILE must contain 32 to 256 random bytes written as hex.".into());
        }
        let standing = variable("AWAY_MCP_STANDING").map(|raw| standing::Standing::read(&raw, &rules)).transpose()?;
        Ok(Some(Self { rules, standing, gateway, secret: Secret::new(text), authorities }))
    }
}

pub(super) struct Delegate {
    pub person: Person,
    pub client: String,
    pub expires: u64,
    pub write: bool,
    pub open: bool,
}

pub(super) fn metadata(signing: &Signing) -> Answer {
    json(Json::object([
        ("resource", format!("{}/mcp", signing.told.public.origin()).into()),
        ("authorization_servers", Json::List(vec![signing.service.settings().service.as_str().into()])),
        ("bearer_methods_supported", Json::List(vec!["header".into()])),
        ("scopes_supported", Json::List(vec!["away.read".into(), "away.write".into(), "away.open".into()])),
    ]))
}

pub(super) fn challenge(signing: &Signing) -> Answer {
    let mut response = plain(StatusCode::UNAUTHORIZED, "A valid access token for this MCP resource is required.\n");
    let value = format!(
        "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\", scope=\"away.read\"",
        signing.told.public.origin()
    );
    if let Ok(header) = HeaderValue::from_str(&value) {
        response.headers_mut().insert(WWW_AUTHENTICATE, header);
    }
    response
}

impl Mcp {
    pub(super) async fn authenticate(&self, request: &Request<Incoming>, signing: &Signing) -> Option<Delegate> {
        let headers = request.headers();
        if headers.contains_key(COOKIE) || headers.get_all(AUTHORIZATION).iter().count() != 1 {
            return None;
        }
        let (scheme, jwt) = headers.get(AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("Bearer") || jwt.len() > 16384 || jwt.split('.').count() != 3 {
            return None;
        }
        let now = now();
        let service = &signing.service;
        let resource = format!("{}/mcp", signing.told.public.origin());
        let check = |keys: &token::Keys| token::check_access(jwt, keys, &service.settings().service, &resource, now);
        let claims = match check(&service.keys(false, now).await.ok()?) {
            Err(token::Wrong::UnknownKey) => check(&service.keys(true, now).await.ok()?).ok()?,
            result => result.ok()?,
        };
        let client = claims.text_of("client_id").or_else(|| claims.text_of("azp"))?;
        if claims.text_of("azp").is_some_and(|azp| azp != client) || !self.settings.rules.iter().any(|r| r.client == client) {
            return None;
        }
        if let Some(access) = self.settings.standing.as_ref().filter(|s| s.client == client) {
            if !access.authentic(headers, claims.text_of("sub")?) {
                return None;
            }
        }
        let has = |scope: &str| claims.text_of("scope").is_some_and(|s| s.split_ascii_whitespace().any(|w| w == scope));
        if !has("away.read") {
            return None;
        }
        let write = has("away.write") && self.settings.rules.iter().any(|rule| rule.client == client && rule.write);
        Some(Delegate {
            person: Person::read(&claims, &signing.told.groups_entry, &signing.told.account_entry)?,
            client: client.to_string(),
            expires: claims.get("exp")?.count()?,
            write,
            open: write && has("away.open") && self.settings.rules.iter().any(|rule| rule.client == client && rule.open),
        })
    }
}
