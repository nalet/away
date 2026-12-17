//! MCP over real HTTP with a signing service, the browser's consent page and
//! a gateway fixture. No physical machine or live user's session is involved.
use super::*;
use away_part::address::{form, read_form};
use away_part::http::{answer, carried, Answers, Listener};
use away_part::{base64, time, Measures};
use away_server::told::{Internal, Mcp};
use hyper::StatusCode;
use std::sync::{Arc, Mutex};

const RULES: &str = r#"[{"client":"workshop","machine":"fin-app-02","channel":"rdp","write":true,"open":true},
    {"client":"viewer","machine":"fin-app-02","channel":"rdp"},
    {"client":"workshop","machine":"hidden","channel":"vnc"}]"#;
const SCOPES: &str = "away.read away.write away.open";

fn config(rules: &str, endpoint: &str, secret: &str) -> Result<Option<Mcp>, String> {
    configured(rules, endpoint, secret, None)
}

fn configured(rules: &str, endpoint: &str, secret: &str, standing: Option<&str>) -> Result<Option<Mcp>, String> {
    Mcp::read(
        |key| match key {
            "AWAY_MCP_CLIENTS" => Some(rules.into()),
            "AWAY_MCP_STANDING" => standing.map(str::to_owned),
            "AWAY_MCP_GATEWAY" => Some(endpoint.into()),
            "AWAY_MCP_GATEWAY_SECRET_FILE" => Some("fixture".into()),
            _ => None,
        },
        |_| Ok(secret.as_bytes().to_vec()),
    )
}
fn setup(port: u16) -> Mcp {
    config(RULES, &format!("http://127.0.0.1:{port}/internal/mcp"), &"ab".repeat(32)).unwrap().unwrap()
}
fn jwt(world: &World, client: &str, scope: &str, subject: &str) -> String {
    let now = time::now().as_secs();
    let claims = Json::object([
        ("sub", subject.into()),
        ("iss", world.service.address().into()),
        ("aud", format!("{}/mcp", world.away).into()),
        ("azp", client.into()),
        ("exp", (now + 300).into()),
        ("iat", now.into()),
        ("typ", "Bearer".into()),
        ("scope", scope.into()),
        ("groups", Json::List(vec!["staff".into()])),
    ]);
    format!("Bearer {}", world.service.access_token(&claims))
}

fn send(world: &World, token: &str, body: &str) -> Page {
    send_from(world, token, &[], body)
}

fn send_from(world: &World, token: &str, keys: &[&str], body: &str) -> Page {
    let mut headers =
        vec![("authorization", token), ("content-type", "application/json"), ("accept", "application/json, text/event-stream")];
    headers.extend(keys.iter().map(|key| ("X-Away-Installation", *key)));
    Browser::default().send("POST", &format!("{}/mcp", world.away), &headers, body)
}

fn invoke(world: &World, token: &str, name: &str, args: Json) -> Json {
    call(world, token, name, args, &[], None)
}

fn call(world: &World, token: &str, name: &str, args: Json, keys: &[&str], thread: Option<&str>) -> Json {
    let mut params = vec![("name".into(), name.into()), ("arguments".into(), args)];
    if let Some(thread) = thread {
        params.push(("_meta".into(), Json::object([("threadId", thread.into())])));
    }
    let body =
        Json::object([("jsonrpc", "2.0".into()), ("id", 1u64.into()), ("method", "tools/call".into()), ("params", Json::Object(params))]);
    let response = send_from(world, token, keys, &body.write());
    assert_eq!(response.status, 200);
    let reply = response.says();
    let result = reply.get("result").unwrap_or_else(|| panic!("No result {reply:?}"));
    let content = result.get("structuredContent").expect("a tool result");
    assert_eq!(result.get("isError").and_then(Json::flag), Some(content.get("error").is_some()));
    content.clone()
}

#[test]
fn mcp_requires_valid_configuration() {
    let endpoint = "https://gateway.example/internal/mcp";
    let secret = "ab".repeat(32);
    assert!(config("[]", endpoint, &secret).is_err());
    assert!(config(RULES, endpoint, "too short").is_err());
    assert!(config(RULES, "http://gateway.example/internal/mcp", &secret).is_err());
    assert!(config(RULES, &format!("{endpoint}?other=1"), &secret).is_err());
    assert!(config(&RULES.replace("write", "rights"), endpoint, &secret).is_err());
    assert!(config(&RULES.replace("workshop", "*"), endpoint, &secret).is_err());
    assert!(config(&RULES.replace("\"write\":true", "\"write\":false"), endpoint, &secret).is_err());
    assert!(config(RULES, endpoint, &secret).is_ok());
}

const SERIAL_RULES: &str = r#"[{"client":"workshop","machine":"build-01-serial","channel":"serial","write":true,"open":true},
    {"client":"viewer","machine":"build-01-serial","channel":"serial","write":true,"open":true},
    {"client":"viewer","machine":"fin-app-02","channel":"rdp"}]"#;
const THREAD: &str = "11111111-1111-1111-1111-111111111111";
// SHA-256 covers the literal 64 ASCII bytes of the fixture header.
const INSTALLATION: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const KEY_HASH: &str = "a8ae6e6ee929abea3afcfc5258c8ccd6f85273e0d4626d26c7279f3250f77c8e";
const SERIAL_FILES: &str = "machines:
  - name: build-01-serial
    kind: linux
    address: controller.example
    desktop: { over: serial }
    console: build-01
    pin: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
    account: operator
    input: [staff]
    signs-in: { kept: serial-line }
rules:
  - name: open-line
    who: [staff]
    reaches: build-01-serial
";

fn standing() -> String {
    Json::object([("client", "workshop".into()), ("subject", "7c1f".into()), ("thread", THREAD.into()), ("keySha256", KEY_HASH.into())])
        .write()
}

fn serial_config(rules: &str, policy: &str) -> Result<Option<Mcp>, String> {
    configured(rules, "http://127.0.0.1:9/internal/mcp", &"ab".repeat(32), Some(policy))
}

#[test]
fn standing_requires_a_single_explicit_identity_and_only_serial_rules_with_open_and_write() {
    let policy = standing();
    assert!(serial_config(SERIAL_RULES, &policy).unwrap().is_some());
    assert!(Mcp::read(|key| (key == "AWAY_MCP_STANDING").then(standing), |_| unreachable!()).is_err());
    for invalid in [
        String::from("{}"),
        policy.replace("workshop", "unknown"),
        policy.replace("7c1f", "*"),
        policy.replace(THREAD, "another"),
        policy.replace(KEY_HASH, &KEY_HASH.to_uppercase()),
        policy.replace(KEY_HASH, "ab"),
        policy.replace("keySha256", "key"),
        policy.replace('}', r#","extra":true}"#),
    ] {
        assert!(serial_config(SERIAL_RULES, &invalid).is_err());
    }
    for invalid in [
        SERIAL_RULES.replacen(r#""channel":"serial""#, r#""channel":"kvm""#, 1),
        SERIAL_RULES.replacen(r#","open":true"#, "", 1),
        SERIAL_RULES.replacen(r#","write":true,"open":true"#, "", 1),
        SERIAL_RULES.replace(r#""viewer","machine":"fin-app-02""#, r#""workshop","machine":"fin-app-02""#),
    ] {
        assert!(serial_config(&invalid, &policy).is_err());
    }
}

#[test]
fn standing_binds_every_rpc_to_the_installation_and_every_tool_to_the_thread() {
    let world = world_with(|told| told.mcp = serial_config(SERIAL_RULES, &standing()).unwrap());
    let token = jwt(&world, "workshop", SCOPES, "7c1f");
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let key = [INSTALLATION];
    for body in [list, r#"{"jsonrpc":"2.0","id":2,"method":"initialize"}"#, r#"{"jsonrpc":"2.0","id":3,"method":"tools/call"}"#] {
        assert_eq!(send(&world, &token, body).status, 401);
    }
    for invalid in [KEY_HASH.to_owned(), INSTALLATION.to_uppercase(), "aa".repeat(32), "ff".repeat(31)] {
        assert_eq!(send_from(&world, &token, &[&invalid], list).status, 401);
    }
    assert_eq!(send_from(&world, &token, &[INSTALLATION, INSTALLATION], list).status, 401);
    for invalid in [jwt(&world, "workshop", SCOPES, "9d2e"), jwt(&world, "workshop", "away.write", "7c1f"), "Bearer invalid".into()] {
        assert_eq!(send_from(&world, &invalid, &key, list).status, 401);
    }
    assert!(send_from(&world, &token, &key, list).says().write().contains("\"open_session\""));
    let read = jwt(&world, "workshop", "away.read", "7c1f");
    let tools = send_from(&world, &read, &key, list).says().write();
    assert!(!tools.contains("\"open_session\"") && !tools.contains("\"name\":\"write\""));

    for name in ["list_targets", "list_sessions", "attach_session", "open_session", "observe", "write", "disconnect"] {
        for thread in [None, Some("11111111-1111-1111-1111-111111111112")] {
            let denied = call(&world, &token, name, Json::object([]), &key, thread);
            assert_eq!(denied.text_of("error"), Some("refused"), "{name}");
        }
    }
    // Putting the correct thread inside the arguments cannot replace params._meta.
    let misplaced = call(&world, &token, "list_targets", Json::object([("threadId", THREAD.into())]), &key, None);
    assert_eq!(misplaced.text_of("error"), Some("refused"));
    let accepted = call(&world, &token, "list_targets", Json::object([]), &key, Some(THREAD));
    assert_eq!(accepted.text_of("error"), Some("audit-unavailable"));
    // Other clients keep their ordinary authentication and consent path.
    let other = jwt(&world, "viewer", "away.read", "9d2e");
    assert_eq!(invoke(&world, &other, "list_targets", Json::object([])).text_of("error"), Some("audit-unavailable"));
    assert!(world.lines.kept().iter().all(|line| !line.contains(INSTALLATION) && !line.contains(THREAD) && !line.contains(&token)));
}

#[test]
fn only_the_signed_in_person_with_serial_access_gets_the_opaque_standing_policy() {
    let files = Folder::with("mcp-standing", &[("machines.yaml", SERIAL_FILES)]);
    let world = world_with(|told| {
        told.files = Some(files.0.clone());
        told.mcp = serial_config(SERIAL_RULES, &standing()).unwrap();
    });
    let url = format!("{}/api/mcp", world.away);
    let mut browser = Browser::default();
    assert_eq!(browser.get(&url).status, 401);
    browser.sign_in(&world, "/");
    let page = browser.get(&url).says();
    let policy = page.get("standing").expect("standing access for the owner");
    assert_eq!(policy.text_of("client"), Some("workshop"));
    assert_eq!(policy.get("machines"), Some(&Json::List(vec!["build-01-serial".into()])));
    assert!(!policy.text_of("policy").unwrap().is_empty());
    assert_eq!(browser.get(&url).says().get("standing"), Some(policy));
    for private in [INSTALLATION, KEY_HASH, THREAD, "controller.example", "serial-line", "\"7c1f\""] {
        assert!(!page.write().contains(private));
    }
    // The public name stayed the same, but the browser must not reuse consent for a different controller.
    std::fs::write(files.0.join("machines.yaml"), SERIAL_FILES.replace("controller.example", "replacement.example")).unwrap();
    until("the new controller requires fresh consent", || {
        let changed = browser.get(&url).says();
        changed.get("standing").and_then(|s| s.text_of("policy")).is_some_and(|p| Some(p) != policy.text_of("policy"))
    });
    // Same machine access with another subject, then the right subject without its group.
    for person in [away_server::stand_in::person(), Json::object([("sub", "7c1f".into()), ("name", "Sam".into())])] {
        world.service.signs_in(person);
        let mut other = Browser::default();
        other.sign_in(&world, "/");
        assert!(other.get(&url).says().get("standing").is_none());
    }
}

#[test]
fn standing_requests_stay_pending_until_the_matching_browser_accepts() {
    let Some(database) = a_database_of_its_own() else { return };
    let files = Folder::with("mcp-standing-approval", &[("machines.yaml", SERIAL_FILES)]);
    let world = world_with(|told| {
        told.files = Some(files.0.clone());
        told.mcp = serial_config(SERIAL_RULES, &standing()).unwrap();
        told.database = Some(database.clone());
    });
    until("the database is reached", || world.lines.kept().iter().any(|line| line.contains("the database is reached, and in shape")));
    let mut browser = Browser::default();
    browser.sign_in(&world, "/");
    let token = jwt(&world, "workshop", SCOPES, "7c1f");
    let open = Json::object([("target", "build-01-serial".into()), ("channel", "serial".into()), ("request_id", 1u64.into())]);
    let request = |token: &str| call(&world, token, "open_session", open.clone(), &[INSTALLATION], Some(THREAD));
    assert_eq!(request(&jwt(&world, "workshop", "away.read away.write", "7c1f")).text_of("error"), Some("refused"));
    let pending = request(&token);
    assert_eq!(pending.text_of("state"), Some("pending"));
    let handle = pending.text_of("handle").unwrap();
    // A normal client asking for exactly the same machine still needs its own consent.
    let ordinary = invoke(&world, &jwt(&world, "viewer", SCOPES, "7c1f"), "open_session", open);
    assert_eq!(ordinary.text_of("state"), Some("pending"));
    let url = format!("{}/api/mcp", world.away);
    let page = browser.get(&url).says();
    let grants = page.get("grants").and_then(Json::list).unwrap();
    assert_eq!(grants.len(), 2);
    let marked = grants.iter().find(|g| g.text_of("id") == Some(handle)).unwrap();
    assert_eq!(marked.text_of("state"), Some("pending"));
    assert_eq!(marked.get("standing"), Some(&Json::Flag(true)));
    let other = grants.iter().find(|g| g.text_of("id") == ordinary.text_of("handle")).unwrap();
    assert!(other.get("standing").is_none());

    let approve = format!("{url}?id={handle}&action=write");
    let headers = [(FROM_AWAYS_PAGE, "1")];
    assert_eq!(browser.ask("POST", &approve, &[]).status, 403);
    world.service.signs_in(away_server::stand_in::person());
    let mut foreign = Browser::default();
    foreign.sign_in(&world, "/");
    assert_eq!(foreign.ask("POST", &approve, &headers).status, 404);
    assert_eq!(browser.ask("POST", &approve, &headers).status, 200);
    let page = browser.get(&url).says();
    let grants = page.get("grants").and_then(Json::list).unwrap();
    assert_eq!(grants.iter().find(|g| g.text_of("id") == Some(handle)).unwrap().text_of("state"), Some("control"));
    assert_eq!(grants.iter().find(|g| g.text_of("client") == Some("viewer")).unwrap().text_of("state"), Some("pending"));
    for (_, _, data) in records(&database) {
        for private in [INSTALLATION, KEY_HASH, THREAD] {
            assert!(!data.write().contains(private));
        }
    }
}

#[test]
fn mcp_disabled_means_no_endpoint_or_metadata() {
    let world = world();
    let mut browser = Browser::default();
    for path in ["/mcp", "/.well-known/oauth-protected-resource/mcp", "/.well-known/oauth-protected-resource"] {
        assert_eq!(browser.get(&format!("{}{path}", world.away)).status, 404);
    }
    assert_eq!(send(&world, "Bearer not-a-token", "{}").status, 404);
    assert_eq!(browser.get(&format!("{}/api/mcp", world.away)).says().get("enabled"), Some(&Json::Flag(false)));
}

#[test]
fn mcp_checks_the_bearer_resource_and_the_origin_on_every_call() {
    let world = world_with(|told| told.mcp = Some(setup(9)));
    let mut browser = Browser::default();
    let endpoint = format!("{}/mcp", world.away);
    let metadata = format!("{}/.well-known/oauth-protected-resource/mcp", world.away);
    assert_eq!(browser.get(&metadata).says().text_of("resource"), Some(endpoint.as_str()));
    let unauthorized = send(&world, "Bearer no", "{}");
    assert_eq!(unauthorized.status, 401);
    assert!(unauthorized.header("www-authenticate").unwrap().contains(&metadata));
    for invalid in [jwt(&world, "unknown", SCOPES, "7c1f"), jwt(&world, "workshop", "away.write", "7c1f")] {
        assert_eq!(send(&world, &invalid, "{}").status, 401);
    }
    let token = jwt(&world, "workshop", SCOPES, "7c1f");
    browser.sign_in(&world, "/");
    assert!(browser.get(&format!("{}/api/mcp", world.away)).says().get("standing").is_none());
    assert_eq!(browser.ask("POST", &endpoint, &[("authorization", &token)]).status, 401);
    assert_eq!(browser.ask("POST", &endpoint, &[("origin", "https://another.example")]).status, 403);
    let init = send(&world, &token, r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#).says();
    assert_eq!(init.get("result").unwrap().text_of("protocolVersion"), Some("2025-11-25"));
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let full = send(&world, &token, list).says();
    assert!(full.write().contains("\"open_session\""));
    let read = send(&world, &jwt(&world, "viewer", "away.read", "7c1f"), list).says();
    assert!(!read.write().contains("\"open_session\""));
    assert!(!read.write().contains("\"name\":\"write\""));
    assert_eq!(send(&world, &token, "{").status, 400);
    let discover = r#"{"jsonrpc":"2.0","id":"d","method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientInfo":{"name":"viewer","version":"1"},"io.modelcontextprotocol/clientCapabilities":{}}}}"#;
    let modern = |method| {
        Browser::default().send(
            "POST",
            &endpoint,
            &[
                ("authorization", &token),
                ("content-type", "application/json"),
                ("mcp-protocol-version", "2026-07-28"),
                ("mcp-method", method),
            ],
            discover,
        )
    };
    assert!(modern("server/discover").says().write().contains("supportedVersions"));
    assert_eq!(modern("tools/call").status, 400);
    assert_eq!(invoke(&world, &token, "list_targets", Json::object([])).text_of("error"), Some("audit-unavailable"));
    assert!(world.lines.kept().iter().all(|line| !line.contains(&token)));
}

fn serve_gateway(world: &World, port: u16) -> (Arc<Mutex<Vec<String>>>, Stopper) {
    let listener = world._runtime.block_on(Listener::bind("test-gateway", &format!("127.0.0.1:{port}"))).unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let captured = calls.clone();
    let answers: Answers = Arc::new(move |request| {
        let captured = captured.clone();
        Box::pin(async move {
            assert_eq!(request.uri().path(), "/internal/mcp");
            let auth = base64::ordinary(format!("away-server:{}", "ab".repeat(32)).as_bytes());
            assert_eq!(request.headers()["authorization"], format!("Basic {auth}"));
            let body = carried(request, 32768).await.unwrap();
            let fields: HashMap<_, _> = read_form(std::str::from_utf8(&body).unwrap()).unwrap().into_iter().collect();
            assert_eq!(fields["channel"], "rdp");
            assert_eq!(fields["subject"], "7c1f");
            let op = &fields["operation"];
            captured.lock().unwrap().push(op.clone());
            let result = match op.as_str() {
                "observe" => Json::object([
                    ("image", "ZmFrZQ==".into()),
                    ("revision", "19".into()),
                    ("writer", if fields["control"] == "1" { "client" } else { "person" }.into()),
                ]),
                "write" => Json::object([("accepted", true.into())]),
                _ => Json::object([("ok", true.into())]),
            };
            answer(StatusCode::OK, "application/json", result.write())
        })
    });
    let (stopper, stop) = stop::pair();
    world._runtime.spawn(listener.answer_with(answers, stop, Lines::kept_for("gateway"), Measures::of("gateway")));
    (calls, stopper)
}

#[test]
fn mcp_uses_the_browser_ticket_then_grants_exactly_one_writer() {
    let Some(database) = a_database_of_its_own() else { return };
    let port = free_port();
    let internal = free_port();
    let world = world_with(|told| {
        told.mcp = Some(setup(port));
        told.internal = Some(Internal { address: format!("127.0.0.1:{internal}"), certificate: None });
        told.database = Some(database.clone());
    });
    let (calls, _stopper) = serve_gateway(&world, port);
    until("the database is reached", || world.lines.kept().iter().any(|line| line.contains("the database is reached, and in shape")));
    let mut browser = Browser::default();
    browser.sign_in(&world, "/");
    let token = jwt(&world, "workshop", SCOPES, "7c1f");
    let viewer = jwt(&world, "viewer", "away.read", "7c1f");
    let targets = invoke(&world, &token, "list_targets", Json::object([]));
    assert!(targets.write().contains("fin-app-02"));
    assert!(!targets.write().contains("hidden"));
    let open = Json::object([("target", "fin-app-02".into()), ("channel", "rdp".into()), ("request_id", 1u64.into())]);
    assert_eq!(invoke(&world, &viewer, "open_session", open.clone()).text_of("error"), Some("refused"));
    let pending = invoke(&world, &token, "open_session", open.clone());
    assert_eq!(pending.text_of("state"), Some("pending"));
    assert_eq!(invoke(&world, &token, "open_session", open), pending);
    let handle = pending.text_of("handle").unwrap();
    let access = format!("{}/api/mcp?id={handle}&action=", world.away);
    let observe = Json::object([("handle", handle.into())]);
    let act = |browser: &mut Browser, action: &str| browser.ask("POST", &format!("{access}{action}"), &[(FROM_AWAYS_PAGE, "1")]).status;
    assert_eq!(invoke(&world, &token, "observe", observe.clone()).text_of("error"), Some("approval-pending"));
    assert_eq!(act(&mut browser, "read"), 409);
    assert_eq!(browser.ask("POST", &format!("{access}write"), &[]).status, 403);
    assert_eq!(act(&mut browser, "write"), 200);
    let address = format!("{}/api/sessions?machine=fin-app-02&mcp={handle}", world.away);
    let ticket = browser.ask("POST", &address, &[(FROM_AWAYS_PAGE, "1")]).says();
    assert_eq!(browser.ask("POST", &address, &[(FROM_AWAYS_PAGE, "1")]).status, 403);
    let body = form(&[("ticket", ticket.text_of("ticket").unwrap()), ("sign_in", &browser.cookie(&world, SIGNED_IN).unwrap())]);
    let taken = Browser::default().send("POST", &format!("http://127.0.0.1:{internal}/internal/take"), &[], &body);
    assert_eq!(taken.status, 200);
    let session = ticket.text_of("session").unwrap();
    assert!(invoke(&world, &token, "list_sessions", Json::object([])).write().contains(session));
    assert_eq!(invoke(&world, &viewer, "observe", observe.clone()).text_of("error"), Some("ended"));
    assert_eq!(invoke(&world, &jwt(&world, "workshop", SCOPES, "other"), "observe", observe.clone()).text_of("error"), Some("ended"));
    let frame = invoke(&world, &token, "observe", observe.clone());
    assert_eq!(frame.text_of("revision"), Some("19"), "{frame:?}");
    let repeated = Json::object([
        ("handle", handle.into()),
        ("revision", "19".into()),
        ("request_id", 1u64.into()),
        ("action", Json::object([("type", "key".into()), ("key", "Enter".into())])),
    ]);
    assert_eq!(invoke(&world, &token, "write", repeated).text_of("error"), Some("already-submitted"));
    let input = Json::object([
        ("handle", handle.into()),
        ("revision", "19".into()),
        ("request_id", 2u64.into()),
        ("action", Json::object([("type", "text".into()), ("text", "fixture-private-input".into())])),
    ]);
    assert_eq!(invoke(&world, &token, "write", input.clone()).get("accepted"), Some(&Json::Flag(true)));
    assert_eq!(invoke(&world, &token, "write", input.clone()).text_of("error"), Some("already-submitted"));
    assert_eq!(act(&mut browser, "takeover"), 200);
    assert_eq!(invoke(&world, &token, "write", input.clone()).text_of("error"), Some("no-control"));
    assert_eq!(invoke(&world, &token, "observe", observe.clone()).text_of("writer"), Some("person"));
    assert_eq!(act(&mut browser, "pause"), 200);
    assert_eq!(invoke(&world, &token, "observe", observe.clone()).text_of("error"), Some("paused"));
    assert_eq!(act(&mut browser, "resume"), 200);
    assert_eq!(invoke(&world, &token, "write", input.clone()).text_of("error"), Some("no-control"));
    assert_eq!(act(&mut browser, "control"), 200);
    let stale = Json::object([
        ("handle", handle.into()),
        ("revision", "19".into()),
        ("request_id", 3u64.into()),
        ("action", Json::object([("type", "key".into()), ("key", "Enter".into())])),
    ]);
    assert_eq!(invoke(&world, &token, "write", stale).text_of("error"), Some("observe-first"));
    assert_eq!(act(&mut browser, "stop"), 200);
    assert_eq!(invoke(&world, &token, "observe", observe).text_of("error"), Some("ended"));
    let attach = Json::object([("session", session.into()), ("channel", "rdp".into()), ("request_id", 3u64.into())]);
    let reading = invoke(&world, &viewer, "attach_session", attach);
    let read = reading.text_of("handle").unwrap();
    let page = format!("{}/api/mcp?id={read}&action=", world.away);
    let mut other = Browser::default();
    other.sign_in(&world, "/");
    assert_eq!(other.ask("POST", &format!("{page}read"), &[(FROM_AWAYS_PAGE, "1")]).status, 404);
    assert_eq!(browser.ask("POST", &format!("{page}read"), &[(FROM_AWAYS_PAGE, "1")]).status, 200);
    assert_eq!(calls.lock().unwrap().last().map(String::as_str), Some("attach"));
    assert_eq!(browser.ask("POST", &format!("{page}control"), &[(FROM_AWAYS_PAGE, "1")]).status, 409);
    assert_eq!(invoke(&world, &viewer, "observe", Json::object([("handle", read.into())])).text_of("writer"), Some("person"));
    let result = invoke(&world, &viewer, "disconnect", Json::object([("handle", read.into()), ("request_id", 4u64.into())]));
    assert_eq!(result.text_of("state"), Some("disconnected"));
    assert_eq!(calls.lock().unwrap().iter().filter(|op| op.as_str() == "write").count(), 1);
    assert!(records(&database).iter().all(|(_, _, data)| !data.write().contains("fixture-private-input")));
    assert!(world.lines.kept().iter().all(|line| !line.contains("fixture-private-input") && !line.contains("ZmFrZQ==")));
}
