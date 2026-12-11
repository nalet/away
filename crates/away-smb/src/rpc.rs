//! Remote calls through a pipe (DCE/RPC, C706 and MS-RPCE): the calls' interfaces are
//! bound with an NTLM sign-in of their own, and every call and every answer is sealed
//! with it, as a Windows machine requires of the calls that list its sessions.
//!
//! A call and its answer each travel in parts of at most [`MOST`] bytes. Every part
//! begins with a head of 16 bytes and ends with the seal's trailer and signature.

use away_rdp::ntlm::Session;

use crate::Error;

/// A call.
pub const REQUEST: u8 = 0;
/// An answer to a call.
pub const RESPONSE: u8 = 2;
/// A call that failed.
pub const FAULT: u8 = 3;
/// Binds interfaces, and begins the sign-in.
pub const BIND: u8 = 11;
/// The machine bound them, and challenges the client.
pub const BIND_ACK: u8 = 12;
/// The machine bound none.
pub const BIND_NAK: u8 = 13;
/// Binds another interface in the same association, with the sign-in it has.
pub const ALTER_CONTEXT: u8 = 14;
/// The machine's answer to that.
pub const ALTER_CONTEXT_RESP: u8 = 15;
/// The client's proof. It has no answer.
pub const AUTH3: u8 = 16;

/// The first part of a call or an answer.
const FIRST: u8 = 0x01;
/// The last part.
const LAST: u8 = 0x02;
/// The sign-in: NTLM.
const NTLM: u8 = 10;
/// Every call and every answer sealed.
const PRIVACY: u8 = 6;
/// How long a signature is.
const SIGNATURE: usize = 16;
/// How long the trailer is that comes before it.
const TRAILER: usize = 8;
/// How long the head of a call and of an answer is.
const CALL_HEAD: usize = 24;

/// The most bytes a part takes, each way: what Windows takes through a pipe.
pub const MOST: u16 = 4280;

/// An interface: what a machine serves remote calls under, and its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interface {
    /// Its UUID, as calls write it.
    pub id: [u8; 16],
    /// Its version: the major number, and the minor one above it.
    pub version: u32,
}

/// A UUID as calls write it: its first three parts with the lowest byte first.
pub const fn uuid(first: u32, second: u16, third: u16, rest: [u8; 8]) -> [u8; 16] {
    let [a, b, c, d] = first.to_le_bytes();
    let [e, f] = second.to_le_bytes();
    let [g, h] = third.to_le_bytes();
    let [i, j, k, l, m, n, o, p] = rest;
    [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p]
}

/// How the calls' bytes are written: NDR, version 2.
const NDR: Interface = Interface { id: uuid(0x8a88_5d04, 0x1ceb, 0x11c9, [0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60]), version: 2 };

fn head(kind: u8, length: usize, auth: usize, call: u32) -> Vec<u8> {
    let mut head = vec![5, 0, kind, FIRST | LAST, 0x10, 0, 0, 0];
    head.extend_from_slice(&(length as u16).to_le_bytes());
    head.extend_from_slice(&(auth as u16).to_le_bytes());
    head.extend_from_slice(&call.to_le_bytes());
    head
}

/// The trailer before the sign-in's bytes: NTLM, everything sealed, how many bytes pad
/// what comes before it, and the one sign-in of the association.
fn trailer(pad: usize) -> [u8; TRAILER] {
    [NTLM, PRIVACY, pad as u8, 0, 0, 0, 0, 0]
}

fn part(kind: u8, call: u32, body: &[u8], auth: &[u8]) -> Vec<u8> {
    let mut out = head(kind, 16 + body.len() + TRAILER + auth.len(), auth.len(), call);
    out.extend_from_slice(body);
    out.extend_from_slice(&trailer(0));
    out.extend_from_slice(auth);
    out
}

/// What a binding asks for: interfaces, each under its number.
fn binding(association: u32, interfaces: &[(u16, Interface)]) -> Vec<u8> {
    let mut body = Vec::with_capacity(12 + 44 * interfaces.len());
    body.extend_from_slice(&MOST.to_le_bytes());
    body.extend_from_slice(&MOST.to_le_bytes());
    body.extend_from_slice(&association.to_le_bytes());
    body.extend_from_slice(&[interfaces.len() as u8, 0, 0, 0]);
    for (number, interface) in interfaces {
        body.extend_from_slice(&number.to_le_bytes());
        body.extend_from_slice(&[1, 0]);
        body.extend_from_slice(&interface.id);
        body.extend_from_slice(&interface.version.to_le_bytes());
        body.extend_from_slice(&NDR.id);
        body.extend_from_slice(&NDR.version.to_le_bytes());
    }
    body
}

/// Binds an interface under the number 0, with NTLM's first message.
pub fn bind(call: u32, interface: Interface, negotiate: &[u8]) -> Vec<u8> {
    part(BIND, call, &binding(0, &[(0, interface)]), negotiate)
}

/// Binds another interface in the association, under another number, with the sign-in it
/// has. A Windows machine binds some interfaces only once the sign-in is done.
pub fn alter(call: u32, association: u32, number: u16, interface: Interface) -> Vec<u8> {
    let body = binding(association, &[(number, interface)]);
    let mut out = head(ALTER_CONTEXT, 16 + body.len(), 0, call);
    out.extend_from_slice(&body);
    out
}

/// What a part's head says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Head {
    kind: u8,
    flags: u8,
    length: usize,
    auth: usize,
    call: u32,
}

fn read_head(part: &[u8]) -> Result<Head, Error> {
    match part {
        [5, 0, kind, flags, 0x10, _, _, _, l0, l1, a0, a1, c0, c1, c2, c3, ..] => {
            let length = usize::from(u16::from_le_bytes([*l0, *l1]));
            let auth = usize::from(u16::from_le_bytes([*a0, *a1]));
            if length > part.len() || length < 16 + auth {
                return Err(Error::NotRpc("a part says it is longer than what arrived"));
            }
            Ok(Head { kind: *kind, flags: *flags, length, auth, call: u32::from_le_bytes([*c0, *c1, *c2, *c3]) })
        }
        _ => Err(Error::NotRpc("a part does not begin as one")),
    }
}

/// How long the part is that these bytes begin with, once its head has arrived.
pub fn whole(bytes: &[u8]) -> Option<usize> {
    bytes.get(8..10).map(|two| usize::from(u16::from_le_bytes([two[0], two[1]])))
}

/// The machine's answer to a binding: whether it bound each interface, the association,
/// and its NTLM challenge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    /// Whether it bound each interface, in the order they were asked for.
    pub taken: Vec<bool>,
    /// The association's number, which binding more interfaces names.
    pub association: u32,
    /// NTLM's second message: empty where the binding added to the association.
    pub challenge: Vec<u8>,
}

/// Reads the machine's answer to the binding.
pub fn read_bound(part: &[u8], call: u32) -> Result<Bound, Error> {
    const WRONG: Error = Error::NotRpc("the answer to the binding is not built as one");
    let head = read_head(part)?;
    if head.call != call {
        return Err(Error::NotRpc("an answer is to another call"));
    }
    match head.kind {
        BIND_ACK | ALTER_CONTEXT_RESP => {}
        BIND_NAK => return Err(Error::NotBound(part.get(16..18).map_or(0, |two| u16::from_le_bytes([two[0], two[1]])))),
        _ => return Err(WRONG),
    }
    let part = &part[..head.length];
    // the pipe's name, after which the results begin at a multiple of four
    let named = usize::from(u16::from_le_bytes(part.get(24..26).ok_or(WRONG)?.try_into().map_err(|_| WRONG)?));
    let at = (26 + named).next_multiple_of(4);
    let count = usize::from(*part.get(at).ok_or(WRONG)?);
    let results = part.get(at + 4..at + 4 + 24 * count).ok_or(WRONG)?;
    let taken = results.as_chunks::<24>().0.iter().map(|result| result[..2] == [0, 0]).collect();
    let association = u32::from_le_bytes(part.get(20..24).ok_or(WRONG)?.try_into().map_err(|_| WRONG)?);
    Ok(Bound { taken, association, challenge: part[head.length - head.auth..].to_vec() })
}

/// The client's proof, NTLM's third message.
pub fn auth3(call: u32, authenticate: &[u8]) -> Vec<u8> {
    part(AUTH3, call, &[0; 4], authenticate)
}

/// A call to an operation of the interface bound under this number, sealed.
pub fn call(call: u32, interface: u16, operation: u16, stub: &[u8], seals: &mut Session) -> Vec<u8> {
    let pad = (4 - stub.len() % 4) % 4;
    let sealed = CALL_HEAD..CALL_HEAD + stub.len() + pad;
    let mut out = head(REQUEST, sealed.end + TRAILER + SIGNATURE, SIGNATURE, call);
    out.extend_from_slice(&(stub.len() as u32).to_le_bytes());
    out.extend_from_slice(&interface.to_le_bytes());
    out.extend_from_slice(&operation.to_le_bytes());
    out.extend_from_slice(stub);
    out.resize(sealed.end, 0);
    out.extend_from_slice(&trailer(pad));
    let signature = seals.seal_within(&mut out, sealed);
    out.extend_from_slice(&signature);
    out
}

/// A part of the machine's answer to a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A part of the answer, opened, and whether it is the last.
    Part {
        /// What it says.
        stub: Vec<u8>,
        /// Whether it is the last part.
        last: bool,
    },
    /// The call failed, with this code of the machine's.
    Fault(u32),
}

/// Reads and opens a part of the answer to a call. `part` begins with it.
pub fn read_answer(part: &mut [u8], call: u32, opens: &mut Session) -> Result<Answer, Error> {
    let head = read_head(part)?;
    if head.call != call {
        return Err(Error::NotRpc("an answer is to another call"));
    }
    let code = part.get(24..28).map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]));
    match head.kind {
        FAULT if head.auth == 0 => return Ok(Answer::Fault(code.unwrap_or(0))),
        FAULT => return Err(Error::NotRpc("the machine sealed a call's failure, which this code doesn't open yet")),
        RESPONSE => {}
        _ => return Err(Error::NotRpc("an answer to a call is neither an answer nor a failure")),
    }
    if head.auth != SIGNATURE || head.length < CALL_HEAD + TRAILER + SIGNATURE {
        return Err(Error::NotRpc("an answer is not sealed"));
    }
    let trailer_at = head.length - SIGNATURE - TRAILER;
    let [NTLM, PRIVACY, pad, ..] = part[trailer_at..trailer_at + TRAILER] else {
        return Err(Error::NotRpc("an answer is sealed in another way than its call"));
    };
    let (message, signature) = part[..head.length].split_at_mut(head.length - SIGNATURE);
    opens.open_within(message, CALL_HEAD..trailer_at, signature).map_err(|_| Error::NotSigned)?;
    let end = trailer_at
        .checked_sub(usize::from(pad))
        .filter(|end| *end >= CALL_HEAD)
        .ok_or(Error::NotRpc("an answer's padding is longer than the answer"))?;
    Ok(Answer::Part { stub: part[CALL_HEAD..end].to_vec(), last: head.flags & LAST != 0 })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const EXAMPLE: Interface = Interface { id: uuid(0x1234_5678, 0x9abc, 0xdef0, [1, 2, 3, 4, 5, 6, 7, 8]), version: 1 };

    #[test]
    fn a_uuid_is_written_with_its_first_parts_lowest_byte_first() {
        assert_eq!(EXAMPLE.id, [0x78, 0x56, 0x34, 0x12, 0xbc, 0x9a, 0xf0, 0xde, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(NDR.id[..4], [0x04, 0x5d, 0x88, 0x8a]);
    }

    #[test]
    fn a_binding_names_its_interface_and_carries_ntlms_first_message() {
        let part = bind(1, EXAMPLE, b"negotiate");
        assert_eq!(part.len(), 16 + 12 + 44 + 8 + 9);
        assert_eq!(whole(&part), Some(part.len()));
        assert_eq!(&part[..4], &[5, 0, BIND, 3]);
        assert_eq!(&part[10..12], &[9, 0]);
        assert_eq!(&part[16..20], &[0xb8, 0x10, 0xb8, 0x10]);
        assert_eq!(part[24], 1);
        assert_eq!(&part[28..30], &[0, 0]);
        assert_eq!(&part[32..48], &EXAMPLE.id);
        assert_eq!(&part[72..80], &[NTLM, PRIVACY, 0, 0, 0, 0, 0, 0]);
        assert!(part.ends_with(b"negotiate"));
    }

    #[test]
    fn another_interface_is_bound_in_the_association_without_a_new_sign_in() {
        let part = alter(4, 0x09a1, 1, EXAMPLE);
        assert_eq!(part.len(), 16 + 12 + 44);
        assert_eq!(&part[..4], &[5, 0, ALTER_CONTEXT, 3]);
        assert_eq!(&part[10..12], &[0, 0]);
        assert_eq!(&part[20..24], &[0xa1, 0x09, 0, 0]);
        assert_eq!(&part[28..30], &[1, 0]);
    }

    /// The machine's answer to a binding, binding these results with this challenge, or
    /// adding to the association where there is none.
    pub(crate) fn bound(results: &[u16], challenge: &[u8]) -> Vec<u8> {
        let mut body = vec![0xb8, 0x10, 0xb8, 0x10, 0x34, 0x12, 0, 0];
        let name = b"\\PIPE\\example\0";
        body.extend_from_slice(&(name.len() as u16).to_le_bytes());
        body.extend_from_slice(name);
        body.resize((16 + body.len()).next_multiple_of(4) - 16, 0);
        body.extend_from_slice(&[results.len() as u8, 0, 0, 0]);
        for result in results {
            body.extend_from_slice(&result.to_le_bytes());
            body.extend_from_slice(&[0; 22]);
        }
        if challenge.is_empty() {
            let mut part = head(ALTER_CONTEXT_RESP, 16 + body.len(), 0, 1);
            part.extend_from_slice(&body);
            return part;
        }
        part(BIND_ACK, 1, &body, challenge)
    }

    /// A call that failed, with this code, as a machine says it.
    pub(crate) fn failed(call: u32, code: u32) -> Vec<u8> {
        let mut part = head(FAULT, 32, 0, call);
        part.extend_from_slice(&[0; 8]);
        part.extend_from_slice(&code.to_le_bytes());
        part.extend_from_slice(&[0; 4]);
        part
    }

    #[test]
    fn the_machines_answer_to_the_binding_says_what_it_bound_and_challenges() {
        let read = read_bound(&bound(&[0, 2], b"challenge"), 1).unwrap();
        assert_eq!(read, Bound { taken: vec![true, false], association: 0x1234, challenge: b"challenge".to_vec() });
        let added = read_bound(&bound(&[0], b""), 1).unwrap();
        assert_eq!(added, Bound { taken: vec![true], association: 0x1234, challenge: Vec::new() });
        assert!(read_bound(&bound(&[0], b"challenge"), 2).is_err());
        let mut refused = head(BIND_NAK, 18, 0, 1);
        refused.extend_from_slice(&[4, 0]);
        assert_eq!(read_bound(&refused, 1), Err(Error::NotBound(4)));
    }

    /// The machine's answer to a call, or a part of it, sealed as a machine seals it.
    pub(crate) fn answered(machine: &mut Session, call: u32, stub: &[u8], last: bool) -> Vec<u8> {
        let pad = (4 - stub.len() % 4) % 4;
        let sealed = CALL_HEAD..CALL_HEAD + stub.len() + pad;
        let mut part = head(RESPONSE, sealed.end + TRAILER + SIGNATURE, SIGNATURE, call);
        part[3] = if last { LAST } else { 0 };
        part.extend_from_slice(&(stub.len() as u32).to_le_bytes());
        part.extend_from_slice(&[1, 0, 0, 0]);
        part.extend_from_slice(stub);
        part.resize(sealed.end, 0);
        part.extend_from_slice(&trailer(pad));
        let signature = machine.seal_within(&mut part, sealed);
        part.extend_from_slice(&signature);
        part
    }

    #[test]
    fn a_sealed_call_is_opened_by_the_machine_and_its_sealed_answer_by_the_client() {
        let key = [0x42; 16];
        let (mut client, mut machine) = (Session::as_the_client(&key), Session::as_the_machine(&key));
        let sent = call(3, 1, 17, &[2, 0, 0, 0, 1, 0, 0, 0, 9], &mut client);
        assert_eq!(sent.len(), 24 + 12 + 8 + 16);
        assert_eq!(&sent[16..24], &[9, 0, 0, 0, 1, 0, 17, 0]);
        assert_eq!(&sent[36..40], &[NTLM, PRIVACY, 3, 0]);
        assert_ne!(&sent[24..33], &[2, 0, 0, 0, 1, 0, 0, 0, 9]);
        let mut received = sent.clone();
        let (message, signature) = received.split_at_mut(sent.len() - SIGNATURE);
        machine.open_within(message, 24..36, signature).unwrap();
        assert_eq!(&received[24..33], &[2, 0, 0, 0, 1, 0, 0, 0, 9]);

        let mut first = answered(&mut machine, 3, &[1, 2, 3, 4, 5], false);
        let mut second = answered(&mut machine, 3, &[6, 7], true);
        // a part that was changed on the way is refused
        let mut changed = first.clone();
        changed[25] ^= 1;
        assert_eq!(read_answer(&mut changed, 3, &mut Session::as_the_client(&key)), Err(Error::NotSigned));
        // and so is one that is not the next
        assert_eq!(read_answer(&mut second.clone(), 3, &mut Session::as_the_client(&key)), Err(Error::NotSigned));
        assert_eq!(read_answer(&mut first, 3, &mut client), Ok(Answer::Part { stub: vec![1, 2, 3, 4, 5], last: false }));
        assert_eq!(read_answer(&mut second, 3, &mut client), Ok(Answer::Part { stub: vec![6, 7], last: true }));
        assert_eq!(
            read_answer(&mut answered(&mut machine, 3, &[], true), 4, &mut client),
            Err(Error::NotRpc("an answer is to another call"))
        );
    }

    #[test]
    fn a_failed_call_says_the_machines_code() {
        let mut failed = head(FAULT, 32, 0, 5);
        failed.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0x0e, 0, 0, 0x1c, 0, 0, 0, 0]);
        let mut session = Session::as_the_client(&[1; 16]);
        assert_eq!(read_answer(&mut failed, 5, &mut session), Ok(Answer::Fault(0x1c00_000e)));
    }
}
