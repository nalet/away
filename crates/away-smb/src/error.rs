//! What can go wrong, in words that say what happened.

use std::fmt;

/// What went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// What arrived is not what a Windows machine sends over SMB 2 at this point.
    NotSmb(&'static str),
    /// The machine refused a step with this status of its own.
    Refused {
        /// What Away asked for.
        step: &'static str,
        /// The machine's status.
        status: u32,
    },
    /// The sign-in's messages went wrong on Away's side, or the machine's are not NTLM's.
    SignIn(away_rdp::Error),
    /// The machine took the account as a guest, or as nobody: neither sees anything.
    Guest,
    /// A message that has to be signed by the machine that was signed in to is not.
    NotSigned,
    /// What came through the pipe is not what a remote call answers with.
    NotRpc(&'static str),
    /// The machine serves none of the calls asked for, for this reason of its own.
    NotBound(u16),
    /// A remote call failed with this code of the machine's.
    Failed {
        /// What the call asks for.
        call: &'static str,
        /// The machine's code.
        code: u32,
    },
}

/// What a status means, for the ones people meet.
fn status(code: u32) -> Option<&'static str> {
    Some(match code {
        0xc000_006d => "the name or the password is wrong",
        0xc000_006e => "the account may not sign in here, or not now",
        0xc000_0072 => "the account is disabled",
        0xc000_0193 => "the account has expired",
        0xc000_0071 => "the account's password has expired",
        0xc000_0224 => "the account's password has to be changed first",
        0xc000_0234 => "the account is locked out",
        0xc000_0022 => "the account may not do that",
        0xc000_0034 => "there is no such pipe",
        0xc000_00bb => "it doesn't do that",
        0xc000_0203 => "it ended the sign-in",
        _ => return None,
    })
}

/// What a remote call's code means, for the ones people meet.
fn code(code: u32) -> Option<&'static str> {
    Some(match code {
        0x0000_0005 => "the account may not ask that",
        0x1c01_0002 => "the call is not one the machine serves",
        0x1c01_0003 => "the call's interface is not one the machine serves",
        0x1c00_000e => "the machine has no answer of that kind for it",
        0x8007_0005 => "the account may not ask that",
        _ => return None,
    })
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotSmb(what) => write!(f, "what the machine sent is not SMB 2 as Away speaks it: {what}"),
            Error::Refused { step, status: number } => match status(*number) {
                Some(means) => write!(f, "the machine refused to {step}: {means} ({number:#010x})"),
                None => write!(f, "the machine refused to {step} ({number:#010x})"),
            },
            Error::SignIn(error) => write!(f, "the sign-in went wrong: {error}"),
            Error::Guest => f.write_str("the machine took the account as a guest, who sees nothing: it doesn't know the account"),
            Error::NotSigned => f.write_str("a message is not signed by the machine that was signed in to"),
            Error::NotRpc(what) => write!(f, "what came through the pipe is not a remote call's answer: {what}"),
            Error::NotBound(reason) => write!(f, "the machine serves none of the calls asked for ({reason})"),
            Error::Failed { call, code: number } => match code(*number) {
                Some(means) => write!(f, "the machine failed to {call}: {means} ({number:#010x})"),
                None => write!(f, "the machine failed to {call} ({number:#010x})"),
            },
        }
    }
}

impl std::error::Error for Error {}

impl From<away_rdp::Error> for Error {
    fn from(error: away_rdp::Error) -> Error {
        Error::SignIn(error)
    }
}
