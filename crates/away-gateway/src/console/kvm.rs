//! The KVM viewer is isolated behind a private Unix socket shared with the gateway.
//! One stream lives for one viewer. The only things it can send us are complete BGRA
//! pictures, a heartbeat or one of a few errors. No HTML, cookies or vendor messages
//! ever leave it, and no browser input is passed to it as code or as a URL.

use std::time::Duration;

use away_part::json::Json;
use away_secret::Secret;
use away_wire::{Button, Did};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::{timeout, timeout_at, Instant};

pub(crate) use super::{BUSY, DISABLED};
use crate::machine::{failure, Area, Failure, Step, Why};
use crate::shown::{Pixels, Shown};

const SOCKET: &str = "/run/away/console/kvm.sock";
const MOST_PIXELS: usize = 3840 * 2160;
const LONGEST_SIDE: usize = 8192;
const FIRST: Duration = Duration::from_secs(45);
const QUIET: Duration = Duration::from_secs(30);
const SEND: Duration = Duration::from_secs(2);

fn broken() -> Failure {
    failure(Step::FirstPicture, Why::Broken, "the console viewer stopped sending a valid picture")
}

fn refused(reason: u8) -> Failure {
    match reason {
        1 => failure(Step::Reaching, Why::Refused, BUSY),
        2 => failure(Step::Reaching, Why::Refused, DISABLED),
        3 => failure(Step::Checking, Why::AnotherIdentity, "the controller's certificate does not match"),
        4 => failure(Step::SigningIn, Why::SignInRefused, "the controller refused the console account"),
        5 => failure(Step::FirstPicture, Why::NoPicture, "the controller supplied no console picture"),
        _ => broken(),
    }
}

pub(crate) async fn open(host: &str, port: u16, pin: &str, username: &str, password: &Secret) -> Result<Desktop, Failure> {
    let unavailable = || failure(Step::Reaching, Why::NoAnswer, "the console viewer is unavailable");
    let stream = timeout(SEND, UnixStream::connect(SOCKET)).await.map_err(|_| unavailable())?.map_err(|_| unavailable())?;
    connect(stream, host, port, pin, username, password).await
}

async fn connect(mut stream: UnixStream, host: &str, port: u16, pin: &str, username: &str, password: &Secret) -> Result<Desktop, Failure> {
    if host.is_empty()
        || host.len() > 255
        || port == 0
        || pin.len() != 64
        || !pin.bytes().all(|b| b.is_ascii_hexdigit())
        || username.is_empty()
        || username.len() > 128
        || password.expose().is_empty()
        || password.expose().len() > 1024
    {
        return Err(failure(Step::Checking, Why::Refused, "the controller's address, pin or account is incomplete"));
    }
    let mut line = Json::object([
        ("host", host.into()),
        ("port", u64::from(port).into()),
        ("pin", pin.into()),
        ("username", username.into()),
        ("password", password.expose().into()),
    ])
    .write()
    .into_bytes();
    line.push(b'\n');
    let sent = timeout(SEND, stream.write_all(&line)).await;
    line.fill(0);
    sent.map_err(|_| broken())?.map_err(|_| broken())?;
    let mut desktop = Desktop {
        stream,
        header: [0; 4],
        pending: Vec::new(),
        have: 0,
        due: Instant::now() + FIRST,
        width: 0,
        height: 0,
        pixels: Vec::new(),
        resized: false,
        held: Vec::new(),
    };
    // Heartbeats do not extend the deadline for the first actual picture.
    while desktop.width == 0 {
        desktop.arrives().await?;
        desktop.take().await?;
    }
    desktop.resized = false;
    Ok(desktop)
}

pub(crate) struct Desktop {
    stream: UnixStream,
    // Keep both partial header and partial body across the session loop's select!.
    header: [u8; 4],
    pending: Vec<u8>,
    have: usize,
    due: Instant,
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    resized: bool,
    held: Vec<Did>,
}

impl Desktop {
    async fn receive(&mut self) -> Result<(), Failure> {
        while self.have < 4 {
            let n = self.stream.read(&mut self.header[self.have..]).await.map_err(|_| broken())?;
            if n == 0 {
                return Err(broken());
            }
            self.have += n;
            if self.have == 4 {
                let size = u32::from_be_bytes(self.header) as usize;
                if !(1..=5 + MOST_PIXELS * 4).contains(&size) {
                    return Err(broken());
                }
                self.pending.resize(size, 0);
            }
        }
        while self.have - 4 < self.pending.len() {
            let n = self.stream.read(&mut self.pending[self.have - 4..]).await.map_err(|_| broken())?;
            if n == 0 {
                return Err(broken());
            }
            self.have += n;
        }
        Ok(())
    }

    fn frame(&mut self) -> Result<Vec<Area>, Failure> {
        self.have = 0;
        let (width, height, pixels) = match self.pending.as_slice() {
            [1, wa, wb, ha, hb, pixels @ ..] => (u16::from_be_bytes([*wa, *wb]) as usize, u16::from_be_bytes([*ha, *hb]) as usize, pixels),
            [2] => return Ok(Vec::new()),
            [3, reason] => return Err(refused(*reason)),
            _ => return Err(broken()),
        };
        if !(1..=LONGEST_SIDE).contains(&width) || !(1..=LONGEST_SIDE).contains(&height) || width * height * 4 != pixels.len() {
            return Err(broken());
        }
        let row = width * 4;
        let (top, bottom) = if (width, height) != (self.width, self.height) {
            self.width = width;
            self.height = height;
            self.resized = true;
            self.pixels.resize(pixels.len(), 0);
            (0, height)
        } else {
            // The controller sends whole pictures. Avoid sending an entire screen
            // over the browser connection if only a line changed.
            let mut rows = pixels.chunks_exact(row).zip(self.pixels.chunks_exact(row));
            let Some(first) = rows.position(|(a, b)| a != b) else {
                return Ok(Vec::new());
            };
            let last = rows.rposition(|(a, b)| a != b).map_or(first + 1, |i| first + 2 + i);
            (first, last)
        };
        self.pixels[top * row..bottom * row].copy_from_slice(&pixels[top * row..bottom * row]);
        Ok(vec![Area { left: 0, top, width, height: bottom - top }])
    }

    fn hold(&mut self, up: Did, down: bool) {
        self.held.retain(|item| match (item, up) {
            (Did::Button { button, .. }, Did::Button { button: other, .. }) => *button != other,
            _ => *item != up,
        });
        if down {
            self.held.push(up);
        }
    }

    fn position(&mut self, x: u16, y: u16) -> (u64, u64) {
        // The viewer positions the pointer before every button or wheel action
        // too. Release at that position, without dragging back to an older one.
        let (x, y) = (x.min((self.width - 1) as u16), y.min((self.height - 1) as u16));
        for held in &mut self.held {
            if let Did::Button { x: a, y: b, .. } = held {
                *a = x;
                *b = y;
            }
        }
        (u64::from(x), u64::from(y))
    }

    fn event(&mut self, did: Did) -> Option<Json> {
        Some(Json::List(match did {
            Did::Moved { x, y } => {
                let (x, y) = self.position(x, y);
                vec!["move".into(), x.into(), y.into()]
            }
            Did::Button { button, down, x, y } => {
                let n = match button {
                    Button::Main => 0,
                    Button::Middle => 1,
                    Button::Second => 2,
                    _ => return None,
                };
                self.hold(Did::Button { button, down: false, x, y }, down);
                let point = self.position(x, y);
                vec!["button".into(), Json::Number(f64::from(n)), down.into(), point.0.into(), point.1.into()]
            }
            Did::Wheel { by, sideways, x, y } => {
                let (x, y) = self.position(x, y);
                vec!["wheel".into(), Json::Number(f64::from(by)), sideways.into(), x.into(), y.into()]
            }
            Did::Key { code, extended, down } => {
                self.hold(Did::Key { code, extended, down: false }, down);
                vec!["key".into(), u64::from(code).into(), extended.into(), down.into()]
            }
            Did::Character { unit, down } => {
                self.hold(Did::Character { unit, down: false }, down);
                vec!["char".into(), u64::from(unit).into(), down.into()]
            }
            Did::Written { .. } | Did::Locks { .. } => return None,
        }))
    }
}

impl Shown for Desktop {
    fn picture(&self) -> Pixels<'_> {
        Pixels { width: self.width, height: self.height, pixels: &self.pixels }
    }

    async fn arrives(&mut self) -> Result<(), Failure> {
        timeout_at(self.due, self.receive()).await.map_err(|_| refused(5))?
    }

    async fn take(&mut self) -> Result<Vec<Area>, Failure> {
        let changes = self.frame()?;
        if self.width != 0 {
            self.due = Instant::now() + QUIET;
        }
        Ok(changes)
    }

    fn resized(&mut self) -> bool {
        std::mem::take(&mut self.resized)
    }

    fn copied(&mut self) -> Option<String> {
        None
    }

    async fn offer(&mut self, _text: &str) -> Result<(), Failure> {
        Ok(())
    }

    async fn did(&mut self, did: &[Did]) -> Result<(), Failure> {
        let deadline = Instant::now() + SEND;
        for batch in did.chunks(128) {
            if Instant::now() >= self.due {
                return Err(refused(5));
            }
            let mut events = Vec::new();
            for event in batch {
                if let Some(event) = self.event(*event) {
                    if self.held.len() > 128 {
                        return Err(broken());
                    }
                    events.push(event);
                }
            }
            if events.is_empty() {
                continue;
            }
            let mut message = Json::object([("events", Json::List(events))]).write();
            message.push('\n');
            timeout_at(deadline, self.stream.write_all(message.as_bytes())).await.map_err(|_| broken())?.map_err(|_| broken())?;
        }
        Ok(())
    }

    async fn release(&mut self) -> Result<(), Failure> {
        // Release just the inputs sent to this controller, in reverse press order.
        let releases: Vec<Did> = self.held.iter().copied().rev().collect();
        self.did(&releases).await
    }

    async fn leave(mut self) {
        let _ = self.release().await;
        let _ = self.stream.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader};

    async fn put(stream: &mut UnixStream, data: &[u8]) {
        stream.write_u32(data.len() as u32).await.unwrap();
        stream.write_all(data).await.unwrap();
    }

    async fn first(stream: UnixStream) -> Result<Desktop, Failure> {
        connect(stream, "controller.example", 443, &"ab".repeat(32), "operator", &Secret::new("test\nline")).await
    }

    #[tokio::test]
    async fn only_the_first_line_has_credentials_and_releasing_keys_and_buttons_uses_the_last_position() {
        let (wire, mut viewer) = UnixStream::pair().unwrap();
        put(&mut viewer, &[2]).await;
        put(&mut viewer, &[1, 0, 2, 0, 1, 99, 22, 11, 255, 88, 55, 99, 255]).await;
        let mut desktop = first(wire).await.unwrap();
        let mut lines = BufReader::new(viewer).lines();
        let init = Json::read(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(init.text_of("password"), Some("test\nline"));
        assert_eq!(init.get("port").and_then(Json::count), Some(443));
        assert_eq!(desktop.picture().pixels, &[99, 22, 11, 255, 88, 55, 99, 255]);
        assert!(!desktop.resized());
        assert!(!desktop.takes_keys_as_written());
        assert_eq!(desktop.copied(), None);
        desktop.offer("does not cross").await.unwrap();
        desktop
            .did(&[
                Did::Key { code: 29, extended: false, down: true },
                Did::Button { button: Button::Second, down: true, x: 0, y: 0 },
                Did::Moved { x: 55, y: 202 },
                Did::Wheel { by: -120, sideways: false, x: 0, y: 0 },
                Did::Written { sym: 0x20, down: true },
            ])
            .await
            .unwrap();
        assert_eq!(
            lines.next_line().await.unwrap().unwrap(),
            r#"{"events":[["key",29,false,true],["button",2,true,0,0],["move",1,0],["wheel",-120,false,0,0]]}"#
        );
        desktop.release().await.unwrap();
        assert_eq!(lines.next_line().await.unwrap().unwrap(), r#"{"events":[["button",2,false,0,0],["key",29,false,false]]}"#);
        desktop.leave().await;
        assert!(lines.next_line().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_stale_view_cannot_send_input() {
        let (wire, mut viewer) = UnixStream::pair().unwrap();
        put(&mut viewer, &[1, 0, 1, 0, 1, 1, 2, 3, 255]).await;
        let mut desktop = first(wire).await.unwrap();
        let mut lines = BufReader::new(viewer).lines();
        assert!(lines.next_line().await.unwrap().is_some());
        desktop.due = Instant::now();
        let key = Did::Key { code: 29, extended: false, down: true };
        assert_eq!(desktop.did(&[key]).await.unwrap_err().why, Why::NoPicture);
        desktop.leave().await;
        assert!(lines.next_line().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_cancelled_read_preserves_headers_and_frames_and_resize_is_announced_once() {
        let (wire, mut viewer) = UnixStream::pair().unwrap();
        put(&mut viewer, &[1, 0, 1, 0, 1, 1, 2, 3, 255]).await;
        let mut d = first(wire).await.unwrap();
        viewer.write_all(&[0, 0]).await.unwrap();
        assert!(timeout(Duration::from_millis(5), d.arrives()).await.is_err());
        viewer.write_all(&[0, 17, 1, 0, 1, 0, 3, 1, 2, 3, 255]).await.unwrap();
        assert!(timeout(Duration::from_millis(5), d.arrives()).await.is_err());
        viewer.write_all(&[0, 1, 0, 255, 1, 2, 3, 255]).await.unwrap();
        d.arrives().await.unwrap();
        assert_eq!(d.take().await.unwrap(), vec![Area { left: 0, top: 0, width: 1, height: 3 }]);
        assert!(d.resized());
        assert!(!d.resized());
        for top in [Some(1), None] {
            put(&mut viewer, &[1, 0, 1, 0, 3, 1, 2, 3, 255, 0, 9, 0, 255, 1, 2, 3, 255]).await;
            d.arrives().await.unwrap();
            let changes = d.take().await.unwrap();
            assert_eq!(changes.first().map(|area| area.top), top);
            assert!(changes.iter().all(|area| area.height == 1));
        }
        viewer.write_u32(u32::MAX).await.unwrap();
        assert_eq!(d.arrives().await.unwrap_err().why, Why::Broken);
    }

    #[tokio::test]
    async fn malformed_or_untrusted_frames_never_become_a_picture_or_a_vendor_error_in_a_record() {
        for (payload, why) in [
            (&[3, 1][..], Why::Refused),
            (&[3, 2], Why::Refused),
            (&[3, 3], Why::AnotherIdentity),
            (&[3, 4], Why::SignInRefused),
            (&[3, 5], Why::NoPicture),
            (&[3, 1, 2], Why::Broken),
            (&[1, 0, 0, 0, 1], Why::Broken),
            (&[1, 0, 1, 0, 2, 1, 1, 1, 1], Why::Broken),
        ] {
            let (wire, mut viewer) = UnixStream::pair().unwrap();
            put(&mut viewer, payload).await;
            let failed = first(wire).await.err().unwrap();
            assert_eq!(failed.why, why);
            assert!(!failed.details.contains("test"));
        }
    }
}
