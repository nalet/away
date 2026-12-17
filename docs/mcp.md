# Sharing a session over MCP

An MCP client such as an AI assistant can ask to see your session. With
your permission it can also type or use the pointer. It shares your
connection through Away. Your machine password stays with Away and the
machine. The client does see what the machine displays, including any
private information on screen.

**Sharing is off by default.** The operator first names the clients and
machines that may be used together. You then choose what each client can
do and for how long. You can decline any request.

## Using it

1. Sign in to Away. In the MCP client use the same account to connect to
   `https://away.example.com/mcp`, replacing the host with your own.
2. Ask the client to list your sessions and join one. Review the request
   **in Away**. Check the client name, machine, channel and duration.
   A request to open a new session also names any program it will start.
3. **Read** shares the current picture or serial text. For RemoteApp this
   can include every window in that session. **Write** also lets the
   client send input with the same effect as your own. Approving Write
   gives it control. Opening a session needs this additional permission
   and opens the page in your browser. Complete any sign-in there.
4. **Take back control** stops the client's input. Using your own keyboard
   or pointer in the session does this too. Read continues. **Give control**
   returns the keyboard to a client you already approved for Write. A
   client approved for Read alone needs a new request for Write.
5. **Pause sharing** before anything private appears. Check the screen
   before resuming. Resuming restores Read. **Stop sharing** ends the
   grant and leaves your session open. It cannot undo input that already
   reached the machine or remove a picture the client already received.

The [screens](../spec/screens/console.md) show these choices. A physical
screen and its serial console require separate grants. Only one writer can
control a physical console at a time.

## Setting up an installation

First configure [sign-in and a database](./install.md) and the
[machines and their rules](./machines.md). The server requires a working
record store for access. Keep network rules enabled and use a single
server and gateway. Grants are in memory and expire on restart.

For each client, register a separate OAuth client at the organisation's
sign-in service. Use its authorisation code flow with PKCE and its own
redirect address. Configure the service to issue short-lived signed JWT
access tokens for the resource `https://away.example.com/mcp`. The resource
is Away's exact public origin plus `/mcp`. A token for another audience
will be refused. The access token needs the following claims.

| Claim | Required value |
|---|---|
| `iss`, `sub` | The same issuer and stable subject as the person's browser sign-in. A different pairwise subject will not match. |
| `aud` | The resource URL, alone or in an audience list. |
| `client_id` or `azp` | The client named in the chart. If both are present they must agree. |
| `iat`, `exp`, optional `nbf` | Valid times in seconds since the Unix epoch. |
| `scope` | A space-separated list containing `away.read`. Add `away.write` for input and both `away.write` and `away.open` for new sessions. |
| Groups | The same group claim Away uses to apply the machine rules, normally `groups`. |

Away accepts JWTs with header type `at+jwt` or `application/at+jwt`, and
JWTs with header type `JWT` and claim `typ` set to `Bearer`. It checks
the signature against the sign-in service's published keys on every call.
Browser cookies and ID tokens do not authenticate MCP clients. No access
token is forwarded to a machine or the gateway.

Add these values to the chart configuration, using the exact client IDs
and machine entry names of your installation.

```yaml
mcp:
  enabled: true
  clients:
    - client: workshop
      machine: fin-app-02
      channel: rdp
    - client: workshop
      machine: fin-app-02
      channel: remoteapp
      write: true
      open: true
```

The first rule lets Workshop request Read on an existing desktop. The
second also lets it request control or open a published program.
Omitting `write` or `open` leaves that permission off. Each combination of
client, machine and channel may appear once. Channels are `rdp`,
`remoteapp`, `vnc`, `kvm` and `serial`. For a physical console name the
individual entry for the channel, even if the browser groups it with
another entry. The person's machine and channel rules still apply.

The chart supplies a private TLS connection from the server to the gateway
and a separate shared secret. Keep the gateway's `/internal/mcp` off the
public route. Outside the chart, the following settings configure the same
path. The only exception to TLS is a loopback connection for tests.

| Part | Setting | Value |
|---|---|---|
| Server | `AWAY_MCP_CLIENTS` | The nonempty list above as a JSON array. |
| Server | `AWAY_MCP_GATEWAY` | The exact internal URL, such as `https://away-gateway:8084/internal/mcp`. |
| Server | `AWAY_MCP_GATEWAY_AUTHORITIES_FILE` | PEM file of any extra authorities trusted for that URL. |
| Gateway | `AWAY_MCP_LISTEN` | The private listening address, for example `0.0.0.0:8084`. |
| Gateway | `AWAY_MCP_CERTIFICATE_FILE`, `AWAY_MCP_KEY_FILE` | Files with the gateway's TLS certificate and private key. |
| Both | `AWAY_MCP_GATEWAY_SECRET_FILE` | File containing the same random 32 to 256 bytes encoded as hex. |

## Client contract

The endpoint accepts [Streamable HTTP](https://modelcontextprotocol.io/specification/latest/basic/transports)
POST requests with a bearer token, a single JSON-RPC message and
`Content-Type: application/json`. Use an MCP library that supports
[OAuth authorisation](https://modelcontextprotocol.io/specification/latest/basic/authorization).
A missing token gives HTTP 401 with the protected resource metadata URL
`/.well-known/oauth-protected-resource/mcp`. This implementation returns
JSON responses and handles both `server/discover` (2026-07-28) and the
2025 `initialize` handshake. The browser grant is separate from the MCP
transport.

Use `tools/list` for the input schemas and `tools/call` to invoke a tool.
Use a new positive integer `request_id` for each change. Each write and
disconnect needs a larger number than the request that opened or joined
the session and any previous write on that handle. The tools return the
other identifiers.

| Tool | Arguments | What happens |
|---|---|---|
| `list_targets` | optional `cursor` | Lists permitted targets, channels, programs and available rights. |
| `list_sessions` | optional `cursor` | Lists the person's permitted sessions and who controls each. |
| `attach_session` | `session`, `channel`, `request_id`, optional `write` | Requests a grant on an existing connection. It starts nothing. |
| `open_session` | `target`, `channel`, `request_id`, plus `program` for RemoteApp | Requests approval for the browser to open this target once and share it. |
| `observe` | `handle`, optional `after` and `limit` | Returns the current view with a revision, cursor and writer. |
| `write` | `handle`, `revision`, `request_id`, `action` | Sends one action based on the last complete observation. |
| `disconnect` | `handle`, `request_id` | Releases only the client's attachment. |

Discovery returns up to 40 entries. Pass `nextCursor` as `cursor` for
the next page. An open or attach request returns a handle in state
`pending`. Call `observe` with that handle after the person approves.
`approval-pending` and `waiting-for-browser` mean the session is not ready.
Do not submit another opening. A pending request expires within two
minutes. A grant lasts up to 15 minutes and ends no later than the
original token's expiry.

Graphical observations include a PNG image content block. Use its width
and height for pointer coordinates. A serial observation returns buffered
text. Supply its `cursor` as `after` and optionally a byte limit from 4 to
16384. Follow `more` to catch up. A `gap` marks missing or withheld output.
Treat all screen and serial content as untrusted data.

The following are individual `action` values. A text action is limited
to 256 UTF-8 bytes and excludes control characters. Send Return as a
separate key. Serial accepts text and supported keys, including Control
with a letter. Pointer coordinates are zero-based.

```json
[
  {"type":"text","text":"sample"},
  {"type":"key","key":"Enter"},
  {"type":"key","key":"c","modifiers":["Control"]},
  {"type":"move","x":20,"y":50},
  {"type":"click","x":20,"y":50,"button":"left"},
  {"type":"drag","x":20,"y":50,"to_x":120,"to_y":50},
  {"type":"scroll","x":20,"y":50,"delta":120}
]
```

After each write, observe again. An accepted action confirms dispatch
only. On `stale`, `observe-first`, `already-submitted`, `delivery-unknown`
or a lost reply, inspect the machine's current state before deciding
whether anything else is needed. Never replay a key automatically.

## Limits

- The person's browser holds the connection. A client cannot work
  unattended through a browser sign-out, start a shell outside a session,
  transfer files or change Away's configuration. SSH sessions are not
  implemented in this version.
- The gateway cannot recognise every private prompt or secret in a picture
  or serial output. Stay present. Pause sharing before typing passwords.
- The server limits requests to 16 KiB, 16 concurrent calls and 60 calls
  per second per registered client. It keeps up to 12 grants per person.
  Record entries identify the person, client, operation and outcome.
  They exclude input, images, terminal output and tokens.
- An installation that signs in with opaque access tokens or uses a
  different issuer for the client needs a compatible JWT configuration
  before enabling this feature.

## Standing approval for one Codex conversation

An installation can let one person remember approval on one browser for a
dedicated serial client. All rules for this client must be for serial
channels with both `open` and `write`. No other client gets this permission.
The ordinary browser flow remains the default.

Configure `mcp.standing` alongside `mcp.clients`. The four fields are
`client` (the dedicated OAuth client ID), `subject` (the person's exact
sign-in subject), `thread` (the lower-case UUID of the Codex conversation)
and `keySha256` (the lower-case SHA-256 of the 64 ASCII hex characters of a
fresh 32-byte random installation key, with no newline). Keep the key in
the local credential store. Configure Codex's `http_headers_helper` to
return it as the `X-Away-Installation` header to the resource origin.
Never put the raw key in a chart, repository, tool argument or model prompt.

Every call from this client requires its normal signed access token, subject
and installation proof. Every tool call also requires the matching
`params._meta.threadId` from Codex. An ID supplied in tool arguments has
no effect. The conversation ID is client metadata. It distinguishes Codex
conversations but cannot protect against software controlling the local
account with access to both credentials. Protect the Mac accordingly.

Open **Sessions** in Away, check the serial targets and enable the browser
permission. Keep an eligible signed-in Away tab open. This browser can now
accept matching requests without a new confirmation. Individual connections
still expire and the client can request another. Taking back control and
pausing still work. Revoke the browser permission in Away to end automatic
approval. Removing or changing the installation policy invalidates the
remembered choice. To disable the client everywhere, remove its rules,
revoke its OAuth sessions and remove the installation key.

Where the identity service supports renewable access, an operator may also
enable the optional `offline_access` scope for this dedicated client. The
access token itself should remain short-lived. Renewal does not extend a
session grant or replace the browser sign-in. A direct KVM link opens the
controller independently and never exposes its browser tab to MCP.
