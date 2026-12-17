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
    Mcp::read(
        |key| match key {
            "AWAY_MCP_CLIENTS" => Some(rules.into()),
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
    Browser::default().send(
        "POST",
        &format!("{}/mcp", world.away),
        &[("authorization", token), ("content-type", "application/json"), ("accept", "application/json, text/event-stream")],
        body,
    )
}

fn invoke(world: &World, token: &str, name: &str, args: Json) -> Json {
    let body = Json::object([
        ("jsonrpc", "2.0".into()),
        ("id", 1u64.into()),
        ("method", "tools/call".into()),
        ("params", Json::object([("name", name.into()), ("arguments", args)])),
    ]);
    let reply = send(world, token, &body.write()).says();
    reply.get("result").and_then(|result| result.get("structuredContent")).unwrap_or_else(|| panic!("No result {reply:?}")).clone()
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
