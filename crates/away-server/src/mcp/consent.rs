//! Only the authenticated Away page can grant access. Revocation always
//! takes effect locally before waiting for an audit write or gateway reply.
use super::*;

impl GettingIn {
    pub(in crate::getting_in) fn bind_mcp(&self, named: &[(String, String)], asked: &Asked) -> bool {
        let mut ids = named.iter().filter(|(key, _)| key == "mcp");
        let Some((_, id)) = ids.next() else { return true };
        let Some(mcp) = &self.mcp else { return false };
        let mut grants = mcp.grants();
        let Some(g) = grants.get_mut(id) else { return false };
        let channel = if asked.program.is_some() { "remoteapp" } else { asked.over.written() };
        if ids.next().is_some()
            || !g.opening
            || g.session.is_some()
            || g.state != State::Control
            || !g.write
            || !asked.input
            || g.sign_in.as_ref() != Some(&asked.sign_in)
            || g.owner.subject != asked.person.subject
            || g.machine != asked.machine
            || g.channel != channel
            || g.program.as_ref() != asked.program.as_ref().map(|(name, _)| name)
        {
            return false;
        }
        g.session = Some(asked.session.clone());
        g.epoch += 1;
        true
    }

    pub(in crate::getting_in) async fn mcp_takeover(&self, session: Option<&str>, id: Option<&str>) -> Answer {
        let (Some(mcp), Some(id), Some(session)) = (&self.mcp, id, session) else { return plain(StatusCode::NOT_FOUND, "No grant.\n") };
        let grant = {
            let mut grants = mcp.grants();
            let Some(g) = grants.get_mut(id).filter(|g| g.session.as_deref() == Some(session) && g.state == State::Control) else {
                return json(empty());
            };
            g.state = State::Reading;
            g.seen = None;
            g.epoch += 1;
            g.clone()
        };
        let _ = self.audit_mcp(&grant.owner, &grant.client, Some(&grant), "takeover", "local-input").await;
        json(empty())
    }

    pub(in crate::getting_in) async fn revoke_mcp(&self, sign_in: &str, person: &Person) {
        let Some(mcp) = &self.mcp else { return };
        let removed: Vec<_> = {
            let mut all = mcp.grants();
            all.extract_if(|_, g| {
                g.sign_in.as_deref() == Some(sign_in)
                    || g.session.as_ref().and_then(|s| self.sessions.running(s)).is_some_and(|s| s.sign_in == sign_in)
            })
            .map(|(_, g)| g)
            .collect()
        };
        for g in removed {
            if g.attached {
                let _ = mcp.send(&g, "revoke", &empty()).await;
            }
            let _ = self.audit_mcp(person, &g.client, Some(&g), "sign-out", "stopped").await;
        }
    }

    pub(super) async fn consent(&self, mcp: &Mcp, request: &Request<Incoming>) -> Answer {
        let Some((signing, person)) = self.signed_in(request) else {
            return plain(StatusCode::UNAUTHORIZED, "Sign in to manage sharing.\n");
        };
        let sign_in = cookie(request, SIGNED_IN).unwrap_or_default();
        if request.method() == Method::GET {
            let policy = mcp.settings.standing.as_ref().and_then(|s| s.policy(self, mcp, &person));
            let standing = policy.as_ref().and_then(|p| p.text_of("client"));
            let grants = mcp.grants().values().filter(|g| g.browser(&person, sign_in)).map(|g| g.visible(standing)).collect();
            let mut fields = vec![("enabled".to_owned(), true.into()), ("grants".to_owned(), Json::List(grants))];
            if let Some(p) = policy {
                fields.push(("standing".to_owned(), p));
            }
            return json(Json::Object(fields));
        }
        if request.method() != Method::POST {
            return plain(StatusCode::METHOD_NOT_ALLOWED, "Use GET or POST.\n");
        }
        if !from_aways_page(request, signing) {
            return plain(StatusCode::FORBIDDEN, "Only Away's pages can change access.\n");
        }
        let named = read_form(request.uri().query().unwrap_or_default()).unwrap_or_default();
        let value = |key: &str| named.iter().find(|(name, _)| name == key).map(|(_, v)| v.as_str());
        let Some(g) = value("id").and_then(|id| mcp.get(id).ok()).filter(|g| g.browser(&person, sign_in)) else {
            return plain(StatusCode::NOT_FOUND, "No such grant.\n");
        };
        let Some(seconds) = value("seconds").unwrap_or("600").parse::<u64>().ok().filter(|n| (1..=MAX_SECONDS).contains(n)) else {
            return plain(StatusCode::BAD_REQUEST, "The duration is outside the allowed range.\n");
        };
        let action = value("action").unwrap_or_default();
        match self.change_grant(mcp, &person, sign_in, g, action, seconds).await {
            Ok(()) => json(empty()),
            Err(why) => answer(StatusCode::CONFLICT, "application/json", Json::object([("error", why.into())]).write()),
        }
    }

    async fn change_grant(&self, mcp: &Mcp, person: &Person, sign_in: &str, g: Grant, action: &str, seconds: u64) -> ResultOf<()> {
        let reducing = matches!(action, "stop" | "decline" | "takeover" | "pause");
        let mut changed = g.clone();
        let operation = match (action, g.state) {
            ("stop" | "decline", _) => "revoke",
            ("pause", State::Reading | State::Control) => {
                changed.state = State::Paused;
                "pause"
            }
            ("takeover", State::Control) => {
                changed.state = State::Reading;
                "control"
            }
            ("resume", State::Paused) => {
                changed.state = State::Reading;
                changed.resumed = true;
                "resume"
            }
            ("control", State::Reading) if g.write => {
                changed.state = State::Control;
                "control"
            }
            ("read" | "write", State::Pending) if (action == "read" && !g.opening) || (action == "write" && g.write) => {
                changed.write = action == "write";
                changed.state = if changed.write { State::Control } else { State::Reading };
                changed.sign_in = Some(sign_in.to_string());
                changed.expires = (now() + seconds).min(g.ceiling);
                "approve"
            }
            _ => return Err("invalid-transition"),
        };
        if !reducing {
            if !self.eligible(&changed, person, changed.write) {
                return Err("refused");
            }
            self.audit_mcp(person, &g.client, Some(&changed), action, "approved").await?;
        }
        // For an existing connection, arm the gateway's local-input
        // interlock immediately. A client may wait before observing.
        let attaching = operation == "approve" && g.session.is_some();
        let _guard = if attaching { Some(g.lock.try_lock().map_err(|_| "busy")?) } else { None };
        changed.epoch += 1;
        {
            let mut all = mcp.grants();
            let current = all.get(&g.id).ok_or("ended")?;
            if current.epoch != g.epoch && operation != "revoke" {
                return Err("changed");
            }
            // A write or first attach can finish while the record is being
            // added. Never roll back its sequence or resurrect a stale view.
            changed.last = current.last;
            changed.attached = current.attached;
            changed.seen = None;
            if operation == "revoke" {
                all.remove(&g.id);
            } else {
                if changed.state == State::Control
                    && changed.session.is_some()
                    && all.values().any(|other| other.id != changed.id && other.session == changed.session && other.state == State::Control)
                {
                    return Err("busy");
                }
                all.insert(g.id.clone(), changed.clone());
            }
        }
        if attaching || (operation != "approve" && changed.attached) {
            let reply = if attaching { mcp.attach(&mut changed).await } else { mcp.send(&changed, operation, &empty()).await.map(|_| ()) };
            if reply.is_err() && operation != "revoke" {
                // An ambiguous handover must not restore authority later.
                mcp.grants().remove(&g.id);
                let _ = mcp.send(&changed, "revoke", &empty()).await;
                let _ = self.audit_mcp(person, &g.client, Some(&changed), action, "stopped").await;
                return Err("sharing-stopped");
            }
        }
        if reducing {
            let _ = self.audit_mcp(person, &g.client, Some(&changed), action, "applied").await;
        }
        Ok(())
    }
}
