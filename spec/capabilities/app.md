# Around the sessions

A person signs in, chooses a machine and moves between open sessions.
The proposed [MCP tools](../architecture/decisions/0020-sessions-over-mcp.md#tools)
let them share a particular session with an assistant and decide whether
it may send input. [Chapter 18](../screens/console.md) shows the controls.

[How to read the tables](./README.md#how-to-read-it).

<!-- generated: areas -->
## Signing in

Signing in to Away once, and from there on each machine. For the goal [Get in without another password](../goals/README.md#get-in-without-another-password).

| Capability | Who | RDP | VNC | SSH | KVM | SOL | Away | Key |
|---|---|---|---|---|---|---|---|---|
| Sign in through the organisation's identity provider | person | — | — | — | — | — | built | `sign-in` |
| Sign in through an identity provider that speaks SAML only | person | — | — | — | — | — | no | `sign-in-with-saml` |
| Stay signed in while the sign-in renews itself | system | — | — | — | — | — | built | `stay-signed-in` |
| Sign in again when the sign-in has run out, with the open sessions kept | person | — | — | — | — | — | built | `sign-in-again` |
| Sign out, and end the sessions Away opened | person | — | — | — | — | — | built | `sign-out` |
| Be signed in on the machine as oneself, with nothing asked | system | v1 | no | v1 | — | — | — | `be-oneself-on-machine` |
| Be signed in with a name and password or a key that Away keeps for the machine | system | v1 | built | v1 | v1 | v1 | — | `use-kept-secret` |
| Type a name and a password when the machine asks for them | person | built | built | v1 | — | — | — | `type-credentials` |
| Have Away remember what one typed for a machine | person | later | later | later | — | — | — | `remember-typed-credentials` |
| Choose which of one's accounts to be on the machine as | person | later | — | later | — | — | — | `choose-account` |
| Reach file shares and printers from the machine as oneself | system | v1 | — | — | — | — | — | `reach-network-as-oneself` |
| Go on from the machine to a further one with nothing asked | person | no | — | no | — | — | — | `go-on-without-password` |
| Open a locked desktop again with nothing asked | person | v1 | later | — | — | — | — | `unlock-without-password` |
| Be signed in as oneself on a Windows machine that is joined to a cloud directory only | system | later | — | — | — | — | — | `be-oneself-cloud-joined` |
| Check that a machine is the one it claims to be, and refuse one that changed | system | built | later | v1 | v1 | v1 | — | `check-machine-identity` |

- *Sign in through the organisation's identity provider*: over OpenID Connect.
- *Sign in through an identity provider that speaks SAML only*: OpenID Connect is the one way in.
- *Be signed in on the machine as oneself, with nothing asked*: a Windows machine in a domain, and a shell that trusts Away; an ordinary account is enough; VNC knows no identity.
- *Be signed in with a name and password or a key that Away keeps for the machine*: The issuer releases the kept secret to the gateway for one sign-in. Neither the person opening the session nor an MCP client receives it.
- *Go on from the machine to a further one with nothing asked*: the further machine is opened from Away: every connection starts there.

## The frame

What is around every page: the rail, the top bar, the search, and the bar of a session. For the goal [Work on a machine that is somewhere else](../goals/README.md#work-on-a-machine-that-is-somewhere-else).

| Capability | Who | Away | Key |
|---|---|---|---|
| Move between home, the programs, the machines, the open sessions and the settings | person | built | `move-between-views` |
| See the sessions that are open, and go to one | person | v1 | `see-open-sessions` |
| Find a machine by its name from any page | person | v1 | `find-from-anywhere` |
| See which account is signed in | person | built | `see-who-is-signed-in` |
| Reach a session's own controls without leaving it: keys, clipboard, files, size, ending it | person | partial | `use-session-bar` |
| Give the machine the whole window while a session is open | system | built | `give-session-the-window` |
| Use every page around a session with the keyboard alone, and with a screen reader | person | built | `use-without-mouse` |
| Use Away in one's own language | person | later | `choose-language` |
| Be told what happened meanwhile: a session ended, a request was answered | person | later | `see-notices` |
| Use an installed app instead of the browser, on a computer or a phone | person | no | `use-installed-app` |

- *Move between home, the programs, the machines, the open sessions and the settings*: a rail of icons on a wide screen, a bar of icons on a phone.
- *Give the machine the whole window while a session is open*: a session with programs keeps the list of their windows beside them.
- *Use Away in one's own language*: English first.
- *Use an installed app instead of the browser, on a computer or a phone*: People work in the browser, including when they give an MCP client access to a session.

## Finding a machine

The machines a person may reach: the list, its groups, the search, what was used last. For the goal [Know the machines](../goals/README.md#know-the-machines).

| Capability | Who | Away | Key |
|---|---|---|---|
| See the machines one may reach, on a page of their own | person | built | `see-machines` |
| Find a machine by its name, its address or its group | person | built | `search-machines` |
| See the machines in the groups an administrator made | person | built | `see-groups` |
| See the machines used last | person | v1 | `see-last-used` |
| Mark machines and programs as favourites, and see them on home | person | built | `keep-favourites` |
| See what a machine is: its kind, its address, how one gets in | person | built | `see-machine-details` |
| See the programs a Windows machine offers, and open one | person | built | `see-programs` |
| See every program one may open on a page of their own, each as an entry, and find it by its name | person | built | `see-all-programs` |
| Choose a desktop, a program, a shell or the physical console on a machine | person | v1 | `choose-way-in` |
| Open a machine from a link or a bookmark | person | built | `open-by-address` |
| See whether a machine is on and can be reached | person | later | `see-machine-state` |
| Wake a machine that sleeps or is off, and connect once it is up | person | later | `wake-machine` |
| Add a machine of one's own that nobody else sees | person | later | `add-own-machine` |

- *See every program one may open on a page of their own, each as an entry, and find it by its name*: the programs of every machine one reaches, whichever machine offers them.
- *Wake a machine that sleeps or is off, and connect once it is up*: needs a way into the machine's own network segment, or to its hypervisor.

## Working together

Two or more people in one session. For the goal [Look at a machine together](../goals/README.md#look-at-a-machine-together).

| Capability | Who | Away | Key |
|---|---|---|---|
| Invite someone into a running session with a link | person | later | `invite-to-session` |
| Let someone watch without touching | person | later | `let-watch-only` |
| Hand the keyboard and the mouse to someone else, and take them back | person | later | `hand-over-control` |
| See who is in the session | person | later | `see-who-is-there` |
| Join a person's session to help, once they agree | admin | later | `join-to-help` |
| Invite someone who has no account | person | no | `invite-without-account` |

- *Invite someone who has no account*: everyone in a session is known to the identity provider.

## Sessions over MCP

A named client works on behalf of a person. The person can grant it a view of a session and separately let it send input to that session. For the goal [Let an assistant work in a session](../goals/README.md#let-an-assistant-work-in-a-session).

| Capability | Who | RDP | VNC | SSH | KVM | SOL | Away | Key |
|---|---|---|---|---|---|---|---|---|
| List the machines, ways in and sessions the client may use | system | — | — | — | — | — | v1 | `mcp-list` |
| Choose a client, a session or a named machine, a channel and an expiry for Read and Write | person | — | — | — | — | — | v1 | `mcp-grant` |
| Join a session without launching anything or taking its keyboard | system | — | — | — | — | — | v1 | `mcp-attach` |
| Open an approved session for the person and let them join it in the browser | system | — | — | — | — | — | v1 | `mcp-open` |
| Read a current picture of the desktop, published program or physical screen | system | v1 | v1 | — | v1 | — | — | `mcp-read-picture` |
| Read the output of a shell or serial console from a position | system | — | — | v1 | — | v1 | — | `mcp-read-text` |
| Send keys, type text, move the pointer, click, drag and scroll | system | v1 | v1 | — | v1 | — | — | `mcp-write-picture` |
| Write text, line endings and control keys to a shell or serial console | system | — | — | v1 | — | v1 | — | `mcp-write-text` |
| See which client is watching or controlling the session and when access ends | person | — | — | — | — | — | v1 | `mcp-presence` |
| Take back control and let the client continue to read | person | — | — | — | — | — | v1 | `mcp-reclaim` |
| Pause sharing for private input and resume from a fresh view | person | — | — | — | — | — | v1 | `mcp-pause` |
| Release an MCP attachment without ending another participant's connection | system | — | — | — | — | — | v1 | `mcp-disconnect` |
| Stop sharing with the client while continuing to work | person | — | — | — | — | — | v1 | `mcp-stop` |
| Reject repeated or stale input, including after a lost reply | system | — | — | — | — | — | v1 | `mcp-once` |

- *List the machines, ways in and sessions the client may use*: List only what the signed-in person and the client are both allowed to discover.
- *Choose a client, a session or a named machine, a channel and an expiry for Read and Write*: Read permits observation. Write permits input. Opening a new session needs its own permission.
- *Join a session without launching anything or taking its keyboard*: Attach to the same gateway session. Leave the other participants connected when the client disconnects.
- *Open an approved session for the person and let them join it in the browser*: Opening requires Write, control and permission for the named way in. Starting a published program also requires its exact name.
- *Read a current picture of the desktop, published program or physical screen*: Return the permitted view, its size and frame identity. Show when the picture is unavailable.
- *Read the output of a shell or serial console from a position*: Expose only text in the grant. Indicate a gap when older output has fallen out of the buffer.
- *Send keys, type text, move the pointer, click, drag and scroll*: The client names the screen and its current geometry. Never act on coordinates from a different screen.
- *Write text, line endings and control keys to a shell or serial console*: Send input to that session through its terminal. Report acceptance separately from what the program does.
- *See which client is watching or controlling the session and when access ends*: Keep this visible while sharing, including when the session bar is closed.
- *Take back control and let the client continue to read*: One writer at a time. Discard queued client input and release keys and mouse buttons during handover.
- *Pause sharing for private input and resume from a fresh view*: Hide the pause interval from both live reads and history. Resuming requires checking the current view.
- *Release an MCP attachment without ending another participant's connection*: Release any control the client held and leave other attachments in place.
- *Stop sharing with the client while continuing to work*: Stop reads and writes on expiry, loss of permission or withdrawal. A reconnect cannot restore old rights.
- *Reject repeated or stale input, including after a lost reply*: Give each write an identity and order. When delivery is uncertain, observe the session again before deciding what to do.

## One's own settings

What a person sets for themselves. For the goal [Work on a machine that is somewhere else](../goals/README.md#work-on-a-machine-that-is-somewhere-else).

| Capability | Who | Away | Key |
|---|---|---|---|
| Set how one's sessions open: their size, the picture, the keyboard layout | person | v1 | `set-own-defaults` |
| Keep one's settings for one machine apart from the rest | person | later | `set-per-machine` |
| See one's own past sessions | person | later | `see-own-sessions` |
| See and remove what Away remembers for oneself | person | later | `forget-remembered` |
| Report a problem, with what Away knows of the session attached | person | later | `report-problem` |
<!-- end: areas -->
