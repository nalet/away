# Architecture

How Away is built: its components, what each reaches and what each keeps, the
decisions behind them, and which component carries each capability. It is the
fourth part of the specification. The [capabilities](../capabilities/README.md)
say what Away does and for whom, and the [screens](../screens/README.md) what
that looks like; this part says which piece of Away does it.

> **A model of something that is being built.** A component exists when
> [components](./components.md) says *there* of it, and no sooner. A decision
> is a record: Proposed until the owner accepts it by its number, Accepted from
> then on. Some decisions require a proof before other work can build on
> them. The [work packages](../plan/README.md) give the tests for each proof.

## The parts that run

<!-- generated: picture -->
```mermaid
flowchart TB
  subgraph l_browser["In the browser"]
    c_web["the web app"]
    c_session_view["the session view"]
  end
  subgraph l_parts["Away's parts"]
    c_server["the server"]
    c_gateway["the gateway"]
    c_issuer["the issuer"]
  end
  subgraph l_rests["What Away rests on"]
    c_database["the database"]
    c_files["the files"]
  end
  subgraph l_outside["Outside Away"]
    c_sign_in_service["the sign-in service"]
    c_machines["the machines"]
    c_farm_feed["a farm's feed"]
    c_domain["the Windows domain"]
    c_authority["the organisation's authority"]
    c_controller["the management controller"]
    c_mcp_client["the MCP client"]
  end
  c_web -- "loads, calls" --> c_server
  c_web -- "sends to" --> c_sign_in_service
  c_session_view -- "streams" --> c_gateway
  c_server -- "signs in" --> c_sign_in_service
  c_server -- "writes" --> c_database
  c_server -- "reads" --> c_files
  c_server -- "fetches" --> c_farm_feed
  c_server -- "asks" --> c_machines
  c_gateway -- "asks" --> c_issuer
  c_gateway -- "opens" --> c_machines
  c_gateway -- "calls" --> c_domain
  c_issuer -- "fetches" --> c_sign_in_service
  c_issuer -- "asks" --> c_authority
  c_issuer -- "calls" --> c_domain
  c_issuer -- "calls" --> c_server
  c_domain -- "fetches" --> c_server
  c_mcp_client -- "signs in" --> c_sign_in_service
  c_gateway -- "opens" --> c_controller
  c_mcp_client -- "calls" --> c_server
  c_server <-- "calls" --> c_gateway
```
<!-- end: picture -->

A browser reaches Away at one address, through the way in that the cluster
already has. The pages and their requests go to **the server**, and a
session's connection goes to **the gateway**. The gateway opens sessions
on the machines. The server can also ask a farm what it publishes and
[which sessions are open](./decisions/0018-the-farms-machines-say-what-is-open-on-them.md).
When a session needs somebody signed in, the gateway asks **the
issuer**, which checks for itself who is asking and for whom before it signs
anything. Each of the three has its own rights and nothing more
([ADR-0003](./decisions/0003-three-parts-with-their-own-rights.md)).

The picture leaves out what the parts are built from, what builds and ships
them, and the way in itself. It also leaves out what each part has alike: its
own secrets from the cluster, the lines it puts out for the log system, and
the measures the monitoring reads. [Components](./components.md) and
[connections](./connections.md) list all of it.

## How a machine is opened

```mermaid
sequenceDiagram
    participant B as the browser
    participant S as the server
    participant G as the gateway
    participant I as the issuer
    participant M as the machine
    B->>S: open fin-app-02
    S->>S: a rule gives it, and the record is written
    S-->>B: a ticket for this session
    B->>G: the session's connection, with the ticket
    G->>S: takes the session over
    S-->>G: the machine, how people get in, what may pass
    G->>M: reaches it, and checks who it is
    G->>I: sign this person in
    I-->>G: a certificate for five minutes
    G->>M: signs in
    M-->>G: the first picture
    G-->>B: each step as it passes, then the picture
```

1. The server decides. It holds the person's sign-in, reads the rules, and
   writes the connection's record before anything else happens. Without a rule
   or without the record there is no ticket.
2. The ticket is good once, for a few seconds, for this session. The browser
   takes it to the gateway with the session's connection.
3. The gateway learns from the server which machine this is, how people get in
   there and what may pass. It reaches the machine and checks that it is the
   one Away knows.
4. The issuer signs the person in, or hands over the kept account's password,
   or signs with the kept account's key. A person who types a name and a
   password types them into Away's own page, and they go to the machine and
   nowhere else.
5. The steps the person sees while this happens
   ([chapter 5](../screens/opening.md)) are these steps, reported as each
   passes.

From then on the gateway keeps the session: the desktop's picture as the
machine has it, or what a shell wrote last. The connection to the browser can
drop, move to another tab or come back, and the session goes on
([ADR-0004](./decisions/0004-the-session-and-its-picture.md)).

## Two proposed additions

[The physical console](./decisions/0019-the-physical-console.md) gives the
gateway a way to reach a machine through its management controller. A person
can see the screen over KVM and the serial output over IPMI Serial over LAN
side by side. Each channel opens independently. Only the selected pane
takes input.

[Sessions over MCP](./decisions/0020-sessions-over-mcp.md) lets a person
give a named client Read on a particular session for a limited time
and add Write if needed. The server checks each request. The gateway
supplies a view of the session and accepts input from one writer at a
time. The person can take back control or stop sharing immediately.

Both proposals use the same server, gateway and issuer. The
[console and sharing screens](../screens/console.md) show how a person
chooses where keys go and who may send them.

## How to read it

A **component** is a piece of Away one can point at, or something Away rests on
or reaches. Each is in one **layer**, has a **kind**, and **comes** at some
time: it is there, it comes with the first release, or later.

A **connection** says that one component reaches another, and how. The kinds of
connection are listed with [the state of the model](#the-state-of-the-model).

A capability is **carried** by the components whose code makes it work. Only
Away's own components carry one: what Away rests on and what is outside it
carry none. [Where each capability is carried](./carried.md) lists every
capability of the first release with its components and the work package that
builds it.

A **decision** is a record under [decisions](./decisions/README.md): what was
decided, why, what follows from it, and what it rules out.

## What is checked

`scripts/model.py --check` runs on every change and fails when:

- a component is in no layer or of no kind that exists, or no connection names
  it;
- a connection is between components that don't exist, is there twice, says
  nothing of what it is on, or is planned sooner than a component it connects;
- a capability of the first release is carried by no component, by one that is
  not Away's own, or by one that comes later;
- a decision record lacks its number, its status or one of its sections, has no
  row, or its row names a component or a capability that doesn't exist;
- a table on these pages is not what the data says.

## The state of the model

<!-- generated: state -->
| Layer | Components | there | first release | later |
|---|---|---|---|---|
| In the browser | 2 | 1 | 1 |  |
| Away's parts | 4 | 3 |  | 1 |
| Away's own protocol code | 11 | 2 | 9 |  |
| What Away rests on | 4 |  | 4 |  |
| Outside Away | 9 |  | 9 |  |
| Making and shipping it | 7 | 6 | 1 |  |
| all | 37 | 12 | 24 | 1 |

| Connections | Rows | Means |
|---|---|---|
| loads | 1 | the browser gets the pages' files from the other |
| calls | 8 | it sends requests to the other |
| streams | 1 | it keeps a connection to the other open for as long as a session lasts, with messages both ways |
| sends to | 1 | it sends the browser to the other's page |
| signs in | 2 | it takes people's sign-ins from the other |
| opens | 6 | it opens the other, speaking the other's own protocol |
| asks | 3 | it asks the other to make something for one session |
| reads | 4 | it reads what the other holds, and changes nothing |
| writes | 1 | it changes what the other holds |
| fetches | 4 | it gets a file from the other |
| passes on | 3 | it hands what arrives on to the other |
| puts out | 3 | it writes lines that the other collects |
| measures | 3 | it reads the other's measures |
| uses | 19 | it is built from the other's code |
| publishes | 2 | it puts what it built where the other holds or shows it |
| tests | 1 | it runs its tests against the other |
| all | 62 |  |

| Decision records | Proposed | Accepted | Superseded | Rejected |
|---|---|---|---|---|
| 20 | 3 | 17 |  |  |

The first release holds 147 capabilities, and a component of Away's own carries each: 29 are carried by one component, the others by up to 6.
<!-- end: state -->

## What follows for the first release

What the first release does not do because of how it is built. Each is said
again where a person would meet it.

| Limit | Because | Lifted by |
|---|---|---|
| An update of Away ends every open shell, and desktops come back by themselves | one gateway holds the sessions, and a shell lives in its connection | keeping the connection open across gateway updates |
| A machine has to be reachable from the gateway | the gateway opens every machine itself | a relay placed in the machine's network |
| A video on a machine stutters on a slow line | the picture travels as still rectangles | the machine's own video stream, passed through |
| Machines, groups and rules are changed in their files, not in the browser | they are files, applied whole or not at all | adding a machine in the browser |
| A [kept password](./decisions/0017-away-keeps-the-secrets-of-machines-sealed.md) cannot unlock a prompt on the physical screen | the password belongs to the controller | a person signs in at the prompt |
| What a shell wrote before the page was loaded again goes back only so far | the gateway keeps a bounded history in memory | keeping a longer history, subject to the operator's limits |
| Being oneself on a Windows machine needs a domain that trusts an authority for sign-ins | a certificate is what signs the person in | being oneself on a machine that is joined to a cloud directory only |

## What the status page calls them

An administrator sees Away's parts by what they do
([chapter 15](../screens/admin-status.md)), not by these names.

| On the status page | Is |
|---|---|
| the sign-in service | `sign-in-service` |
| signing in on machines | `issuer` |
| the certificate authority | the issuer's own authority, or `authority` where the organisation's issues |
| the records | `database` as far as the records go, and the lines put out for `log-system` |
| the files | `files` |

## Pages

| Page | Covers |
|---|---|
| [components](./components.md) | every component, layer by layer |
| [connections](./connections.md) | what reaches what, and on what |
| [where each capability is carried](./carried.md) | every capability of the first release: its components and its work package |
| [decisions](./decisions/README.md) | the decision records, and what each governs |
| [the work packages](../plan/README.md) | the order in which it is built |
