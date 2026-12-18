# The specification

The specification says what Away is for and what it has to do, before any of it
is built. It is written for the people who decide what Away becomes and for the
people who build it, and every release is checked against it.

> **Proposed on 17 December 2026.** [Chapter 18](./screens/console.md)
> shows how to work at a physical console and how to give an assistant
> Read or Read and Write access to a session. [Packages 17–22](./plan/README.md#physical-console-and-mcp)
> describe the work and how to test it. The owner agreed to the original
> specification on 14 November. The new drawings, targets, decisions and
> packages are proposals.

It has five parts:

| Part | What it specifies |
|---|---|
| [what it is for](./goals/README.md) | the goals: what people want, what that takes, what being open adds; the qualities each has to be met with |
| [capabilities](./capabilities/README.md) | what Away does, for whom, for which kind of connection, and when: in the first release, later, or not at all; what is expected of it, and what is left out |
| [screens](./screens/README.md) | what Away looks like: every screen of the first release as a drawing, with its parts, its rules and its words |
| [architecture](./architecture/README.md) | how Away is built: its components, what each reaches and keeps, which of them carries each capability, and the decisions behind it, each a record of its own |
| [work packages](./plan/README.md) | in what order the first release is built: what each package delivers, and the gate that ends it |

Each part rests on the ones before it. A component carries capabilities, a
work package delivers them, and a program checks that none of the first
release is left without either.

Away's pages take their look and their rules from the
[nalet design system](https://nalet.github.io/design-system/), which holds what
every product shares. The specification doesn't repeat them.

## The state of the model

<!-- generated: state -->
|  | Rows | Of them |
|---|---|---|
| Goals | 10 | 5 what people want, 4 what that takes, 1 what being open adds |
| Qualities | 41 | 35 with a target, 41 with a proposal |
| Expectations | 108 | 20 there, 27 partly, 23 first release, 5 first release in part, 25 later, 8 not planned |
| Capabilities | 230 | in 21 areas: 48 built, 32 partly built, 68 first release, 68 later, 14 not planned |
| Figures | 92 | in 16 chapters; they show 71 of the 82 capabilities the first release holds for a person or an administrator |
| Components | 37 | in 6 layers: 12 there, 24 first release, 1 later |
| Connections | 62 | of 16 kinds |
| Decision records | 20 | 3 proposed, 17 accepted |
| Work packages | 22 | 4 proofs and 18 builds: 6 proposed, 10 agreed, 1 begun, 5 done |
<!-- end: state -->

A capability counts once, by the soonest it is planned for any kind of
connection. How the words are meant is in
[how to read the capabilities](./capabilities/README.md#how-to-read-it) and
[how to read the expectations](./capabilities/expectations.md#how-to-read-it).

## Reviewing the proposed additions

| Question | Where to look |
|---|---|
| Can I reach the machine before it starts its operating system? | [The physical console](./capabilities/session.md#the-physical-console) and [the controller proof](./plan/README.md#17-prove-the-two-console-channels) |
| Which channel receives my keys? | [Screen and serial side by side](./screens/console.md#182-one-keyboard-two-views) and [ADR-0019](./architecture/decisions/0019-the-physical-console.md) |
| What can an assistant see or do? | [Sessions over MCP](./capabilities/app.md#sessions-over-mcp) and [the tool contract](./architecture/decisions/0020-sessions-over-mcp.md#tools) |
| How do I keep watching and take over? | [The session controls](./screens/console.md#186-taking-back-control) and [the input tests](./plan/README.md#21-mcp-input-and-human-takeover) |

The [plan](./plan/README.md) names the equipment and tests each package
needs. Support for a controller and firmware depends on an end-to-end test
of its video, input and serial connections.

The frame's components, the top bar, the rail and a phone's tab bar, are
drafts in the design system. Away builds its own from those drafts and offers
them back ([ADR-0011](./architecture/decisions/0011-the-web-app.md)), so
nothing waits for them.

## How it is kept

Written by hand, counted by a program. The model is twelve tables, kept as CSV
files beside these pages; `scripts/model.py` checks them and writes every table
and number on the pages from them, and the site draws its maps from the same
data. The screens are drawn in HTML files beside their chapters, and
`scripts/render-mockups.mjs` makes their pictures. [Changing the model](../docs/model.md)
says how.
