//! The calls that list a Windows machine's sessions (MS-TSTS), the ones its own tools
//! make, and what they answer.
//!
//! The list says each session's number, its state and the name of the connection it is
//! on. Asked about one session, the machine says who is signed in to it and when they
//! signed in, connected, left and last did something.

use crate::rpc::{uuid, Interface};
use crate::Error;

/// The interface that lists the sessions.
pub const ENUMERATION: Interface =
    Interface { id: uuid(0x8814_3fd0, 0xc28d, 0x4b2b, [0x8f, 0xef, 0x8d, 0x88, 0x2f, 0x6a, 0x93, 0x90]), version: 1 };
/// The interface that says what a session is.
pub const SESSION: Interface =
    Interface { id: uuid(0x4848_09d6, 0x4239, 0x471b, [0xb5, 0xbc, 0x61, 0xdf, 0x8c, 0x23, 0xac, 0x48]), version: 1 };
/// The pipe both are served on.
pub const PIPE: &str = "LSM_API_service";

/// Opens a list of the sessions.
pub const OPEN_ENUM: u16 = 0;
/// Closes it.
pub const CLOSE_ENUM: u16 = 1;
/// Gives what it lists.
pub const GET_ENUM_RESULT: u16 = 5;
/// Says what one session is.
pub const GET_SESSION_INFORMATION_EX: u16 = 17;

/// The interface that lists a machine's processes, each with the session it runs in.
pub const LEGACY: Interface =
    Interface { id: uuid(0x5ca4_a760, 0xebb1, 0x11cf, [0x86, 0x11, 0x00, 0xa0, 0x24, 0x54, 0x20, 0xed]), version: 1 };
/// The pipe it is served on.
pub const LEGACY_PIPE: &str = "Ctx_WinStation_API_service";
/// Opens the machine, for what follows.
pub const OPEN_SERVER: u16 = 0;
/// Lists its processes.
pub const GET_ALL_PROCESSES: u16 = 43;

/// The way of answering both calls ask for: the first, which is all of what they say.
const LEVEL: u32 = 1;
/// The most processes asked for.
const MOST_PROCESSES: u32 = 0x8000;

/// A session's state, as Windows names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Someone is signed in and connected.
    Active,
    /// A client is connected, and nobody is signed in yet.
    Connected,
    /// A client is on its way in.
    ConnectQuery,
    /// Someone is signed in and connected, and someone else watches.
    Shadow,
    /// Someone is signed in, and no client is connected: what they opened goes on running.
    Disconnected,
    /// It waits for a client.
    Idle,
    /// It listens for connections, and is no session of anyone's.
    Listen,
    /// It is being ended.
    Reset,
    /// It failed.
    Down,
    /// It is being made.
    Init,
    /// A state this code doesn't know.
    Other(u32),
}

impl State {
    fn from(number: u32) -> State {
        match number {
            0 => State::Active,
            1 => State::Connected,
            2 => State::ConnectQuery,
            3 => State::Shadow,
            4 => State::Disconnected,
            5 => State::Idle,
            6 => State::Listen,
            7 => State::Reset,
            8 => State::Down,
            9 => State::Init,
            other => State::Other(other),
        }
    }

    /// Whether someone is signed in to a session in this state.
    pub fn has_someone(self) -> bool {
        matches!(self, State::Active | State::Shadow | State::Disconnected)
    }
}

/// A session as the list names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its number on the machine.
    pub id: u32,
    /// Its state.
    pub state: State,
    /// The name of the connection it is on, such as `RDP-Tcp#7`; empty when it has none.
    pub station: String,
}

/// A session as the machine says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// Its number on the machine.
    pub id: u32,
    /// Its state.
    pub state: State,
    /// The name of the connection it is on, such as `RDP-Tcp#7`; empty when it has none.
    pub station: String,
    /// The domain of the account signed in to it.
    pub domain: String,
    /// The account's name.
    pub user: String,
    /// Whether its desktop is locked, where the machine says.
    pub locked: Option<bool>,
    /// When the account signed in. Each time is in units of a ten-millionth of a second
    /// since 1601, as Windows counts.
    pub signed_in: Option<u64>,
    /// When a client last connected to it.
    pub connected: Option<u64>,
    /// When the last client left it.
    pub disconnected: Option<u64>,
    /// When someone last did something in it.
    pub last_input: Option<u64>,
    /// What runs in it: each program's file once, such as `ledger.exe`, in the order the
    /// machine lists them.
    pub running: Vec<String>,
}

impl Seen {
    /// Whether it holds programs in windows of their own rather than a desktop: Windows
    /// runs its shell for such programs in it.
    pub fn holds_programs(&self) -> bool {
        self.running.iter().any(|file| file.eq_ignore_ascii_case("rdpshell.exe") || file.eq_ignore_ascii_case("rdpinit.exe"))
    }
}

/// A process, as the machine lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    /// The session it runs in.
    pub session: u32,
    /// Its number.
    pub id: u32,
    /// Its file, such as `ledger.exe`.
    pub file: String,
}

/// A time as Windows counts it, in seconds since 1970.
pub fn unix_seconds(windows: u64) -> Option<u64> {
    (windows / 10_000_000).checked_sub(11_644_473_600)
}

fn u32_at(stub: &[u8], at: usize) -> Option<u32> {
    stub.get(at..at + 4).and_then(|four| four.try_into().ok()).map(u32::from_le_bytes)
}

fn u64_at(stub: &[u8], at: usize) -> Option<u64> {
    stub.get(at..at + 8).and_then(|eight| eight.try_into().ok()).map(u64::from_le_bytes)
}

/// A text of a fixed number of UTF-16 characters, up to its first zero.
fn text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).take_while(|unit| *unit != 0).collect();
    String::from_utf16_lossy(&units)
}

/// The code a call ends its answer with: zero where it went well.
fn ended(stub: &[u8], call: &'static str) -> Result<(), Error> {
    match u32_at(stub, stub.len().checked_sub(4).ok_or(Error::NotRpc("an answer is too short"))?) {
        Some(0) => Ok(()),
        Some(code) => Err(Error::Failed { call, code }),
        None => Err(Error::NotRpc("an answer is too short")),
    }
}

/// Reads the answer to opening the list: the list's handle.
pub fn read_opened(stub: &[u8]) -> Result<[u8; 20], Error> {
    ended(stub, "open the list of its sessions")?;
    stub.get(..20).and_then(|handle| handle.try_into().ok()).ok_or(Error::NotRpc("the list's handle is too short"))
}

/// Asks what the list holds.
pub fn listing(handle: &[u8; 20]) -> Vec<u8> {
    [&handle[..], &LEVEL.to_le_bytes()].concat()
}

/// How long each session in the list is.
const LISTED: usize = 84;

/// Reads what the list holds.
pub fn read_listed(stub: &[u8]) -> Result<Vec<Listed>, Error> {
    const WRONG: Error = Error::NotRpc("the list of sessions is not built as one");
    ended(stub, "list its sessions")?;
    if u32_at(stub, 0).ok_or(WRONG)? == 0 {
        return Ok(Vec::new());
    }
    let count = u32_at(stub, 4).ok_or(WRONG)? as usize;
    let listed = stub.get(8..count.checked_mul(LISTED).and_then(|length| length.checked_add(8)).ok_or(WRONG)?).ok_or(WRONG)?;
    listed
        .as_chunks::<LISTED>()
        .0
        .iter()
        .map(|one| {
            if u32_at(one, 0) != Some(LEVEL) {
                return Err(WRONG);
            }
            Ok(Listed { id: u32_at(one, 8).ok_or(WRONG)?, state: State::from(u32_at(one, 12).ok_or(WRONG)?), station: text(&one[16..82]) })
        })
        .collect()
}

/// Closes the list.
pub fn closing(handle: &[u8; 20]) -> Vec<u8> {
    handle.to_vec()
}

/// Asks what a session is.
pub fn asking_about(id: u32) -> Vec<u8> {
    [id.to_le_bytes(), LEVEL.to_le_bytes()].concat()
}

/// Reads what the machine says a session is.
pub fn read_seen(id: u32, stub: &[u8]) -> Result<Seen, Error> {
    const WRONG: Error = Error::NotRpc("what the machine says of a session is not built as it");
    ended(stub, "say what a session is")?;
    if stub.len() < 204 || u32_at(stub, 4) != Some(LEVEL) {
        return Err(WRONG);
    }
    let time = |at: usize| u64_at(stub, at).filter(|time| *time != 0);
    Ok(Seen {
        id,
        state: State::from(u32_at(stub, 8).ok_or(WRONG)?),
        locked: match u32_at(stub, 12).ok_or(WRONG)? {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        },
        station: text(&stub[16..82]),
        domain: text(&stub[82..118]),
        user: text(&stub[118..160]),
        connected: time(160),
        disconnected: time(168),
        signed_in: time(176),
        last_input: time(184),
        running: Vec::new(),
    })
}

/// Reads the answer to opening the machine: its handle.
pub fn read_server_opened(stub: &[u8]) -> Result<[u8; 20], Error> {
    match (u32_at(stub, 0), stub.get(4..24), stub.get(24)) {
        (Some(0), Some(handle), Some(yes)) if *yes != 0 => Ok(handle.try_into().map_err(|_| Error::NotRpc("the handle is too short"))?),
        (Some(code), Some(_), Some(_)) => Err(Error::Failed { call: "open itself for the list of its processes", code }),
        _ => Err(Error::NotRpc("the answer to opening the machine is too short")),
    }
}

/// Asks for the machine's processes.
pub fn all_processes(handle: &[u8; 20]) -> Vec<u8> {
    [&handle[..], &0u32.to_le_bytes(), &MOST_PROCESSES.to_le_bytes()].concat()
}

/// How long a process's own part of the list is, before its file's name.
const PROCESS: usize = 136;

/// Reads the machine's processes.
pub fn read_processes(stub: &[u8]) -> Result<Vec<Process>, Error> {
    const WRONG: Error = Error::NotRpc("the list of processes is not built as one");
    match (u32_at(stub, 0), stub.last()) {
        (Some(0), Some(yes)) if *yes != 0 => {}
        (Some(code), Some(_)) => return Err(Error::Failed { call: "list its processes", code }),
        _ => return Err(WRONG),
    }
    if u32_at(stub, 8).ok_or(WRONG)? == 0 {
        return Ok(Vec::new());
    }
    let count = u32_at(stub, 12).ok_or(WRONG)? as usize;
    let listed = stub.get(16..count.checked_mul(12).and_then(|length| length.checked_add(16)).ok_or(WRONG)?).ok_or(WRONG)?;
    // after the list come what its entries point at, in order: each process, its file's
    // name, and the account it runs as where the machine says
    let mut at = 16 + listed.len();
    let mut processes = Vec::with_capacity(count);
    for entry in listed.as_chunks::<12>().0 {
        let points = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]) != 0;
        if points(0) {
            at = at.next_multiple_of(8);
            let one = stub.get(at..at + PROCESS).ok_or(WRONG)?;
            at += PROCESS;
            let named = u32_at(one, 60).ok_or(WRONG)? != 0;
            let mut file = String::new();
            if named {
                let characters = u32_at(stub, at + 8).ok_or(WRONG)? as usize;
                let name = stub.get(at + 12..at + 12 + 2 * characters).ok_or(WRONG)?;
                file = text(name);
                at += 12 + 2 * characters;
            }
            processes.push(Process { session: u32_at(one, 80).ok_or(WRONG)?, id: u32_at(one, 68).ok_or(WRONG)?, file });
        }
        if points(8) {
            at = at.next_multiple_of(4);
            let length = u32_at(stub, at).ok_or(WRONG)? as usize;
            at += 4 + length;
        }
    }
    Ok(processes)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn wide(text: &str, characters: usize) -> Vec<u8> {
        let mut bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes.resize(2 * characters, 0);
        bytes
    }

    /// The list as a machine answers it.
    pub(crate) fn list(sessions: &[(u32, u32, &str)]) -> Vec<u8> {
        let mut stub = vec![0, 0, 2, 0];
        stub.extend_from_slice(&(sessions.len() as u32).to_le_bytes());
        for (id, state, station) in sessions {
            stub.extend_from_slice(&LEVEL.to_le_bytes());
            stub.extend_from_slice(&LEVEL.to_le_bytes());
            stub.extend_from_slice(&id.to_le_bytes());
            stub.extend_from_slice(&state.to_le_bytes());
            stub.extend_from_slice(&wide(station, 33));
            stub.extend_from_slice(&[0, 0]);
        }
        stub.extend_from_slice(&(sessions.len() as u32).to_le_bytes());
        stub.extend_from_slice(&0u32.to_le_bytes());
        stub
    }

    /// What a machine says of a session: its state, the account, and when it connected
    /// and left.
    pub(crate) fn session(state: u32, domain: &str, user: &str, connected: u64, disconnected: u64) -> Vec<u8> {
        let mut stub = vec![1, 0, 0, 0, 1, 0, 0, 0];
        stub.extend_from_slice(&state.to_le_bytes());
        stub.extend_from_slice(&0u32.to_le_bytes());
        stub.extend_from_slice(&wide("", 33));
        stub.extend_from_slice(&wide(domain, 18));
        stub.extend_from_slice(&wide(user, 21));
        for time in [connected, disconnected, connected - 600_000_000, disconnected] {
            stub.extend_from_slice(&time.to_le_bytes());
        }
        stub.extend_from_slice(&[0; 8]);
        stub.extend_from_slice(&0u32.to_le_bytes());
        stub
    }

    /// The machine's processes as it lists them: each one's session, number and file.
    pub(crate) fn processes(listed: &[(u32, u32, &str)]) -> Vec<u8> {
        let mut stub = vec![0, 0, 0, 0];
        stub.extend_from_slice(&(listed.len() as u32).to_le_bytes());
        stub.extend_from_slice(&0x0002_0000u32.to_le_bytes());
        stub.extend_from_slice(&(listed.len() as u32).to_le_bytes());
        for number in 0..listed.len() as u32 {
            stub.extend_from_slice(&(0x0002_0004 + 8 * number).to_le_bytes());
            stub.extend_from_slice(&[0; 8]);
        }
        for (session, id, file) in listed {
            stub.resize(stub.len().next_multiple_of(8), 0);
            // Windows says the name's length in bytes, and sends as many characters
            let characters = 2 * (file.len() + 1);
            let mut one = vec![0u8; PROCESS];
            one[4..8].copy_from_slice(&1u32.to_le_bytes());
            one[56..58].copy_from_slice(&(characters as u16).to_le_bytes());
            one[58..60].copy_from_slice(&(characters as u16).to_le_bytes());
            one[60..64].copy_from_slice(&0x0002_0008u32.to_le_bytes());
            one[68..72].copy_from_slice(&id.to_le_bytes());
            one[80..84].copy_from_slice(&session.to_le_bytes());
            stub.extend_from_slice(&one);
            for count in [characters, 0, characters] {
                stub.extend_from_slice(&(count as u32).to_le_bytes());
            }
            stub.extend_from_slice(&wide(file, characters));
        }
        stub.push(1);
        stub
    }

    #[test]
    fn the_processes_say_their_session_and_their_file() {
        let stub = processes(&[(2, 5464, "csrss.exe"), (2, 2060, "rdpinit.exe"), (3, 4100, "ledger.exe")]);
        assert_eq!(stub.len() % 2, 1);
        let read = read_processes(&stub).unwrap();
        assert_eq!(read[1], Process { session: 2, id: 2060, file: "rdpinit.exe".to_string() });
        assert_eq!(read.iter().map(|process| process.session).collect::<Vec<_>>(), [2, 2, 3]);
        assert_eq!(read_processes(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]), Ok(Vec::new()));
        assert_eq!(read_processes(&[5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), Err(Error::Failed { call: "list its processes", code: 5 }));
        let mut cut = stub.clone();
        cut.truncate(stub.len() - 40);
        cut.push(1);
        assert!(read_processes(&cut).is_err());
    }

    #[test]
    fn the_list_names_each_session_with_its_state_and_its_connection() {
        let stub = list(&[(0, 4, "Services"), (1, 1, "Console"), (2, 4, ""), (3, 0, "RDP-Tcp#7"), (65536, 6, "RDP-Tcp")]);
        assert_eq!(stub.len(), 8 + 5 * 84 + 8);
        let listed = read_listed(&stub).unwrap();
        assert_eq!(listed.len(), 5);
        assert_eq!(listed[3], Listed { id: 3, state: State::Active, station: "RDP-Tcp#7".to_string() });
        assert_eq!(listed[4].state, State::Listen);
        assert_eq!(listed.iter().filter(|one| one.state.has_someone() && one.id != 0).map(|one| one.id).collect::<Vec<_>>(), [2, 3]);
    }

    #[test]
    fn an_empty_list_and_a_failed_one_are_told_apart() {
        assert_eq!(read_listed(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), Ok(Vec::new()));
        assert_eq!(read_listed(&[0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0]), Err(Error::Failed { call: "list its sessions", code: 5 }));
    }

    #[test]
    fn a_session_says_who_is_signed_in_and_when_they_left() {
        let stub = session(4, "CORP", "alex.urban", 134_079_408_000_000_000, 134_079_480_000_000_000);
        assert_eq!(stub.len(), 204);
        let seen = read_seen(2, &stub).unwrap();
        assert_eq!(seen.state, State::Disconnected);
        assert_eq!((seen.domain.as_str(), seen.user.as_str()), ("CORP", "alex.urban"));
        assert_eq!(seen.locked, Some(true));
        assert_eq!(seen.connected.and_then(unix_seconds), Some(1_763_467_200));
        assert_eq!(seen.disconnected.and_then(unix_seconds), Some(1_763_474_400));
        assert_eq!(seen.signed_in.and_then(unix_seconds), Some(1_763_467_140));
    }

    #[test]
    fn the_calls_carry_the_handle_or_the_session_and_ask_for_the_first_way_of_answering() {
        let handle = [7u8; 20];
        assert_eq!(listing(&handle).len(), 24);
        assert_eq!(&listing(&handle)[20..], &[1, 0, 0, 0]);
        assert_eq!(asking_about(2), [2, 0, 0, 0, 1, 0, 0, 0]);
        let mut opened = handle.to_vec();
        opened.extend_from_slice(&[0, 0, 0, 0]);
        assert_eq!(read_opened(&opened), Ok(handle));
    }
}
