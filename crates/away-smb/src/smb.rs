//! The messages of SMB 2 (MS-SMB2) that Away sends and reads, as far as a named pipe
//! needs: the dialect, the sign-in, the share of pipes, the pipe, and bytes through it.
//!
//! Away speaks the dialects 2.0.2 and 2.1. Once signed in, it signs every message with
//! the key of the sign-in (HMAC-SHA256), and takes an answer only signed with the same
//! key. What travels through the pipe is unreadable to others all the same: the remote
//! calls seal themselves.
//!
//! Every message travels over TCP after four bytes: a zero, and its length in three.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::Error;

/// Asks which dialect the machine speaks.
pub const NEGOTIATE: u16 = 0x00;
/// Signs in.
pub const SESSION_SETUP: u16 = 0x01;
/// Opens a share: the one of pipes, here.
pub const TREE_CONNECT: u16 = 0x03;
/// Opens a file: a pipe, here.
pub const CREATE: u16 = 0x05;
/// Reads from it.
pub const READ: u16 = 0x08;
/// Writes to it.
pub const WRITE: u16 = 0x09;
/// Asks a file to do something of its own: a pipe, to pass a message and give its answer.
pub const IOCTL: u16 = 0x0b;

/// All went well.
pub const SUCCESS: u32 = 0;
/// The machine is still at it, and will answer once it is done.
pub const PENDING: u32 = 0x0000_0103;
/// The sign-in needs another message.
pub const MORE_PROCESSING: u32 = 0xc000_0016;
/// What was read is only the beginning: the rest is read next.
pub const BUFFER_OVERFLOW: u32 = 0x8000_0005;

/// The dialects Away speaks.
pub const DIALECTS: [u16; 2] = [0x0202, 0x0210];
/// The dialect that counts what a message costs.
const COUNTS_COSTS: u16 = 0x0210;
/// How long a message's head is.
pub const HEAD: usize = 64;

// what a message's head says of it
const ANSWER: u32 = 0x0000_0001;
const LATER: u32 = 0x0000_0002;
const SIGNED: u32 = 0x0000_0008;

/// That the client signs, said in the dialect's question and in the sign-in.
const SIGNS: u16 = 0x0001;
/// That the machine takes only signed messages, said in its answer about the dialect.
const SIGNS_ALWAYS: u16 = 0x0002;
/// How many messages Away asks to be allowed to send ahead: it sends one at a time.
const CREDITS: u16 = 8;

/// Passes a message through a pipe and gives the pipe's answer, in one message.
const PIPE_TRANSCEIVE: u32 = 0x0011_c017;

/// Cuts a connection's bytes into the messages that travel in it.
#[derive(Default)]
pub struct Frames {
    held: Vec<u8>,
}

impl Frames {
    /// Nothing received yet.
    pub fn new() -> Frames {
        Frames::default()
    }

    /// Bytes that arrived.
    pub fn push(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
    }

    /// The next whole message, once it has all arrived.
    pub fn take(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let [zero, high, middle, low, ..] = self.held[..] else { return Ok(None) };
        if zero != 0 {
            return Err(Error::NotSmb("a message does not begin as one over TCP does"));
        }
        let length = usize::from(high) << 16 | usize::from(middle) << 8 | usize::from(low);
        if self.held.len() < 4 + length {
            return Ok(None);
        }
        let message = self.held[4..4 + length].to_vec();
        self.held.drain(..4 + length);
        Ok(Some(message))
    }
}

/// A message as it travels over TCP: after the four bytes that say its length.
pub fn framed(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + message.len());
    out.push(0);
    out.extend_from_slice(&(message.len() as u32).to_be_bytes()[1..]);
    out.extend_from_slice(message);
    out
}

/// What a message's head says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Which command it is, or answers.
    pub command: u16,
    /// How it went, in an answer.
    pub status: u32,
    /// What it says of itself.
    pub flags: u32,
    /// Its number, which its answer has too.
    pub message: u64,
    /// The share it is about.
    pub tree: u32,
    /// The sign-in it belongs to.
    pub session: u64,
}

impl Head {
    /// Whether it is an answer.
    pub fn is_answer(&self) -> bool {
        self.flags & ANSWER != 0
    }

    /// Whether it carries a signature.
    pub fn is_signed(&self) -> bool {
        self.flags & SIGNED != 0
    }

    /// Whether the machine says only that it is still at it: the answer comes later.
    pub fn is_interim(&self) -> bool {
        self.status == PENDING && self.flags & LATER != 0
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2).map(|two| u16::from_le_bytes([two[0], two[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).and_then(|four| four.try_into().ok()).map(u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    bytes.get(at..at + 8).and_then(|eight| eight.try_into().ok()).map(u64::from_le_bytes)
}

/// Reads a message's head.
pub fn read_head(message: &[u8]) -> Result<Head, Error> {
    const WRONG: Error = Error::NotSmb("a message's head is not built as one");
    if message.len() < HEAD || message[..4] != [0xfe, b'S', b'M', b'B'] || u16_at(message, 4) != Some(64) {
        return Err(WRONG);
    }
    Ok(Head {
        command: u16_at(message, 12).ok_or(WRONG)?,
        status: u32_at(message, 8).ok_or(WRONG)?,
        flags: u32_at(message, 16).ok_or(WRONG)?,
        message: u64_at(message, 24).ok_or(WRONG)?,
        tree: u32_at(message, 36).ok_or(WRONG)?,
        session: u64_at(message, 40).ok_or(WRONG)?,
    })
}

/// Where a request goes, and what it costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct To {
    /// The dialect agreed on, which says whether a message's cost is counted.
    pub dialect: u16,
    /// The message's number.
    pub message: u64,
    /// The share it is about.
    pub tree: u32,
    /// The sign-in it belongs to.
    pub session: u64,
}

/// A request: its head and its body. It is signed afterwards, where the sign-in has a key.
pub fn request(command: u16, to: To, body: &[u8]) -> Vec<u8> {
    // every message Away sends is shorter than 64 KiB, which costs one where costs count
    let cost: u16 = if to.dialect == COUNTS_COSTS { 1 } else { 0 };
    let mut out = Vec::with_capacity(HEAD + body.len());
    out.extend_from_slice(&[0xfe, b'S', b'M', b'B']);
    out.extend_from_slice(&64u16.to_le_bytes());
    out.extend_from_slice(&cost.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&command.to_le_bytes());
    out.extend_from_slice(&CREDITS.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&to.message.to_le_bytes());
    out.extend_from_slice(&0x0000_feffu32.to_le_bytes());
    out.extend_from_slice(&to.tree.to_le_bytes());
    out.extend_from_slice(&to.session.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(body);
    out
}

fn signer(key: &[u8; 16], message: &[u8]) -> Hmac<Sha256> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("a key of any length is taken");
    mac.update(&message[..48]);
    mac.update(&[0; 16]);
    mac.update(&message[HEAD..]);
    mac
}

/// Signs a request with the key of the sign-in.
pub fn sign(message: &mut [u8], key: &[u8; 16]) {
    let flags = u32_at(message, 16).unwrap_or(0) | SIGNED;
    message[16..20].copy_from_slice(&flags.to_le_bytes());
    let signature = signer(key, message).finalize().into_bytes();
    message[48..HEAD].copy_from_slice(&signature[..16]);
}

/// Whether the machine signed a message with the key of the sign-in.
pub fn signed_with(message: &[u8], key: &[u8; 16]) -> bool {
    message.len() >= HEAD && signer(key, message).verify_truncated_left(&message[48..HEAD]).is_ok()
}

/// The first message: which dialects Away speaks, and that it signs.
pub fn negotiate(client: &[u8; 16]) -> Vec<u8> {
    let mut body = Vec::with_capacity(36 + 2 * DIALECTS.len());
    body.extend_from_slice(&36u16.to_le_bytes());
    body.extend_from_slice(&(DIALECTS.len() as u16).to_le_bytes());
    body.extend_from_slice(&SIGNS.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(client);
    body.extend_from_slice(&0u64.to_le_bytes());
    for dialect in DIALECTS {
        body.extend_from_slice(&dialect.to_le_bytes());
    }
    body
}

/// What the machine said about the dialect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Negotiated {
    /// The dialect it chose.
    pub dialect: u16,
    /// Whether it takes only signed messages.
    pub signs_always: bool,
    /// Its clock, in units of a ten-millionth of a second since 1601.
    pub clock: u64,
}

/// Reads the machine's answer about the dialect.
pub fn read_negotiated(message: &[u8]) -> Result<Negotiated, Error> {
    const WRONG: Error = Error::NotSmb("the answer about the dialect is not built as one");
    let body = message.get(HEAD..).ok_or(WRONG)?;
    if u16_at(body, 0) != Some(65) || body.len() < 64 {
        return Err(WRONG);
    }
    let dialect = u16_at(body, 4).ok_or(WRONG)?;
    if !DIALECTS.contains(&dialect) {
        return Err(Error::NotSmb("the machine chose a dialect Away did not offer"));
    }
    Ok(Negotiated { dialect, signs_always: u16_at(body, 2).ok_or(WRONG)? & SIGNS_ALWAYS != 0, clock: u64_at(body, 40).ok_or(WRONG)? })
}

/// A message of the sign-in, carrying what the sign-in itself says.
pub fn session_setup(token: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(24 + token.len());
    body.extend_from_slice(&25u16.to_le_bytes());
    body.push(0);
    body.push(SIGNS as u8);
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(&((HEAD + 24) as u16).to_le_bytes());
    body.extend_from_slice(&(token.len() as u16).to_le_bytes());
    body.extend_from_slice(&0u64.to_le_bytes());
    body.extend_from_slice(token);
    body
}

/// The machine took the account as a guest.
pub const AS_A_GUEST: u16 = 0x0001;
/// The machine took the account as nobody.
pub const AS_NOBODY: u16 = 0x0002;

/// Reads the machine's answer in the sign-in: what it says of the sign-in, and what the
/// sign-in itself says.
pub fn read_session_setup(message: &[u8]) -> Result<(u16, &[u8]), Error> {
    const WRONG: Error = Error::NotSmb("an answer in the sign-in is not built as one");
    let body = message.get(HEAD..).ok_or(WRONG)?;
    if u16_at(body, 0) != Some(9) {
        return Err(WRONG);
    }
    let flags = u16_at(body, 2).ok_or(WRONG)?;
    let at = usize::from(u16_at(body, 4).ok_or(WRONG)?);
    let length = usize::from(u16_at(body, 6).ok_or(WRONG)?);
    let token = if length == 0 { &[][..] } else { message.get(at..at + length).ok_or(WRONG)? };
    Ok((flags, token))
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Opens a share, such as `\\fin-app-02.example.com\IPC$`.
pub fn tree_connect(path: &str) -> Vec<u8> {
    let path = wide(path);
    let mut body = Vec::with_capacity(8 + path.len());
    body.extend_from_slice(&9u16.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&((HEAD + 8) as u16).to_le_bytes());
    body.extend_from_slice(&(path.len() as u16).to_le_bytes());
    body.extend_from_slice(&path);
    body
}

/// A share of pipes.
pub const PIPES: u8 = 0x02;

/// Reads the machine's answer to opening a share: which kind of share it is.
pub fn read_tree_connected(message: &[u8]) -> Result<u8, Error> {
    match message.get(HEAD..) {
        Some(body) if u16_at(body, 0) == Some(16) && body.len() >= 16 => Ok(body[2]),
        _ => Err(Error::NotSmb("the answer to opening a share is not built as one")),
    }
}

/// Opens a pipe by its name, to read and to write.
pub fn create(name: &str) -> Vec<u8> {
    let name = wide(name);
    let mut body = Vec::with_capacity(56 + name.len().max(1));
    body.extend_from_slice(&57u16.to_le_bytes());
    body.push(0);
    body.push(0);
    // the machine acts as the account on Away's behalf
    body.extend_from_slice(&2u32.to_le_bytes());
    body.extend_from_slice(&0u64.to_le_bytes());
    body.extend_from_slice(&0u64.to_le_bytes());
    // to read, to write and to wait on it, as a pipe's client asks
    body.extend_from_slice(&0x0012_019fu32.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    // others may read and write it too
    body.extend_from_slice(&3u32.to_le_bytes());
    // only one that is there is opened
    body.extend_from_slice(&1u32.to_le_bytes());
    // and it is no folder
    body.extend_from_slice(&0x0000_0040u32.to_le_bytes());
    body.extend_from_slice(&((HEAD + 56) as u16).to_le_bytes());
    body.extend_from_slice(&(name.len() as u16).to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(&name);
    if name.is_empty() {
        body.push(0);
    }
    body
}

/// Reads the machine's answer to opening a pipe: the pipe's number.
pub fn read_created(message: &[u8]) -> Result<[u8; 16], Error> {
    message
        .get(HEAD..)
        .filter(|body| u16_at(body, 0) == Some(89))
        .and_then(|body| body.get(64..80))
        .and_then(|file| file.try_into().ok())
        .ok_or(Error::NotSmb("the answer to opening a pipe is not built as one"))
}

/// Passes a message through a pipe and asks for its answer, up to this many bytes.
pub fn transceive(file: &[u8; 16], input: &[u8], most: u32) -> Vec<u8> {
    let at = (HEAD + 56) as u32;
    let mut body = Vec::with_capacity(56 + input.len());
    body.extend_from_slice(&57u16.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&PIPE_TRANSCEIVE.to_le_bytes());
    body.extend_from_slice(file);
    body.extend_from_slice(&at.to_le_bytes());
    body.extend_from_slice(&(input.len() as u32).to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(&(at + input.len() as u32).to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(&most.to_le_bytes());
    // it is asked of the file, not of the machine
    body.extend_from_slice(&1u32.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(input);
    body
}

/// Reads the machine's answer to passing a message through a pipe: the pipe's answer.
pub fn read_transceived(message: &[u8]) -> Result<&[u8], Error> {
    const WRONG: Error = Error::NotSmb("the pipe's answer is not built as one");
    let body = message.get(HEAD..).ok_or(WRONG)?;
    if u16_at(body, 0) != Some(49) {
        return Err(WRONG);
    }
    let at = u32_at(body, 32).ok_or(WRONG)? as usize;
    let length = u32_at(body, 36).ok_or(WRONG)? as usize;
    if length == 0 {
        return Ok(&[]);
    }
    message.get(at..at.checked_add(length).ok_or(WRONG)?).ok_or(WRONG)
}

/// Writes bytes to a pipe.
pub fn write(file: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(48 + data.len());
    body.extend_from_slice(&49u16.to_le_bytes());
    body.extend_from_slice(&((HEAD + 48) as u16).to_le_bytes());
    body.extend_from_slice(&(data.len() as u32).to_le_bytes());
    body.extend_from_slice(&0u64.to_le_bytes());
    body.extend_from_slice(file);
    body.extend_from_slice(&[0; 16]);
    body.extend_from_slice(data);
    body
}

/// Reads up to this many bytes from a pipe.
pub fn read(file: &[u8; 16], most: u32) -> Vec<u8> {
    let mut body = Vec::with_capacity(49);
    body.extend_from_slice(&49u16.to_le_bytes());
    body.push((HEAD + 16) as u8);
    body.push(0);
    body.extend_from_slice(&most.to_le_bytes());
    body.extend_from_slice(&0u64.to_le_bytes());
    body.extend_from_slice(file);
    body.extend_from_slice(&[0; 17]);
    body
}

/// Reads the machine's answer to reading a pipe: what was read.
pub fn read_read(message: &[u8]) -> Result<&[u8], Error> {
    const WRONG: Error = Error::NotSmb("what was read from the pipe is not built as an answer");
    let body = message.get(HEAD..).ok_or(WRONG)?;
    if u16_at(body, 0) != Some(17) || body.len() < 16 {
        return Err(WRONG);
    }
    let at = usize::from(body[2]);
    let length = u32_at(body, 4).ok_or(WRONG)? as usize;
    if length == 0 {
        return Ok(&[]);
    }
    message.get(at..at.checked_add(length).ok_or(WRONG)?).ok_or(WRONG)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TO: To = To { dialect: 0x0210, message: 7, tree: 5, session: 0x0000_1234_0000_0041 };

    #[test]
    fn messages_are_cut_where_their_length_says() {
        let mut frames = Frames::new();
        let both = [framed(b"one"), framed(b"second")].concat();
        frames.push(&both[..5]);
        assert_eq!(frames.take(), Ok(None));
        frames.push(&both[5..]);
        assert_eq!(frames.take(), Ok(Some(b"one".to_vec())));
        assert_eq!(frames.take(), Ok(Some(b"second".to_vec())));
        assert_eq!(frames.take(), Ok(None));
        frames.push(&[1, 0, 0, 0]);
        assert!(frames.take().is_err());
    }

    #[test]
    fn a_request_says_where_it_goes_and_what_it_costs() {
        let message = request(TREE_CONNECT, TO, &[1, 2, 3]);
        assert_eq!(message.len(), HEAD + 3);
        let head = read_head(&message).unwrap();
        assert_eq!(head, Head { command: TREE_CONNECT, status: 0, flags: 0, message: 7, tree: 5, session: 0x0000_1234_0000_0041 });
        assert_eq!(u16_at(&message, 6), Some(1));
        assert_eq!(u16_at(&request(NEGOTIATE, To { dialect: 0, ..TO }, &[]), 6), Some(0));
    }

    #[test]
    fn a_signed_message_is_known_by_its_key_and_by_nothing_else() {
        let key = [7u8; 16];
        let mut message = request(WRITE, TO, &[9; 20]);
        sign(&mut message, &key);
        assert!(read_head(&message).unwrap().is_signed());
        assert!(signed_with(&message, &key));
        assert!(!signed_with(&message, &[8u8; 16]));
        let mut changed = message.clone();
        changed[HEAD + 3] ^= 1;
        assert!(!signed_with(&changed, &key));
    }

    #[test]
    fn the_first_message_offers_both_dialects_and_says_away_signs() {
        let body = negotiate(&[0xaa; 16]);
        assert_eq!(body.len(), 40);
        assert_eq!(&body[..8], &[36, 0, 2, 0, 1, 0, 0, 0]);
        assert_eq!(&body[36..], &[0x02, 0x02, 0x10, 0x02]);
    }

    #[test]
    fn the_machines_answer_about_the_dialect_is_read() {
        let mut body = vec![0u8; 64];
        body[..2].copy_from_slice(&65u16.to_le_bytes());
        body[2..4].copy_from_slice(&1u16.to_le_bytes());
        body[4..6].copy_from_slice(&0x0210u16.to_le_bytes());
        body[40..48].copy_from_slice(&134_079_408_000_000_000u64.to_le_bytes());
        let message = request(NEGOTIATE, TO, &body);
        assert_eq!(read_negotiated(&message), Ok(Negotiated { dialect: 0x0210, signs_always: false, clock: 134_079_408_000_000_000 }));
        body[4..6].copy_from_slice(&0x0311u16.to_le_bytes());
        assert!(read_negotiated(&request(NEGOTIATE, TO, &body)).is_err());
    }

    #[test]
    fn the_pipe_is_opened_by_its_name_and_its_number_is_read() {
        let body = create("example_pipe");
        assert_eq!(body.len(), 56 + 24);
        assert_eq!(u16_at(&body, 44), Some(120));
        assert_eq!(u16_at(&body, 46), Some(24));
        let mut answer = vec![0u8; 88];
        answer[..2].copy_from_slice(&89u16.to_le_bytes());
        answer[64..80].copy_from_slice(&[3; 16]);
        assert_eq!(read_created(&request(CREATE, TO, &answer)), Ok([3; 16]));
    }

    #[test]
    fn what_the_pipe_answers_is_found_where_the_answer_says() {
        let body = transceive(&[3; 16], b"call", 4280);
        assert_eq!(body.len(), 60);
        assert_eq!(u32_at(&body, 24), Some(120));
        assert_eq!(u32_at(&body, 28), Some(4));
        assert_eq!(u32_at(&body, 44), Some(4280));
        let mut answer = vec![0u8; 48];
        answer[..2].copy_from_slice(&49u16.to_le_bytes());
        answer[32..36].copy_from_slice(&112u32.to_le_bytes());
        answer[36..40].copy_from_slice(&6u32.to_le_bytes());
        answer.extend_from_slice(b"answer");
        assert_eq!(read_transceived(&request(IOCTL, TO, &answer)), Ok(&b"answer"[..]));
        answer[36..40].copy_from_slice(&60u32.to_le_bytes());
        assert!(read_transceived(&request(IOCTL, TO, &answer)).is_err());
    }

    #[test]
    fn what_is_read_from_the_pipe_is_found_where_the_answer_says() {
        assert_eq!(read(&[3; 16], 4280).len(), 49);
        let mut answer = vec![0u8; 16];
        answer[..2].copy_from_slice(&17u16.to_le_bytes());
        answer[2] = 80;
        answer[4..8].copy_from_slice(&4u32.to_le_bytes());
        answer.extend_from_slice(b"more");
        assert_eq!(read_read(&request(READ, TO, &answer)), Ok(&b"more"[..]));
    }
}
