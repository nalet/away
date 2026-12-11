//! The wrapping SMB 2 signs in with (SPNEGO, RFC 4178 and MS-SPNG): it names NTLM as the
//! way of signing in, carries NTLM's messages, and at the end carries a check that
//! nobody changed which way was offered.

use away_rdp::der::{self, of_its_own, Reader, OBJECT_NAME, OCTET_STRING, SEQUENCE};

use crate::Error;

/// The name of the wrapping itself.
const SPNEGO: &[u8] = &[0x2b, 0x06, 0x01, 0x05, 0x05, 0x02];
/// The name of NTLM.
const NTLM: &[u8] = &[0x2b, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x02, 0x0a];
/// How the first of the wrapping's messages begins.
const FIRST: u8 = 0x60;
/// What kind of value says how far the sign-in is.
const ENUMERATED: u8 = 0x0a;

/// The machine has taken the sign-in.
pub const DONE: u32 = 0;
/// The machine needs another message.
pub const MORE: u32 = 1;

/// The ways of signing in the client offers, as written: what the check at the end is
/// made over.
pub fn offered() -> Vec<u8> {
    der::write(SEQUENCE, &der::write(OBJECT_NAME, NTLM))
}

/// The first message: NTLM, offered, with its first message.
pub fn first(negotiate: &[u8]) -> Vec<u8> {
    let offer = der::write(
        SEQUENCE,
        &[der::write(of_its_own(0), &offered()), der::write(of_its_own(2), &der::write(OCTET_STRING, negotiate))].concat(),
    );
    der::write(FIRST, &[der::write(OBJECT_NAME, SPNEGO), der::write(of_its_own(0), &offer)].concat())
}

/// The last message: NTLM's proof, and the check over what was offered.
pub fn last(authenticate: &[u8], check: &[u8; 16]) -> Vec<u8> {
    let answer = der::write(
        SEQUENCE,
        &[der::write(of_its_own(2), &der::write(OCTET_STRING, authenticate)), der::write(of_its_own(3), &der::write(OCTET_STRING, check))]
            .concat(),
    );
    der::write(of_its_own(1), &answer)
}

/// What the machine answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer<'a> {
    /// How far the sign-in is, where it says.
    pub state: Option<u32>,
    /// NTLM's message, where it carries one.
    pub token: Option<&'a [u8]>,
    /// Its check over what was offered, where it sends one.
    pub check: Option<&'a [u8]>,
}

/// Reads the machine's answer.
pub fn read(answer: &[u8]) -> Result<Answer<'_>, Error> {
    const WRONG: Error = Error::NotSmb("the machine's answer in the sign-in is not built as one");
    let mut outer = Reader::new(answer);
    let holds = outer.expect(of_its_own(1)).map_err(|_| WRONG)?;
    let mut fields = Reader::new(Reader::new(holds).expect(SEQUENCE).map_err(|_| WRONG)?);
    let mut read = Answer { state: None, token: None, check: None };
    while !fields.is_empty() {
        let field = fields.value().map_err(|_| WRONG)?;
        let mut inner = Reader::new(field.holds);
        match field.kind {
            0xa0 => read.state = Some(der::read_number(inner.expect(ENUMERATED).map_err(|_| WRONG)?).map_err(|_| WRONG)?),
            0xa1 => {
                if inner.expect(OBJECT_NAME).map_err(|_| WRONG)? != NTLM {
                    return Err(Error::NotSmb("the machine chose a way of signing in other than NTLM"));
                }
            }
            0xa2 => read.token = Some(inner.expect(OCTET_STRING).map_err(|_| WRONG)?),
            0xa3 => read.check = Some(inner.expect(OCTET_STRING).map_err(|_| WRONG)?),
            _ => {}
        }
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_message_offers_ntlm_alone_and_carries_its_first_message() {
        let message = first(b"NTLMSSP\0negotiate");
        assert_eq!(message[0], 0x60);
        assert_eq!(&message[2..10], &[0x06, 0x06, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x02]);
        assert_eq!(offered(), [0x30, 0x0c, 0x06, 0x0a, 0x2b, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x02, 0x0a]);
        assert!(message.windows(offered().len()).any(|part| part == offered()));
        assert!(message.ends_with(b"NTLMSSP\0negotiate"));
    }

    #[test]
    fn the_machines_answer_says_how_far_it_is_and_carries_ntlms_message() {
        let answer = der::write(
            of_its_own(1),
            &der::write(
                SEQUENCE,
                &[
                    der::write(of_its_own(0), &der::write(ENUMERATED, &[1])),
                    der::write(of_its_own(1), &der::write(OBJECT_NAME, NTLM)),
                    der::write(of_its_own(2), &der::write(OCTET_STRING, b"challenge")),
                ]
                .concat(),
            ),
        );
        assert_eq!(read(&answer), Ok(Answer { state: Some(MORE), token: Some(b"challenge"), check: None }));
        let other = answer.iter().map(|byte| if *byte == 0x0a { 0x0b } else { *byte }).collect::<Vec<u8>>();
        assert!(read(&other).is_err());
    }

    #[test]
    fn the_last_message_carries_the_proof_and_the_check() {
        let message = last(b"proof", &[5; 16]);
        let read = read(&message).unwrap();
        assert_eq!(read.token, Some(&b"proof"[..]));
        assert_eq!(read.check, Some(&[5u8; 16][..]));
    }
}
