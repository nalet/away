//! Away's own code for asking a Windows machine which sessions are open on it.
//!
//! A Windows machine that serves remote desktops tells an account of its domain who is
//! signed in to it, since when, and whether they are connected now. It tells it to
//! whoever asks the way its own tools ask (`qwinsta` does): with remote calls (MS-TSTS)
//! through a named pipe of SMB 2. With that list Away can offer a person the sessions
//! they left running, whichever program they opened them with.
//!
//! It takes bytes and gives bytes and what happened, like Away's RDP code. It opens no
//! connection, reads no clock and starts no thread.
//!
//! | Module | Does |
//! |---|---|
//! | [`smb`] | the messages of SMB 2 that open a named pipe and pass bytes through it |
//! | [`spnego`] | wraps NTLM's messages the way SMB 2 signs in with them |
//! | [`rpc`] | the remote calls through the pipe, each sealed with a sign-in of its own |
//! | [`sessions`] | the calls that list a machine's sessions, and what they answer |
//! | [`asking`] | goes through all of it, from the first message to the list |
//!
//! The sign-in is NTLM, Away's own from its RDP code. The cryptography is not this
//! crate's: a hash and a cipher come from libraries.

pub mod asking;
pub mod rpc;
pub mod sessions;
pub mod smb;
pub mod spnego;

mod error;

pub use asking::{Asking, Step};
pub use error::Error;
