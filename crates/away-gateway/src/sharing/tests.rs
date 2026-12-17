use super::*;
use crate::machine::Passes;

fn console(channel: &str, input: bool) -> Taken {
    Taken {
        channel: channel.to_owned(),
        input,
        console: Some(("build-01".into(), "test".into(), "pin".into())),
        session: channel.into(),
        machine: format!("build-01-{channel}"),
        address: "controller.example".into(),
        port: if channel == "kvm" { 443 } else { 623 },
        collection: None,
        served_by: vec![],
        program: None,
        themselves: false,
        restricted_admin: false,
        subject: "owner".into(),
        clipboard: Passes::NEITHER,
        over_vnc: false,
        kept: true,
    }
}

fn call(channel: &str, operation: &str, expires: u64) -> Request {
    Request {
        session: channel.into(),
        subject: "owner".into(),
        channel: channel.into(),
        grant: format!("grant-{channel}"),
        operation: operation.into(),
        write: true,
        control: true,
        expires,
        args: Json::Null,
    }
}

async fn request(line: &mut Live, r: Request) -> (Reply, Option<Vec<u8>>) {
    let registry = line.registry.clone();
    let (result, written) = tokio::join!(registry.dispatch(r), async {
        let c = line.next().await.unwrap();
        if let Some((bytes, reply)) = line.serial(c) {
            let _ = reply.send(Ok(accepted()));
            Some(bytes)
        } else {
            None
        }
    });
    (result, written)
}

#[tokio::test]
async fn serial_input_requires_the_current_observation_and_stops_on_local_input_in_either_pane() {
    let registry = Registry::default();
    let mut line = registry.join(&console("serial", true));
    let mut screen = registry.join(&console("kvm", true));
    let end = now() + 100;
    let serial = |op: &str| call("serial", op, end);
    registry.dispatch(serial("attach")).await.unwrap();
    assert_eq!(registry.dispatch(call("kvm", "attach", end)).await, Err("no-control"));
    line.output("test $ ");
    let (view, _) = request(&mut line, serial("observe")).await;
    let view = view.unwrap();
    assert_eq!(view.text_of("text"), Some("test $ "));
    assert_eq!(view.text_of("writer"), Some("client"));
    let write = |revision: &str| Request {
        args: Json::object([("action", Json::object([("type", "text".into()), ("text", "pwd".into())])), ("revision", revision.into())]),
        ..serial("write")
    };
    let revision = view.text_of("revision").unwrap();
    assert_eq!(request(&mut line, write(revision)).await, (Ok(accepted()), Some(b"pwd".to_vec())));
    assert_eq!(request(&mut line, write(revision)).await, (Err("stale"), None));
    let (view, _) = request(&mut line, serial("observe")).await;
    let view = view.unwrap();
    let pending = write(view.text_of("revision").unwrap());
    let (result, ()) = tokio::join!(registry.dispatch(pending), async {
        let call = line.next().await.unwrap();
        screen.local(None);
        assert!(line.serial(call).is_none());
    });
    assert_eq!(result, Err("no-control"));
    let (view, _) = request(&mut line, serial("observe")).await;
    assert_eq!(view.unwrap().text_of("writer"), Some("person"));
    registry.dispatch(call("kvm", "attach", end)).await.unwrap();
    assert_eq!(registry.dispatch(serial("control")).await, Err("no-control"));
    drop(screen);
    registry.dispatch(serial("control")).await.unwrap();
    drop(line);
    assert_eq!(registry.dispatch(serial("observe")).await, Err("ended"));
}

#[tokio::test]
async fn paused_text_stays_private_and_a_serial_grant_never_reads_the_screen() {
    let registry = Registry::default();
    let mut line = registry.join(&console("serial", true));
    let _screen = registry.join(&console("kvm", false));
    let end = now() + 100;
    let serial = |op: &str| call("serial", op, end);
    assert_eq!(registry.dispatch(call("kvm", "attach", end)).await, Err("no-control"));
    registry.dispatch(serial("attach")).await.unwrap();
    assert_eq!(registry.dispatch(Request { subject: "stranger".into(), ..serial("observe") }).await, Err("ended"));
    assert_eq!(registry.dispatch(Request { grant: "grant-serial".into(), ..call("kvm", "observe", end) }).await, Err("refused"));
    registry.dispatch(serial("pause")).await.unwrap();
    line.output("private");
    assert_eq!(registry.dispatch(serial("observe")).await, Err("paused"));
    registry.dispatch(serial("resume")).await.unwrap();
    line.output("ready");
    let (view, _) = request(&mut line, serial("observe")).await;
    let view = view.unwrap();
    assert_eq!(view.text_of("text"), Some("ready"));
    assert_eq!(view.text_of("writer"), Some("person"));
    line.output(&"λ".repeat(40000));
    let (view, _) =
        request(&mut line, Request { args: Json::object([("after", "0".into()), ("limit", 5u64.into())]), ..serial("observe") }).await;
    let view = view.unwrap();
    assert_eq!(view.get("gap"), Some(&Json::Flag(true)));
    assert_eq!(view.get("more"), Some(&Json::Flag(true)));
    assert_eq!(view.text_of("text"), Some("λλ"));
    registry.dispatch(serial("revoke")).await.unwrap();
    assert_eq!(registry.dispatch(serial("observe")).await, Err("ended"));
}
