//! Delegated sessions over MCP. Access tokens and machine rules limit what a
//! client may ask for. Only a signed-in person's own page grants that request.
//! The gateway is the final arbiter of session ownership and the writer.
mod auth;
mod consent;
mod protocol;
mod standing;
mod tools;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use super::{
    answer, carried, cookie, from_aways_page, plain, read_form, time, Answer, Asked, Client, GettingIn, HeaderValue, Incoming, Json,
    Machine, Method, Person, Record, Records, Request, Signing, StatusCode, COOKIE, ORIGIN, SIGNED_IN,
};
use crate::sessions::Running;
use crate::sign_ins::random_name;
use auth::Delegate;
pub use auth::Settings;

const MAX_SECONDS: u64 = 900;
const MAX_GRANTS: usize = 1024;
const MAX_PER_PERSON: usize = 12;
const MAX_OUTPUT: usize = 12 * 1024 * 1024;

type ResultOf<T> = Result<T, &'static str>;

fn now() -> u64 {
    time::now().as_secs()
}
fn empty() -> Json {
    Json::object([])
}
fn json(value: Json) -> Answer {
    answer(StatusCode::OK, "application/json", value.write())
}
fn closed(value: &Json, fields: &[&str]) -> bool {
    matches!(value,Json::Object(items) if items.iter().all(|(name,_)| fields.contains(&name.as_str())))
}
fn text<'a>(args: &'a Json, field: &str) -> ResultOf<&'a str> {
    args.text_of(field).filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)).ok_or("bad-arguments")
}
fn number(value: &Json, field: &str) -> ResultOf<u64> {
    value.get(field).and_then(Json::count).filter(|n| *n > 0 && *n < 1 << 53).ok_or("bad-arguments")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Pending,
    Reading,
    Control,
    Paused,
}
impl State {
    fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Reading => "reading",
            Self::Control => "control",
            Self::Paused => "paused",
        }
    }
}

// Do not derive Debug. A grant binds to a particular browser sign-in, which
// must never reach a page, a log or a tool.
#[derive(Clone)]
struct Grant {
    id: String,
    owner: Person,
    client: String,
    machine: String,
    channel: String,
    program: Option<String>,
    opening: bool,
    session: Option<String>,
    sign_in: Option<String>,
    state: State,
    write: bool,
    expires: u64,
    ceiling: u64,
    attached: bool,
    // If sharing is paused before first observation, establish a fresh
    // serial history boundary when attaching as well.
    resumed: bool,
    epoch: u64,
    first: u64,
    last: u64,
    // One successful, complete observation permits at most one action.
    seen: Option<String>,
    lock: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl Grant {
    fn visible(&self, standing: Option<&str>) -> Json {
        let Json::Object(mut entries) = Json::object([
            ("id", self.id.as_str().into()),
            ("client", self.client.as_str().into()),
            ("machine", self.machine.as_str().into()),
            ("channel", self.channel.as_str().into()),
            ("opening", self.opening.into()),
            ("state", self.state.name().into()),
            ("write", self.write.into()),
            ("expires", self.expires.into()),
        ]) else {
            unreachable!()
        };
        if standing == Some(self.client.as_str()) && self.channel == "serial" {
            entries.push(("standing".into(), true.into()));
        }
        if let Some(s) = &self.session {
            entries.push(("session".into(), s.as_str().into()));
        }
        if let Some(p) = &self.program {
            entries.push(("program".into(), p.as_str().into()));
        }
        Json::Object(entries)
    }

    fn handle(&self) -> Json {
        Json::object([
            ("handle", self.id.as_str().into()),
            ("state", self.state.name().into()),
            ("expires", self.expires.into()),
            ("channel", self.channel.as_str().into()),
            ("write", self.write.into()),
        ])
    }

    fn belongs(&self, delegate: &Delegate) -> bool {
        self.client == delegate.client && self.owner.subject == delegate.person.subject && self.expires > now() && delegate.expires > now()
    }

    fn browser(&self, person: &Person, sign_in: &str) -> bool {
        self.owner.subject == person.subject && self.sign_in.as_deref().is_none_or(|id| id == sign_in) && self.expires > now()
    }
}

pub(super) struct Mcp {
    settings: Settings,
    gateway: Client,
    grants: Mutex<HashMap<String, Grant>>,
    calls: tokio::sync::Semaphore,
    // Keys are limited to the operator's finite client list.
    rate: Mutex<HashMap<String, (u64, u16)>>,
}

impl Mcp {
    pub(super) fn new(settings: Settings) -> Result<Self, String> {
        let gateway = Client::new(settings.authorities.as_deref())?.with_limits(Duration::from_secs(5), MAX_OUTPUT);
        Ok(Self { settings, gateway, grants: Mutex::default(), calls: tokio::sync::Semaphore::new(16), rate: Mutex::default() })
    }

    fn admit(&self, client: &str) -> bool {
        let mut rates = self.rate.lock().unwrap_or_else(|e| e.into_inner());
        let (at, count) = rates.entry(client.to_owned()).or_default();
        let second = now();
        if *at != second {
            *at = second;
            *count = 0;
        }
        *count = count.saturating_add(1);
        *count <= 60
    }

    fn grants(&self) -> std::sync::MutexGuard<'_, HashMap<String, Grant>> {
        let mut grants = self.grants.lock().unwrap_or_else(|e| e.into_inner());
        let at = now();
        grants.retain(|_, grant| grant.expires > at);
        grants
    }

    fn rule(&self, client: &str, machine: &str, channel: &str) -> Option<&auth::Rule> {
        self.settings.rules.iter().find(|r| r.client == client && r.machine == machine && r.channel == channel)
    }

    fn get(&self, id: &str) -> ResultOf<Grant> {
        self.grants().get(id).cloned().ok_or("ended")
    }

    fn current(&self, g: &Grant) -> bool {
        self.grants().get(&g.id).is_some_and(|current| current.epoch == g.epoch)
    }

    // The caller holds the grant's call lock. Stop, pause and local
    // takeover can still advance its epoch while the gateway answers.
    async fn attach(&self, g: &mut Grant) -> ResultOf<()> {
        self.send(g, "attach", &empty()).await?;
        if g.resumed && g.channel == "serial" {
            let resumed = self.send(g, "resume", &empty()).await;
            if let Err(why) = resumed {
                let _ = self.send(g, "revoke", &empty()).await;
                return Err(why);
            }
            if g.state == State::Control {
                if let Err(why) = self.send(g, "control", &empty()).await {
                    let _ = self.send(g, "revoke", &empty()).await;
                    return Err(why);
                }
            }
        }
        {
            let mut all = self.grants();
            if let Some(saved) = all.get_mut(&g.id).filter(|s| s.epoch == g.epoch) {
                saved.attached = true;
                g.attached = true;
                return Ok(());
            }
        }
        let _ = self.send(g, "revoke", &empty()).await;
        Err("ended")
    }

    async fn send(&self, g: &Grant, operation: &str, arguments: &Json) -> ResultOf<Json> {
        let session = g.session.as_deref().ok_or("waiting-for-browser")?;
        let args = arguments.write();
        let expires = g.expires.to_string();
        let pairs = [
            ("session", session),
            ("subject", g.owner.subject.as_str()),
            ("channel", g.channel.as_str()),
            ("grant", g.id.as_str()),
            ("operation", operation),
            ("expires", expires.as_str()),
            ("arguments", args.as_str()),
            ("write", if g.write { "1" } else { "0" }),
            ("control", if g.state == State::Control { "1" } else { "0" }),
        ];
        let got = self
            .gateway
            .send_form(&self.settings.gateway, &pairs, Some(("away-server", &self.settings.secret)))
            .await
            .map_err(|_| if operation == "write" { "delivery-unknown" } else { "gateway-unavailable" })?;
        let result = std::str::from_utf8(&got.body).ok().and_then(|s| Json::read(s).ok());
        match result {
            Some(value @ Json::Object(_)) if got.status == 200 => Ok(value),
            Some(value) => Err(match value.text_of("error") {
                Some("stale") => "stale",
                Some("no-control") => "no-control",
                Some("ended") => "ended",
                Some("paused") => "paused",
                Some("busy") => "busy",
                Some("unavailable") => "unavailable",
                Some("protected") => "protected",
                Some("read-only") => "read-only",
                Some("delivery-unknown") => "delivery-unknown",
                Some("bad-arguments") => "bad-arguments",
                Some("bad-action") => "bad-action",
                Some("bad-cursor") => "bad-cursor",
                Some("too-large") => "too-large",
                _ => "refused",
            }),
            None => Err(if operation == "write" { "delivery-unknown" } else { "gateway-unavailable" }),
        }
    }
}

fn channel(s: &Running) -> &'static str {
    if s.program.is_some() {
        "remoteapp"
    } else {
        s.over.written()
    }
}

fn same_destination(s: &Running, m: &Machine) -> bool {
    s.machine == m.name
        && s.address == m.address
        && s.console == m.console
        && s.collection == m.collection
        && s.served_by == m.served_by
        && s.kept == m.kept
        && m.signs_in.select(Some(super::way_of_signing_in(s.restricted_admin, s.themselves, s.kept.as_deref()))).is_some()
        && match &s.program {
            None => m.desktop == Some((s.over, s.port)),
            Some(program) => super::offers_program(m, program, s.port),
        }
}

impl GettingIn {
    pub(in crate::getting_in) fn mcp_ended(&self, session: &str) {
        if let Some(mcp) = &self.mcp {
            mcp.grants().retain(|_, g| g.session.as_deref() != Some(session));
        }
    }

    // An owner must still be signed in, the chosen machine must still be
    // available to both identities, and the running destination must match.
    fn eligible(&self, g: &Grant, person: &Person, writing: bool) -> bool {
        if g.owner.subject != person.subject || g.expires <= now() {
            return false;
        }
        let (catalog, _) = self.register.in_force();
        let Some((machine, _)) = catalog.reached_by(&person.groups).into_iter().find(|(m, _)| m.name == g.machine) else { return false };
        if writing && !machine.input_for(&person.groups) {
            return false;
        }
        if let Some(id) = &g.session {
            let Some(s) = self.sessions.running(id) else { return false };
            if !same_destination(&s, machine) || s.person.subject != person.subject || channel(&s) != g.channel || (writing && !s.input) {
                return false;
            }
            let Some((current, false)) = self.signing.as_ref().and_then(|signing| signing.sign_ins.who(&s.sign_in, now())) else {
                return false;
            };
            if current.subject != person.subject
                || !catalog.reached_by(&current.groups).iter().any(|(m, _)| m.name == g.machine)
                || (writing && !machine.input_for(&current.groups))
            {
                return false;
            }
        }
        if let Some(sign_in) = &g.sign_in {
            let Some((owner, false)) = self.signing.as_ref().and_then(|signing| signing.sign_ins.who(sign_in, now())) else {
                return false;
            };
            if owner.subject != person.subject
                || !catalog.reached_by(&owner.groups).iter().any(|(m, _)| m.name == g.machine)
                || (writing && !machine.input_for(&owner.groups))
            {
                return false;
            }
        }
        true
    }

    // Record only server-selected fields. In particular no free-form tool
    // arguments, responses, token, browser cookie or controller secret.
    async fn audit_mcp(&self, person: &Person, client: &str, g: Option<&Grant>, operation: &str, outcome: &str) -> ResultOf<()> {
        let details = Json::object([
            ("client", client.into()),
            ("operation", operation.into()),
            ("outcome", outcome.into()),
            ("grant", g.map_or(Json::Null, |g| g.id.as_str().into())),
            ("session", g.and_then(|g| g.session.as_deref()).map_or(Json::Null, Json::from)),
            ("channel", g.map_or(Json::Null, |g| g.channel.as_str().into())),
            ("write", g.is_some_and(|g| g.write).into()),
        ]);
        let record = Record {
            key: Records::key().map_err(|_| "audit-unavailable")?,
            kind: "session-mcp".into(),
            person: Some((person.subject.clone(), person.name.clone())),
            machine: g.map(|g| g.machine.clone()),
            details,
        };
        self.records.add(&record).await.map_err(|_| "audit-unavailable")
    }
}
