//! Asks a Windows machine which sessions are open on it, with Away's own code, and says
//! what it answered.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use away_rdp::ntlm::{Account, Fresh};
use away_secret::Secret;
use away_smb::sessions::{unix_seconds, Seen};
use away_smb::{Asking, Step};

pub const USAGE: &str = "\
away-try sessions <address> --as <account> --password-file <file>

  Asks a Windows machine which sessions are open on it, the way its own tools ask:
  over SMB 2, on port 445, with remote calls through a named pipe. It says each
  session that someone is signed in to: its number, its state, the account, and when
  they signed in, connected, left and last did something.

  The account is one of the machine's domain, written as people write it:
  CORP\\alex.urban. Its password is read from a file, so that it is on no command line.
";

/// How long the machine gets to answer, at each step.
const WITHIN: Duration = Duration::from_secs(10);

struct Asked {
    address: String,
    account: String,
    password_file: String,
}

fn asked(words: &[String]) -> Option<Asked> {
    let [address, rest @ ..] = words else { return None };
    if address.starts_with('-') {
        return None;
    }
    let (mut account, mut password_file) = (None, None);
    let mut rest = rest;
    while let [option, value, after @ ..] = rest {
        match option.as_str() {
            "--as" if account.is_none() => account = Some(value.clone()),
            "--password-file" if password_file.is_none() => password_file = Some(value.clone()),
            _ => return None,
        }
        rest = after;
    }
    rest.is_empty().then_some(())?;
    Some(Asked { address: address.clone(), account: account?, password_file: password_file? })
}

pub fn run(words: &[String]) -> Option<Result<(), String>> {
    let asked = asked(words)?;
    Some(tried(&asked))
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|error| format!("The system gave no random bytes: {error}."))?;
    Ok(bytes)
}

fn fresh() -> Result<Fresh, String> {
    Ok(Fresh { challenge: random()?, key: random()? })
}

/// A time as Windows counts it, written as people read it, in UTC.
fn when(time: Option<u64>) -> String {
    let Some(seconds) = time.and_then(unix_seconds) else { return "-".to_string() };
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // the civil date from the days since 1970 (Howard Hinnant's algorithm)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 { month_part + 3 } else { month_part - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

fn said(seen: &Seen) {
    println!(
        "   {:>5}  {:<12} {:<12} {}\\{}{}",
        seen.id,
        format!("{:?}", seen.state),
        if seen.station.is_empty() { "-" } else { &seen.station },
        seen.domain,
        seen.user,
        match seen.locked {
            Some(true) => "  (locked)",
            _ => "",
        }
    );
    println!(
        "          signed in {}, connected {}, left {}, last input {}",
        when(seen.signed_in),
        when(seen.connected),
        when(seen.disconnected),
        when(seen.last_input)
    );
    println!(
        "          {}, {} processes' files: {}",
        if seen.holds_programs() { "programs in windows of their own" } else { "a desktop" },
        seen.running.len(),
        seen.running.join(" ")
    );
}

fn tried(asked: &Asked) -> Result<(), String> {
    let password = std::fs::read_to_string(&asked.password_file).map_err(|error| format!("The password's file can't be read: {error}."))?;
    let account = Account::named(&asked.account, Secret::new(password.trim_end_matches(['\r', '\n'])));
    let (host, port) = match asked.address.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => (host, port.parse().unwrap_or(445)),
        _ => (asked.address.as_str(), 445),
    };
    println!("Reaching {host}, on port {port}");
    let to = (host, port)
        .to_socket_addrs()
        .map_err(|error| format!("{host} leads to no address: {error}."))?
        .next()
        .ok_or_else(|| format!("{host} leads to no address."))?;
    let began = Instant::now();
    let mut machine = TcpStream::connect_timeout(&to, WITHIN).map_err(|error| format!("It could not be reached: {error}."))?;
    println!("   It answered in {} ms.", began.elapsed().as_millis());
    machine.set_nodelay(true).ok();
    machine.set_read_timeout(Some(WITHIN)).map_err(|error| error.to_string())?;

    let (mut asking, first) = Asking::begin(host, account, [fresh()?, fresh()?, fresh()?], random()?);
    machine.write_all(&first).map_err(|error| format!("It couldn't be sent: {error}."))?;
    let mut buffer = vec![0u8; 65_536];
    let mut exchanged = 1usize;
    loop {
        let read = machine.read(&mut buffer).map_err(|error| format!("The machine said nothing more: {error}."))?;
        if read == 0 {
            return Err("The machine ended the connection.".to_string());
        }
        match asking.received(&buffer[..read]).map_err(|error| format!("It went wrong: {error}."))? {
            Step::Send(bytes) => {
                exchanged += 1;
                machine.write_all(&bytes).map_err(|error| format!("It couldn't be sent: {error}."))?;
            }
            Step::Wait => {}
            Step::Done(seen) => {
                println!(
                    "   It answered {exchanged} messages in {} ms: {} sessions with someone signed in.",
                    began.elapsed().as_millis(),
                    seen.len()
                );
                if let Some(why) = asking.unlisted() {
                    println!("   What runs in them is not known: {why}.");
                }
                for one in &seen {
                    said(one);
                }
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_as_people_read_it() {
        assert_eq!(when(Some(134_079_408_000_000_000)), "2025-11-18 12:00:00");
        assert_eq!(when(None), "-");
    }

    #[test]
    fn it_needs_an_account_and_its_password() {
        let words = |text: &str| text.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert!(asked(&words("fin-app-02.example.com --as CORP\\alex.urban --password-file p")).is_some());
        assert!(asked(&words("fin-app-02.example.com --as CORP\\alex.urban")).is_none());
        assert!(asked(&words("--as CORP\\alex.urban --password-file p")).is_none());
    }
}
