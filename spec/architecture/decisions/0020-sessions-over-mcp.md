# ADR-0020: Sessions over MCP

**Status:** Proposed · 2026-12-17. The endpoint and tools are planned. Package 20 covers discovery, attaching, reading and disconnecting. Package 21 adds opening a session, writing and taking control back.

## Context

A person wants an assistant to see the same error they are looking at.
They may then want it to type a command, click a button or respond to a boot
prompt while they watch. Opening a second desktop might show something else.
Opening the first program again might start a second copy.

[Sessions over MCP](../../capabilities/app.md#sessions-over-mcp) lets a client
of the Model Context Protocol use the person's session. Seeing a session can
disclose everything on it. Sending input can do anything the signed-in
account can do through that screen. The person needs to know which client
has which right and be able to end it immediately.

## Decision

1. **The server offers an optional endpoint at `/mcp`.** It uses
   [Streamable HTTP](https://modelcontextprotocol.io/specification/latest/basic/transports)
   over HTTPS on Away's address and follows
   [MCP authorisation](https://modelcontextprotocol.io/specification/latest/basic/authorization).
   The server publishes protected resource metadata and checks the issuer,
   audience for this endpoint, subject, client, expiry and scopes of the
   OAuth access token on every request. It validates the origin where
   present. The client gets a token of its own for the person. Away refuses
   browser cookies, session tickets and tokens meant for other services
   here. The token goes no further.
2. **The person grants access in Away.** A right to discover a choice
   lets the client ask for access. Away shows the request to the person
   before releasing any view or opening anything. The grant names the
   client, the person's own session or a machine and session to open, the
   channels, the rights and an expiry. The page shows what will be visible.
   A RemoteApp session can show all its windows. Read alone
   lets the client attach and observe. Only the person can add Write
   and give the client control. A grant to open requires both in advance,
   names any program to start and binds to one session as soon as it opens.
   Each call must fit the current machine rules, the client's scopes and
   the person's grant. Missing permission means refusal. The client
   cannot approve, widen or renew its grant.
3. **The gateway owns the session.** The server checks the grant, writes
   the record and calls the gateway over the authenticated internal
   connection. The gateway checks the session, owner, channel and grant
   again before serving a view or applying input. An attachment shares
   the existing connection to the machine. The browser keeps its own
   [session connection](./0004-the-session-and-its-picture.md). Only the
   server speaks MCP. It passes the requested result back without storing
   it. Machine sign-in still goes through the gateway and issuer.

### Tools

The server advertises [tools](https://modelcontextprotocol.io/specification/latest/server/tools)
with closed input schemas. Names below are proposed. Identifiers are opaque
and scoped to the person, client and grant. Possession of one gives no right
on its own.

| Tool and arguments | Result and limits |
|---|---|
| `list_targets(cursor?)` | One page of machine, desktop, program, shell and console choices granted for discovery, with supported channels and effective rights. |
| `list_sessions(cursor?)` | One page of the person's sessions granted for discovery, with their state, channels and current writer. |
| `open_session(target, channel, request_id, program?)` | With Write, control and explicit permission to open, starts the authorised session and returns a handle, state and expiry. Only a named program may be launched. |
| `attach_session(session, channel, request_id)` | Returns a handle to an existing session. A missing session gives `ended`. Attaching never starts a program or a replacement session. |
| `observe(handle, after?, limit?)` | Returns a bounded current view with its channel, revision, time, dimensions, writer and continuation cursor. An unavailable view is marked as such. Supply the cursor in `after` to request changes. |
| `write(handle, revision, request_id, action)` | Sends one bounded action with Write and control. Returns whether input was accepted, refused or delivery is uncertain. Acceptance says nothing about a program's success. |
| `disconnect(handle, request_id)` | Releases this attachment and its control. The person's other connections continue. With nobody attached, Away applies the session's usual disconnect policy. |

| Session | Read through `observe` | Write through `write` |
|---|---|---|
| RDP desktop, RemoteApp, VNC or KVM | A current picture and pointer position. RemoteApp also identifies the visible windows and focus. | A key chord, text typed as keys, or a pointer move, click, drag or scroll in the reported bounds. |
| SSH shell or [Serial](./0019-the-physical-console.md) | The terminal screen and cursor, or a bounded run of new text with a continuation cursor. | A short piece of text or a key, including control keys. Return is an explicit key. |

The gateway uses the [same terminal code](./0005-the-shells-screen-in-the-browser.md)
as the browser for a text view. It treats escape sequences as terminal data.
Pictures and text from a machine are untrusted content and can never grant
permission. A client must treat them as data even when they look like
instructions.

### An interrupted serial write

A person shares only Serial on a split console and hands control to an
assistant. Its first `observe` returns the prompt and revision 12. The
assistant sends `pwd` as text with request number 7 against that revision.
If the response is lost, an identical request 7 returns the original
receipt without typing again. The assistant observes the resulting line
before requesting Return. If the person takes over, the next request is
refused even if the line has stayed the same. The client may still read
Serial until the grant ends. Its handle never reveals the KVM picture.

[Figure 18.8](../../screens/console.md#188-letting-a-client-type-on-serial)
shows the point at which the person can take over.

### Who has control

1. **The person can always take over.** Away shows the client, scope, writer
   and remaining time in the session and sessions list. A session the client
   opens appears there immediately. The person can join it to watch without
   starting a second connection to the machine or relaunching a program.
   There is only one writer for the session, including both panes of a
   physical console. Taking control back or using the local controls
   immediately stops the client's input and leaves its Read grant in place.
   The gateway invalidates outstanding revisions, drops queued input and
   releases held keys and buttons. Only the person can give control back.
   Stopping sharing also ends observation. Neither action waits for the client.
2. **Input follows a current view.** Each handle names one channel. The
   gateway refuses an old or incomplete view, a changed destination, focus
   or size, an out-of-bounds pointer, unsupported keys and input while
   disconnected. It checks again at dispatch. A stale view requires a
   fresh observation. A switch never sends pending input to the new pane.
3. **The person handles private prompts.** Away suspends observation and
   input during its sign-in steps and detected protected prompts. The
   person can pause sharing before entering private information on a
   machine. Away cannot recognise every prompt in pixels or serial text.
   Resuming starts with a fresh view and excludes the intervening history.
4. **A lost response cannot repeat an action.** For each grant the gateway
   accepts increasing request numbers for changes, serialises them and
   keeps a bounded set of receipts. A duplicate gets the same receipt.
   A conflicting or older unknown number is refused. When delivery is
   uncertain the client observes again before deciding what to do. Losing
   that state invalidates the handle. No automatic retry sends input again.
5. **Loss and revocation are explicit.** Limit call rate, result size,
   waiting time and queued work. A lost cursor returns a gap and requires
   a new view. A lost client releases control after a bounded idle time.
   Sign-out, expiry, revocation or loss of a right stops the affected
   calls and invalidates the handles. Fail closed if the grant cannot be
   checked or a required record cannot be written. A person can always
   stop access, including during a failure.

### Validation

Try each row of the session table with both rights. Deny another client,
another person's session, a changed channel and expired access. Lose a reply
after sending a key, change focus before a click and take over while input
is queued. Prove that no key repeats or reaches the wrong session. Inspect
the records and logs with known test data in the picture, text and input.

## Consequences

- The server can see a requested picture or text while returning it. This
  extends [ADR-0003](./0003-three-parts-with-their-own-rights.md) and
  [ADR-0006](./0006-the-sign-in-is-held-by-the-server.md) solely for these
  delegated calls. A client may keep what it has already seen.
- Records identify person, client, grant, session, channel, right, operation,
  time, outcome and reason, including denials, takeover and revocation.
  They exclude tokens, credentials, tool bodies, keys, text and pictures.
- A person taking control stops further input. An action that already
  reached the machine cannot be recalled.

### What this rules out

- No anonymous or unattended installation-wide access. No tool to grant
  access, administer Away, change a rule or read a stored credential.
- No arbitrary destination, separate command runner, clipboard or file
  interface, controller commands, power controls or forced sign-out.
