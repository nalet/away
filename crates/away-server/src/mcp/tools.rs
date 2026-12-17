//! Each call checks the client's grant against today's register and the
//! owner's live browser sign-in. Mutating request numbers are consumed before
//! dispatch, even if the gateway's answer never arrives.
use super::*;

pub(super) const NAMES: [&str; 7] = ["list_targets", "list_sessions", "attach_session", "open_session", "observe", "write", "disconnect"];

fn offered(machine: &Machine, channel: &str) -> bool {
    if channel == "remoteapp" {
        !machine.programs.is_empty()
    } else {
        machine.desktop.is_some_and(|(over, _)| over.written() == channel)
    }
}

fn allowed_action(action: &Json, channel: &str) -> bool {
    let coord = |field| action.get(field).and_then(Json::count).is_some_and(|n| n <= 65535);
    match action.text_of("type") {
        Some("text") => closed(action, &["type", "text"]) && text(action, "text").is_ok(),
        Some("key") => {
            closed(action, &["type", "key", "modifiers"])
                && text(action, "key").is_ok_and(|key| key.len() <= 24 && key.is_ascii())
                && action.get("modifiers").is_none_or(|m| {
                    m.list().is_some_and(|list| {
                        list.len() <= 4
                            && list
                                .iter()
                                .enumerate()
                                .all(|(i, v)| matches!(v.text(), Some("Control" | "Alt" | "Shift" | "Meta")) && !list[..i].contains(v))
                    })
                })
        }
        _ if channel == "serial" => false,
        Some(kind @ ("move" | "click" | "drag" | "scroll")) if coord("x") && coord("y") => {
            let button = action.get("button").is_none_or(|v| matches!(v.text(), Some("left" | "middle" | "right")));
            match kind {
                "move" => closed(action, &["type", "x", "y"]),
                "click" => closed(action, &["type", "x", "y", "button"]) && button,
                "drag" => closed(action, &["type", "x", "y", "button", "to_x", "to_y"]) && button && coord("to_x") && coord("to_y"),
                "scroll" => {
                    closed(action, &["type", "x", "y", "delta"])
                        && matches!(action.get("delta"),Some(Json::Number(n)) if n.fract()==0.0 && *n!=0.0 && n.abs()<=1200.0)
                }
                _ => false,
            }
        }
        _ => false,
    }
}

impl GettingIn {
    fn choices(&self, mcp: &Mcp, d: &Delegate, sessions: bool, args: &Json) -> ResultOf<Json> {
        if !closed(args, &["cursor"]) {
            return Err("bad-arguments");
        }
        let cursor = match args.get("cursor") {
            None => 0,
            Some(c) => c.text().and_then(|s| s.parse::<usize>().ok()).ok_or("bad-arguments")?,
        };
        let (catalog, _) = self.register.in_force();
        let reached = catalog.reached_by(&d.person.groups);
        let mut choices = Vec::new();
        if sessions {
            for (id, s) in self.sessions.running_for(&d.person.subject) {
                let Some(rule) = mcp.rule(&d.client, &s.machine, channel(&s)) else { continue };
                let Some((machine, _)) = reached.iter().find(|(m, _)| same_destination(&s, m)) else { continue };
                let Some((owner, false)) = self.signing.as_ref().and_then(|signing| signing.sign_ins.who(&s.sign_in, now())) else {
                    continue;
                };
                if owner.subject != d.person.subject || !catalog.reached_by(&owner.groups).iter().any(|(m, _)| m.name == s.machine) {
                    continue;
                }
                let controlled = mcp.grants().values().any(|g| g.session.as_deref() == Some(&id) && g.state == State::Control);
                choices.push(Json::object([
                    ("session", id.into()),
                    ("machine", s.machine.into()),
                    ("channel", rule.channel.as_str().into()),
                    (
                        "write",
                        (s.input && d.write && rule.write && machine.input_for(&d.person.groups) && machine.input_for(&owner.groups))
                            .into(),
                    ),
                    ("writer", if controlled { "client" } else { "person" }.into()),
                ]));
            }
        } else {
            for rule in mcp.settings.rules.iter().filter(|rule| rule.client == d.client) {
                let Some((m, _)) = reached.iter().find(|(m, _)| m.name == rule.machine && offered(m, &rule.channel)) else { continue };
                let write = rule.write && d.write && m.input_for(&d.person.groups);
                let programs =
                    if rule.channel == "remoteapp" { m.programs.iter().map(|p| p.name.as_str().into()).collect() } else { Vec::new() };
                choices.push(Json::object([
                    ("target", rule.machine.as_str().into()),
                    ("channel", rule.channel.as_str().into()),
                    ("write", write.into()),
                    ("open", (write && rule.open && d.open).into()),
                    ("programs", Json::List(programs)),
                ]));
            }
        }
        let next = cursor.saturating_add(40);
        let after = if next < choices.len() { next.to_string().into() } else { Json::Null };
        Ok(Json::object([
            (if sessions { "sessions" } else { "targets" }, Json::List(choices.into_iter().skip(cursor).take(40).collect())),
            ("nextCursor", after),
        ]))
    }

    fn request_grant(&self, mcp: &Mcp, d: &Delegate, opening: bool, args: &Json) -> ResultOf<Grant> {
        let request = number(args, "request_id")?;
        let way = text(args, "channel")?;
        let (target, session, program, write, sign_in) = if opening {
            if !closed(args, &["request_id", "target", "channel", "program"]) || !d.open {
                return Err("refused");
            }
            let program = if way == "remoteapp" {
                Some(text(args, "program")?)
            } else if args.get("program").is_some() {
                return Err("bad-arguments");
            } else {
                None
            };
            (text(args, "target")?.to_string(), None, program.map(str::to_string), true, None)
        } else {
            if !closed(args, &["request_id", "session", "channel", "write"]) {
                return Err("bad-arguments");
            }
            let session = text(args, "session")?;
            let s = self.sessions.running(session).filter(|s| s.person.subject == d.person.subject && channel(s) == way).ok_or("ended")?;
            let write = args.get("write").map_or(Ok(false), |v| v.flag().ok_or("bad-arguments"))?;
            (s.machine, Some(session.to_string()), None, write, Some(s.sign_in))
        };
        let rule = mcp.rule(&d.client, &target, way).ok_or("refused")?;
        if (opening && !rule.open) || (write && (!d.write || !rule.write)) {
            return Err("refused");
        }
        let (catalog, _) = self.register.in_force();
        if !catalog.reached_by(&d.person.groups).iter().any(|(m, _)| {
            m.name == target && offered(m, way) && program.as_ref().is_none_or(|name| m.programs.iter().any(|p| &p.name == name))
        }) {
            return Err("refused");
        }
        let g = Grant {
            id: random_name(),
            owner: d.person.clone(),
            client: d.client.clone(),
            machine: target,
            channel: way.to_string(),
            opening,
            session,
            program,
            write,
            sign_in,
            state: State::Pending,
            expires: (now() + 120).min(d.expires),
            ceiling: d.expires,
            epoch: 0,
            attached: false,
            resumed: false,
            first: request,
            last: request,
            seen: None,
            lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
        };
        if !self.eligible(&g, &d.person, write) {
            return Err("refused");
        }
        let mut all = mcp.grants();
        if let Some(old) = all.values().find(|old| old.belongs(d) && old.first == request) {
            if old.opening != g.opening
                || old.channel != g.channel
                || old.machine != g.machine
                || old.program != g.program
                || (old.state == State::Pending && old.write != g.write)
                || (!opening && old.session != g.session)
            {
                return Err("request-conflict");
            }
            return Ok(old.clone());
        }
        if all.len() >= MAX_GRANTS || all.values().filter(|old| old.owner.subject == g.owner.subject).count() >= MAX_PER_PERSON {
            return Err("busy");
        }
        if all.values().any(|other| {
            other.belongs(d)
                && other.machine == g.machine
                && other.channel == g.channel
                && other.opening == g.opening
                && (opening || other.session == g.session)
        }) {
            return Err("already-requested");
        }
        all.insert(g.id.clone(), g.clone());
        Ok(g)
    }

    async fn session_call(&self, mcp: &Mcp, d: &Delegate, name: &str, args: &Json, g: &Grant) -> ResultOf<Json> {
        if name == "disconnect" {
            if !closed(args, &["handle", "request_id"]) {
                return Err("bad-arguments");
            }
            if number(args, "request_id")? <= g.last {
                return Err("already-submitted");
            }
            mcp.grants().remove(&g.id);
            if g.attached {
                let _ = mcp.send(g, "disconnect", &empty()).await;
            }
            return Ok(Json::object([("state", "disconnected".into())]));
        }
        if g.state == State::Pending {
            return Err("approval-pending");
        }
        if g.state == State::Paused {
            return Err("paused");
        }
        if g.opening && g.session.as_ref().is_none_or(|id| self.sessions.running(id).is_none()) {
            return Err("waiting-for-browser");
        }
        let writing = name == "write";
        if writing {
            if !d.write || !g.write || g.state != State::Control {
                return Err("no-control");
            }
            if !closed(args, &["handle", "request_id", "revision", "action"])
                || text(args, "revision").is_err()
                || !args.get("action").is_some_and(|action| allowed_action(action, &g.channel))
            {
                return Err("bad-arguments");
            }
        } else if !closed(args, &["handle", "after", "limit"])
            || args.get("after").is_some_and(|v| v.text().is_none_or(|s| s.len() > 128))
            || args.get("limit").is_some_and(|v| v.count().is_none_or(|n| !(4..=16384).contains(&n)))
        {
            return Err("bad-arguments");
        }
        let _guard = g.lock.try_lock().map_err(|_| "busy")?;
        let mut current = mcp.get(&g.id)?;
        if current.epoch != g.epoch || !current.belongs(d) {
            return Err("refused");
        }
        if !self.eligible(g, &d.person, g.write) {
            mcp.grants().remove(&g.id);
            if current.attached {
                let _ = mcp.send(&current, "revoke", &empty()).await;
            }
            return Err("refused");
        }
        if !current.attached {
            if writing {
                return Err("observe-first");
            }
            match mcp.attach(&mut current).await {
                Err("ended") if current.opening => return Err("waiting-for-browser"),
                Err(why) => return Err(why),
                Ok(_) => {}
            }
        }
        if writing {
            let request = number(args, "request_id")?;
            let mut all = mcp.grants();
            let saved = all.get_mut(&g.id).filter(|s| s.epoch == g.epoch && s.state == State::Control).ok_or("no-control")?;
            if request <= saved.last {
                return Err("already-submitted");
            }
            if saved.seen.as_deref() != args.text_of("revision") {
                return Err("observe-first");
            }
            saved.seen = None;
            saved.last = request;
        }
        if !mcp.current(&current) || d.expires <= now() {
            return Err("ended");
        }
        let reply = mcp.send(&current, name, args).await;
        if !mcp.current(&current) || d.expires <= now() || !self.eligible(&current, &d.person, writing) {
            return Err("ended");
        }
        if g.state == State::Control
            && (matches!(reply, Err("no-control")) || reply.as_ref().ok().and_then(|v| v.text_of("writer")) == Some("person"))
        {
            let _ = self.mcp_takeover(g.session.as_deref(), Some(&g.id)).await;
        } else if !writing && g.state == State::Control {
            let mut all = mcp.grants();
            if let Some(saved) = all.get_mut(&g.id).filter(|s| s.epoch == g.epoch) {
                saved.seen = reply
                    .as_ref()
                    .ok()
                    .filter(|view| {
                        view.text_of("writer") == Some("client")
                            && view.get("gap").and_then(Json::flag) != Some(true)
                            && view.get("more").and_then(Json::flag) != Some(true)
                    })
                    .and_then(|v| v.text_of("revision"))
                    .map(str::to_owned);
            }
        }
        reply
    }

    pub(super) async fn call_tool(&self, mcp: &Mcp, d: &Delegate, name: &str, args: &Json) -> ResultOf<Json> {
        if !NAMES.contains(&name) || d.expires <= now() {
            return Err("refused");
        }
        let mut grant = args.text_of("handle").and_then(|id| mcp.get(id).ok()).filter(|g| g.belongs(d));
        // Only the name of a recognised action may be included, regardless
        // of what the caller supplied as text, a key, or an unknown kind.
        let operation = match (name, args.get("action").and_then(|a| a.text_of("type"))) {
            ("write", Some("text")) => "write-text",
            ("write", Some("key")) => "write-key",
            ("write", Some("move")) => "write-move",
            ("write", Some("click")) => "write-click",
            ("write", Some("drag")) => "write-drag",
            ("write", Some("scroll")) => "write-scroll",
            _ => name,
        };
        let logged = self.audit_mcp(&d.person, &d.client, grant.as_ref(), operation, "requested").await;
        if name != "disconnect" {
            logged?;
        }
        let reply = match name {
            "list_targets" | "list_sessions" => self.choices(mcp, d, name == "list_sessions", args),
            "open_session" | "attach_session" => self.request_grant(mcp, d, name == "open_session", args).map(|g| {
                let result = g.handle();
                grant = Some(g);
                result
            }),
            _ => match &grant {
                Some(g) => self.session_call(mcp, d, name, args, g).await,
                None => Err("ended"),
            },
        };
        let after =
            self.audit_mcp(&d.person, &d.client, grant.as_ref(), operation, reply.as_ref().map_or_else(|e| *e, |_| "accepted")).await;
        if name == "write" && reply.is_ok() && after.is_err() {
            return Err("delivery-unknown");
        }
        if name != "disconnect" {
            after?;
        }
        if name == "observe" && grant.as_ref().is_none_or(|g| !mcp.current(g) || d.expires <= now()) {
            return Err("ended");
        }
        reply
    }
}
