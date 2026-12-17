//! A signed client and a browser using the same VNC connection through the
//! production server and gateway. Only the machine and identity provider
//! are stand-ins, and all connections stay on loopback.
use super::*;

pub(super) fn settings(port: u16) -> (Option<away_server::told::Mcp>, Option<away_gateway::sharing::Settings>) {
    let key = |_: &str| Ok("a5".repeat(32).into_bytes());
    let server = away_server::told::Mcp::read(
        |name| match name {
            "AWAY_MCP_CLIENTS" => Some(r#"[{"client":"workshop","machine":"tux-02","channel":"vnc","write":true}]"#.to_owned()),
            "AWAY_MCP_GATEWAY" => Some(format!("http://127.0.0.1:{port}/internal/mcp")),
            "AWAY_MCP_GATEWAY_SECRET_FILE" => Some("test".into()),
            _ => None,
        },
        key,
    )
    .unwrap();
    let gateway = away_gateway::Told::read(
        |name| match name {
            "AWAY_MCP_LISTEN" => Some(format!("127.0.0.1:{port}")),
            "AWAY_MCP_GATEWAY_SECRET_FILE" => Some("test".into()),
            _ => None,
        },
        key,
    )
    .unwrap();
    (server, gateway.sharing)
}

fn call(world: &World, token: &str, tool: &str, args: Json) -> Json {
    let origin = world.away.trim_start_matches("http://");
    let body = Json::object([
        ("jsonrpc", "2.0".into()),
        ("id", 1u64.into()),
        ("method", "tools/call".into()),
        ("params", Json::object([("name", tool.into()), ("arguments", args)])),
    ])
    .write();
    let request=format!("POST /mcp HTTP/1.1\r\nHost: {origin}\r\nConnection: close\r\nAuthorization: Bearer {token}\r\nAccept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len());
    let mut connection = std::net::TcpStream::connect(origin).unwrap();
    connection.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
    connection.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    connection.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let response = Json::read(body).unwrap();
    response.get("result").expect("tool result").clone()
}

fn data(reply: &Json) -> &Json {
    reply.get("structuredContent").expect("a structured answer")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_mcp_client_observes_and_types_into_the_browsers_vnc_session_and_loses_control_on_local_input() {
    let Some(world) = configured("mcp-vnc", None, true).await else { return };
    let mut browser = Browser::default();
    browser.sign_in(&world);
    let (status, body) = browser.open(&world, "tux-02");
    assert_eq!(status, 200);
    let opened = Json::read(&body).unwrap();
    let id = opened.text_of("session").unwrap();
    let mut session = Session::begin(&world, &browser.signed_in_as(&world), opened.text_of("ticket").unwrap()).await;
    let (_, desktop) = session.steps().await;
    assert!(desktop.get("desktop").is_some());
    let drawn = session.until("drawn").await.get("drawn").and_then(Json::count).unwrap();
    session.say(Json::object([("seen", drawn.into())])).await;
    let at = away_part::time::now().as_secs();
    let token = world._service.access_token(&Json::object([
        ("iss", world._service.address().into()),
        ("sub", "7c1f".into()),
        ("typ", "Bearer".into()),
        ("scope", "away.read away.write".into()),
        ("azp", "workshop".into()),
        ("aud", format!("{}/mcp", world.away).into()),
        ("groups", Json::List(vec!["staff".into()])),
        ("iat", at.into()),
        ("exp", (at + 300).into()),
    ]));
    let joined = call(
        &world,
        &token,
        "attach_session",
        Json::object([("session", id.into()), ("channel", "vnc".into()), ("request_id", 1u64.into()), ("write", true.into())]),
    );
    let grant = data(&joined).text_of("handle").expect("a request");
    let consent = format!("{}/api/mcp?id={grant}&action=", world.away);
    assert_eq!(browser.ask("POST", &format!("{consent}write"), true).0, 200);
    let observe = || call(&world, &token, "observe", Json::object([("handle", grant.into())]));
    let current = observe();
    let view = data(&current);
    assert_eq!(view.text_of("writer"), Some("client"), "{view:?}");
    assert_eq!(view.get("width").and_then(Json::count), Some(200));
    let content = current.get("content").and_then(Json::list).unwrap();
    assert!(content[1].text_of("data").unwrap().starts_with("iVBOR"));
    let send = |request: u64, revision: &str| {
        call(
            &world,
            &token,
            "write",
            Json::object([
                ("handle", grant.into()),
                ("request_id", request.into()),
                ("revision", revision.into()),
                ("action", Json::object([("type", "key".into()), ("key", "a".into())])),
            ]),
        )
    };
    let result = send(2, view.text_of("revision").unwrap());
    assert_eq!(data(&result).get("accepted"), Some(&Json::Flag(true)), "{result:?}");
    assert_eq!(data(&send(2, view.text_of("revision").unwrap())).text_of("error"), Some("already-submitted"));
    let typed = stand_in::vnc::typed(0x61);
    while session.pixel(5, 5) != [typed[0], typed[1], typed[2]] {
        let drawn = session.until("drawn").await.get("drawn").and_then(Json::count).unwrap();
        session.say(Json::object([("seen", drawn.into())])).await;
    }
    assert_eq!(world.open_desk.seen().last().unwrap().keys, [(0x61, true), (0x61, false)]);
    session.did(&[2, 0, 1, 0, 9, 0, 9, 2, 0, 0, 0, 9, 0, 9]).await;
    let clicked = stand_in::vnc::CLICKED;
    while session.pixel(12, 12) != [clicked[0], clicked[1], clicked[2]] {
        let drawn = session.until("drawn").await.get("drawn").and_then(Json::count).unwrap();
        session.say(Json::object([("seen", drawn.into())])).await;
    }
    let page = format!("{}/api/mcp", world.away);
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let grants = browser.ask("GET", &page, false).2;
            if grants.contains("\"state\":\"reading\"") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("gateway notified the browser's server");
    let current = observe();
    assert_eq!(data(&current).text_of("writer"), Some("person"));
    assert_eq!(data(&send(3, data(&current).text_of("revision").unwrap())).text_of("error"), Some("no-control"));
    assert_eq!(browser.ask("POST", &format!("{consent}stop"), true).0, 200);
    assert_eq!(data(&observe()).text_of("error"), Some("ended"));
    session.say(Json::object([("leaves", true.into())])).await;
    assert_eq!(session.until("ended").await.text_of("ended"), Some("left"));
}
