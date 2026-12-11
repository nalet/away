//! Goes through it all, one message at a time: from the first message to a machine to the
//! list of who is signed in to it.
//!
//! 1. SMB 2: the dialect, the sign-in with NTLM, the share of pipes, and the pipe.
//! 2. Through the pipe: the interface bound with a sign-in of its own, sealed.
//! 3. The calls: open the list, read it, close it, and ask about each session that
//!    someone is signed in to.
//! 4. Where there is one, the same through a second pipe, for the processes of the
//!    machine: which programs run in each session. A machine that doesn't list them
//!    still gives its sessions.
//!
//! Whoever uses it sends what [`Asking::begin`] gives, then passes on what arrives and
//! sends what [`Asking::received`] gives, until it gives the sessions.

use away_rdp::ntlm::{self, Account, Fresh, Session};

use crate::rpc::{self, Answer};
use crate::sessions::{self, Listed, Seen};
use crate::smb::{self, Frames, To};
use crate::{spnego, Error};

/// What to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Send these bytes, and pass on what arrives.
    Send(Vec<u8>),
    /// Pass on what arrives: the answer is not all there yet.
    Wait,
    /// The machine said all: these are its sessions that someone is signed in to.
    Done(Vec<Seen>),
}

/// Which pipe the calls go through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    /// The sessions'.
    Sessions,
    /// The processes'.
    Processes,
}

/// Where the asking is.
enum At {
    /// The dialect was asked for.
    Dialect,
    /// The sign-in began.
    SigningIn { first: Vec<u8> },
    /// The proof was sent.
    Proven,
    /// The share of pipes is being opened.
    Share,
    /// The pipe is being opened.
    Pipe,
    /// Bytes went through the pipe and its answer is read.
    Through(Calling),
    /// The proof of the calls' sign-in was written.
    CallsProven,
    /// Done.
    Done,
}

/// The call whose answer the pipe gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Calling {
    Bind,
    Alter,
    Open,
    List,
    Close,
    About(u32),
    OpenServer,
    Processes,
}

/// The numbers the interfaces are bound under: the one that lists the sessions first,
/// and the one that says what a session is once the sign-in is done, since a Windows
/// machine binds that one only then.
const LISTS: u16 = 0;
const SAYS: u16 = 1;

/// Asks one machine which sessions are open on it.
pub struct Asking {
    host: String,
    account: Account,
    fresh: [Fresh; 3],
    frames: Frames,
    at: At,
    of: Of,
    /// Why the processes are not known, where they are not.
    unlisted: Option<Error>,
    to: To,
    clock: u64,
    /// The key of the SMB sign-in, which signs every message once it is known.
    key: Option<[u8; 16]>,
    file: [u8; 16],
    /// The NTLM messages of the calls' sign-in so far.
    calls_first: Vec<u8>,
    seals: Option<Session>,
    association: u32,
    call: u32,
    /// Bytes from the pipe that are not yet a whole part.
    pipe: Vec<u8>,
    /// The parts of the answer so far.
    stub: Vec<u8>,
    handle: [u8; 20],
    listed: Vec<Listed>,
    seen: Vec<Seen>,
}

impl Asking {
    /// Begins: gives what to send first. `host` is the machine's name, as its share is
    /// named. `fresh` is new for each of the three sign-ins: SMB's, and the calls' through
    /// each pipe. `client` names this client to the machine: random bytes, new each time.
    pub fn begin(host: &str, account: Account, fresh: [Fresh; 3], client: [u8; 16]) -> (Asking, Vec<u8>) {
        let mut asking = Asking {
            host: host.to_string(),
            account,
            fresh,
            frames: Frames::new(),
            at: At::Dialect,
            of: Of::Sessions,
            unlisted: None,
            to: To { dialect: 0, message: 0, tree: 0, session: 0 },
            clock: 0,
            key: None,
            file: [0; 16],
            calls_first: Vec::new(),
            seals: None,
            association: 0,
            call: 0,
            pipe: Vec::new(),
            stub: Vec::new(),
            handle: [0; 20],
            listed: Vec::new(),
            seen: Vec::new(),
        };
        let first = asking.request(smb::NEGOTIATE, &smb::negotiate(&client));
        (asking, first)
    }

    /// A request with the next number, signed where the sign-in has a key, as it travels.
    fn request(&mut self, command: u16, body: &[u8]) -> Vec<u8> {
        let mut message = smb::request(command, self.to, body);
        if let Some(key) = &self.key {
            smb::sign(&mut message, key);
        }
        self.to.message += 1;
        smb::framed(&message)
    }

    /// Why the sessions came without what runs in them, where they did.
    pub fn unlisted(&self) -> Option<&Error> {
        self.unlisted.as_ref()
    }

    /// Bytes that arrived: gives what to do next.
    pub fn received(&mut self, bytes: &[u8]) -> Result<Step, Error> {
        self.frames.push(bytes);
        let mut send = Vec::new();
        while let Some(message) = self.frames.take()? {
            let answered = match self.answered(&message) {
                // the sessions are known by then: they are given without their programs
                Err(error) if self.of == Of::Processes => {
                    self.unlisted = Some(error);
                    self.at = At::Done;
                    Ok(Step::Done(std::mem::take(&mut self.seen)))
                }
                answered => answered,
            };
            match answered? {
                Step::Send(bytes) => send.extend_from_slice(&bytes),
                Step::Wait => {}
                Step::Done(seen) => return Ok(Step::Done(seen)),
            }
        }
        Ok(if send.is_empty() { Step::Wait } else { Step::Send(send) })
    }

    fn answered(&mut self, message: &[u8]) -> Result<Step, Error> {
        let head = smb::read_head(message)?;
        if !head.is_answer() {
            return Err(Error::NotSmb("the machine sent a request"));
        }
        if head.is_interim() {
            return Ok(Step::Wait);
        }
        if head.message + 1 != self.to.message {
            return Err(Error::NotSmb("an answer is to a message that was not sent last"));
        }
        let went_well = matches!(head.status, smb::SUCCESS | smb::BUFFER_OVERFLOW | smb::MORE_PROCESSING);
        if let Some(key) = &self.key {
            // once signed in, what is read is only what the machine signed; a failure needs no signature to be believed
            let proven = matches!(self.at, At::Proven);
            if (head.is_signed() && !smb::signed_with(message, key)) || (went_well && !head.is_signed() && !proven) {
                return Err(Error::NotSigned);
            }
        }
        match std::mem::replace(&mut self.at, At::Done) {
            At::Dialect => {
                let negotiated = smb::read_negotiated(refused(message, head.status, "say which dialect it speaks")?)?;
                self.to.dialect = negotiated.dialect;
                self.clock = negotiated.clock;
                let first = ntlm::negotiate();
                let token = spnego::first(&first);
                self.at = At::SigningIn { first };
                Ok(Step::Send(self.request(smb::SESSION_SETUP, &smb::session_setup(&token))))
            }
            At::SigningIn { first } => {
                if head.status != smb::MORE_PROCESSING {
                    refused(message, head.status, "begin the sign-in")?;
                    return Err(Error::NotSmb("the machine took the sign-in without a proof"));
                }
                self.to.session = head.session;
                let (_, token) = smb::read_session_setup(message)?;
                let second =
                    spnego::read(token)?.token.ok_or(Error::NotSmb("the machine's answer in the sign-in carries no challenge"))?.to_vec();
                let challenge = ntlm::read_challenge(&second)?;
                let serves = format!("cifs/{}", self.host);
                let (third, mut signs) =
                    ntlm::authenticate(&first, &second, &challenge, &self.account, &serves, &self.fresh[0], self.clock);
                let check = signs.signature(&spnego::offered());
                let token = spnego::last(&third, &check);
                let sent = self.request(smb::SESSION_SETUP, &smb::session_setup(&token));
                self.key = Some(signs.key());
                self.at = At::Proven;
                Ok(Step::Send(sent))
            }
            At::Proven => {
                let (flags, _) = smb::read_session_setup(refused(message, head.status, "sign the account in")?)?;
                if flags & (smb::AS_A_GUEST | smb::AS_NOBODY) != 0 {
                    return Err(Error::Guest);
                }
                self.at = At::Share;
                let path = format!("\\\\{}\\IPC$", self.host);
                Ok(Step::Send(self.request(smb::TREE_CONNECT, &smb::tree_connect(&path))))
            }
            At::Share => {
                if smb::read_tree_connected(refused(message, head.status, "open its share of pipes")?)? != smb::PIPES {
                    return Err(Error::NotSmb("its share of pipes is not one"));
                }
                self.to.tree = head.tree;
                self.at = At::Pipe;
                Ok(Step::Send(self.request(smb::CREATE, &smb::create(sessions::PIPE))))
            }
            At::Pipe => {
                let (interface, pipe) = match self.of {
                    Of::Sessions => (sessions::ENUMERATION, "open the pipe of its sessions"),
                    Of::Processes => (sessions::LEGACY, "open the pipe of its processes"),
                };
                self.file = smb::read_created(refused(message, head.status, pipe)?)?;
                self.calls_first = ntlm::negotiate();
                self.call += 1;
                let bind = rpc::bind(self.call, interface, &self.calls_first);
                self.at = At::Through(Calling::Bind);
                Ok(Step::Send(self.through(&bind)))
            }
            At::Through(calling) => {
                let more = head.status == smb::BUFFER_OVERFLOW;
                let data = match head.command {
                    smb::IOCTL => smb::read_transceived(refused(message, head.status, "pass a call through the pipe")?)?,
                    _ => smb::read_read(refused(message, head.status, "read the pipe")?)?,
                };
                self.pipe.extend_from_slice(data);
                self.at = At::Through(calling);
                if more {
                    return Ok(Step::Send(self.read_more()));
                }
                self.off_the_pipe(calling)
            }
            At::CallsProven => {
                refused(message, head.status, "take the proof of the calls' sign-in")?;
                Ok(Step::Send(self.calling(match self.of {
                    Of::Sessions => Calling::Open,
                    Of::Processes => Calling::OpenServer,
                })))
            }
            At::Done => Err(Error::NotSmb("the machine sent more after all was said")),
        }
    }

    /// Passes a call through the pipe, and asks for the pipe's answer.
    fn through(&mut self, part: &[u8]) -> Vec<u8> {
        let body = smb::transceive(&self.file, part, u32::from(rpc::MOST));
        self.request(smb::IOCTL, &body)
    }

    /// Reads the rest of what the pipe has.
    fn read_more(&mut self) -> Vec<u8> {
        let body = smb::read(&self.file, u32::from(rpc::MOST));
        self.request(smb::READ, &body)
    }

    /// A call, sealed, through the pipe.
    fn calling(&mut self, calling: Calling) -> Vec<u8> {
        let (interface, operation, stub) = match calling {
            Calling::Bind | Calling::Alter => unreachable!("a binding is no call"),
            Calling::Open => (LISTS, sessions::OPEN_ENUM, Vec::new()),
            Calling::List => (LISTS, sessions::GET_ENUM_RESULT, sessions::listing(&self.handle)),
            Calling::Close => (LISTS, sessions::CLOSE_ENUM, sessions::closing(&self.handle)),
            Calling::About(id) => (SAYS, sessions::GET_SESSION_INFORMATION_EX, sessions::asking_about(id)),
            Calling::OpenServer => (0, sessions::OPEN_SERVER, Vec::new()),
            Calling::Processes => (0, sessions::GET_ALL_PROCESSES, sessions::all_processes(&self.handle)),
        };
        self.call += 1;
        let seals = self.seals.as_mut().expect("calls are made once their sign-in is done");
        let part = rpc::call(self.call, interface, operation, &stub, seals);
        self.at = At::Through(calling);
        self.through(&part)
    }

    /// Reads the whole parts the pipe gave, and goes on once the answer is all there.
    fn off_the_pipe(&mut self, calling: Calling) -> Result<Step, Error> {
        loop {
            let Some(length) = rpc::whole(&self.pipe).filter(|length| *length <= self.pipe.len()) else {
                return Ok(Step::Send(self.read_more()));
            };
            let mut part: Vec<u8> = self.pipe.drain(..length).collect();
            match calling {
                Calling::Bind => return self.bound(&part),
                Calling::Alter => {
                    if rpc::read_bound(&part, self.call)?.taken != [true] {
                        return Err(Error::NotRpc("the machine doesn't serve the call that says what a session is"));
                    }
                    return Ok(self.next_session());
                }
                _ => {}
            }
            let seals = self.seals.as_mut().expect("calls are made once their sign-in is done");
            match rpc::read_answer(&mut part, self.call, seals)? {
                Answer::Part { stub, last } => {
                    self.stub.extend_from_slice(&stub);
                    if last {
                        let stub = std::mem::take(&mut self.stub);
                        return self.answer(calling, Ok(stub));
                    }
                }
                Answer::Fault(code) => {
                    self.stub.clear();
                    return self.answer(calling, Err(code));
                }
            }
        }
    }

    /// The machine bound the interface: the calls' sign-in is proven.
    fn bound(&mut self, part: &[u8]) -> Result<Step, Error> {
        let bound = rpc::read_bound(part, self.call)?;
        if bound.taken != [true] {
            return Err(Error::NotRpc(match self.of {
                Of::Sessions => "the machine doesn't serve the calls that list its sessions",
                Of::Processes => "the machine doesn't serve the call that lists its processes",
            }));
        }
        if bound.challenge.is_empty() {
            return Err(Error::NotRpc("the machine sent no challenge"));
        }
        self.association = bound.association;
        let challenge = ntlm::read_challenge(&bound.challenge)?;
        let serves = format!("host/{}", self.host);
        let fresh = match self.of {
            Of::Sessions => &self.fresh[1],
            Of::Processes => &self.fresh[2],
        };
        let (third, seals) = ntlm::authenticate(&self.calls_first, &bound.challenge, &challenge, &self.account, &serves, fresh, self.clock);
        self.seals = Some(seals);
        let auth3 = rpc::auth3(self.call, &third);
        self.at = At::CallsProven;
        Ok(Step::Send(self.request(smb::WRITE, &smb::write(&self.file, &auth3))))
    }

    /// A call's whole answer, or its failure: the next call, or the end.
    fn answer(&mut self, calling: Calling, answer: Result<Vec<u8>, u32>) -> Result<Step, Error> {
        let failed = |call: &'static str| move |code: u32| Error::Failed { call, code };
        match calling {
            Calling::Bind | Calling::Alter => unreachable!("a binding has no answer of this kind"),
            Calling::Open => {
                self.handle = sessions::read_opened(&answer.map_err(failed("open the list of its sessions"))?)?;
                Ok(Step::Send(self.calling(Calling::List)))
            }
            Calling::List => {
                self.listed = sessions::read_listed(&answer.map_err(failed("list its sessions"))?)?;
                // the machine's own services and its listeners are nobody's
                self.listed.retain(|listed| listed.id != 0 && listed.state.has_someone());
                self.listed.reverse();
                Ok(Step::Send(self.calling(Calling::Close)))
            }
            Calling::Close => {
                answer.map_err(failed("close the list of its sessions"))?;
                if self.listed.is_empty() {
                    return Ok(self.next_session());
                }
                self.call += 1;
                let alter = rpc::alter(self.call, self.association, SAYS, sessions::SESSION);
                self.at = At::Through(Calling::Alter);
                Ok(Step::Send(self.through(&alter)))
            }
            Calling::About(id) => {
                // a session that ended since it was listed has nothing to say
                if let Ok(stub) = answer {
                    let seen = sessions::read_seen(id, &stub)?;
                    if seen.state.has_someone() && !seen.user.is_empty() {
                        self.seen.push(seen);
                    }
                }
                Ok(self.next_session())
            }
            Calling::OpenServer => {
                self.handle = sessions::read_server_opened(&answer.map_err(failed("open itself for the list of its processes"))?)?;
                Ok(Step::Send(self.calling(Calling::Processes)))
            }
            Calling::Processes => {
                let processes = sessions::read_processes(&answer.map_err(failed("list its processes"))?)?;
                for seen in &mut self.seen {
                    for process in processes.iter().filter(|process| process.session == seen.id) {
                        if !process.file.is_empty() && !seen.running.contains(&process.file) {
                            seen.running.push(process.file.clone());
                        }
                    }
                }
                self.at = At::Done;
                Ok(Step::Done(std::mem::take(&mut self.seen)))
            }
        }
    }

    fn next_session(&mut self) -> Step {
        if let Some(listed) = self.listed.pop() {
            return Step::Send(self.calling(Calling::About(listed.id)));
        }
        if self.seen.is_empty() {
            self.at = At::Done;
            return Step::Done(Vec::new());
        }
        // the processes, through a pipe of their own with a sign-in of its own
        self.of = Of::Processes;
        self.seals = None;
        self.call = 0;
        self.pipe.clear();
        self.at = At::Pipe;
        Step::Send(self.request(smb::CREATE, &smb::create(sessions::LEGACY_PIPE)))
    }
}

/// The message, where the machine's status says it went well; the refusal otherwise.
fn refused<'a>(message: &'a [u8], status: u32, step: &'static str) -> Result<&'a [u8], Error> {
    match status {
        smb::SUCCESS | smb::BUFFER_OVERFLOW => Ok(message),
        status => Err(Error::Refused { step, status }),
    }
}

#[cfg(test)]
mod tests {
    use away_rdp::der::{self, of_its_own, OBJECT_NAME, OCTET_STRING, SEQUENCE};
    use away_rdp::ntlm::{challenge_for_tests, check_for_tests};
    use away_secret::Secret;

    use super::*;
    use crate::rpc::tests::{answered, bound, failed};
    use crate::sessions::tests::{list, processes, session};
    use crate::sessions::State;

    const WHEN: u64 = 134_079_408_000_000_000;
    const HOUR: u64 = 36_000_000_000;

    /// A Windows machine with two people signed in, as far as the asking needs one.
    struct Machine {
        account: Account,
        key: Option<[u8; 16]>,
        ntlm: Vec<Vec<u8>>,
        seals: Option<Session>,
        /// What the pipe holds for the client's next read.
        held: Vec<u8>,
        pipe: u8,
        /// Whether a read is answered later, the way a machine does while it is at it.
        later: bool,
        refuses_processes: bool,
    }

    impl Machine {
        fn new() -> Machine {
            Machine {
                account: Account::named("CORP\\svc-away", Secret::new("its password")),
                key: None,
                ntlm: Vec::new(),
                seals: None,
                held: Vec::new(),
                pipe: 0,
                later: true,
                refuses_processes: false,
            }
        }

        fn answer(&self, asked: &[u8], status: u32, body: &[u8]) -> Vec<u8> {
            let head = smb::read_head(asked).unwrap();
            let mut message = smb::request(head.command, To { dialect: 0x0210, message: head.message, tree: 5, session: 0x41 }, body);
            message[8..12].copy_from_slice(&status.to_le_bytes());
            message[16] |= 1;
            if let Some(key) = &self.key {
                smb::sign(&mut message, key);
            }
            smb::framed(&message)
        }

        /// What the machine answers to one of the client's messages.
        fn answers(&mut self, asked: &[u8]) -> Vec<u8> {
            let head = smb::read_head(asked).unwrap();
            if let Some(key) = &self.key {
                assert!(smb::signed_with(asked, key), "every message after the sign-in is signed");
            }
            let body = &asked[smb::HEAD..];
            match head.command {
                smb::NEGOTIATE => {
                    let mut said = vec![0u8; 64];
                    said[..2].copy_from_slice(&65u16.to_le_bytes());
                    said[4..6].copy_from_slice(&0x0210u16.to_le_bytes());
                    said[40..48].copy_from_slice(&WHEN.to_le_bytes());
                    self.answer(asked, smb::SUCCESS, &said)
                }
                smb::SESSION_SETUP if self.ntlm.is_empty() => {
                    let token = &body[24..];
                    let at = token.windows(8).position(|part| part == b"NTLMSSP\0").unwrap();
                    self.ntlm = vec![token[at..].to_vec(), challenge_for_tests("FIN-APP-02", "CORP", "corp.example.com", 26_100)];
                    let ntlm_name = [0x2b, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x02, 0x0a];
                    let answer = der::write(
                        of_its_own(1),
                        &der::write(
                            SEQUENCE,
                            &[
                                der::write(of_its_own(0), &der::write(0x0a, &[1])),
                                der::write(of_its_own(1), &der::write(OBJECT_NAME, &ntlm_name)),
                                der::write(of_its_own(2), &der::write(OCTET_STRING, &self.ntlm[1])),
                            ]
                            .concat(),
                        ),
                    );
                    self.answer(asked, smb::MORE_PROCESSING, &setup_answer(&answer))
                }
                smb::SESSION_SETUP => {
                    let said = spnego::read(&body[24..]).unwrap();
                    let Some(key) = check_for_tests(&self.ntlm[0], &self.ntlm[1], said.token.unwrap(), &self.account).unwrap() else {
                        return self.answer(asked, 0xc000_006d, &[9, 0, 0, 0, 0, 0, 0, 0, 0]);
                    };
                    // the check over what was offered is the client's, made with the key
                    let mut offered = spnego::offered();
                    Session::as_the_machine(&key).open_within(&mut offered, 0..0, said.check.unwrap()).unwrap();
                    self.key = Some(key);
                    self.answer(asked, smb::SUCCESS, &setup_answer(&[]))
                }
                smb::TREE_CONNECT => {
                    let path: Vec<u16> = body[8..].as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
                    assert_eq!(String::from_utf16_lossy(&path), "\\\\fin-app-02.corp.example.com\\IPC$");
                    self.answer(asked, smb::SUCCESS, &[16, 0, smb::PIPES, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
                }
                smb::CREATE => {
                    let name: Vec<u16> = body[56..].as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
                    self.pipe = match String::from_utf16_lossy(&name).as_str() {
                        sessions::PIPE => 1,
                        sessions::LEGACY_PIPE => 2,
                        other => panic!("no pipe {other}"),
                    };
                    self.ntlm.truncate(2);
                    let mut said = vec![0u8; 88];
                    said[..2].copy_from_slice(&89u16.to_le_bytes());
                    said[64..80].copy_from_slice(&[self.pipe; 16]);
                    self.answer(asked, smb::SUCCESS, &said)
                }
                smb::WRITE => {
                    // the proof of the calls' sign-in
                    let part = &body[48..];
                    assert_eq!(part[2], rpc::AUTH3);
                    let third = &part[part.len() - usize::from(u16::from_le_bytes([part[10], part[11]]))..];
                    let key = check_for_tests(&self.ntlm[2], &self.ntlm[3], third, &self.account).unwrap().unwrap();
                    self.seals = Some(Session::as_the_machine(&key));
                    self.answer(asked, smb::SUCCESS, &[17, 0, 0, 0, part.len() as u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
                }
                smb::IOCTL => {
                    let part = body[56..].to_vec();
                    let out = self.through(part);
                    // what is longer than one part waits for the client's read
                    let first = rpc::whole(&out).unwrap();
                    self.held = out[first..].to_vec();
                    self.answer(asked, smb::SUCCESS, &pipe_answer(&out[..first], 48))
                }
                smb::READ if self.later => {
                    self.later = false;
                    let mut interim =
                        smb::request(smb::READ, To { dialect: 0x0210, message: head.message, tree: 5, session: 0x41 }, &[9, 0]);
                    interim[8..12].copy_from_slice(&smb::PENDING.to_le_bytes());
                    interim[16] |= 3;
                    [smb::framed(&interim), self.answers(asked)].concat()
                }
                smb::READ => {
                    // the read takes half of what is held, and says there is more
                    let half = self.held.len().div_ceil(2);
                    let taken: Vec<u8> = self.held.drain(..half).collect();
                    let status = if self.held.is_empty() { smb::SUCCESS } else { smb::BUFFER_OVERFLOW };
                    self.answer(asked, status, &pipe_answer(&taken, 16))
                }
                other => panic!("no command {other}"),
            }
        }

        /// What comes back through the pipe for a part the client passed.
        fn through(&mut self, mut part: Vec<u8>) -> Vec<u8> {
            let call = u32::from_le_bytes(part[12..16].try_into().unwrap());
            match part[2] {
                rpc::BIND => {
                    let auth = usize::from(u16::from_le_bytes([part[10], part[11]]));
                    self.ntlm.push(part[part.len() - auth..].to_vec());
                    self.ntlm.push(challenge_for_tests("FIN-APP-02", "CORP", "corp.example.com", 26_100));
                    let mut bound = bound(&[0], &self.ntlm[3]);
                    bound[12..16].copy_from_slice(&call.to_le_bytes());
                    bound
                }
                rpc::ALTER_CONTEXT => {
                    let mut added = bound(&[0], &[]);
                    added[12..16].copy_from_slice(&call.to_le_bytes());
                    added
                }
                rpc::REQUEST => {
                    let length = part.len();
                    let pad = usize::from(part[length - 22]);
                    let (message, signature) = part.split_at_mut(length - 16);
                    let seals = self.seals.as_mut().unwrap();
                    seals.open_within(message, 24..length - 24, signature).unwrap();
                    let stub = part[24..length - 24 - pad].to_vec();
                    let (interface, operation) = (part[20], part[22]);
                    let answer = match (self.pipe, interface, operation) {
                        (1, 0, 0) => [vec![9; 20], vec![0; 4]].concat(),
                        (1, 0, 5) => {
                            assert_eq!(stub, sessions::listing(&[9; 20]));
                            list(&[
                                (0, 4, "Services"),
                                (1, 1, "Console"),
                                (2, 4, ""),
                                (3, 0, "RDP-Tcp#7"),
                                (4, 4, ""),
                                (65536, 6, "RDP-Tcp"),
                            ])
                        }
                        (1, 0, 1) => [vec![0; 20], vec![0; 4]].concat(),
                        (1, 1, 17) => match stub[0] {
                            2 => session(4, "CORP", "alex.urban", WHEN, WHEN + HOUR),
                            3 => session(0, "CORP", "sam.lee", WHEN + HOUR, WHEN + HOUR),
                            // one that ended since it was listed
                            _ => return failed(call, 0x1c00_000e),
                        },
                        (2, 0, 0) => [vec![0; 4], vec![7; 20], vec![1]].concat(),
                        (2, 0, 43) if self.refuses_processes => [vec![5, 0, 0, 0], vec![0; 8], vec![0]].concat(),
                        (2, 0, 43) => processes(&[
                            (0, 4, "System"),
                            (2, 2060, "rdpinit.exe"),
                            (2, 2070, "rdpshell.exe"),
                            (2, 4100, "ledger.exe"),
                            (2, 4110, "ledger.exe"),
                            (3, 5000, "explorer.exe"),
                            (3, 5010, "reports.exe"),
                        ]),
                        other => panic!("no call {other:?}"),
                    };
                    // a long answer comes in two parts
                    let seals = self.seals.as_mut().unwrap();
                    match answer.len() > 200 {
                        true => [answered(seals, call, &answer[..100], false), answered(seals, call, &answer[100..], true)].concat(),
                        false => answered(seals, call, &answer, true),
                    }
                }
                other => panic!("no part {other}"),
            }
        }
    }

    fn setup_answer(token: &[u8]) -> Vec<u8> {
        let mut body = vec![9, 0, 0, 0];
        body.extend_from_slice(&((smb::HEAD + 8) as u16).to_le_bytes());
        body.extend_from_slice(&(token.len() as u16).to_le_bytes());
        body.extend_from_slice(token);
        body
    }

    /// The machine's answer that carries bytes from the pipe, which begin `at` bytes into it.
    fn pipe_answer(data: &[u8], at: usize) -> Vec<u8> {
        let mut body = vec![0u8; at];
        let offset = (smb::HEAD + at) as u32;
        if at == 48 {
            body[..2].copy_from_slice(&49u16.to_le_bytes());
            body[32..36].copy_from_slice(&offset.to_le_bytes());
            body[36..40].copy_from_slice(&(data.len() as u32).to_le_bytes());
        } else {
            body[..2].copy_from_slice(&17u16.to_le_bytes());
            body[2] = offset as u8;
            body[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
        }
        body.extend_from_slice(data);
        body
    }

    fn fresh(number: u8) -> Fresh {
        Fresh { challenge: [number; 8], key: [number; 16] }
    }

    /// Asks the machine, a few bytes at a time, until it says all.
    fn ask(machine: &mut Machine, password: &str) -> (Result<Vec<Seen>, Error>, Asking) {
        let account = Account::named("CORP\\svc-away", Secret::new(password));
        let (mut asking, mut sent) = Asking::begin("fin-app-02.corp.example.com", account, [fresh(1), fresh(2), fresh(3)], [0xaa; 16]);
        let mut frames = Frames::new();
        loop {
            frames.push(&sent);
            let mut answers = Vec::new();
            while let Some(message) = frames.take().unwrap() {
                answers.extend_from_slice(&machine.answers(&message));
            }
            sent = Vec::new();
            for bytes in answers.chunks(7) {
                match asking.received(bytes) {
                    Ok(Step::Send(more)) => sent.extend_from_slice(&more),
                    Ok(Step::Wait) => {}
                    Ok(Step::Done(seen)) => return (Ok(seen), asking),
                    Err(error) => return (Err(error), asking),
                }
            }
            assert!(!sent.is_empty(), "the asking waits for nothing");
        }
    }

    #[test]
    fn a_machine_says_who_is_signed_in_and_what_runs_in_their_sessions() {
        let (seen, asking) = ask(&mut Machine::new(), "its password");
        let seen = seen.unwrap();
        assert_eq!(asking.unlisted(), None);
        assert_eq!(seen.len(), 2);
        assert_eq!((seen[0].id, seen[0].state, seen[0].user.as_str()), (2, State::Disconnected, "alex.urban"));
        assert_eq!(seen[0].disconnected, Some(WHEN + HOUR));
        assert_eq!(seen[0].running, ["rdpinit.exe", "rdpshell.exe", "ledger.exe"]);
        assert!(seen[0].holds_programs());
        assert_eq!((seen[1].id, seen[1].state, seen[1].user.as_str()), (3, State::Active, "sam.lee"));
        assert_eq!(seen[1].running, ["explorer.exe", "reports.exe"]);
        assert!(!seen[1].holds_programs());
    }

    #[test]
    fn a_machine_that_doesnt_list_its_processes_still_gives_its_sessions() {
        let mut machine = Machine::new();
        machine.refuses_processes = true;
        let (seen, asking) = ask(&mut machine, "its password");
        assert_eq!(seen.unwrap().iter().map(|seen| seen.running.len()).collect::<Vec<_>>(), [0, 0]);
        assert_eq!(asking.unlisted(), Some(&Error::Failed { call: "list its processes", code: 5 }));
    }

    #[test]
    fn a_wrong_password_is_said_as_the_machine_says_it() {
        let (seen, _) = ask(&mut Machine::new(), "not its password");
        assert_eq!(seen, Err(Error::Refused { step: "sign the account in", status: 0xc000_006d }));
    }

    #[test]
    fn an_answer_the_machine_didnt_sign_is_refused() {
        let (mut asking, _) = Asking::begin(
            "fin-app-02.corp.example.com",
            Account::named("CORP\\svc-away", Secret::new("x")),
            [fresh(1), fresh(2), fresh(3)],
            [0; 16],
        );
        asking.key = Some([4; 16]);
        asking.at = At::Share;
        let mut message = smb::request(smb::TREE_CONNECT, To { dialect: 0x0210, message: 0, tree: 5, session: 0x41 }, &[16, 0, 2, 0]);
        message[16] |= 1;
        smb::sign(&mut message, &[5; 16]);
        assert_eq!(asking.received(&smb::framed(&message)), Err(Error::NotSigned));
    }
}
