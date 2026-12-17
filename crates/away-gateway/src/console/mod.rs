//! Two independent connections to a machine's physical console (ADR-0019).
//! The machine, identity and account come exclusively from a consumed ticket.

pub(crate) mod kvm;
pub(crate) mod sol;

pub(crate) const BUSY: &str = "the controller's console is already in use";
pub(crate) const DISABLED: &str = "this console is disabled at the controller";

#[cfg(test)]
mod proof {
    use super::sol;
    use away_secret::Secret;
    use std::{env, fs, time::Duration};

    // Opt-in only, for a controller with a free SOL slot. No keys, Break,
    // deactivation of another session, or recording of terminal output.
    #[tokio::test]
    #[ignore = "requires a controller expressly reserved for a read-only test"]
    async fn serial_without_input() {
        let var = |name| env::var(name).expect("set the test controller, GUID and credentials file");
        let account = fs::read_to_string(var("AWAY_TEST_ACCOUNT_FILE")).expect("read the account");
        let (name, password) = account.trim_end_matches(['\r', '\n']).split_once(':').expect("user:password");
        let mut line =
            sol::open(&var("AWAY_TEST_HOST"), 623, &var("AWAY_TEST_GUID"), name, &Secret::new(password)).await.expect("open SOL");
        let result = tokio::time::timeout(Duration::from_secs(2), line.read()).await;
        line.leave().await;
        match result {
            Ok(result) => {
                assert!(!result.expect("read SOL").is_empty());
                eprintln!("received serial output");
            }
            Err(_) => eprintln!("connected, silent serial line"),
        }
    }
}
