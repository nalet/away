//! A browser may remember consent for one installation of one serial client.
//! Thread metadata is supplied by the client, so it never replaces authentication
//! or the independent, randomly generated installation key.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub(super) struct Standing {
    pub client: String,
    pub subject: String,
    pub thread: String,
    key_hash: String,
}

impl Standing {
    pub fn read(raw: &str, rules: &[auth::Rule]) -> Result<Self, String> {
        let bad = || "AWAY_MCP_STANDING needs one serial-only client, subject, thread UUID and installation key SHA-256.".to_owned();
        let entry = Json::read(raw).map_err(|_| bad())?;
        if !closed(&entry, &["client", "subject", "thread", "keySha256"]) {
            return Err(bad());
        }
        let field = |name| {
            entry
                .text_of(name)
                .filter(|s| !s.is_empty() && s.trim() == *s && s.len() <= 256 && !s.contains('*') && !s.chars().any(char::is_control))
                .map(str::to_owned)
                .ok_or_else(bad)
        };
        let config = Self { client: field("client")?, subject: field("subject")?, thread: field("thread")?, key_hash: field("keySha256")? };
        let uuid = config.thread.len() == 36
            && config.thread.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
                }
            });
        let mut selected = rules.iter().filter(|r| r.client == config.client).peekable();
        if !uuid
            || !hex(config.key_hash.as_bytes())
            || selected.peek().is_none()
            || selected.any(|r| r.channel != "serial" || !r.open || !r.write)
        {
            return Err(bad());
        }
        Ok(config)
    }

    pub fn authentic(&self, headers: &hyper::HeaderMap, subject: &str) -> bool {
        let mut values = headers.get_all("x-away-installation").iter();
        let Some(first) = values.next() else { return false };
        let key = first.as_bytes();
        self.subject == subject && values.next().is_none() && hex(key) && encoded(&Sha256::digest(key)) == self.key_hash
    }

    // Invalidate stored browser permission on any change of identity, device,
    // trusted conversation, allowed targets or actual serial destination.
    pub fn policy(&self, getting: &GettingIn, mcp: &Mcp, person: &Person) -> Option<Json> {
        if person.subject != self.subject {
            return None;
        }
        let (catalog, _) = getting.register.in_force();
        let permitted = catalog.reached_by(&person.groups);
        let mut machines = vec![];
        let mut fingerprint = Sha256::new();
        let add = |state: &mut Sha256, field: &str| {
            state.update((field.len() as u64).to_be_bytes());
            state.update(field.as_bytes());
        };
        add(&mut fingerprint, &getting.signing.as_ref()?.service.settings().service);
        for field in [&self.client, &self.subject, &self.thread, &self.key_hash] {
            add(&mut fingerprint, field);
        }
        for rule in mcp.settings.rules.iter().filter(|r| r.client == self.client) {
            let (m, _) = permitted.iter().find(|(m, _)| m.name == rule.machine)?;
            let (over, port) = m.desktop?;
            if over.written() != "serial" || !m.input_for(&person.groups) {
                return None;
            }
            let console = m.console.as_ref()?;
            for field in [&m.name, &m.address, &console.account, &console.pin] {
                add(&mut fingerprint, field);
            }
            fingerprint.update(port.to_be_bytes());
            machines.push(m.name.as_str().into());
        }
        Some(Json::object([
            ("client", self.client.as_str().into()),
            ("machines", Json::List(machines)),
            ("policy", encoded(&fingerprint.finalize()).into()),
        ]))
    }
}
fn hex(value: &[u8]) -> bool {
    value.len() == 64 && value.iter().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn encoded(value: &[u8]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}
