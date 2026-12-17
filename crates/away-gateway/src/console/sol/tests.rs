//! The peer here is a UDP socket on loopback. It exposes only the described
//! exchanges, with a fixed test challenge. No controller or fixture secret is used.

use super::super::{checksum, identity, open, Incoming, Serial, BUSY, COMMAND, DISABLED, SERIAL};
use super::*;

fn bytes(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn encrypted_and_authenticated_packet_matches_an_independent_openssl_vector() {
    // SIK = 00..1f, IV = 00..0f, K1 and K2 via HMAC-SHA256. Full block
    // of padding to check that the length counts only the numbered bytes.
    let keys = Keys::new(&(0u8..32).collect::<Vec<_>>());
    let packet = bytes(concat!(
        "0600ff0706c101020304070000003000000102030405060708090a0b0c0d0e0f",
        "235484e9c6e1c397980a20998a296074bda27e49c670efe81ab28cfac872ae3a",
        "ffff0207c5a1a76b2d7345f397f93584bce60348"
    ));
    let id = [1, 2, 3, 4];
    let data = [2, 0, 0, 0, b'E', b'x', b'a', b'm', b'p', b'l', b'e', b' ', b't', b'e', b'x', b't'];
    assert_eq!(keys.seal(SERIAL, id, 7, &data, std::array::from_fn(|i| i as u8)), packet);
    assert_eq!(keys.unseal(id, &packet).unwrap(), (7, SERIAL, data.to_vec()));
    assert!(keys.unseal([4, 3, 2, 1], &packet).is_err());
    for n in 0..packet.len() {
        assert!(keys.unseal(id, &packet[..n]).is_err());
        let mut damaged = packet.clone();
        damaged[n] ^= 1;
        assert!(keys.unseal(id, &damaged).is_err());
    }
    for len in 1..=259 {
        let text = vec![1; len];
        let encoded = keys.seal(SERIAL, id, 8, &text, [1; 16]);
        assert_eq!(keys.unseal(id, &encoded).unwrap().2, text);
    }
}

#[test]
fn identities_must_be_full_wire_order_and_repeats_must_match() {
    assert!(identity("").is_err());
    assert!(identity(&"ff".repeat(16)).is_err());
    assert!(identity(&"00".repeat(16)).is_err());
    assert!(identity("00112233-4455-6677-8899-aabbccddeeff").is_err());
    assert_eq!(identity("00112233445566778899aabbccddeeff").unwrap().to_vec(), bytes("00112233445566778899aabbccddeeff"));
    let mut line = Incoming::default();
    assert_eq!(line.update(15, b"hello").unwrap(), b"hello");
    assert_eq!(line.update(15, b"hello").unwrap(), b"");
    assert_eq!(line.update(15, b"hello!").unwrap(), b"!");
    assert!(line.update(15, b"changed").is_err());
    assert_eq!(line.update(1, b"next").unwrap(), b"next");
    assert!(line.update(3, b"skipped").is_err());
    assert!(line.update(2, &[0; 256]).is_err());
}

const ID: [u8; 4] = [8, 7, 6, 5];
const CHALLENGE: [u8; 16] = [7; 16];
const GUID: [u8; 16] = [3; 16];
const ACCOUNT: &[u8] = b"\x13\x08operator";
const KEY: &[u8] = b"test-only";

struct Peer {
    socket: UdpSocket,
    id: [u8; 4],
    keys: Keys,
    sent: u32,
    got: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    Suite,
    Identity,
    Password,
    Proof,
    Busy,
    Disabled,
    Redirect,
}

async fn hear(socket: &UdpSocket) -> Vec<u8> {
    let mut buf = [0; 1024];
    let n = timeout(Duration::from_secs(4), socket.recv(&mut buf)).await.expect("a packet").unwrap();
    buf[..n].to_vec()
}

impl Peer {
    async fn start(socket: UdpSocket, fault: Fault) -> Option<Self> {
        let mut buf = [0; 1024];
        let (len, address) = socket.recv_from(&mut buf).await.unwrap();
        socket.connect(address).await.unwrap();
        assert_eq!(len, 48);
        assert_eq!(&buf[..6], &[6, 0, 255, 7, 6, 0x10]);
        assert_eq!(&buf[16..20], &[1, 3, 0, 0]);
        let id: [u8; 4] = buf[20..24].try_into().unwrap();
        assert_eq!(&buf[24..48], &SUITE);
        let mut agreed = [&[1, 0, 3, 0][..], &id, &ID, &SUITE].concat();
        if fault == Fault::Suite {
            agreed[16] = 1;
        }
        socket.send(&packet(0x11, [0; 4], 0, &agreed)).await.unwrap();
        if fault == Fault::Suite {
            return None;
        }
        let one = hear(&socket).await;
        assert_eq!(one[5], 0x12);
        assert_eq!(&one[20..24], &ID);
        assert_eq!(&one[40..], b"\x13\0\0\x08operator");
        let nonce = &one[24..40];
        let proof = sign(KEY, &[&id, &ID, nonce, &CHALLENGE, &GUID, ACCOUNT]);
        let mut two = [&[2, 0, 0, 0][..], &id, &CHALLENGE, &GUID, &proof].concat();
        if fault == Fault::Identity {
            two[24] ^= 1;
        }
        if fault == Fault::Password {
            two[40] ^= 1;
        }
        socket.send(&packet(0x13, [0; 4], 0, &two)).await.unwrap();
        if matches!(fault, Fault::Identity | Fault::Password) {
            return None;
        }
        let three = hear(&socket).await;
        assert_eq!(three[5], 0x14);
        assert_eq!(&three[20..24], &ID);
        assert_eq!(&three[24..], &sign(KEY, &[&CHALLENGE, &id, ACCOUNT]));
        let sik = sign(KEY, &[nonce, &CHALLENGE, ACCOUNT]);
        let mut four = [&[3, 0, 0, 0][..], &id, &sign(&sik, &[nonce, &ID, &GUID])[..16]].concat();
        if fault == Fault::Proof {
            four[8] ^= 1;
        }
        socket.send(&packet(0x15, [0; 4], 0, &four)).await.unwrap();
        if fault == Fault::Proof {
            return None;
        }
        let mut p = Self { socket, id, keys: Keys::new(&sik), sent: 0, got: 0 };
        p.command(0x3b, &[3], &[0, 3]).await;
        let mut response = vec![0, 0, 0, 0, 0, 9, 0, 64, 0, 0, 0, 0, 0];
        let port = p.socket.local_addr().unwrap().port();
        response[9..11].copy_from_slice(&port.to_le_bytes());
        match fault {
            Fault::Busy => response = vec![0x80],
            Fault::Disabled => response = vec![0x81],
            Fault::Redirect => response[9] ^= 1,
            _ => (),
        }
        p.command(0x48, &[1, 1, 0xc6, 0, 0, 0], &response).await;
        Some(p)
    }

    async fn send(&mut self, kind: u8, message: &[u8]) {
        self.sent += 1;
        let packet = self.keys.seal(kind, self.id, self.sent, message, [self.sent as u8; 16]);
        self.socket.send(&packet).await.unwrap();
    }

    async fn receive(&mut self, kind: u8) -> Vec<u8> {
        let datagram = hear(&self.socket).await;
        let (seq, what, data) = self.keys.unseal(ID, &datagram).unwrap();
        assert_eq!(what, kind);
        assert!(seq > self.got);
        self.got = seq;
        data
    }

    async fn command(&mut self, code: u8, expected: &[u8], response: &[u8]) {
        let request = self.receive(COMMAND).await;
        assert_eq!(&request[..4], &[0x20, 0x18, 0xc8, 0x81]);
        assert_eq!(request[5], code);
        assert_eq!(&request[6..request.len() - 1], expected);
        assert_eq!(checksum(&request), 0);
        let mut reply = vec![0x81, 0x1c, 0x63, 0x20, request[4], code];
        reply.extend_from_slice(response);
        reply.push(checksum(&reply[3..]));
        self.send(COMMAND, &reply).await;
    }

    // This must always be Close Session, never Deactivate Payload by number.
    async fn closed(&mut self) {
        let request = self.receive(COMMAND).await;
        assert_eq!(&request[5..10], &[0x3c, 8, 7, 6, 5]);
    }
}

async fn pair(fault: Fault) -> (Result<Serial, Failure>, Option<Peer>) {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let guid = "03".repeat(16);
    let key = Secret::new("test-only");
    tokio::join!(open("127.0.0.1", port, &guid, "operator", &key), Peer::start(socket, fault))
}

#[tokio::test]
async fn refuse_downgrades_bad_proofs_changed_identity_busy_disabled_and_port_redirects() {
    for (fault, why) in [
        (Fault::Suite, Why::Refused),
        (Fault::Identity, Why::AnotherIdentity),
        (Fault::Password, Why::SignInRefused),
        (Fault::Proof, Why::SignInRefused),
        (Fault::Busy, Why::Refused),
        (Fault::Disabled, Why::Refused),
        (Fault::Redirect, Why::SentElsewhere),
    ] {
        let (result, peer) = pair(fault).await;
        let failed = result.err().unwrap();
        assert_eq!(failed.why, why);
        if fault == Fault::Busy {
            assert_eq!(failed.details, BUSY);
        }
        if fault == Fault::Disabled {
            assert_eq!(failed.details, DISABLED);
        }
        if let Some(mut peer) = peer {
            peer.closed().await;
        }
    }
}

#[tokio::test]
async fn output_is_acknowledged_once_per_packet_and_input_continues_only_from_the_accepted_count() {
    let (serial, peer) = pair(Fault::None).await;
    let (mut line, mut p) = (serial.unwrap(), peer.unwrap());
    for _ in 0..2 {
        p.send(SERIAL, b"\x01\0\0\0hello").await;
        assert_eq!(p.receive(SERIAL).await, [0, 1, 5, 0]);
    }
    assert_eq!(line.read().await.unwrap(), b"hello");
    // Tilde and dot are literal bytes, never interpreted as a local escape.
    let (written, ()) = tokio::join!(line.write(b"~.test"), async {
        assert_eq!(p.receive(SERIAL).await, b"\x01\0\0\0~.tes");
        p.send(SERIAL, b"\x02\x01\x02\0there").await;
        assert_eq!(p.receive(SERIAL).await, [0, 2, 5, 0]);
        assert_eq!(p.receive(SERIAL).await, b"\x02\0\0\0test");
        p.send(SERIAL, &[0, 2, 4, 0]).await;
    });
    written.unwrap();
    assert_eq!(line.read().await.unwrap(), b"there");
    line.leave().await;
    p.closed().await;
}

#[tokio::test]
async fn ignore_transport_replays_and_stop_on_a_missing_serial_packet() {
    let (serial, peer) = pair(Fault::None).await;
    let (mut line, mut p) = (serial.unwrap(), peer.unwrap());
    p.send(SERIAL, b"\x01\0\0\0first").await;
    assert_eq!(p.receive(SERIAL).await, [0, 1, 5, 0]);
    assert_eq!(line.read().await.unwrap(), b"first");
    // A previously used transport number has no effect on the SOL sequence.
    p.sent -= 1;
    p.send(SERIAL, b"\x02\0\0\0old").await;
    p.send(SERIAL, b"\x02\0\0\0next").await;
    assert_eq!(p.receive(SERIAL).await, [0, 2, 4, 0]);
    assert_eq!(line.read().await.unwrap(), b"next");
    p.send(SERIAL, b"\x04\0\0\0gap").await;
    p.closed().await;
    assert!(line.read().await.is_err());
    line.leave().await;
}

#[tokio::test]
async fn impossible_counts_or_negative_acknowledgements_end_the_write() {
    for reply in [[0, 1, 0, 0], [0, 1, 2, 0], [0, 1, 1, 0x40]] {
        let (serial, peer) = pair(Fault::None).await;
        let (mut line, mut p) = (serial.unwrap(), peer.unwrap());
        let (written, ()) = tokio::join!(line.write(b"x"), async {
            assert_eq!(p.receive(SERIAL).await, b"\x01\0\0\0x");
            p.send(SERIAL, &reply).await;
            p.closed().await;
        });
        assert_eq!(written.unwrap_err().why, Why::Broken);
        line.leave().await;
    }
}

#[tokio::test]
async fn losing_all_acknowledgements_stops_input_without_starting_a_new_session() {
    let (serial, peer) = pair(Fault::None).await;
    let (mut line, mut p) = (serial.unwrap(), peer.unwrap());
    let (written, ()) = tokio::join!(line.write(b"abc"), async {
        for _ in 0..3 {
            assert_eq!(p.receive(SERIAL).await, b"\x01\0\0\0abc");
        }
        p.closed().await;
    });
    assert_eq!(written.unwrap_err().why, Why::Broken);
    assert!(line.write(b"xyz").await.is_err());
    line.leave().await;
}

#[tokio::test]
async fn loss_of_the_writer_aborts_pending_input_and_closes_just_this_session() {
    let (serial, peer) = pair(Fault::None).await;
    let (mut line, mut p) = (serial.unwrap(), peer.unwrap());
    tokio::select! {
        _ = line.write(b"abcdef") => panic!("no answer was sent"),
        frame = p.receive(SERIAL) => assert_eq!(frame, b"\x01\0\0\0abcde"),
    }
    p.closed().await;
    assert!(line.read().await.is_err());
    line.leave().await;
}
