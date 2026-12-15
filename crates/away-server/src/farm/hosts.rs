//! What the machines that serve a farm say is open on them: the sessions people left
//! running there or use elsewhere, and what runs in them
//! ([ADR-0018](../../../../spec/architecture/decisions/0018-the-farms-machines-say-what-is-open-on-them.md)).
//!
//! The server asks each machine a farm's file names as serving it, as the account it
//! reads the farm's feed with, the way Windows' own tools ask: over SMB, on port 445. It
//! keeps what a machine said for a few seconds, so that many people looking at the same
//! time ask it once.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use away_part::json::Json;
use away_rdp::ntlm::{Account, Fresh};
use away_secret::Secret;
use away_smb::sessions::{unix_seconds, Seen, State};
use away_smb::{Asking, Step};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::register::Program;

/// The port the machines are asked on.
const PORT: u16 = 445;
/// How long what a machine said is taken as what is open on it, in seconds.
const FRESH_FOR: u64 = 15;
/// How long a machine may take to say it all.
const SAYS_ALL_WITHIN: Duration = Duration::from_secs(10);

/// What one machine said, and when.
#[derive(Clone)]
struct Said {
    at: u64,
    seen: Result<Arc<Vec<Seen>>, String>,
}

/// Asks the machines that serve farms what is open on them, as one account.
pub struct Hosts {
    account: Account,
    said: Mutex<BTreeMap<String, Arc<tokio::sync::Mutex<Option<Said>>>>>,
}

impl Hosts {
    /// Asks as this account: `CORP\svc-away`, the one the farms' feeds are read with.
    pub fn new(account: &str, password: Secret) -> Hosts {
        Hosts { account: Account::named(account, password), said: Mutex::new(BTreeMap::new()) }
    }

    /// The short name of the account's domain, which the people of the farm have too
    /// where their sign-in names no domain. Empty where the account names none.
    pub fn domain(&self) -> &str {
        &self.account.domain
    }

    /// What a machine says is open on it: the sessions someone is signed in to. `host`
    /// is the machine's name, as a farm's file writes it, a port after a colon left out.
    /// It is asked anew where what it said last is older than a few seconds.
    pub async fn open_on(&self, host: &str, now: u64) -> Result<Arc<Vec<Seen>>, String> {
        self.asked(host, now, FRESH_FOR).await
    }

    /// The same, asked anew whatever it said a moment ago: for a session that is about to
    /// be picked up, which may have begun since.
    pub async fn open_now(&self, host: &str, now: u64) -> Result<Arc<Vec<Seen>>, String> {
        self.asked(host, now, 0).await
    }

    /// What a machine said, where it said it less than so many seconds ago, and what it
    /// says now where not.
    async fn asked(&self, host: &str, now: u64, fresh_for: u64) -> Result<Arc<Vec<Seen>>, String> {
        let host = without_port(host);
        let held = self.said.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).entry(host.to_string()).or_default().clone();
        let mut held = held.lock().await;
        if let Some(said) = held.as_ref().filter(|said| now < said.at + fresh_for) {
            return said.seen.clone();
        }
        let seen = match tokio::time::timeout(SAYS_ALL_WITHIN, ask(host, self.account.clone())).await {
            Ok(seen) => seen.map(Arc::new),
            Err(_) => Err("It took longer to say what is open on it than a machine may.".to_string()),
        };
        *held = Some(Said { at: now, seen: seen.clone() });
        seen
    }
}

/// A machine's name without the port a farm's file may write after it.
fn without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') && port.parse::<u16>().is_ok() => name,
        _ => host,
    }
}

/// What a sign-in needs that has to be new each time.
fn fresh(random: &[u8]) -> Fresh {
    Fresh { challenge: random[..8].try_into().expect("8 bytes"), key: random[8..24].try_into().expect("16 bytes") }
}

/// Asks one machine, over one connection.
async fn ask(host: &str, account: Account) -> Result<Vec<Seen>, String> {
    let mut random = [0u8; 16 + 3 * 24];
    getrandom::fill(&mut random).map_err(|_| "The system gave no random bytes for the sign-in.".to_string())?;
    let fresh = [fresh(&random[16..40]), fresh(&random[40..64]), fresh(&random[64..88])];
    let (mut asking, first) = Asking::begin(host, account, fresh, random[..16].try_into().expect("16 bytes"));
    let mut machine = tokio::net::TcpStream::connect((host, PORT)).await.map_err(|error| format!("It could not be reached: {error}."))?;
    machine.set_nodelay(true).ok();
    machine.write_all(&first).await.map_err(|error| format!("It could not be sent to: {error}."))?;
    let mut buffer = vec![0u8; 65_536];
    loop {
        let read = machine.read(&mut buffer).await.map_err(|error| format!("It said nothing more: {error}."))?;
        if read == 0 {
            return Err("It ended the connection before it said all.".to_string());
        }
        match asking.received(&buffer[..read]).map_err(|error| format!("It was asked, and {error}."))? {
            Step::Send(bytes) => machine.write_all(&bytes).await.map_err(|error| format!("It could not be sent to: {error}."))?,
            Step::Wait => {}
            Step::Done(seen) => return Ok(seen),
        }
    }
}

/// Whether a session is the person's whose sign-in names this account. The account is
/// written as the issuer reads it: `CORP\alex.urban`, `alex.urban`, or the name the person
/// signs in with, `alex.urban@corp.example`, of which what stands before the `@` is the
/// account's. Where it names no domain, the domain is that of the account Away asks as.
pub fn is_theirs(seen: &Seen, account: &str, domain: &str) -> bool {
    let (named_domain, name) = match account.split_once('\\') {
        Some((domain, name)) => (domain, name),
        None => (domain, account.rsplit_once('@').map_or(account, |(name, _)| name)),
    };
    !name.is_empty() && seen.user.eq_ignore_ascii_case(name) && (named_domain.is_empty() || seen.domain.eq_ignore_ascii_case(named_domain))
}

/// The programs of a farm that run in a session: those whose file runs there. A program
/// is published under a name that begins with its file's name, such as `ledger` or
/// `ledger-Finance-Farm` for `ledger.exe`.
pub fn running<'a>(seen: &Seen, programs: &'a [Program]) -> Vec<&'a Program> {
    let files: Vec<String> = seen
        .running
        .iter()
        .filter_map(|file| {
            let lower = file.to_ascii_lowercase();
            lower.strip_suffix(".exe").map(str::to_string)
        })
        .collect();
    let desktop = !seen.holds_programs();
    programs
        .iter()
        .filter(|program| {
            let published = program.run.trim_start_matches("||").to_ascii_lowercase();
            let is = |name: &str| !name.is_empty() && (published == name || published.starts_with(&format!("{name}-")));
            // on a desktop the files' explorer is the desktop itself
            !(desktop && is("explorer")) && files.iter().any(|file| is(file) || file.split_once('.').is_some_and(|(before, _)| is(before)))
        })
        .collect()
}

/// Whether someone uses a session elsewhere now, rather than having left it running.
pub fn in_use(seen: &Seen) -> bool {
    matches!(seen.state, State::Active | State::Shadow)
}

/// Since when a session is as it is: since it was left, or since it was connected to, in
/// seconds since 1970.
pub fn since(seen: &Seen) -> Option<u64> {
    if in_use(seen) { seen.connected } else { seen.disconnected.or(seen.connected) }.and_then(unix_seconds)
}

/// What a person is told of a session of theirs: the farm, the machine of Away's through
/// which it is opened again, whether that picks up programs, whether it is in use, since
/// when, and which of the programs the farm publishes run in it.
pub fn for_a_person(seen: &Seen, farm: &str, machine: &str, picks_up: bool, published: &[Program]) -> Json {
    Json::object([
        ("farm", farm.into()),
        ("machine", machine.into()),
        ("picks_up", picks_up.into()),
        ("in_use", in_use(seen).into()),
        ("since", since(seen).map_or(Json::Null, Json::from)),
        ("programs", Json::List(running(seen, published).into_iter().map(Program::for_a_person).collect())),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(domain: &str, user: &str, state: State, running: &[&str]) -> Seen {
        Seen {
            id: 2,
            state,
            station: String::new(),
            domain: domain.to_string(),
            user: user.to_string(),
            locked: None,
            signed_in: Some(134_079_400_000_000_000),
            connected: Some(134_079_408_000_000_000),
            disconnected: Some(134_079_480_000_000_000),
            last_input: None,
            running: running.iter().map(|file| file.to_string()).collect(),
        }
    }

    fn program(name: &str, run: &str) -> Program {
        Program { name: name.to_string(), icon: None, run: run.to_string() }
    }

    #[test]
    fn a_session_is_theirs_whose_account_their_sign_in_names() {
        let session = seen("CORP", "alex.urban", State::Disconnected, &[]);
        assert!(is_theirs(&session, "alex.urban", "CORP"));
        assert!(is_theirs(&session, "Alex.Urban", ""));
        assert!(is_theirs(&session, "corp\\alex.urban", "OTHER"));
        assert!(is_theirs(&session, "alex.urban@corp.example", "CORP"));
        assert!(!is_theirs(&session, "OTHER\\alex.urban", "CORP"));
        assert!(!is_theirs(&session, "alex.urban", "OTHER"));
        assert!(!is_theirs(&session, "sam.lee", "CORP"));
        assert!(!is_theirs(&session, "", "CORP"));
        assert!(!is_theirs(&session, "@corp.example", "CORP"));
    }

    #[test]
    fn the_programs_that_run_are_those_whose_file_runs() {
        let programs = [
            program("Ledger", "||ledger-Finance-Farm"),
            program("Reports", "||REPORTS"),
            program("Chat", "||Chat-Finance-Farm"),
            program("Files", "||explorer-Finance-Farm"),
            program("Mail", "||mail-Finance-Farm"),
        ];
        let names = |seen: &Seen| running(seen, &programs).iter().map(|program| program.name.as_str()).collect::<Vec<_>>();
        let apps = seen(
            "CORP",
            "alex.urban",
            State::Disconnected,
            &["rdpinit.exe", "rdpshell.exe", "Ledger.exe", "reports.exe", "Chat.Root.exe", "explorer.exe"],
        );
        assert_eq!(names(&apps), ["Ledger", "Reports", "Chat", "Files"]);
        // on a desktop, the files' explorer is the desktop
        let desktop = seen("CORP", "alex.urban", State::Disconnected, &["explorer.exe", "ledger.exe"]);
        assert_eq!(names(&desktop), ["Ledger"]);
        assert!(names(&seen("CORP", "alex.urban", State::Disconnected, &["ledgerx.exe", "led.exe"])).is_empty());
    }

    #[test]
    fn a_session_left_running_is_since_it_was_left_and_one_in_use_since_it_was_connected_to() {
        assert_eq!(since(&seen("CORP", "alex.urban", State::Disconnected, &[])), Some(1_763_474_400));
        assert_eq!(since(&seen("CORP", "alex.urban", State::Active, &[])), Some(1_763_467_200));
        assert!(in_use(&seen("CORP", "alex.urban", State::Active, &[])));
    }

    #[test]
    fn a_person_is_told_of_their_session_with_its_programs_and_where_their_icons_are() {
        let programs = [Program { icon: Some("5d41".to_string()), ..program("Ledger", "||ledger") }, program("Payroll", "||payroll")];
        let session = seen("CORP", "alex.urban", State::Disconnected, &["rdpshell.exe", "ledger.exe"]);
        assert_eq!(
            for_a_person(&session, "Work Resources", "Work Resources", true, &programs).write(),
            concat!(
                r#"{"farm":"Work Resources","machine":"Work Resources","picks_up":true,"in_use":false,"since":1763474400,"#,
                r#""programs":[{"name":"Ledger","icon":"/api/icons/5d41.png"}]}"#
            )
        );
    }

    #[test]
    fn a_port_after_a_machines_name_is_left_out() {
        assert_eq!(without_port("rdsh-01.corp.example:3389"), "rdsh-01.corp.example");
        assert_eq!(without_port("rdsh-01.corp.example"), "rdsh-01.corp.example");
        assert_eq!(without_port("fd00::7"), "fd00::7");
    }
}
