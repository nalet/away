//! One IPMI 2.0 Serial over LAN payload, without a shell or a management command
//! interface. Only its own session can carry text. Disconnection, lost output or
//! uncertain delivery ends the channel. No byte is queued for a later connection.

mod rmcp;

use std::net::SocketAddr;
use std::time::Duration;

use away_secret::Secret;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{timeout, timeout_at, Instant};

pub(crate) use super::{BUSY, DISABLED};
use crate::machine::{failure, Failure, Step, Why};
use rmcp::Session;

const OPERATOR: u8 = 3;
const COMMAND: u8 = 0;
const SERIAL: u8 = 1;
const PRIVILEGE: u8 = 0x3b;
const ACTIVATE: u8 = 0x48;
const CLOSE: u8 = 0x3c;
const MAX_WRITE: usize = 4096;
const QUIET: Duration = Duration::from_secs(12);
const REPLY: Duration = Duration::from_secs(3);
const ACK: Duration = Duration::from_millis(600);

fn broken() -> Failure {
    failure(Step::FirstPicture, Why::Broken, "the serial connection was interrupted and some text may be missing")
}

fn no_answer() -> Failure {
    failure(Step::Reaching, Why::NoAnswer, "the serial controller did not answer in time")
}

fn refused() -> Failure {
    failure(Step::SigningIn, Why::SignInRefused, "the controller refused the serial console account")
}

fn identity(guid: &str) -> Result<[u8; 16], Failure> {
    let missing = || failure(Step::Checking, Why::AnotherIdentity, "the serial controller needs an identity");
    if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(missing());
    }
    let mut id = [0u8; 16];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&guid[2 * i..2 * i + 2], 16).map_err(|_| missing())?;
    }
    if id == [0; 16] || id == [0xff; 16] {
        return Err(missing());
    }
    Ok(id)
}

async fn socket(host: &str, port: u16) -> Result<UdpSocket, Failure> {
    let host = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(host);
    let addr = tokio::net::lookup_host((host, port))
        .await
        .ok()
        .and_then(|mut found| found.next())
        .ok_or_else(|| failure(Step::Reaching, Why::NoAddress, "the serial controller has no address"))?;
    let local = match addr {
        SocketAddr::V4(_) => "0.0.0.0:0",
        SocketAddr::V6(_) => "[::]:0",
    };
    let socket = UdpSocket::bind(local).await.map_err(|_| no_answer())?;
    socket.connect(addr).await.map_err(|_| no_answer())?;
    Ok(socket)
}

pub(crate) async fn open(host: &str, port: u16, guid: &str, username: &str, password: &Secret) -> Result<Serial, Failure> {
    let id = identity(guid)?;
    // Reject rather than truncate an account. There is no anonymous login.
    if !(1..=16).contains(&username.len())
        || !username.is_ascii()
        || username.bytes().any(|b| b.is_ascii_control())
        || !(1..=20).contains(&password.expose().len())
        || password.expose().contains('\0')
        || port == 0
    {
        return Err(refused());
    }
    let socket = timeout(REPLY, socket(host, port)).await.map_err(|_| no_answer())??;
    let session = Session::establish(socket, id, username, password).await?;
    // The receiver bounds unconsumed output to 64 SOL packets (at most 16 KiB).
    let (output, read) = mpsc::channel(64);
    let mut line = Line { session, output: output.clone(), request: 0, next: 1, incoming: Incoming::default(), limit: 0 };
    let (write, requests) = mpsc::channel(1);
    let (ready, opening) = oneshot::channel();
    let worker = tokio::spawn(async move {
        // Cancelling open() at any point after authentication must release our
        // own session too. Cancelling a single read() does not drop the receiver.
        tokio::select! {
            biased;
            () = output.closed() => (),
            () = async {
                match line.activate(port).await {
                    Err(failed) => { let _ = ready.send(Err(failed)); }
                    Ok(()) => {
                        if ready.send(Ok(())).is_ok() {
                            if let Err(failed) = line.serve(requests).await {
                                let _ = output.try_send(Err(failed));
                            }
                        }
                    }
                }
            } => (),
        }
        line.close().await;
    });
    opening.await.map_err(|_| broken())??;
    Ok(Serial { read, write, worker })
}

type Output = Result<Vec<u8>, Failure>;
struct Input {
    bytes: Vec<u8>,
    sent: oneshot::Sender<Result<(), Failure>>,
}

pub(crate) struct Serial {
    read: mpsc::Receiver<Output>,
    write: mpsc::Sender<Input>,
    worker: tokio::task::JoinHandle<()>,
}

impl Serial {
    pub(crate) async fn read(&mut self) -> Output {
        self.read.recv().await.unwrap_or_else(|| Err(broken()))
    }

    pub(crate) async fn write(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        if bytes.is_empty() {
            return Ok(());
        }
        if bytes.len() > MAX_WRITE {
            return Err(broken());
        }
        let (sent, ack) = oneshot::channel();
        self.write.send(Input { bytes: bytes.to_vec(), sent }).await.map_err(|_| broken())?;
        ack.await.map_err(|_| broken())?
    }

    pub(crate) async fn leave(self) {
        drop(self.read);
        let _ = self.worker.await;
    }
}

struct Line {
    session: Session,
    output: mpsc::Sender<Output>,
    request: u8,
    next: u8,
    incoming: Incoming,
    limit: usize,
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |value, byte| value.wrapping_sub(*byte))
}

// SOL has its own packet numbers 1..15. Zero means no data to acknowledge.
fn next(seq: u8) -> u8 {
    seq % 15 + 1
}

#[derive(Default)]
struct Incoming {
    number: u8,
    last: Vec<u8>,
}

impl Incoming {
    // Some controllers extend a retransmission. Acknowledge all of it again
    // but show only new bytes. A missing packet invalidates the view.
    fn update<'a>(&mut self, number: u8, data: &'a [u8]) -> Result<&'a [u8], Failure> {
        if number == 0 || number > 15 || data.len() > 255 {
            return Err(broken());
        }
        let start = if number == self.number {
            if !data.starts_with(&self.last) {
                return Err(broken());
            }
            self.last.len()
        } else {
            if self.number != 0 && number != next(self.number) {
                return Err(broken());
            }
            0
        };
        self.number = number;
        self.last.clear();
        self.last.extend_from_slice(data);
        Ok(&data[start..])
    }
}

impl Line {
    async fn request(&mut self, command: u8, data: &[u8]) -> Result<(), Failure> {
        self.request = (self.request + 4) & 0xfc;
        let mut msg = vec![0x20, 0x18, 0xc8, 0x81, self.request, command];
        msg.extend_from_slice(data);
        msg.push(checksum(&msg[3..]));
        self.session.send(COMMAND, &msg).await
    }

    async fn command(&mut self, command: u8, data: &[u8]) -> Result<Vec<u8>, Failure> {
        self.request(command, data).await?;
        let due = Instant::now() + REPLY;
        loop {
            let (kind, reply) = timeout_at(due, self.session.receive()).await.map_err(|_| no_answer())??;
            if kind == SERIAL {
                self.serial(&reply).await?;
                continue;
            }
            if reply.len() < 8
                || reply[0..2] != [0x81, 0x1c]
                || reply[3] != 0x20
                || checksum(&reply[..3]) != 0
                || checksum(&reply[3..]) != 0
            {
                return Err(broken());
            }
            if reply[4] != self.request || reply[5] != command {
                continue;
            }
            match (command, reply[6]) {
                (_, 0) => return Ok(reply[7..reply.len() - 1].to_vec()),
                (ACTIVATE, 0x80 | 0x82) => return Err(failure(Step::Reaching, Why::Refused, BUSY)),
                (ACTIVATE, 0x81) => return Err(failure(Step::Reaching, Why::Refused, DISABLED)),
                _ => return Err(refused()),
            }
        }
    }

    async fn activate(&mut self, port: u16) -> Result<(), Failure> {
        if self.command(PRIVILEGE, &[OPERATOR]).await?.as_slice() != [OPERATOR] {
            return Err(refused());
        }
        // IPMI 2.0 §24.1: SOL, instance 1, require encryption and integrity.
        let active = self.command(ACTIVATE, &[SERIAL, 1, 0xc6, 0, 0, 0]).await?;
        if active.len() != 12 {
            return Err(broken());
        }
        if active[8..10] != port.to_le_bytes() {
            return Err(failure(Step::Checking, Why::SentElsewhere, "the serial console requested a different port"));
        }
        let inbound = u16::from_le_bytes([active[4], active[5]]) as usize;
        if inbound <= 4 {
            return Err(broken());
        }
        self.limit = (inbound - 4).min(255);
        Ok(())
    }

    async fn close(&mut self) {
        // Close only our authenticated session and with it its payload. A separate
        // Deactivate Payload by instance could disconnect a subsequent holder.
        let id = self.session.theirs;
        let _ = timeout(Duration::from_millis(500), self.request(CLOSE, &id)).await;
    }

    // An acknowledgement can itself carry output, and vice versa.
    async fn serial(&mut self, frame: &[u8]) -> Result<(u8, u8), Failure> {
        let [number, acked, count, flags, text @ ..] = frame else {
            return Err(broken());
        };
        // NACK, transfer unavailable, inactive or overrun. Never silently move on.
        if flags & 0x78 != 0 || *acked > 15 || (*number == 0 && !text.is_empty()) {
            return Err(broken());
        }
        if *number != 0 {
            let unseen = self.incoming.update(*number, text)?;
            if !unseen.is_empty() {
                self.output.try_send(Ok(unseen.to_vec())).map_err(|_| broken())?;
            }
            self.session.send(SERIAL, &[0, *number, text.len() as u8, 0]).await?;
        }
        Ok((*acked, *count))
    }

    async fn send_part(&mut self, bytes: &[u8]) -> Result<usize, Failure> {
        let number = self.next;
        self.next = next(number);
        let payload = [&[number, 0, 0, 0][..], bytes].concat();
        for _ in 0..3 {
            self.session.send(SERIAL, &payload).await?;
            let due = Instant::now() + ACK;
            while let Ok(answer) = timeout_at(due, self.session.receive()).await {
                let (kind, data) = answer?;
                if kind != SERIAL {
                    continue;
                }
                let (acked, count) = self.serial(&data).await?;
                if acked != number {
                    continue;
                }
                let accepted = usize::from(count);
                if accepted == 0 || accepted > bytes.len() {
                    return Err(broken());
                }
                return Ok(accepted);
            }
            // No answer. The same SOL number in this session only lets the
            // controller recognise the retry. Never resubmit it as new text.
        }
        Err(broken())
    }

    async fn transfer(&mut self, mut bytes: &[u8]) -> Result<(), Failure> {
        while !bytes.is_empty() {
            let accepted = self.send_part(&bytes[..bytes.len().min(self.limit)]).await?;
            bytes = &bytes[accepted..];
        }
        Ok(())
    }

    async fn serve(&mut self, mut input: mpsc::Receiver<Input>) -> Result<(), Failure> {
        loop {
            tokio::select! {
                received = self.session.receive() => {
                    let (kind, data) = received?;
                    if kind == SERIAL {
                        self.serial(&data).await?;
                    }
                }
                request = input.recv() => {
                    let Some(Input {bytes, mut sent}) = request else { return Ok(()); };
                    // Revocation can cancel the sender in the middle of a write.
                    // Stop immediately and do not start the next chunk.
                    let result = tokio::select! {
                        biased;
                        () = sent.closed() => return Err(broken()),
                        result = timeout(Duration::from_secs(4), self.transfer(&bytes)) => result.unwrap_or_else(|_| Err(broken())),
                    };
                    let _ = sent.send(result.clone());
                    result?;
                }
                () = tokio::time::sleep(QUIET) => {
                    // Query this session's privilege, without changing it or
                    // inserting even a single byte into a quiet serial line.
                    if self.command(PRIVILEGE, &[0]).await?.as_slice() != [OPERATOR] {
                        return Err(refused());
                    }
                }
            }
        }
    }
}
