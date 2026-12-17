//! Getting in: the addresses a person's browser is sent through to sign in, the one that
//! says who is signed in, and the one that signs out.
//!
//! | Address | Does |
//! |---|---|
//! | `GET /sign-in?to=/a/page` | sends the browser to the sign-in service, and remembers the page asked for |
//! | `GET /sign-in/back` | where the sign-in service sends the browser back to: takes what it signed, holds the sign-in, and goes to the page |
//! | `GET /api/who` | who is signed in, or why signing in failed |
//! | `POST /sign-out` | ends the sign-in |
//! | `GET /api/favourites` | what the person starred, of what they reach |
//! | `PUT /api/favourites?machine=…&program=…` | stars a machine, or a program of it; `DELETE` takes the star away |
//! | `GET /api/kept` | the secrets Away keeps for machines, by their names, and the key a browser seals one to: for those who administer Away |
//! | `PUT /api/kept?name=…` | keeps a secret for machines, as an administrator's browser sealed it; `DELETE` keeps it no more |
//! | `POST /api/sessions?machine=…` | asks to open a machine's desktop: writes the record, and gives the ticket the page's connection to the gateway begins with |
//!
//! The gateway asks the server on an address of its own, which no browser reaches:
//!
//! | Address | Does |
//! |---|---|
//! | `POST /internal/take` | takes a session over with its ticket, once: who it is for, and where the machine is |
//! | `POST /internal/told` | says what became of a session: what the machine showed of itself, that it is open, that it failed, that it ended |
//! | `POST /internal/start` | asks for another program of the machine in a session that runs: writes the record, and gives what the machine is asked to start |
//!
//! The browser holds two cookies and nothing else: one that names its sign-in, and for
//! the minutes a sign-in is under way one that ties it to the browser that began it.
//! Neither can be read by a script, and neither is sent to anyone but Away.

use std::collections::BTreeMap;
use std::sync::Arc;

use away_part::address::read_form;
use away_part::client::{self, Client};
use away_part::http::{answer, carried, plain, Answer};
use away_part::json::Json;
use away_part::{time, version, Part};
use hyper::body::Incoming;
use hyper::header::{HeaderValue, CACHE_CONTROL, COOKIE, LOCATION, ORIGIN, SET_COOKIE};
use hyper::{Method, Request, StatusCode};

use crate::records::Records;
use crate::register::files::Register;
use crate::register::{Machine, Over, SignsIn};
use crate::service::{Failed, Service};
use crate::sessions::{way_of_signing_in, Asked, Sessions};
use crate::sign_ins::{Failure, Person, SignIns, KEPT_FOR};
use crate::store::favourites::Favourite;
use crate::store::records::Record;
use crate::store::{self, Store};
use crate::told::{DatabaseConnection, SignIn, Told};

#[path = "mcp/mod.rs"]
pub(crate) mod mcp;

/// The cookie that names a browser's sign-in.
pub const SIGNED_IN: &str = "__Host-away";
/// The cookie that ties a sign-in under way to the browser that began it.
pub const SIGNING_IN: &str = "__Host-away-signing-in";
/// The header a request that changes something has to carry, which only a page of
/// Away's own can set.
pub const FROM_AWAYS_PAGE: &str = "x-away";
/// Where a browser goes that came back from the sign-in service without a sign-in: the
/// page that says how one signs in.
pub const NOT_SIGNED_IN: &str = "/?sign-in=none";

/// What the program is built from: every part with its version and its licence, as
/// `scripts/contents.py --parts` writes it from the lock files. The build fails when
/// the two differ.
const BUILT_FROM: &str = include_str!("../built-from.json");
/// The text of the licence Away is under.
const LICENCE_TEXT: &str = include_str!("../../../LICENSE");

struct Signing {
    told: SignIn,
    service: Service,
    sign_ins: SignIns,
    /// Held while a sign-in is renewed: what a sign-in is renewed with is good once,
    /// so no two renewals of one sign-in run at a time.
    renewing: tokio::sync::Mutex<()>,
}

/// Whether a machine still offers the program a session is for, where it is for one, on
/// the port it was opened on: that program, or its programs with none started, where
/// the session picks up the programs the person left running.
fn offers_program(machine: &Machine, (name, run): &(String, String), port: u16) -> bool {
    machine.desktop.map_or(3389, |(_, port)| port) == port
        && match name.is_empty() && run.is_empty() {
            true => !machine.programs.is_empty(),
            false => machine.programs.iter().any(|offered| &offered.name == name && &offered.run == run),
        }
}

/// A farm as a person reaches it: the machine of its programs, its first desktop, and the
/// machines that serve it.
type OfAFarm<'a> = (Option<&'a Machine>, Option<&'a Machine>, &'a [String]);

/// Everything that getting in needs.
pub struct GettingIn {
    mcp: Option<mcp::Mcp>,
    contact: Option<String>,
    signing: Option<Signing>,
    register: Arc<Register>,
    /// What Away keeps, where it is given a database.
    store: Option<Arc<Store>>,
    /// Why the database last gave nothing, so that it is written once and not with every request.
    said_of_the_store: std::sync::Mutex<Option<String>>,
    /// What adds records.
    records: Records,
    /// The sessions that were asked for, and those that run.
    sessions: Sessions,
    /// The key the secrets Away keeps are sealed to, where it keeps any.
    keeping: Option<crate::keeping::Keeping>,
    /// What asks the machines that serve farms what is open on them, where Away is
    /// given an account for the farms.
    hosts: Option<Arc<crate::farm::hosts::Hosts>>,
    part: Part,
}

impl GettingIn {
    /// Getting in, as the installation is told. Gives the reason where the authorities
    /// it is told to trust can't be used.
    pub fn new(told: Told, part: Part, hosts: Option<Arc<crate::farm::hosts::Hosts>>) -> Result<GettingIn, String> {
        let signing = match told.sign_in {
            Some(sign_in) => {
                let client = Client::new(sign_in.authorities.as_deref())?;
                Some(Signing {
                    service: Service::new(sign_in.service.clone(), client),
                    sign_ins: SignIns::new(),
                    told: sign_in,
                    renewing: tokio::sync::Mutex::new(()),
                })
            }
            None => None,
        };
        let register = Arc::new(Register::new(told.files, part.lines.clone(), time::now().as_secs()));
        let store = match told.database {
            None => None,
            Some(database) => {
                let unusable = |why: String| format!("The authorities to trust for the database can't be used: {why}.");
                let secured = match database.connection {
                    DatabaseConnection::Verified => {
                        store::Secured::Verified(client::securing(database.authorities.as_deref(), b"postgresql").map_err(unusable)?)
                    }
                    DatabaseConnection::Encrypted => {
                        store::Secured::Encrypted(client::encrypting_unchecked(b"postgresql").map_err(unusable)?)
                    }
                    DatabaseConnection::Plain => store::Secured::Plain,
                };
                let settings = store::Settings {
                    host: database.host,
                    port: database.port,
                    database: database.name,
                    account: database.account,
                    password: database.password,
                    secured,
                    within: std::time::Duration::from_secs(10),
                };
                Some(Arc::new(Store::new(settings, part.lines.clone())))
            }
        };
        let records = Records::new(store.clone(), part.lines.clone());
        let keeping = match &told.keeping {
            None => None,
            Some(certificate) => {
                let keeping =
                    crate::keeping::read(certificate).map_err(|why| format!("AWAY_KEEPING_CERTIFICATE_FILE can't be used: {why}."))?;
                part.lines.info("secrets Away keeps for machines are sealed to the issuer's key", &[("key", keeping.name.as_str().into())]);
                Some(keeping)
            }
        };
        Ok(GettingIn {
            mcp: told.mcp.map(mcp::Mcp::new).transpose()?,
            contact: told.contact,
            signing,
            register,
            store,
            said_of_the_store: std::sync::Mutex::new(None),
            records,
            sessions: Sessions::default(),
            keeping,
            hosts,
            part,
        })
    }

    /// What Away keeps, where it is given a database.
    pub fn store(&self) -> Option<Arc<Store>> {
        self.store.clone()
    }

    /// Whether the installation is told about a sign-in service.
    pub fn is_set_up(&self) -> bool {
        self.signing.is_some()
    }

    /// Answers a request at one of the addresses above, or says that it is none of them.
    pub async fn answer(&self, request: &Request<Incoming>) -> Option<Answer> {
        let reading = matches!(*request.method(), Method::GET | Method::HEAD);
        Some(match (request.uri().path(), reading) {
            ("/api/who", true) => self.who(request),
            (path, true) if path.starts_with("/api/icons/") => self.icon(request, path),
            ("/api/built-from", true) => self.built_from(request),
            ("/api/machines", true) => self.machines(request),
            ("/api/register", true) => self.in_force(request),
            ("/api/favourites", true) => self.favourites(request).await,
            ("/api/favourites", _) if matches!(*request.method(), Method::PUT | Method::DELETE) => self.star(request).await,
            ("/api/favourites", _) => plain(StatusCode::METHOD_NOT_ALLOWED, "This address answers GET, PUT and DELETE.\n"),
            ("/api/kept", true) => self.kept_secrets(request).await,
            ("/api/kept", _) if request.method() == Method::DELETE => self.forget(request).await,
            ("/api/kept", _) => plain(StatusCode::METHOD_NOT_ALLOWED, "This address answers GET, PUT and DELETE.\n"),
            ("/api/sessions", true) => self.left_running(request).await,
            ("/api/sessions", _) if request.method() == Method::POST => self.open(request).await,
            ("/api/sessions", _) => plain(StatusCode::METHOD_NOT_ALLOWED, "This address answers GET and POST.\n"),
            ("/licence.txt", true) => answer(StatusCode::OK, "text/plain; charset=utf-8", LICENCE_TEXT),
            ("/sign-in", true) => self.begin(request).await,
            ("/sign-in/back", true) => self.back(request).await,
            ("/sign-out", _) if request.method() == Method::POST => self.sign_out(request).await,
            ("/api/who" | "/api/built-from" | "/api/machines" | "/api/register" | "/licence.txt" | "/sign-in" | "/sign-in/back", _) => {
                plain(StatusCode::METHOD_NOT_ALLOWED, "This address only answers GET.\n")
            }
            ("/sign-out", _) => plain(StatusCode::METHOD_NOT_ALLOWED, "This address only answers POST.\n"),
            _ => return None,
        })
    }

    /// Who asks, where they are signed in and their sign-in has not run out.
    fn signed_in(&self, request: &Request<Incoming>) -> Option<(&Signing, Person)> {
        let signing = self.signing.as_ref()?;
        match signing.sign_ins.who(cookie(request, SIGNED_IN)?, time::now().as_secs())? {
            (person, false) => Some((signing, person)),
            _ => None,
        }
    }

    /// The register, for whatever looks at its files as time passes.
    pub fn register(&self) -> Arc<Register> {
        self.register.clone()
    }

    /// What Away is built from, for whoever is signed in.
    fn built_from(&self, request: &Request<Incoming>) -> Answer {
        match self.signed_in(request) {
            Some(_) => answer(StatusCode::OK, "application/json", BUILT_FROM),
            None => plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n"),
        }
    }

    /// The machines that whoever asks may reach: those a rule gives to one of their
    /// groups, and no others.
    fn machines(&self, request: &Request<Incoming>) -> Answer {
        let Some((_, person)) = self.signed_in(request) else {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        };
        let (in_force, _) = self.register.in_force();
        let machines: Vec<Json> =
            in_force.reached_by(&person.groups).into_iter().map(|(machine, _)| machine.visible_to(&person.groups)).collect();
        answer(StatusCode::OK, "application/json", Json::object([("machines", Json::List(machines))]).write())
    }

    /// The person's sessions at the machines of the farms they reach: those they left
    /// running, to pick up, and those they use elsewhere now, whichever program opened
    /// them. Each with what to open to get back to it, and the farm's programs that run
    /// in it.
    async fn left_running(&self, request: &Request<Incoming>) -> Answer {
        use crate::farm::hosts;
        let Some((_, person)) = self.signed_in(request) else {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        };
        let empty = || answer(StatusCode::OK, "application/json", Json::object([("sessions", Json::List(Vec::new()))]).write());
        let (Some(asks), Some(account)) = (&self.hosts, person.account.as_deref()) else { return empty() };
        let (in_force, _) = self.register.in_force();
        // each farm the person reaches: the machine of its programs, its first desktop,
        // and the machines that serve it
        let mut farms: BTreeMap<&str, OfAFarm> = BTreeMap::new();
        for (machine, _) in in_force.reached_by(&person.groups) {
            let Some(farm) = machine.farm.as_deref() else { continue };
            let held = farms.entry(farm).or_insert((None, None, &machine.served_by));
            match machine.desktop {
                None if !machine.programs.is_empty() => held.0 = Some(machine),
                Some(_) => {
                    held.1.get_or_insert(machine);
                }
                None => {}
            }
        }
        // every machine is asked at once: one that doesn't answer holds up none of the others
        let now = time::now().as_secs();
        let mut asked = tokio::task::JoinSet::new();
        for host in farms.values().flat_map(|(_, _, served_by)| served_by.iter()).collect::<std::collections::BTreeSet<_>>() {
            let (asks, host) = (Arc::clone(asks), host.clone());
            asked.spawn(async move {
                let said = asks.open_on(&host, now).await;
                (host, said)
            });
        }
        let mut said = BTreeMap::new();
        while let Some(answered) = asked.join_next().await {
            if let Ok((host, seen)) = answered {
                said.insert(host, seen);
            }
        }
        let mut found: Vec<(u64, Json)> = Vec::new();
        for (farm, (programs, desktop, served_by)) in farms {
            for host in served_by {
                let Some(seen) = said.get(host) else { continue };
                let seen = match seen {
                    Ok(seen) => seen,
                    Err(why) => {
                        self.part.lines.warn(
                            "a machine of a farm did not say what is open on it",
                            &[("farm", farm.into()), ("machine", host.as_str().into()), ("why", why.as_str().into())],
                        );
                        continue;
                    }
                };
                for session in seen.iter().filter(|session| hosts::is_theirs(session, account, asks.domain())) {
                    // a session of programs is picked up through the farm's programs, a
                    // desktop through its desktop
                    let (opens, picks_up) = match session.holds_programs() {
                        true => (programs, true),
                        false => (desktop, false),
                    };
                    let Some(opens) = opens else { continue };
                    let published = programs.map_or(&[][..], |programs| &programs.programs);
                    found.push((hosts::since(session).unwrap_or(0), hosts::for_a_person(session, farm, &opens.name, picks_up, published)));
                }
            }
        }
        // the one left last comes first
        found.sort_by_key(|(since, _)| std::cmp::Reverse(*since));
        let sessions = Json::List(found.into_iter().map(|(_, session)| session).collect());
        answer(StatusCode::OK, "application/json", Json::object([("sessions", sessions)]).write())
    }

    /// Whether the person left a session of programs running on the machines that serve
    /// a farm's entry, as these say it: nothing where none of them is asked or answers, as
    /// for a machine of no farm.
    async fn left_programs_on(&self, person: &Person, machine: &Machine) -> Option<bool> {
        use crate::farm::hosts;
        let (Some(asks), Some(account)) = (&self.hosts, person.account.as_deref()) else { return None };
        // a machine of no farm is asked nothing
        machine.farm.as_ref()?;
        let now = time::now().as_secs();
        let mut asked = tokio::task::JoinSet::new();
        for host in &machine.served_by {
            let (asks, host) = (Arc::clone(asks), host.clone());
            asked.spawn(async move { asks.open_now(&host, now).await });
        }
        let mut answered = false;
        while let Some(said) = asked.join_next().await {
            let Ok(Ok(seen)) = said else { continue };
            answered = true;
            if seen.iter().any(|session| session.holds_programs() && hosts::is_theirs(session, account, asks.domain())) {
                return Some(true);
            }
        }
        answered.then_some(false)
    }

    /// The picture a program has as its icon, for whoever is signed in. A picture is
    /// asked for by a name that is made from the picture itself, so a browser may keep it.
    fn icon(&self, request: &Request<Incoming>, path: &str) -> Answer {
        if self.signed_in(request).is_none() {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        }
        let name = path.trim_start_matches("/api/icons/").strip_suffix(".png").unwrap_or_default();
        let (in_force, _) = self.register.in_force();
        match in_force.pictures.get(name) {
            Some(picture) => {
                let mut answer = answer(StatusCode::OK, "image/png", picture.as_ref().clone());
                answer.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
                answer
            }
            None => plain(StatusCode::NOT_FOUND, "No picture is at this address.\n"),
        }
    }

    /// What is in force, for those who administer Away: every machine and every rule
    /// with the file it comes from, since when, and the change that was refused, where
    /// one was.
    fn in_force(&self, request: &Request<Incoming>) -> Answer {
        let Some((signing, person)) = self.signed_in(request) else {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        };
        if !person.groups.iter().any(|group| signing.told.administrators.contains(group)) {
            return plain(StatusCode::FORBIDDEN, "This is for those who administer Away.\n");
        }
        let (in_force, since) = self.register.in_force();
        let texts = |texts: &[String]| Json::List(texts.iter().map(|text| text.as_str().into()).collect());
        let written_in = |(file, line): &(String, usize)| [("file", Json::from(file.as_str())), ("line", Json::from(*line as u64))];
        let machines = in_force.machines.iter().map(|machine| {
            let Json::Object(mut says) = machine.for_a_person() else { unreachable!("a machine is an object") };
            says.extend(written_in(&machine.written_in).map(|(name, value)| (name.to_string(), value)));
            // who reaches it: each rule that gives it, and to whom
            let given: Vec<Json> = in_force
                .rules
                .iter()
                .filter(|rule| rule.reaches.iter().any(|reached| machine.is_reached_as(reached)))
                .map(|rule| Json::object([("rule", rule.name.as_str().into()), ("who", texts(&rule.who))]))
                .collect();
            says.push(("given_by".to_string(), Json::List(given)));
            says.push(("served_by".to_string(), texts(&machine.served_by)));
            says.push(("farm".to_string(), machine.farm.as_deref().map_or(Json::Null, Json::from)));
            Json::Object(says)
        });
        let rules = in_force.rules.iter().map(|rule| {
            let [file, line] = written_in(&rule.written_in);
            Json::object([("name", rule.name.as_str().into()), ("who", texts(&rule.who)), ("reaches", texts(&rule.reaches)), file, line])
        });
        let refused = self.register.refused().map_or(Json::Null, |refusal| {
            Json::object([
                ("at", refusal.at.into()),
                ("file", refusal.why.file.as_str().into()),
                ("line", (refusal.why.line as u64).into()),
                ("why", refusal.why.why.as_str().into()),
            ])
        });
        // the farms, each with how its feed was last read
        let farms = self.register.farms().into_iter().map(|state| {
            let [file, line] = written_in(&state.farm.written_in);
            Json::object([
                ("name", state.farm.name.as_str().into()),
                ("feed", state.farm.feed.as_str().into()),
                ("groups", texts(&state.farm.groups)),
                ("read_at", state.read_at.map_or(Json::Null, Json::from)),
                ("failed", state.failed.as_deref().map_or(Json::Null, Json::from)),
                ("desktops", (state.desktops as u64).into()),
                ("programs", (state.programs as u64).into()),
                ("left_out", texts(&state.left_out)),
                file,
                line,
            ])
        });
        let says = Json::object([
            ("has_files", self.register.has_files().into()),
            ("since", since.into()),
            ("machines", Json::List(machines.collect())),
            ("rules", Json::List(rules.collect())),
            ("farms", Json::List(farms.collect())),
            ("refused", refused),
        ]);
        answer(StatusCode::OK, "application/json", says.write())
    }

    /// Who is signed in, for the page.
    fn who(&self, request: &Request<Incoming>) -> Answer {
        let now = time::now().as_secs();
        let mut says = vec![
            ("version", version::VERSION.into()),
            ("commit", version::COMMIT.into()),
            ("source", version::SOURCE.into()),
            ("licence", version::LICENCE.into()),
            ("contact", self.contact.as_deref().map_or(Json::Null, Json::from)),
            ("set_up", self.signing.is_some().into()),
        ];
        let held = self.signing.as_ref().and_then(|signing| Some((signing, signing.sign_ins.who(cookie(request, SIGNED_IN)?, now)?)));
        match held {
            Some((signing, (person, ran_out))) => {
                let among = |groups: &[String]| person.groups.iter().any(|group| groups.contains(group));
                says.extend([
                    ("signed_in", true.into()),
                    ("ran_out", ran_out.into()),
                    ("name", person.name.as_str().into()),
                    ("address", person.address.as_deref().map_or(Json::Null, Json::from)),
                    ("initials", person.initials().into()),
                    ("administers", among(&signing.told.administrators).into()),
                    ("reads_records", among(&signing.told.record_readers).into()),
                ]);
            }
            None => {
                let failure = self
                    .signing
                    .as_ref()
                    .and_then(|signing| signing.sign_ins.take_failure(cookie(request, SIGNING_IN)?))
                    .map_or(Json::Null, |failure| Json::object([("why", failure.why.into()), ("details", failure.details.into())]));
                says.extend([("signed_in", false.into()), ("failed", failure)]);
            }
        }
        answer(
            StatusCode::OK,
            "application/json",
            Json::Object(says.into_iter().map(|(name, value)| (name.to_string(), value)).collect()).write(),
        )
    }

    /// Sends the browser to the sign-in service.
    async fn begin(&self, request: &Request<Incoming>) -> Answer {
        let Some(signing) = &self.signing else { return go_to("/") };
        let now = time::now().as_secs();
        let asked = read_form(request.uri().query().unwrap_or_default()).unwrap_or_default();
        let to = asked.iter().find(|(name, _)| name == "to").map(|(_, to)| to.as_str()).filter(|to| is_a_page(to)).unwrap_or("/");
        let beginning = signing.sign_ins.begin(to, now);
        let mut answer = match signing.service.sign_in_page(&beginning.state, &beginning.number, &beginning.challenge).await {
            Ok(page) => go_to(&page),
            Err(failed) => self.failed(signing, &beginning.browser, failed, now),
        };
        set_cookie(&mut answer, SIGNING_IN, &beginning.browser, 600);
        answer
    }

    /// Takes the browser back from the sign-in service.
    async fn back(&self, request: &Request<Incoming>) -> Answer {
        let Some(signing) = &self.signing else { return go_to("/") };
        let now = time::now().as_secs();
        let came_with = read_form(request.uri().query().unwrap_or_default()).unwrap_or_default();
        let came_with = |name: &str| came_with.iter().find(|(its, _)| its == name).map(|(_, value)| value.as_str());
        let browser = cookie(request, SIGNING_IN);
        // a sign-in that this browser didn't begin, or began too long ago: to the way in,
        // which doesn't send the browser on by itself, so that it never goes in circles
        let Some(begun) = came_with("state").and_then(|state| signing.sign_ins.back(state, browser, now)) else {
            return go_to(NOT_SIGNED_IN);
        };
        let mut answer = match (came_with("error"), came_with("code")) {
            // the person gave up on the sign-in page, or was refused there, and it said so itself
            (Some("access_denied" | "login_required" | "interaction_required" | "consent_required" | "account_selection_required"), _) => {
                go_to(NOT_SIGNED_IN)
            }
            (Some(error), _) => {
                let more = came_with("error_description").map(|more| format!(": {more}")).unwrap_or_default();
                let failed = Failed::Unusable(format!("The sign-in service sent the browser back with an error ({error}{more})."));
                self.failed(signing, &begun.browser, failed, now)
            }
            (None, None) => {
                let failed = Failed::Unusable("The sign-in service sent the browser back with nothing to exchange.".to_string());
                self.failed(signing, &begun.browser, failed, now)
            }
            (None, Some(code)) => match signing.service.exchange(code, &begun.proof, &begun.number, now).await {
                Err(failed) => self.failed(signing, &begun.browser, failed, now),
                Ok(signed) => {
                    match signed.says.as_ref().and_then(|says| Person::read(says, &signing.told.groups_entry, &signing.told.account_entry))
                    {
                        None => {
                            let failed = Failed::Unusable("What the sign-in service signed doesn't say who signed in.".to_string());
                            self.failed(signing, &begun.browser, failed, now)
                        }
                        Some(person) => {
                            // a sign-in of this browser that ran out is good again for the same
                            // person; anybody else gets a new one, and the old one ends
                            let had = cookie(request, SIGNED_IN);
                            let name = match had {
                                Some(had) if signing.sign_ins.again(had, person.clone(), &signed, now) => had.to_string(),
                                _ => {
                                    if let Some((_, Some(renewal))) = had.and_then(|had| signing.sign_ins.end(had)) {
                                        signing.service.forget(&renewal).await;
                                    }
                                    signing.sign_ins.hold(person.clone(), &signed, now)
                                }
                            };
                            self.part
                                .lines
                                .info("signed in", &[("who", (&person.subject).into()), ("groups", (person.groups.len() as u64).into())]);
                            self.count(signing);
                            let mut answer = go_to(&begun.to);
                            set_cookie(&mut answer, SIGNED_IN, &name, KEPT_FOR);
                            answer
                        }
                    }
                }
            },
        };
        // the sign-in is no longer under way, unless its failure is still to be said
        if answer.headers().get(LOCATION).is_none_or(|to| to != "/?sign-in=failed") {
            set_cookie(&mut answer, SIGNING_IN, "", 0);
        }
        answer
    }

    /// What whoever asks starred, of what they reach now: the first starred first.
    async fn favourites(&self, request: &Request<Incoming>) -> Answer {
        let Some((_, person)) = self.signed_in(request) else {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        };
        let says = |kept: bool, starred: Vec<Json>| {
            answer(StatusCode::OK, "application/json", Json::object([("kept", kept.into()), ("favourites", Json::List(starred))]).write())
        };
        let Some(store) = &self.store else { return says(false, Vec::new()) };
        let starred = match store.favourites(&person.subject).await {
            Ok(starred) => starred,
            Err(unusable) => return self.kept_nothing(&unusable),
        };
        self.store_answers();
        let (in_force, _) = self.register.in_force();
        let reached = in_force.reached_by(&person.groups);
        let starred = starred
            .into_iter()
            .filter(|favourite| reached.iter().any(|(machine, _)| is_there(machine, favourite)))
            .map(|favourite| {
                Json::object([
                    ("machine", favourite.machine.as_str().into()),
                    ("program", favourite.program.as_deref().map_or(Json::Null, Json::from)),
                ])
            })
            .collect();
        says(true, starred)
    }

    /// Stars a machine or a program for whoever asks, or takes the star away: only
    /// something they reach.
    async fn star(&self, request: &Request<Incoming>) -> Answer {
        let Some((signing, person)) = self.signed_in(request) else {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        };
        if !from_aways_page(request, signing) {
            return plain(StatusCode::FORBIDDEN, "Only Away's own pages change what is starred.\n");
        }
        let named = read_form(request.uri().query().unwrap_or_default()).unwrap_or_default();
        let named =
            |name: &str| named.iter().find(|(its, _)| its == name).map(|(_, value)| value.clone()).filter(|value| !value.is_empty());
        let Some(machine) = named("machine") else {
            return plain(
                StatusCode::BAD_REQUEST,
                "A star is for a machine, named as machine=, or for a program of it, named as program= too.\n",
            );
        };
        let favourite = Favourite { machine, program: named("program") };
        let (in_force, _) = self.register.in_force();
        if !in_force.reached_by(&person.groups).iter().any(|(machine, _)| is_there(machine, &favourite)) {
            return plain(StatusCode::NOT_FOUND, "Nothing of that name is there for you.\n");
        }
        let Some(store) = &self.store else {
            return plain(StatusCode::SERVICE_UNAVAILABLE, "Away keeps nothing here: it is given no database.\n");
        };
        match store.star(&person.subject, &favourite, *request.method() == Method::PUT).await {
            Ok(()) => {
                self.store_answers();
                answer(StatusCode::OK, "application/json", "{}")
            }
            Err(unusable) => self.kept_nothing(&unusable),
        }
    }

    /// Asks to open a machine's desktop, or one of its programs, for whoever asks. The
    /// record is written before anything is opened, and nothing is opened where it can't
    /// be written. The answer is the ticket that the page's connection to the gateway
    /// begins with.
    async fn open(&self, request: &Request<Incoming>) -> Answer {
        let Some((signing, person)) = self.signed_in(request) else {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        };
        if !from_aways_page(request, signing) {
            return plain(StatusCode::FORBIDDEN, "Only Away's own pages open a machine.\n");
        }
        let Some(sign_in) = cookie(request, SIGNED_IN) else {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        };
        let named = read_form(request.uri().query().unwrap_or_default()).unwrap_or_default();
        let Some(name) = named.iter().find(|(its, value)| its == "machine" && !value.is_empty()).map(|(_, value)| value.as_str()) else {
            return plain(StatusCode::BAD_REQUEST, "A machine is opened by its name, as machine=.\n");
        };
        let (in_force, _) = self.register.in_force();
        let reached = in_force.reached_by(&person.groups);
        let Some((machine, _)) = reached.iter().find(|(machine, _)| machine.name == name) else {
            return plain(StatusCode::NOT_FOUND, "Nothing of that name is there for you.\n");
        };
        if machine.signs_in == SignsIn::RestrictedAdmin {
            return plain(StatusCode::FORBIDDEN, "This desktop opens in Windows Remote Desktop with Restricted Admin.\n");
        }
        let methods: Vec<_> = named.iter().filter(|(key, _)| key == "signs_in").collect();
        if methods.len() > 1 {
            return plain(StatusCode::BAD_REQUEST, "Choose one sign-in method.\n");
        }
        let Some(method) = machine.signs_in.select(methods.first().map(|(_, value)| value.as_str())) else {
            return plain(StatusCode::FORBIDDEN, "This sign-in method is not allowed for this machine.\n");
        };
        let themselves = method == SignsIn::Themselves;
        let restricted_admin = method == SignsIn::RestrictedAdminSso;
        let kept = if method == SignsIn::Kept { machine.kept.clone() } else { None };
        // what Away opens so far: a desktop, over RDP or over VNC, of one machine or of a
        // farm's collection, and the programs of a Windows machine
        let asked_for = named.iter().find(|(its, value)| its == "program" && !value.is_empty()).map(|(_, value)| value.as_str());
        // a session of programs the person left running is picked up with none started
        let picks_up = named.iter().any(|(its, value)| its == "picks_up" && value == "1");
        let (over, port, program) = match asked_for {
            None if picks_up => {
                if machine.programs.is_empty() {
                    return plain(StatusCode::NOT_FOUND, "This machine has no programs to pick up.\n");
                }
                // where the farm's machines say that nothing is left running there, the farm
                // would begin an empty session, and keep it
                if self.left_programs_on(&person, machine).await == Some(false) {
                    return plain(StatusCode::NOT_FOUND, "Nothing is left running there for you.\n");
                }
                let port = match machine.desktop {
                    Some((Over::Rdp, port)) => port,
                    _ => 3389,
                };
                (Over::Rdp, port, Some((String::new(), String::new())))
            }
            None => {
                let Some((over, port)) = machine.desktop else {
                    return plain(
                        StatusCode::NOT_IMPLEMENTED,
                        "Away opens desktops and programs so far, and this machine offers neither.\n",
                    );
                };
                (over, port, None)
            }
            Some(asked_for) => {
                let Some(program) = machine.programs.iter().find(|program| program.name == asked_for) else {
                    return plain(StatusCode::NOT_FOUND, "Nothing of that name is there for you.\n");
                };
                // a program is started where the machine's desktop is opened
                let port = match machine.desktop {
                    Some((Over::Rdp, port)) => port,
                    _ => 3389,
                };
                (Over::Rdp, port, Some((program.name.clone(), program.run.clone())))
            }
        };
        if !self.records.are_kept() {
            return plain(StatusCode::SERVICE_UNAVAILABLE, "Away opens no machine here: it is given no database to keep its records in.\n");
        }
        let session = match Records::key() {
            Ok(session) => session,
            Err(why) => {
                self.part.lines.error("a session could not be begun", &[("why", why.as_str().into())]);
                return plain(StatusCode::INTERNAL_SERVER_ERROR, "The session could not be begun.\n");
            }
        };
        let record = Record {
            key: session.clone(),
            kind: "session-asked".to_string(),
            person: Some((person.subject.clone(), person.name.clone())),
            machine: Some(machine.name.clone()),
            details: Json::object([
                (
                    "way",
                    match &program {
                        Some((name, _)) if name.is_empty() => "picks-up",
                        Some(_) => "program",
                        None => "desktop",
                    }
                    .into(),
                ),
                ("program", program.as_ref().map_or(Json::Null, |(name, _)| name.as_str().into())),
                ("address", machine.address.as_str().into()),
                ("port", u64::from(port).into()),
                ("over", over.written().into()),
                ("signs_in", way_of_signing_in(restricted_admin, themselves, kept.as_deref()).into()),
                ("clipboard", machine.clipboard.word().into()),
            ]),
        };
        // no connection is made without its record
        if let Err(unusable) = self.records.add(&record).await {
            let _ = self.kept_nothing(&unusable);
            return plain(
                StatusCode::SERVICE_UNAVAILABLE,
                "No machine is opened without a record, and the record can't be written right now.\n",
            );
        }
        self.store_answers();
        let asked = Asked {
            input: machine.input_for(&person.groups),
            console: machine.console.clone(),
            session: session.clone(),
            person,
            sign_in: sign_in.to_string(),
            machine: machine.name.clone(),
            address: machine.address.clone(),
            port,
            over,
            collection: machine.collection.clone(),
            served_by: machine.served_by.clone(),
            themselves,
            restricted_admin,
            kept,
            clipboard: machine.clipboard,
            program,
            at: time::now().as_secs(),
        };
        if !self.bind_mcp(&named, &asked) {
            return plain(StatusCode::FORBIDDEN, "The request to open this session is not authorised.\n");
        }
        match self.sessions.ask(asked) {
            Ok(ticket) => answer(
                StatusCode::OK,
                "application/json",
                Json::object([("session", session.as_str().into()), ("ticket", ticket.as_str().into())]).write(),
            ),
            Err(why) => {
                self.part.lines.error("a session could not be begun", &[("why", why.as_str().into())]);
                plain(StatusCode::INTERNAL_SERVER_ERROR, "The session could not be begun.\n")
            }
        }
    }

    /// Answers the gateway, on the address no browser reaches.
    pub async fn answer_internal(&self, request: Request<Incoming>) -> Answer {
        if request.method() != Method::POST {
            return plain(StatusCode::METHOD_NOT_ALLOWED, "This address only answers POST.\n");
        }
        let path = request.uri().path().to_string();
        let said = match carried(request, 16 * 1024).await.and_then(|sent| read_form(std::str::from_utf8(&sent).ok()?)) {
            Some(said) => said,
            None => return plain(StatusCode::BAD_REQUEST, "What is said here is said as a form.\n"),
        };
        let said = |name: &str| said.iter().find(|(its, _)| its == name).map(|(_, value)| value.as_str());
        match path.as_str() {
            "/internal/take" => {
                let taken = said("ticket")
                    .zip(said("sign_in"))
                    .and_then(|(ticket, sign_in)| self.sessions.take(ticket, sign_in, time::now().as_secs()));
                let Some(asked) = taken else { return plain(StatusCode::NOT_FOUND, "No session is asked for with this ticket.\n") };
                // A pending ticket cannot outlive a management policy or target change.
                let (in_force, _) = self.register.in_force();
                let current = in_force.machines.iter().find(|machine| machine.name == asked.machine);
                let method = way_of_signing_in(asked.restricted_admin, asked.themselves, asked.kept.as_deref());
                let allowed = current.is_some_and(|machine| {
                    machine.signs_in.select(Some(method)).is_some()
                        && machine.kept == asked.kept
                        && machine.console == asked.console
                        && machine.input_for(&asked.person.groups) == asked.input
                        && machine.address == asked.address
                        && machine.collection == asked.collection
                        && machine.served_by == asked.served_by
                        && (match &asked.program {
                            None => machine.desktop == Some((asked.over, asked.port)),
                            Some(program) => offers_program(machine, program, asked.port),
                        })
                        && in_force.reached_by(&asked.person.groups).iter().any(|(allowed, _)| allowed.name == asked.machine)
                });
                if !allowed {
                    self.sessions.end(&asked.session);
                    self.mcp_ended(&asked.session);
                    return plain(StatusCode::NOT_FOUND, "No session is asked for with this ticket.\n");
                }
                self.count_sessions();
                let says = Json::object([
                    ("session", asked.session.as_str().into()),
                    (
                        "person",
                        Json::object([("subject", asked.person.subject.as_str().into()), ("name", asked.person.name.as_str().into())]),
                    ),
                    (
                        "machine",
                        Json::object([
                            ("name", asked.machine.as_str().into()),
                            ("address", asked.address.as_str().into()),
                            ("port", u64::from(asked.port).into()),
                            ("collection", asked.collection.as_deref().map_or(Json::Null, Json::from)),
                            ("served_by", Json::List(asked.served_by.iter().map(|served| served.as_str().into()).collect())),
                            ("signs_in", method.into()),
                            ("clipboard", asked.clipboard.word().into()),
                            ("over", asked.over.written().into()),
                            ("input", asked.input.into()),
                            (
                                "console",
                                asked.console.as_ref().map_or(Json::Null, |c| {
                                    Json::object([
                                        ("name", c.name.as_str().into()),
                                        ("account", c.account.as_str().into()),
                                        ("pin", c.pin.as_str().into()),
                                    ])
                                }),
                            ),
                            (
                                "program",
                                asked.program.as_ref().map_or(Json::Null, |(name, run)| {
                                    Json::object([("name", name.as_str().into()), ("run", run.as_str().into())])
                                }),
                            ),
                        ]),
                    ),
                ]);
                answer(StatusCode::OK, "application/json", says.write())
            }
            "/internal/mcp-takeover" => self.mcp_takeover(said("session"), said("grant")).await,
            "/internal/told" => self.told(&said).await,
            "/internal/start" => self.start(said("session"), said("program")).await,
            "/internal/vouch" => self.vouch(said("session")).await,
            _ => plain(StatusCode::NOT_FOUND, "Nothing is at this address.\n"),
        }
    }

    /// Answers for a session that runs, to the issuer: whose it is, on which machine,
    /// and what the sign-in service signs about that person at this moment. The
    /// person's sign-in is renewed for it, so that what is handed over is new, and the
    /// issuer checks the signature for itself
    /// ([ADR-0007](../../../spec/architecture/decisions/0007-short-lived-certificates.md)).
    /// A session that doesn't run, and a person whose sign-in has run out, get nothing.
    async fn vouch(&self, session: Option<&str>) -> Answer {
        let Some(session) = session else { return plain(StatusCode::BAD_REQUEST, "A session is named, as session=.\n") };
        let Some(running) = self.sessions.running(session) else { return plain(StatusCode::NOT_FOUND, "No session of that name runs.\n") };
        let Some(signing) = &self.signing else { return plain(StatusCode::NOT_FOUND, "Nobody is signed in here.\n") };
        let now = time::now().as_secs();
        let renewing = signing.renewing.lock().await;
        let Some(renewal) = signing.sign_ins.renewal_of(&running.sign_in) else {
            return plain(StatusCode::FORBIDDEN, "The person's sign-in has run out.\n");
        };
        let signed = match signing.service.renew(&renewal, now).await {
            Ok(signed) => signed,
            Err(Failed::Refused(why)) => {
                signing.sign_ins.refused(&running.sign_in);
                self.part.lines.info("a sign-in ran out", &[("details", (&why).into())]);
                return plain(StatusCode::FORBIDDEN, "The person's sign-in has run out.\n");
            }
            Err(Failed::NoAnswer(why) | Failed::Unusable(why)) => {
                self.part.lines.warn("a sign-in could not be renewed", &[("details", (&why).into())]);
                return plain(StatusCode::BAD_GATEWAY, "The sign-in service did not sign anew who this person is.\n");
            }
        };
        signing.sign_ins.renewed(&running.sign_in, &signed, (&signing.told.groups_entry, &signing.told.account_entry), now);
        drop(renewing);
        // whoever the service now says this is has to be the person the session is of
        let still_them = signing
            .sign_ins
            .who(&running.sign_in, now)
            .is_some_and(|(person, ran_out)| !ran_out && person.subject == running.person.subject);
        let (true, Some(token)) = (still_them, &signed.token) else {
            return plain(StatusCode::FORBIDDEN, "The sign-in service did not sign anew who this person is.\n");
        };
        let method = way_of_signing_in(running.restricted_admin, running.themselves, running.kept.as_deref());
        let (in_force, _) = self.register.in_force();
        let allowed = signing.sign_ins.who(&running.sign_in, now).is_some_and(|(person, expired)| {
            !expired
                && in_force.reached_by(&person.groups).iter().any(|(machine, _)| {
                    machine.name == running.machine
                        && machine.signs_in.select(Some(method)).is_some()
                        && machine.kept == running.kept
                        && machine.console == running.console
                        && machine.input_for(&person.groups) == running.input
                        && machine.address == running.address
                        && machine.collection == running.collection
                        && machine.served_by == running.served_by
                        && (match &running.program {
                            // a desktop over VNC is answered for where a kept secret signs in on it
                            None => machine.desktop.is_some_and(|(over, port)| {
                                over == running.over && port == running.port && (over == Over::Rdp || running.kept.is_some())
                            }),
                            Some(program) => offers_program(machine, program, running.port),
                        })
                })
        });
        if !allowed {
            return plain(StatusCode::FORBIDDEN, "The refreshed sign-in or current policy no longer authorizes this session.\n");
        }
        let says = Json::object([
            ("session", session.into()),
            ("subject", running.person.subject.as_str().into()),
            ("machine", running.machine.as_str().into()),
            ("signs_in", method.into()),
            (
                "targets",
                Json::List(
                    std::iter::once(format!("{}:{}", running.address, running.port))
                        .chain(running.served_by.iter().cloned())
                        .map(Json::from)
                        .collect(),
                ),
            ),
            ("kept", running.kept.as_deref().map_or(Json::Null, Json::from)),
            ("token", token.expose().into()),
        ]);
        // the secret Away keeps for the machine, sealed as it is kept, for the issuer to open
        let sealed = match (&running.kept, &self.store) {
            (Some(name), Some(store)) => match store.sealed_secret(name).await {
                Ok(sealed) => sealed,
                Err(unusable) => return self.kept_nothing(&unusable),
            },
            _ => None,
        };
        let says = match (says, sealed) {
            (Json::Object(mut fields), Some(sealed)) => {
                fields.push(("kept_sealed".to_string(), away_part::base64::ordinary(&sealed).into()));
                Json::Object(fields)
            }
            (says, _) => says,
        };
        answer(StatusCode::OK, "application/json", says.write())
    }

    /// Whether a person administers Away.
    fn administers(signing: &Signing, person: &Person) -> bool {
        person.groups.iter().any(|group| signing.told.administrators.contains(group))
    }

    /// The secrets Away keeps for machines, for those who administer it: each name that a
    /// machine names or that is kept, with the machines that name it, and since when and
    /// by whom one is kept; and the key a browser seals a new one to. Nothing of a secret
    /// itself, sealed or not, ever leaves the server.
    async fn kept_secrets(&self, request: &Request<Incoming>) -> Answer {
        let Some((signing, person)) = self.signed_in(request) else {
            return plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n");
        };
        if !Self::administers(signing, &person) {
            return plain(StatusCode::FORBIDDEN, "This is for those who administer Away.\n");
        }
        let kept = match &self.store {
            Some(store) => match store.kept_secrets().await {
                Ok(kept) => kept,
                Err(unusable) => return self.kept_nothing(&unusable),
            },
            None => Vec::new(),
        };
        let (in_force, _) = self.register.in_force();
        let mut named: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
        for machine in &in_force.machines {
            if let Some(name) = &machine.kept {
                named.entry(name.clone()).or_default().push(machine.name.clone());
            }
        }
        for one in &kept {
            named.entry(one.name.clone()).or_default();
        }
        let secrets = named.into_iter().map(|(name, machines)| {
            let held = kept.iter().find(|one| one.name == name);
            Json::object([
                ("name", name.as_str().into()),
                ("machines", Json::List(machines.iter().map(|machine| machine.as_str().into()).collect())),
                ("kept", held.is_some().into()),
                ("since", held.map_or(Json::Null, |held| u64::try_from(held.since).unwrap_or(0).into())),
                ("by", held.map_or(Json::Null, |held| held.by.as_str().into())),
                ("sealed_to", held.map_or(Json::Null, |held| held.key.as_str().into())),
            ])
        });
        let key = self.keeping.as_ref().map_or(Json::Null, |keeping| {
            Json::object([("name", keeping.name.as_str().into()), ("public", away_part::base64::ordinary(&keeping.public).into())])
        });
        let says = Json::object([
            ("keeps", (self.store.is_some() && self.keeping.is_some()).into()),
            ("key", key),
            ("secrets", Json::List(secrets.collect())),
        ]);
        answer(StatusCode::OK, "application/json", says.write())
    }

    /// Who may change what Away keeps for machines, and the secret's name: an administrator,
    /// on one of Away's own pages, with a name a machine's entry may give.
    fn may_keep<'a>(
        &'a self,
        request: &Request<Incoming>,
    ) -> Result<(Person, String, &'a Store, &'a crate::keeping::Keeping), Box<Answer>> {
        let Some((signing, person)) = self.signed_in(request) else {
            return Err(Box::new(plain(StatusCode::UNAUTHORIZED, "This is for people who are signed in.\n")));
        };
        if !from_aways_page(request, signing) {
            return Err(Box::new(plain(StatusCode::FORBIDDEN, "Only Away's own pages change what Away keeps.\n")));
        }
        if !Self::administers(signing, &person) {
            return Err(Box::new(plain(StatusCode::FORBIDDEN, "This is for those who administer Away.\n")));
        }
        let named = read_form(request.uri().query().unwrap_or_default()).unwrap_or_default();
        let Some(name) =
            named.iter().find(|(its, _)| its == "name").map(|(_, name)| name.clone()).filter(|name| crate::register::is_a_kept_name(name))
        else {
            return Err(Box::new(plain(
                StatusCode::BAD_REQUEST,
                "A kept secret is named as name=: letters, digits and - _ ., 63 of them at most.\n",
            )));
        };
        let (Some(store), Some(keeping)) = (self.store.as_deref(), self.keeping.as_ref()) else {
            return Err(Box::new(plain(
                StatusCode::SERVICE_UNAVAILABLE,
                "Away keeps no secrets for machines here: it is given no database or no key to seal them to.\n",
            )));
        };
        Ok((person, name, store, keeping))
    }

    /// Keeps a secret for machines, as an administrator's browser sealed it to the
    /// issuer's key, in place of one kept under that name before. The record says who
    /// and which, and nothing of the secret.
    pub async fn keep(&self, request: Request<Incoming>) -> Answer {
        let (person, name, store, keeping) = match self.may_keep(&request) {
            Ok(may) => may,
            Err(refused) => return *refused,
        };
        let Some(sealed) =
            carried(request, away_part::sealed::LONGEST + 1).await.filter(|sealed| sealed.len() <= away_part::sealed::LONGEST)
        else {
            return plain(StatusCode::BAD_REQUEST, "What is kept is a secret sealed to the issuer's key, as Away's pages seal it.\n");
        };
        let Some(parts) = away_part::sealed::read(&sealed) else {
            return plain(StatusCode::BAD_REQUEST, "What is kept is a secret sealed to the issuer's key, as Away's pages seal it.\n");
        };
        if away_part::sealed::written(&parts.key) != keeping.name {
            return plain(StatusCode::CONFLICT, "The secret is sealed to another key than the issuer's: seal it anew.\n");
        }
        if let Err(unusable) = store.keep_secret(&name, &sealed, &keeping.name, (&person.subject, &person.name)).await {
            return self.kept_nothing(&unusable);
        }
        self.kept_record(&person, "kept-secret-set", Json::object([("name", name.as_str().into()), ("key", keeping.name.as_str().into())]))
            .await;
        answer(StatusCode::OK, "application/json", "{}")
    }

    /// Keeps a secret for machines no more.
    async fn forget(&self, request: &Request<Incoming>) -> Answer {
        let (person, name, store, _) = match self.may_keep(request) {
            Ok(may) => may,
            Err(refused) => return *refused,
        };
        match store.forget_secret(&name).await {
            Ok(true) => {
                self.kept_record(&person, "kept-secret-removed", Json::object([("name", name.as_str().into())])).await;
                answer(StatusCode::OK, "application/json", "{}")
            }
            Ok(false) => plain(StatusCode::NOT_FOUND, "No secret of that name is kept.\n"),
            Err(unusable) => self.kept_nothing(&unusable),
        }
    }

    /// The record of a change to what Away keeps for machines.
    async fn kept_record(&self, person: &Person, kind: &str, details: Json) {
        let Ok(key) = Records::key() else { return };
        let record =
            Record { key, kind: kind.to_string(), person: Some((person.subject.clone(), person.name.clone())), machine: None, details };
        if let Err(unusable) = self.records.add(&record).await {
            let _ = self.kept_nothing(&unusable);
        }
    }

    /// Answers the gateway that asks for another program of the machine in a session that
    /// runs, by the name Away gives it: what the machine is asked to start, where the
    /// person may open that program there as their sign-in says now. The record that it
    /// was asked for is written first, as for every session.
    async fn start(&self, session: Option<&str>, program: Option<&str>) -> Answer {
        let (Some(session), Some(name)) = (session, program.filter(|program| !program.is_empty())) else {
            return plain(StatusCode::BAD_REQUEST, "A program is asked for in a session, as session= and program=.\n");
        };
        let Some(running) = self.sessions.running(session) else { return plain(StatusCode::NOT_FOUND, "No session of that name runs.\n") };
        let Some(signing) = &self.signing else { return plain(StatusCode::NOT_FOUND, "Nobody is signed in here.\n") };
        // the person as their sign-in says now: one that ran out opens nothing more
        let person = match signing.sign_ins.who(&running.sign_in, time::now().as_secs()) {
            Some((person, false)) if person.subject == running.person.subject => person,
            _ => return plain(StatusCode::FORBIDDEN, "The person's sign-in has run out.\n"),
        };
        let (in_force, _) = self.register.in_force();
        let reached = in_force.reached_by(&person.groups);
        let program = reached
            .iter()
            .find(|(machine, _)| machine.name == running.machine)
            .and_then(|(machine, _)| machine.programs.iter().find(|program| program.name == name));
        let Some(program) = program else { return plain(StatusCode::NOT_FOUND, "Nothing of that name is there for you.\n") };
        let key = match Records::key() {
            Ok(key) => key,
            Err(why) => {
                self.part.lines.error("a program could not be asked for", &[("why", why.as_str().into())]);
                return plain(StatusCode::INTERNAL_SERVER_ERROR, "The program could not be asked for.\n");
            }
        };
        let record = Record {
            key: format!("{session}-started-{key}"),
            kind: "session-started".to_string(),
            person: Some((person.subject.clone(), person.name.clone())),
            machine: Some(running.machine.clone()),
            details: Json::object([("session", session.into()), ("program", program.name.as_str().into())]),
        };
        // no program is started without its record
        if let Err(unusable) = self.records.add(&record).await {
            let _ = self.kept_nothing(&unusable);
            return plain(
                StatusCode::SERVICE_UNAVAILABLE,
                "No program is started without a record, and the record can't be written right now.\n",
            );
        }
        self.store_answers();
        let says = Json::object([("program", program.name.as_str().into()), ("run", program.run.as_str().into())]);
        answer(StatusCode::OK, "application/json", says.write())
    }

    /// Takes what the gateway says became of a session.
    async fn told<'said>(&self, said: &impl Fn(&str) -> Option<&'said str>) -> Answer {
        let Some(session) = said("session") else { return plain(StatusCode::BAD_REQUEST, "A session is named, as session=.\n") };
        let Some(running) = self.sessions.running(session) else { return plain(StatusCode::NOT_FOUND, "No session of that name runs.\n") };
        let record = |kind: &str, details: Json| Record {
            key: format!("{session}-{kind}"),
            kind: format!("session-{kind}"),
            person: Some((running.person.subject.clone(), running.person.name.clone())),
            machine: Some(running.machine.clone()),
            details,
        };
        let text = |name: &str| Json::from(said(name).unwrap_or_default());
        let count = |name: &str| Json::from(said(name).and_then(|count| count.parse::<u64>().ok()).unwrap_or(0));
        match said("what") {
            // what the machine showed of itself: kept the first time, and compared ever after
            Some("identity") => {
                let (Some(at), Some(shows)) = (said("at"), said("shows")) else {
                    return plain(
                        StatusCode::BAD_REQUEST,
                        "A machine's identity is said with where it was reached, as at=, and what it shows, as shows=.\n",
                    );
                };
                let Some(store) = &self.store else {
                    return plain(StatusCode::SERVICE_UNAVAILABLE, "Away keeps nothing here: it is given no database.\n");
                };
                match store.identity(at, shows).await {
                    Ok(known) if known == shows => answer(StatusCode::OK, "application/json", "{}"),
                    Ok(_) => plain(StatusCode::CONFLICT, "The machine shows another identity than the one Away knows.\n"),
                    Err(unusable) => self.kept_nothing(&unusable),
                }
            }
            Some("opened") => {
                let mut details = vec![
                    ("session".to_string(), Json::from(session)),
                    ("width".to_string(), count("width")),
                    ("height".to_string(), count("height")),
                ];
                // the machine a farm's broker chose for it, where one did
                details.extend(said("served_by").map(|served_by| ("served_by".to_string(), Json::from(served_by))));
                match self.records.add(&record("opened", Json::Object(details))).await {
                    Ok(()) => answer(StatusCode::OK, "application/json", "{}"),
                    Err(unusable) => self.kept_nothing(&unusable),
                }
            }
            // a sign-in the issuer made on the machine for the person: kept before the
            // issuer hands out what signs them in, and not handed out where it can't be kept
            Some("signed-in") => {
                let (Some(account), Some(number)) =
                    (said("as").filter(|said| !said.is_empty()), said("number").filter(|said| !said.is_empty()))
                else {
                    return plain(
                        StatusCode::BAD_REQUEST,
                        "A sign-in that was made is said with the account, as as=, and the certificate's number, as number=.\n",
                    );
                };
                let details = Json::object([
                    ("session", session.into()),
                    ("as", account.into()),
                    ("number", number.into()),
                    ("until", count("until")),
                ]);
                let record = Record { key: format!("{session}-signed-in-{number}"), ..record("signed-in", details) };
                match self.records.add(&record).await {
                    Ok(()) => answer(StatusCode::OK, "application/json", "{}"),
                    Err(unusable) => self.kept_nothing(&unusable),
                }
            }
            // the issuer handed out the secret kept for the machine: which one, by its name
            Some("kept-secret") => {
                let Some(kept) = said("kept").filter(|kept| crate::register::is_a_kept_name(kept)) else {
                    return plain(StatusCode::BAD_REQUEST, "A kept secret that was handed out is said by its name, as kept=.\n");
                };
                let details = Json::object([("session", session.into()), ("kept", kept.into())]);
                match self.records.add(&record("kept-secret", details)).await {
                    Ok(()) => answer(StatusCode::OK, "application/json", "{}"),
                    Err(unusable) => self.kept_nothing(&unusable),
                }
            }
            // a file that passed between the person's device and the machine: which one,
            // how large, and which way, and nothing of what is in it
            Some("file") => {
                let details = Json::object([
                    ("session", session.into()),
                    ("name", text("name")),
                    ("size", count("size")),
                    ("direction", text("direction")),
                ]);
                let record = Record { key: format!("{session}-file-{}", said("number").unwrap_or_default()), ..record("file", details) };
                match self.records.add(&record).await {
                    Ok(()) => answer(StatusCode::OK, "application/json", "{}"),
                    Err(unusable) => self.kept_nothing(&unusable),
                }
            }
            Some(what @ ("failed" | "ended")) => {
                self.sessions.end(session);
                self.mcp_ended(session);
                self.count_sessions();
                let seconds = time::now().as_secs().saturating_sub(running.since);
                let details = match what {
                    "failed" => Json::object([
                        ("session", session.into()),
                        ("step", text("step")),
                        ("why", text("why")),
                        ("details", text("details")),
                    ]),
                    _ => Json::object([("session", session.into()), ("why", text("why")), ("seconds", seconds.into())]),
                };
                let record = record(what, details);
                // the session is over whether its end can be written or not: where it can't, it is on the output at least
                if let Err(unusable) = self.records.add(&record).await {
                    let (why, details) = (unusable.to_string(), record.details.write());
                    self.part.lines.warn(
                        "the end of a session could not be kept as a record",
                        &[("why", why.as_str().into()), ("kind", record.kind.as_str().into()), ("details", details.as_str().into())],
                    );
                }
                answer(StatusCode::OK, "application/json", "{}")
            }
            _ => plain(StatusCode::BAD_REQUEST, "What became of a session is one of: identity, opened, signed-in, file, failed, ended.\n"),
        }
    }

    fn count_sessions(&self) {
        self.part.measures.gauge("away_sessions", "The sessions that run.", &[]).set(self.sessions.count() as u64);
    }

    /// The answer where the database gave nothing. Why is written once, and again only
    /// when it is another reason or the database answered in between.
    fn kept_nothing(&self, unusable: &store::Unusable) -> Answer {
        let why = unusable.to_string();
        let mut said = self.said_of_the_store.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if said.as_deref() != Some(why.as_str()) {
            self.part.lines.warn("the database gave nothing", &[("why", why.as_str().into())]);
            *said = Some(why);
        }
        plain(StatusCode::SERVICE_UNAVAILABLE, "What Away keeps can't be reached right now.\n")
    }

    fn store_answers(&self) {
        let mut said = self.said_of_the_store.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if said.take().is_some() {
            self.part.lines.info("the database answers again", &[]);
        }
    }

    /// Ends the sign-in of the browser that asks.
    async fn sign_out(&self, request: &Request<Incoming>) -> Answer {
        let Some(signing) = &self.signing else { return plain(StatusCode::NOT_FOUND, "Nobody is signed in here.\n") };
        if !from_aways_page(request, signing) {
            return plain(StatusCode::FORBIDDEN, "Only Away's own pages sign out.\n");
        }
        if let Some((person, renewal)) = cookie(request, SIGNED_IN).and_then(|name| signing.sign_ins.end(name)) {
            self.revoke_mcp(cookie(request, SIGNED_IN).unwrap_or_default(), &person).await;
            if let Some(renewal) = renewal {
                signing.service.forget(&renewal).await;
            }
            self.part.lines.info("signed out", &[("who", (&person.subject).into())]);
            self.count(signing);
        }
        let mut answer = answer(StatusCode::OK, "application/json", "{}");
        set_cookie(&mut answer, SIGNED_IN, "", 0);
        answer
    }

    /// Keeps why a sign-in failed for the page to say, writes a line, and sends the
    /// browser to that page.
    fn failed(&self, signing: &Signing, browser: &str, failed: Failed, now: u64) -> Answer {
        let why = match failed {
            Failed::NoAnswer(_) => "no-answer",
            Failed::Unusable(_) | Failed::Refused(_) => "unusable",
        };
        self.part.lines.warn("signing in failed", &[("why", why.into()), ("details", failed.details().into())]);
        self.part.measures.counter("away_sign_in_failures_total", "Sign-ins that failed, by what failed.", &[("why", why)]).add_one();
        signing.sign_ins.failed(browser, Failure { why, details: failed.details().to_string() }, now);
        go_to("/?sign-in=failed")
    }

    fn count(&self, signing: &Signing) {
        self.part.measures.gauge("away_sign_ins", "The sign-ins the server holds.", &[]).set(signing.sign_ins.count() as u64);
    }

    /// Renews the sign-ins that are about to run out.
    pub async fn renew(&self) {
        let Some(signing) = &self.signing else { return };
        let now = time::now().as_secs();
        for renewal in signing.sign_ins.forget_old(now) {
            signing.service.forget(&renewal).await;
        }
        self.count(signing);
        for (name, _) in signing.sign_ins.due(now) {
            // one renewal at a time, and with what the sign-in is renewed with at that moment
            let _renewing = signing.renewing.lock().await;
            let Some(renewal) = signing.sign_ins.renewal_of(&name) else { continue };
            match signing.service.renew(&renewal, now).await {
                Ok(signed) => signing.sign_ins.renewed(&name, &signed, (&signing.told.groups_entry, &signing.told.account_entry), now),
                Err(Failed::Refused(why)) => {
                    signing.sign_ins.refused(&name);
                    self.part.lines.info("a sign-in ran out", &[("details", (&why).into())]);
                }
                Err(Failed::NoAnswer(why) | Failed::Unusable(why)) => {
                    signing.sign_ins.unanswered(&name, now);
                    self.part.lines.warn("a sign-in could not be renewed", &[("details", (&why).into())]);
                }
            }
        }
    }

    /// Renews sign-ins as they come due, until the part stops.
    pub async fn keep_renewing(self: Arc<Self>) {
        let Some(every) = self.signing.as_ref().map(|signing| signing.told.looks_every) else { return };
        let mut stop = self.part.stop.clone();
        loop {
            tokio::select! {
                _ = tokio::time::sleep(every) => self.renew().await,
                _ = stop.wait() => return,
            }
        }
    }
}

/// Whether a text names a page of Away's own, and nothing anywhere else.
fn is_a_page(to: &str) -> bool {
    to.starts_with('/')
        && !to.starts_with("//")
        && to.len() <= 2048
        && !to.chars().any(|character| character == '\\' || character.is_control())
}

/// What a cookie of this name holds, in what the browser sent.
fn cookie<'a>(request: &'a Request<Incoming>, name: &str) -> Option<&'a str> {
    request
        .headers()
        .get_all(COOKIE)
        .iter()
        .filter_map(|sent| sent.to_str().ok())
        .flat_map(|sent| sent.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(its, value)| *its == name && !value.is_empty())
        .map(|(_, value)| value)
}

/// Gives the browser a cookie that no script can read, that travels over TLS alone, and
/// that is sent to Away alone. For no seconds at all, the browser forgets it.
fn set_cookie(answer: &mut Answer, name: &str, value: &str, for_seconds: u64) {
    let cookie = format!("{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={for_seconds}");
    if let Ok(cookie) = HeaderValue::from_str(&cookie) {
        answer.headers_mut().append(SET_COOKIE, cookie);
    }
}

/// Sends the browser on to another address.
/// Whether a request that changes something comes from a page of Away's own: only such
/// a page can add the header, and a browser says where a request is from.
fn from_aways_page(request: &Request<Incoming>, signing: &Signing) -> bool {
    let from_elsewhere = request.headers().get(ORIGIN).is_some_and(|origin| origin.as_bytes() != signing.told.public.origin().as_bytes());
    request.headers().get(FROM_AWAYS_PAGE).is_some() && !from_elsewhere
}

/// Whether a machine is what was starred, or offers the program that was.
fn is_there(machine: &crate::register::Machine, favourite: &Favourite) -> bool {
    machine.name == favourite.machine
        && favourite.program.as_ref().is_none_or(|program| machine.programs.iter().any(|offered| offered.name == *program))
}

fn go_to(address: &str) -> Answer {
    let mut answer = plain(StatusCode::SEE_OTHER, "This way.\n");
    let to = HeaderValue::from_str(address).unwrap_or(HeaderValue::from_static("/"));
    answer.headers_mut().insert(LOCATION, to);
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_of_aways_own_is_gone_to_after_signing_in() {
        for page in ["/", "/machines/fin-app-02", "/sessions?open=1", "/a/b#c"] {
            assert!(is_a_page(page), "{page}");
        }
        for elsewhere in [
            "",
            "machines",
            "//elsewhere.example.com",
            "/\\elsewhere.example.com",
            "https://elsewhere.example.com/",
            "/a\r\nx: y",
            "javascript:alert(1)",
        ] {
            assert!(!is_a_page(elsewhere), "{elsewhere:?}");
        }
        assert!(!is_a_page(&format!("/{}", "a".repeat(2048))));
    }
}
