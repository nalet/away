//! A real, deliberately backpressured WebSocket. The browser starts reading
//! a large frame and then stops. Input must still reach the desktop.
use super::*;
use away_wire::Did;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::protocol::Role;

struct Machine {
    pixels: Vec<u8>,
    input: Option<oneshot::Sender<Vec<Did>>>,
}

impl Shown for Machine {
    fn picture(&self) -> Pixels<'_> {
        Pixels { width: 256, height: 256, pixels: &self.pixels }
    }
    async fn arrives(&mut self) -> Result<(), Failure> {
        std::future::pending().await
    }
    async fn take(&mut self) -> Result<Vec<Area>, Failure> {
        unreachable!()
    }
    fn resized(&mut self) -> bool {
        false
    }
    fn copied(&mut self) -> Option<String> {
        None
    }
    async fn offer(&mut self, _: &str) -> Result<(), Failure> {
        Ok(())
    }
    async fn did(&mut self, did: &[Did]) -> Result<(), Failure> {
        self.input.take().unwrap().send(did.to_vec()).unwrap();
        Ok(())
    }
    async fn leave(self) {}
}

#[tokio::test]
async fn a_blocked_picture_does_not_hold_back_pointer_or_keys() {
    let (gateway, client) = tokio::io::duplex(512);
    let mut gateway = WebSocketStream::from_raw_socket(gateway, Role::Server, None).await;
    let mut browser = WebSocketStream::from_raw_socket(tokio::io::BufReader::with_capacity(1, client), Role::Client, None).await;
    let (input, got) = oneshot::channel();
    let mut desktop = Machine { pixels: vec![0; 256 * 256 * 4], input: Some(input) };
    getrandom::fill(&mut desktop.pixels).unwrap();
    let (stopper, stop) = away_part::stop::pair();
    let mut live = sharing::Registry::default().join(&Taken {
        channel: "rdp".into(),
        input: true,
        console: None,
        session: "test".into(),
        machine: "desktop".into(),
        address: "desktop.example".into(),
        port: 3389,
        collection: None,
        served_by: vec![],
        program: None,
        themselves: false,
        restricted_admin: false,
        subject: "owner".into(),
        clipboard: Passes::NEITHER,
        over_vnc: false,
        kept: false,
    });
    let session = show(&mut gateway, &mut desktop, Screen::of(256, 256), Passes::NEITHER, None, None, stop, &mut live, true);
    let test = async {
        for expected in ["desktop", "clipboard", "graphics"] {
            let event = browser.next().await.unwrap().unwrap();
            assert!(event.to_text().unwrap().contains(expected), "{event}");
        }
        // Wait for one byte of the next frame on the underlying connection.
        // Don't consume it: the whole picture must still be decodable later.
        assert!(!tokio::io::AsyncBufReadExt::fill_buf(browser.get_mut()).await.unwrap().is_empty());
        browser.send(Message::binary(vec![1, 0, 17, 0, 18, 4, 30, 0, 1, 4, 30, 0, 0])).await.unwrap();
        assert_eq!(
            got.await.unwrap(),
            [
                Did::Moved { x: 17, y: 18 },
                Did::Key { code: 30, extended: false, down: true },
                Did::Key { code: 30, extended: false, down: false }
            ]
        );
        let data = browser.next().await.unwrap().unwrap().into_data();
        assert!(data.len() > 512 && data[9] == 1);
        assert_eq!(browser.next().await.unwrap().unwrap(), Message::text(r#"{"drawn":1}"#));
        browser.send(Message::text(r#"{"seen":1}"#)).await.unwrap();
        browser.send(Message::text(r#"{"probe":42}"#)).await.unwrap();
        assert_eq!(browser.next().await.unwrap().unwrap(), Message::text(r#"{"probe":42}"#));
        stopper.stop();
    };
    let (ended, ()) =
        tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(session, test) }).await.expect("input was blocked by rendering");
    assert!(matches!(ended, Ended::Updating));
}
