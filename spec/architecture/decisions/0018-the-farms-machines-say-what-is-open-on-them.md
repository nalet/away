# ADR-0018: The machines of a farm say which sessions are open on them, and the server asks them

**Status:** Accepted · 2026-12-14. The owner asked for a way back to the session they left, named for what it is rather than for the program they opened it with, chose the account that asks among those that were put to them, and had it built: the server asks the machines a farm's entry names, home and the sessions page show what each person left running there, and a click picks it up. It was proposed on 2026-12-11, and the owner accepted it by its number.

## Context

A person opens a program of a farm, opens others in the same session, and closes the browser. On the farm the session goes on: Windows keeps it, disconnected, with everything in it running. When they come back they see the programs on home, and the one they click starts that program again in the session the farm gives back. That is not what they left: the program they first opened may be closed, and others are open. The session is the thing to go back to, not a program.

The clients of Windows offer exactly that: they ask the farm which sessions the person has, and reconnect to one, named as the farm's programs or as a desktop. They can because they ask the machines that serve the farm, which know which sessions are open on them, whose they are, and since when. A farm's feed says none of it ([ADR-0014](./0014-a-farm-says-what-it-publishes.md)): it says what is published, to whom, and nothing of what runs.

A Windows machine says which sessions are open on it to an account of its domain that asks over the network: over SMB, through the calls its own tools use to list sessions and the programs in them. It answers any account of the domain, which is a fact of the machines and not a choice of Away's.

Three ways to ask were put to the owner: as the account that reads the farms' feeds; as an account of the person's, which would take a sign-in on the machine for every look at home; and through an agent on the machines, which runs something of Away's where nothing of Away's runs. The owner chose the first.

## Decision

1. **The server asks the machines a farm's entry names which sessions are open on them**, as the account that reads the farms' feeds ([ADR-0014](./0014-a-farm-says-what-it-publishes.md) 6). It asks over SMB with NTLM, signs every message, and reads the answers sealed, as the machine's own tools do. The code is Away's own, written for these calls alone ([ADR-0001](./0001-own-protocol-code.md)).
2. **It asks what is open and what runs, and nothing else.** For each session: whose it is, whether it is in use or left, since when, and whether it holds programs in windows of their own or a desktop. For each, the names of the programs that run in it, to say which of the farm's programs these are. It starts nothing, ends nothing, and changes nothing on a machine.
3. **Each person sees their own sessions, and only these.** A session is theirs where its account is the one the issuer signs them in as: the same entry of their sign-in, read the same way. The server asks when a person looks, at most once in fifteen seconds for each machine, every machine at once, and keeps what it heard in memory alone.
4. **A session is named for what it is.** A session of programs is "Apps", and is picked up through the farm's programs; one of a desktop is "Desktop", and is opened through the farm's desktop. Both carry the farm's name and the programs that run in them.
5. **Picking up starts no program.** A session of programs is opened for programs and asks the machine to start none: Windows gives the person back the session they left, its windows as they were. A desktop is opened as any desktop of the farm, and the farm gives back the one that was left.
6. **This is a second way from the server to the machines of a farm**, beside the feed, and it amends [ADR-0003](./0003-three-parts-with-their-own-rights.md) and [ADR-0014](./0014-a-farm-says-what-it-publishes.md) 5 by exactly that: the server reaches the machines a farm's entry names, on SMB's port, and no other machine and no other port. Opening a machine stays the gateway's.

## Consequences

- A person comes back to what they left, from home, in one click, and sees what runs in it before they do.
- The account that reads the feeds now also signs in over the network on the farm's machines. It needs no more rights for that: the machines answer an account of the domain. An account that may not sign in at their screens or over Remote Desktop still may over the network, and has to.
- Whoever breaks the server can list the sessions on the farm's machines and the programs in them. Any account of the domain can, so this gives them little they could not have had.
- A machine that does not answer, or answers too slowly, shows nothing of its sessions, and the server's log says why. Home is not held up by it.
- A session is known as a person's by the name of its account. Where the sign-in names the account differently from the machine, nothing shows as theirs.
- The chart's network rules open SMB's port from the server to the machines' addresses, and an operator can narrow them.
- A session of programs has one address, whichever program opened it, and the program goes along with the click rather than in the address. Opening that address with no program, from a card, a link or a reload, picks the session up. Before it does, the server asks the farm's machines again, whatever they said a moment before, and where none of their sessions of programs is the person's it opens nothing: the farm would make a new one with nothing in it, and keep it. The page shows the machine's page instead. A session that ends between that answer and the connection still leaves an empty one, and the page says, after two minutes, that no picture came. (Added on 2026-12-15, with the session's own address.)

### What this rules out

- **No agent on the machines.** Nothing of Away's runs on them.
- **No asking as the person.** The sessions are asked for as one account, at the server's pace.
- **No ending or signing out of a session from Away.** What the server learns it shows; signing out is done in the session.
- **No machine beyond a farm's entry.** A machine of the files is not asked, and neither is one a broker names that the entry doesn't.
