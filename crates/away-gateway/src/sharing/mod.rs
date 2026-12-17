//! The server's private interface to an already open session. There is no
//! endpoint for creating a connection, fetching a password or running a command.
//! The task holding the machine connection checks every operation at dispatch.
mod action;
mod transport;
pub use transport::Settings;

use crate::machine::{Area, Failure};
use crate::session::{packed, Server, Taken};
use crate::shown::Shown;
use away_part::{base64, json::Json, time};
use away_wire::{Carried, Did, ToBrowser, Window};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, MutexGuard,
};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

type Reply = Result<Json, &'static str>;
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn now() -> u64 {
    time::now().as_secs()
}

#[derive(Clone, Default)]
pub(crate) struct Registry(Arc<Mutex<HashMap<String, Entry>>>);
#[derive(Clone)]
struct Entry {
    subject: String,
    channel: String,
    group: String,
    input: bool,
    send: mpsc::Sender<Call>,
    cursor: Arc<AtomicU64>,
    policy: Arc<Mutex<Policy>>,
}

struct Grant {
    session: String,
    write: bool,
    paused: bool,
    expires: u64,
    start: u64,
    observed: Option<u64>,
}
#[derive(Default)]
struct Policy {
    grants: HashMap<String, Grant>,
    private: std::collections::HashSet<String>,
    // One writer for both channels. A local key in either view invalidates
    // the rights checked by all pending requests, including ones in flight.
    writer: Option<(String, String)>,
    epoch: u64,
}
struct Request {
    session: String,
    subject: String,
    channel: String,
    grant: String,
    operation: String,
    write: bool,
    control: bool,
    expires: u64,
    args: Json,
}
pub(crate) struct Call {
    request: Request,
    epoch: u64,
    reply: oneshot::Sender<Reply>,
}

impl Registry {
    pub(crate) fn join(&self, t: &Taken) -> Live {
        let mut entries = locked(&self.0);
        let group = match &t.console {
            Some(_) => format!("console:{}", t.address.to_ascii_lowercase()),
            None => format!("session:{}", t.session),
        };
        let policy = entries.values().find(|e| e.group == group).map(|e| e.policy.clone()).unwrap_or_default();
        let (send, receive) = mpsc::channel(1);
        let entry =
            Entry { subject: t.subject.clone(), channel: t.channel.clone(), input: t.input, cursor: Arc::default(), group, policy, send };
        entries.insert(t.session.clone(), entry.clone());
        Live {
            registry: self.clone(),
            entry,
            session: t.session.clone(),
            receive,
            revision: 1,
            windows: Json::Null,
            pointer: Json::Null,
            serial: String::new(),
            offset: 0,
        }
    }

    async fn dispatch(&self, r: Request) -> Reply {
        let entry = locked(&self.0).get(&r.session).cloned().ok_or("ended")?;
        if entry.subject.is_empty() || r.subject != entry.subject || r.channel != entry.channel || r.grant.is_empty() {
            return Err("ended");
        }
        let epoch = {
            let mut p = locked(&entry.policy);
            let at = now();
            p.grants.retain(|_, g| g.expires > at);
            if p.writer.as_ref().is_some_and(|(_, id)| !p.grants.contains_key(id)) {
                p.writer = None;
            }
            if r.expires <= at {
                return Err("ended");
            }
            let key = (r.session.clone(), r.grant.clone());
            if p.grants.get(&r.grant).is_some_and(|g| g.session != r.session) {
                return Err("refused");
            }
            match r.operation.as_str() {
                "observe" | "write" => {
                    p.check(&r)?;
                    p.epoch
                }
                "attach" | "control" | "revoke" | "pause" | "resume" | "disconnect" => {
                    let give = matches!(r.operation.as_str(), "attach" | "control") && r.control;
                    if give && (!entry.input || !r.write || p.writer.as_ref().is_some_and(|other| *other != key)) {
                        return Err("no-control");
                    }
                    let id = &r.grant;
                    match r.operation.as_str() {
                        "attach" => {
                            if p.grants.contains_key(id) || p.grants.len() >= 32 || (r.write && !entry.input) {
                                return Err("refused");
                            }
                            let start = if p.private.contains(&r.session) { entry.cursor.load(Ordering::Acquire) } else { 0 };
                            p.grants.insert(
                                id.clone(),
                                Grant {
                                    session: r.session.clone(),
                                    write: r.write,
                                    paused: false,
                                    expires: r.expires,
                                    start,
                                    observed: None,
                                },
                            );
                        }
                        "disconnect" | "revoke" => {
                            p.grants.remove(id);
                        }
                        _ => {
                            if r.operation == "pause" {
                                p.private.insert(r.session.clone());
                            }
                            let g = p.grants.get_mut(id).ok_or("ended")?;
                            g.observed = None;
                            if r.expires != g.expires || (give && !g.write) {
                                return Err("refused");
                            }
                            match r.operation.as_str() {
                                "pause" => g.paused = true,
                                "resume" => {
                                    g.paused = false;
                                    g.start = entry.cursor.load(Ordering::Acquire);
                                }
                                _ if g.paused => return Err("paused"),
                                _ => {}
                            }
                        }
                    }
                    if give {
                        p.writer = Some(key);
                    } else if p.writer.as_ref() == Some(&key) {
                        p.writer = None;
                    }
                    p.epoch += 1;
                    return Ok(Json::object([("ok", true.into())]));
                }
                _ => return Err("refused"),
            }
        };
        let writing = r.operation == "write";
        let (reply, result) = oneshot::channel();
        entry.send.try_send(Call { request: r, epoch, reply }).map_err(|_| "busy")?;
        tokio::time::timeout(Duration::from_secs(4), result).await.ok().and_then(Result::ok).unwrap_or(Err(if writing {
            "delivery-unknown"
        } else {
            "ended"
        }))
    }
}
impl Policy {
    fn check(&self, r: &Request) -> Result<bool, &'static str> {
        let g = self.grants.get(&r.grant).ok_or("ended")?;
        if g.session != r.session || g.expires != r.expires || now() >= r.expires {
            return Err("ended");
        }
        if g.paused {
            return Err("paused");
        }
        let writer = self.writer.as_ref().is_some_and(|(s, id)| s == &r.session && id == &r.grant);
        if r.operation == "write" && !(g.write && writer) {
            return Err("no-control");
        }
        Ok(writer)
    }
}

pub(crate) struct Live {
    registry: Registry,
    entry: Entry,
    session: String,
    receive: mpsc::Receiver<Call>,
    revision: u64,
    windows: Json,
    pointer: Json,
    serial: String,
    offset: u64,
}

impl Drop for Live {
    fn drop(&mut self) {
        locked(&self.registry.0).remove(&self.session);
        let mut p = locked(&self.entry.policy);
        p.grants.retain(|_, g| g.session != self.session);
        p.private.remove(&self.session);
        if p.writer.as_ref().is_some_and(|(s, _)| s == &self.session) {
            p.writer = None;
        }
        p.epoch += 1;
    }
}
impl Live {
    pub(crate) fn input(&self) -> bool {
        self.entry.input
    }
    pub(crate) fn changed(&mut self) {
        self.revision += 1;
    }
    pub(crate) async fn next(&mut self) -> Option<Call> {
        self.receive.recv().await
    }
    pub(crate) fn local(&mut self, records: Option<(&Server, &str)>) {
        self.changed();
        let mut p = locked(&self.entry.policy);
        if let Some((session, grant)) = p.writer.take() {
            p.epoch += 1;
            if let Some((server, _)) = records {
                let server = server.clone();
                tokio::spawn(async move {
                    let _ = server.ask("/internal/mcp-takeover", &[("session", &session), ("grant", &grant)]).await;
                });
            }
        }
    }

    pub(crate) fn pointer(&mut self, did: &[Did]) {
        if let Some((x, y)) = did.iter().rev().find_map(|d| match *d {
            Did::Moved { x, y } | Did::Button { x, y, .. } | Did::Wheel { x, y, .. } => Some((x, y)),
            _ => None,
        }) {
            self.pointer = Json::object([("x", u64::from(x).into()), ("y", u64::from(y).into())]);
        }
    }
    pub(crate) fn windows(&mut self, windows: &[Window], in_front: Option<u32>, whole: bool) {
        let value = ToBrowser::Windows { windows, in_front, whole }.write();
        if let Carried::Text(s) = value {
            self.windows = Json::read(&s).unwrap_or(Json::Null);
        }
        self.changed();
    }

    fn check(&self, c: &Call) -> Result<bool, &'static str> {
        let p = locked(&self.entry.policy);
        let writer = p.check(&c.request)?;
        if c.reply.is_closed() || p.epoch != c.epoch {
            return Err("ended");
        }
        if c.request.operation == "write"
            && (c.request.args.text_of("revision") != Some(&self.revision.to_string())
                || p.grants[&c.request.grant].observed != Some(self.revision))
        {
            return Err("stale");
        }
        Ok(writer)
    }
    fn view(&self, c: &Call, fields: Vec<(&str, Json)>) -> Reply {
        let writer = self.check(c)?;
        let mut p = locked(&self.entry.policy);
        if c.epoch != p.epoch {
            return Err("ended");
        }
        p.grants.get_mut(&c.request.grant).ok_or("ended")?.observed = Some(self.revision);
        drop(p);
        let mut entries = vec![
            ("channel", self.entry.channel.as_str().into()),
            ("revision", self.revision.to_string().into()),
            ("time", time::rfc3339(time::now()).into()),
            ("writer", if writer { "client" } else { "person" }.into()),
        ];
        entries.extend(fields);
        Ok(Json::Object(entries.into_iter().map(|(k, v)| (k.into(), v)).collect()))
    }
    pub(crate) async fn graphical<D: Shown>(&mut self, call: Call, desktop: &mut D) -> Result<(), Failure> {
        match self.check(&call) {
            Err(e) => {
                let _ = call.reply.send(Err(e));
                return Ok(());
            }
            Ok(true) => desktop.release().await?,
            Ok(false) => {}
        }
        let picture = desktop.picture();
        let (width, height) = (picture.width, picture.height);
        let result = if call.request.operation == "observe" {
            let area = Area { left: 0, top: 0, width, height };
            if width.saturating_mul(height) > 4096 * 2160 {
                Err("too-large")
            } else if let Some((_, png)) = packed(picture, vec![area]).await.pop().filter(|(_, bytes)| bytes.len() <= 8 * 1024 * 1024) {
                self.view(
                    &call,
                    vec![
                        ("image", base64::ordinary(&png).into()),
                        ("width", (width as u64).into()),
                        ("height", (height as u64).into()),
                        ("pointer", self.pointer.clone()),
                        ("remoteapp", self.windows.clone()),
                        ("cursor", self.revision.to_string().into()),
                    ],
                )
            } else {
                Err("too-large")
            }
        } else if self.entry.channel == "kvm"
            && call.request.args.get("action").and_then(|a| a.text_of("text")).is_some_and(|text| !text.is_ascii())
        {
            Err("bad-action")
        } else if let Some(events) = action::graphical(&call.request.args, width, height, desktop.takes_keys_as_written()) {
            if let Err(e) = self.check(&call) {
                Err(e)
            } else {
                self.changed();
                self.pointer(&events);
                if let Err(failure) = desktop.did(&events).await {
                    let _ = call.reply.send(Err("delivery-unknown"));
                    return Err(failure);
                }
                Ok(accepted())
            }
        } else {
            Err("bad-action")
        };
        let _ = call.reply.send(result);
        Ok(())
    }
    pub(crate) fn output(&mut self, text: &str) {
        self.changed();
        self.serial.push_str(text);
        self.offset += text.len() as u64;
        self.entry.cursor.store(self.offset, Ordering::Release);
        if self.serial.len() > 65536 {
            let remove = self.serial.ceil_char_boundary(self.serial.len() - 65536);
            self.serial.drain(..remove);
        }
    }

    fn transcript(&self, call: &Call) -> Reply {
        let floor = self.offset - self.serial.len() as u64;
        let start = locked(&self.entry.policy).grants.get(&call.request.grant).ok_or("ended")?.start;
        let args = &call.request.args;
        let limit = args.get("limit").and_then(Json::count).unwrap_or(8192).clamp(4, 16384) as usize;
        let after = match args.get("after") {
            None => self.offset.saturating_sub(limit as u64).max(start),
            Some(v) => v.text().and_then(|s| s.parse::<u64>().ok()).ok_or("bad-cursor")?,
        };
        if after > self.offset {
            return Err("bad-cursor");
        }
        let from = self.serial.ceil_char_boundary((after.max(floor).max(start) - floor) as usize);
        let to = self.serial.floor_char_boundary((from + limit).min(self.serial.len()));
        self.view(
            call,
            vec![
                ("text", self.serial[from..to].into()),
                ("cursor", (floor + to as u64).to_string().into()),
                ("gap", (after < floor.max(start)).into()),
                ("more", (to < self.serial.len()).into()),
            ],
        )
    }
    pub(crate) fn serial(&mut self, call: Call) -> Option<(Vec<u8>, oneshot::Sender<Reply>)> {
        let result = match self.check(&call) {
            Err(e) => Err(e),
            Ok(_) if call.request.operation == "observe" => self.transcript(&call),
            Ok(_) => {
                if let Some(bytes) = action::serial(&call.request.args) {
                    self.changed();
                    return Some((bytes, call.reply));
                } else {
                    Err("bad-action")
                }
            }
        };
        let _ = call.reply.send(result);
        None
    }
}
pub(crate) fn accepted() -> Json {
    Json::object([("accepted", true.into())])
}

#[cfg(test)]
mod tests;
