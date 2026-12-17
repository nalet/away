//! IPMI 2.0 §§13.17–13.24, 13.28–13.32. Only suite 17 is offered and
//! accepted: RAKP-HMAC-SHA256, HMAC-SHA256-128 and AES-CBC-128. The keys,
//! address and packet numbers belong to exactly one connected UDP socket.

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use away_secret::Secret;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use tokio::net::UdpSocket;
use tokio::time::{timeout, Duration};

use super::{broken, no_answer, refused, OPERATOR};
use crate::machine::{failure, Failure, Step, Why};

const RMCP: [u8; 5] = [6, 0, 0xff, 7, 6];
const HEADER: usize = 16;
const ENCRYPTED_AND_SIGNED: u8 = 0xc0;
const SUITE: [u8; 24] = [0, 0, 0, 8, 3, 0, 0, 0, 1, 0, 0, 8, 4, 0, 0, 0, 2, 0, 0, 8, 1, 0, 0, 0];
// Match by name alone and cap the session's privilege at operator.
const ROLE: u8 = 0x10 | OPERATOR;
const PACKET: usize = 1024;

fn fresh<const N: usize>() -> Result<[u8; N], Failure> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| broken())?;
    Ok(bytes)
}

fn mac(key: &[u8], pieces: &[&[u8]]) -> Hmac<Sha256> {
    let mut state = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(key).expect("HMAC accepts any length");
    for piece in pieces {
        state.update(piece);
    }
    state
}

fn sign(key: &[u8], pieces: &[&[u8]]) -> [u8; 32] {
    mac(key, pieces).finalize().into_bytes().into()
}

fn packet(kind: u8, to: [u8; 4], number: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + data.len() + 20);
    out.extend_from_slice(&RMCP);
    out.push(kind);
    out.extend_from_slice(&to);
    out.extend_from_slice(&number.to_le_bytes());
    out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    out.extend_from_slice(data);
    out
}

struct Keys {
    integrity: [u8; 32],
    cipher: [u8; 16],
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.integrity.fill(0);
        self.cipher.fill(0);
    }
}

impl Keys {
    fn new(sik: &[u8]) -> Keys {
        // The key constants are twenty octets even with the SHA-256 suite.
        let integrity = sign(sik, &[&[1; 20]]);
        let mut cipher = [0; 16];
        cipher.copy_from_slice(&sign(sik, &[&[2; 20]])[..16]);
        Keys { integrity, cipher }
    }

    fn seal(&self, kind: u8, to: [u8; 4], number: u32, data: &[u8], iv: [u8; 16]) -> Vec<u8> {
        let cipher = aes::Aes128::new((&self.cipher).into());
        let mut body = iv.to_vec();
        body.extend_from_slice(data);
        let pad = 15 - (data.len() % 16) as u8;
        body.extend(1..=pad);
        body.push(pad);
        let mut last = iv;
        for block in body[16..].as_chunks_mut::<16>().0 {
            for (a, b) in block.iter_mut().zip(last) {
                *a ^= b;
            }
            cipher.encrypt_block(block.into());
            last = *block;
        }
        let mut out = packet(kind | ENCRYPTED_AND_SIGNED, to, number, &body);
        // The encrypted payload is a multiple of 16, hence two integrity pads.
        out.extend_from_slice(&[0xff, 0xff, 2, 7]);
        let check = sign(&self.integrity, &[&out[4..]]);
        out.extend_from_slice(&check[..16]);
        out
    }

    fn unseal(&self, to: [u8; 4], bytes: &[u8]) -> Result<(u32, u8, Vec<u8>), Failure> {
        if bytes.len() < HEADER + 32 + 20 || bytes[..5] != RMCP || !matches!(bytes[5], 0xc0 | 0xc1) || bytes[6..10] != to {
            return Err(broken());
        }
        let size = u16::from_le_bytes([bytes[14], bytes[15]]) as usize;
        let end = HEADER + size;
        if bytes.len() != end + 20 || !size.is_multiple_of(16) || bytes[end..end + 4] != [0xff, 0xff, 2, 7] {
            return Err(broken());
        }
        // Verify before decrypting. Padding and integrity failures are indistinguishable.
        mac(&self.integrity, &[&bytes[4..end + 4]]).verify_truncated_left(&bytes[end + 4..]).map_err(|_| broken())?;
        let cipher = aes::Aes128::new((&self.cipher).into());
        let mut clear = bytes[HEADER + 16..end].to_vec();
        for (block, prev) in clear.as_chunks_mut::<16>().0.iter_mut().zip(bytes[HEADER..].as_chunks::<16>().0) {
            cipher.decrypt_block(block.into());
            for (a, b) in block.iter_mut().zip(prev) {
                *a ^= b;
            }
        }
        let pad = clear.pop().ok_or_else(broken)?;
        if pad > 15 || !clear.iter().rev().take(pad as usize).copied().eq((1..=pad).rev()) {
            return Err(broken());
        }
        clear.truncate(clear.len() - pad as usize);
        let seq = u32::from_le_bytes(bytes[10..14].try_into().expect("4 bytes"));
        Ok((seq, bytes[5] & 0x3f, clear))
    }
}

async fn exchange(socket: &UdpSocket, kind: u8, id: [u8; 4], request: &[u8]) -> Result<Vec<u8>, Failure> {
    // A retry repeats the same tag, session identifiers and random challenge.
    let message = packet(kind, [0; 4], 0, request);
    for _ in 0..2 {
        socket.send(&message).await.map_err(|_| broken())?;
        let answer = async {
            let mut buf = [0; PACKET];
            loop {
                let len = socket.recv(&mut buf).await.map_err(|_| broken())?;
                if len < HEADER + 8 || buf[..5] != RMCP || buf[5] != kind + 1 || buf[6..14] != [0; 8] {
                    continue;
                }
                let data = &buf[HEADER..len];
                if data[0] != request[0] || data[4..8] != id {
                    continue;
                }
                if data.len() != u16::from_le_bytes([buf[14], buf[15]]) as usize {
                    return Err(broken());
                }
                if data[1] != 0 {
                    return Err(refused());
                }
                return Ok(data.to_vec());
            }
        };
        if let Ok(reply) = timeout(Duration::from_secs(2), answer).await {
            return reply;
        }
    }
    Err(no_answer())
}

pub(super) struct Session {
    socket: UdpSocket,
    keys: Keys,
    ours: [u8; 4],
    pub(super) theirs: [u8; 4],
    sent: u32,
    received: u32,
}

impl Session {
    pub(super) async fn establish(socket: UdpSocket, guid: [u8; 16], user: &str, password: &Secret) -> Result<Self, Failure> {
        let mut ours = fresh::<4>()?;
        if ours == [0; 4] {
            ours[0] = 1;
        }
        let open = [&[1, OPERATOR, 0, 0][..], &ours, &SUITE].concat();
        let agreed = exchange(&socket, 0x10, ours, &open).await?;
        if agreed.len() != 36 || agreed[2] < OPERATOR || agreed[8..12] == [0; 4] || agreed[12..] != SUITE {
            return Err(failure(Step::Checking, Why::Refused, "the controller did not offer IPMI cipher suite 17 at operator level"));
        }
        let theirs: [u8; 4] = agreed[8..12].try_into().expect("4 bytes");
        let name = user.as_bytes();
        let key = password.expose().as_bytes();
        let random = fresh::<16>()?;
        let first = [&[2, 0, 0, 0][..], &theirs, &random, &[ROLE, 0, 0, name.len() as u8], name].concat();
        let second = exchange(&socket, 0x12, ours, &first).await?;
        if second.len() != 72 {
            return Err(refused());
        }
        if second[24..40] != guid {
            return Err(failure(Step::Checking, Why::AnotherIdentity, "the controller's identity does not match the serial console"));
        }
        let challenge = &second[8..24];
        let account = [&[ROLE, name.len() as u8][..], name].concat();
        mac(key, &[&ours, &theirs, &random, challenge, &guid, &account]).verify_slice(&second[40..]).map_err(|_| refused())?;
        let proof = sign(key, &[challenge, &ours, &account]);
        let third = [&[3, 0, 0, 0][..], &theirs, &proof].concat();
        let fourth = exchange(&socket, 0x14, ours, &third).await?;
        if fourth.len() != 24 {
            return Err(refused());
        }
        let mut sik = sign(key, &[&random, challenge, &account]);
        mac(&sik, &[&random, &theirs, &guid]).verify_truncated_left(&fourth[8..]).map_err(|_| refused())?;
        let keys = Keys::new(&sik);
        sik.fill(0);
        Ok(Self { socket, keys, ours, theirs, sent: 0, received: 0 })
    }

    pub(super) async fn send(&mut self, kind: u8, data: &[u8]) -> Result<(), Failure> {
        self.sent = self.sent.checked_add(1).ok_or_else(broken)?;
        let packet = self.keys.seal(kind, self.theirs, self.sent, data, fresh()?);
        self.socket.send(&packet).await.map_err(|_| broken())?;
        Ok(())
    }

    pub(super) async fn receive(&mut self) -> Result<(u8, Vec<u8>), Failure> {
        let mut buf = [0; PACKET];
        loop {
            let len = self.socket.recv(&mut buf).await.map_err(|_| broken())?;
            let (number, kind, payload) = self.keys.unseal(self.ours, &buf[..len])?;
            // A retried SOL packet uses the same four-bit SOL sequence but a fresh
            // RMCP+ sequence. Never deliver a replay of an authenticated datagram.
            if number <= self.received {
                continue;
            }
            self.received = number;
            return Ok((kind, payload));
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
