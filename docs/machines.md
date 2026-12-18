# The machines and the rules

Away knows the machines, their groups and the rules from files. The files live
where an operator keeps configuration, are reviewed like code, and are applied
as they change. Nothing in the browser changes them.

This version reads the files, tells each person the machines a rule gives
them, shows those who administer Away what is in force, and opens Windows
desktops and the programs of Windows machines: those of one machine, and
those of a farm of machines ([opening a desktop](#opening-a-desktop),
[opening a program](#opening-a-program)). It doesn't open shells or other
desktops yet.

## The files

The files are YAML. A file holds machines, rules and farms, any of them, and
an installation has as many files as suit it: one for everything, or one for
each department.

```yaml
machines:
  - name: fin-app-02
    kind: windows
    address: fin-app-02.corp.example
    groups: [finance]
    desktop: true
    programs:
      - name: Ledger
        icon: icons/ledger.png
      - Payroll
      - Reports
      - Mail

  - name: build-01
    kind: linux
    address: build-01.corp.example
    groups: [engineering]
    shell: true

rules:
  - name: finance-desktops
    who: [finance]
    reaches: [finance]

  - name: engineers-build
    who: [engineering]
    reaches: [build-01]
```

### A machine

| Part | Means | |
|---|---|---|
| `name` | what people know the machine by, and what its page's address ends in. No two machines share one, however their letters are written. It takes letters, digits, spaces and `- _ . ( ) + &` | needed |
| `kind` | what it is: `windows`, `linux` or `mac` | needed |
| `address` | where it is reached: a name of the network, or a number | needed |
| `groups` | the groups of machines it is in. A group is there as soon as a machine names it | none |
| `desktop` | its desktop: `true`, or its port and what it is reached over | none |
| `programs` | the programs of a Windows machine that open in windows of their own: each its name, or its name and its icon | none |
| `shell` | its shell: `true`, or its port | none |
| `collection` | for a farm of Windows machines that people see as one: the collection this entry stands for. Its address is then the farm's broker | none |
| `served-by` | the machines that serve the collection, by their addresses. One that opens its desktop on another port than the broker names it after a colon, as `rdsh-02.corp.example:3390`. Away goes on to no other machine for the collection | none |
| `signs-in` | how people are signed in: on a Windows machine `typed` with a password, `themselves` with a certificate, or `restricted-admin` with the native Windows client; on a desktop over VNC `typed`, or `{ kept: <name> }` with the password Away keeps for it under that name ([a kept password](#a-kept-password)) | `typed` |
| `clipboard` | which ways text and pictures pass between the person's clipboard and the machine's, and with them files: one's own to the machine, and the ones that are copied there from it: `both`, `to-the-machine`, `from-the-machine` or `none` | `both` |

A machine offers at least one way in: a desktop, programs, or a shell.

A desktop is reached over RDP on a Windows machine, on port 3389, and over VNC
on a Mac and on a Linux machine, on port 5900. A Linux desktop that speaks RDP
says so, and a way in that listens elsewhere names its port:

```yaml
    desktop: { over: rdp }
    shell: { port: 2222 }
```

A shell is reached over SSH, on port 22.

Set `signs-in: restricted-admin` on a direct Windows management entry with
an RDP desktop and a fully qualified DNS name. The existing machine tile
provides a [Windows Remote Desktop command](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/mstsc)
to run on the person's Windows device. The device needs direct access to
the target. Windows checks that the target supports Restricted Admin and the
account has administrator rights there. The connection and its credentials
stay with the native client. Away does not open a browser session or collect
a password for the entry. This setting is only for direct desktops. Published
programs and brokered collections use their existing sign-in options.

Windows client policy can override the command-line mode. To confirm the mode
on a test connection, check Security event 4624 on the destination for logon
type 10 and **Restricted Admin Mode: Yes**.

A program is known by its name. With an icon it is known by its picture too:
the icon names a PNG picture of the folder, by where it is in the folder. A
picture is 256 KiB at most. Away serves the pictures itself, to people who are
signed in.

```yaml
    programs:
      - name: Ledger
        icon: icons/ledger.png
      - Payroll
```

### A rule

| Part | Means | |
|---|---|---|
| `name` | what the rule is called. No two rules share one | needed |
| `who` | the groups of people it is for, as the sign-in service names them | needed |
| `reaches` | what they reach: machines and groups of machines, by name | needed |

Someone reaches a machine when a rule that names one of their groups reaches
the machine or a group the machine is in. Nobody reaches a machine that no
rule gives them: they don't see it, and its address says that there is no
machine of that name for them.

A group of people is the whole name the sign-in service gives it, such as
`finance` or `/departments/finance`. A name in `reaches` is a machine or a
group of machines; one that is both is refused, since the rule could mean
either.

### A farm

A farm of Windows machines publishes desktops and programs through a broker,
and its web access says what there is, in a feed. Name the feed, and Away asks
it: a program the farm publishes tomorrow shows tomorrow, and no file changes.

```yaml
farms:
  - name: Work Resources
    feed: https://broker.corp.example/RDWeb/Feed/webfeed.aspx
    groups: [published]
    served-by: [rdsh-01.corp.example, rdsh-02.corp.example]

rules:
  - name: staff-published
    who: [staff]
    reaches: [published]
```

A farm says `signs-in: themselves` as a machine does, for everything it
publishes.

| Part | Means | |
|---|---|---|
| `name` | what the farm is called. Its programs show as the programs of a machine of this name, so no machine and no other farm shares it | needed |
| `feed` | the address of the farm's feed, over HTTPS | needed |
| `groups` | the groups of machines that everything the farm publishes is in | none |
| `served-by` | the machines that serve what the farm publishes, by their addresses. Away goes on to no other machine for it, so a farm names them unless its broker serves everything itself | none |
| `clipboard` | which ways text and pictures pass between the person's clipboard and the machines', and with them files, one's own to the machines and the ones that are copied there from them, for everything the farm publishes: `both`, `to-the-machine`, `from-the-machine` or `none` | `both` |

- **A desktop the farm publishes is a machine**, by the name the farm gives
  it. It is opened through the farm's broker
  ([opening a desktop](#opening-a-desktop)).
- **The farm's programs are the programs of one machine**, which has the
  farm's name. Each keeps the icon the farm gives it, and is started as the
  farm publishes it ([opening a program](#opening-a-program)).
- **The rules give them like everything else.** A rule reaches the farm by
  its name, or by a group the farm names.
- **Away asks every five minutes.** What the farm changed shows the next time
  a page asks, and the server writes a line: `a farm's feed was read`, with
  how many desktops and programs.
- **A feed that can't be read changes nothing.** What the farm published
  before stays, the administration says why the feed could not be read, and
  the server writes a line:
  `a farm's feed could not be read, and what it published before stays`.
  What a farm publishes is held in memory: after the server starts, a farm
  shows nothing until its feed was read once.
- **A machine of the files keeps its name.** A desktop that the farm
  publishes under the name of a machine in the files is left out, and the
  administration names it.
- **What a farm publishes shows where the farm is written**: after the
  machines that are written before it in the files' order, and before those
  after it.
- **What a person left running on the farm is on home**, first, and on the
  page of the sessions. Away asks the machines of `served-by` which sessions
  are open on them, and shows each person their own: a session of programs as
  Apps, and one of a desktop as Desktop, with the farm's name, since when it
  was left or that it is open on another device, and the programs that run in
  it. A click picks it up as it was left, and starts no program; so does
  reloading a session of the farm's programs, whose address is the session's
  and names no program. Before it picks one up, the server asks the machines
  again, and where they say nothing is left there, the farm's page shows
  instead of an empty session. A farm that
  names no machines shows nothing left running, and a machine that doesn't
  answer shows nothing of its own; the server writes a line:
  `a machine of a farm did not say what is open on it`.

Away reads the feeds as an account of its own, which the installation names
([installing Away](./install.md#the-farms-feeds)). A farm shows that account
what it would show it in a browser, so:

- the account is in the groups the farm publishes to;
- what the account sees is what Away offers, to the people its rules name.
  Whom the farm lets open a program stays the farm's to say;
- the account signs in at the farm's web access, with NTLM inside the secured
  connection, and over the network on the machines of `served-by`, to ask
  which sessions are open on them. Away opens nothing with it, and starts or
  changes nothing on a machine.

Without the account, a farm in the files shows nothing, and the administration
says so. A web access that sends its readers to another address to sign in is
not followed: name the feed where the farm itself signs its readers in.

### What the files don't take

One document a file, and plain YAML: no references (`&`, `*`), no tags (`!`).
A part that a machine or a rule doesn't have is refused, so a slip of the
keys doesn't pass for a setting.

## Giving Away the files

The chart takes the files as values, each by its name. A name may have folders:

```sh
helm upgrade away oci://ghcr.io/nalet/charts/away --version <version> \
  --namespace away --reuse-values \
  --set-file 'files.machines/finance\.yaml=machines/finance.yaml' \
  --set-file 'files.rules/access\.yaml=rules/access.yaml'
```

The pictures go the same way, each by its name and in Base64:

```sh
  --set "pictures.icons/ledger\.png=$(base64 < icons/ledger.png | tr -d '\n')"
```

Or keep them in a ConfigMap of one's own, each file and each picture under its
name, and name the ConfigMap:

```sh
kubectl --namespace away create configmap away-files --from-file=machines.yaml --from-file=rules.yaml
helm upgrade away oci://ghcr.io/nalet/charts/away --version <version> \
  --namespace away --reuse-values --set filesConfigMap=away-files
```

The server reads every `.yaml` and `.yml` file of the folder and of its
folders, takes every `.png` picture for a program to name as its icon, and
leaves everything else.

## A change is applied whole or not at all

The server looks at the files every few seconds. When they changed, it reads
the whole set and checks it as one: every machine, every rule, and everything
a rule names. A cluster brings a changed ConfigMap to the server within about
a minute.

- **A set that holds up is applied.** People see what the rules now give them
  the next time their page asks, and the server writes a line:
  `the files were applied`, with how many files, machines and rules.
- **A set with one thing wrong is refused whole.** What was in force stays in
  force. The administration shows the file, the line and the reason until the
  files are put right, and the server writes a line:
  `a change to the files was refused, and what was in force stays`.

```
A change to machines/finance.yaml was not applied on 14 November 2026 at 09:10.
In line 14, “prot” is not something a machine has. What was in force before stays.
```

When the files are wrong as the server starts, nothing is in force until they
are put right.

With a database ([installing Away](./install.md#the-database)), each of the two
is kept as a record, and so is what a farm publishes whenever it is something
else than before. A record is only ever added: the database itself refuses to
change or to remove one. Each is also a line on the server's output at the
moment it is written, `record`, with its kind and its details, so that the
organisation's log system holds a copy. A server that starts anew and finds
the files as they were adds no record.

## Opening a desktop

A click on a machine that offers its desktop and nothing else opens it. A
machine that offers more is opened from its own page, where each way in is.

- **The steps show as they happen**: reaching the machine, checking that it is
  the one Away knows, signing in, its first picture. A step that fails says
  why, with the technical reason behind *details*.
- **The machine is known by what it showed the first time.** A machine that
  shows another identity later is not connected to.
- **The person types a name and a password** when the machine asks. Away
  passes them on to the machine and keeps them nowhere. A Windows machine
  takes them before it shows anything, so a wrong one is asked for again.
- **Or nothing is typed.** On a machine whose entry says
  `signs-in: themselves`, the person is signed in as themselves. Away asks the
  organisation's own authority for a certificate that lasts five minutes,
  proves the person to the domain with it, and hands the machine a smart card
  that exists in Away's memory alone. The machine signs the person in as it
  does with a card at a desk, so they reach file shares and printers as
  themselves. Such a machine is named by the name its domain knows it by, and
  by no number, and so are the machines that serve a farm. A person Away
  signs in as themselves on no machine, such as one of the directory's
  administrators, is asked for a name and a password on the same machine, and
  told that it is in place of that: such a machine needs no second entry for
  them. It needs the installation to name the domain, its
  authority and the account Away asks the authority as
  ([signing in as oneself](./install.md#signing-in-as-oneself-on-a-windows-domain)).
- **A farm's desktop is opened through its broker.** Away tells the broker
  which collection is wanted and signs the person in there. The broker says
  which machine serves the session, and Away goes on to that machine, where
  the same name and password sign in. The person sees the same steps and
  types once.
- **A broker's word alone leads Away to no machine.** Away goes on only to a
  machine the files name for the collection: one under `served-by`, or the
  entry's own address, where the broker serves the collection itself. To any
  other machine it doesn't go, and says so. The broker and each machine behind
  it is known by what it showed the first time, and the record of the open
  desktop names the machine that served it.
- **A desktop has the whole window.** Every key, every click and the wheel go
  to it. A small handle at the top edge opens the session's bar, and so does
  Ctrl + Alt + Shift, pressed and let go with no other key. The bar sends the
  key combinations a browser keeps for itself (Ctrl + Alt + Del, Alt + Tab,
  Alt + F4, the Windows key, Ctrl + W, Print Screen and Windows + Shift + S),
  holds the clipboard's panel, fills
  the screen and ends the session. While a session fills the screen, a browser that allows it gives
  every key to the machine.
- **A Windows desktop opens at the window's size, in the screen's own dots.**
  On a screen with more dots than a page counts, the machine is asked for
  that many and draws larger by as much, so text has the size it has at the
  machine and is sharp. A very large window on such a screen gets a desktop of
  3840 by 2160 dots at most, drawn a little less large.
- **Text or a picture copied on one side is pasted on the other**, on a
  Windows machine, each way where the machine's entry lets it. In a browser
  that lets a page read its clipboard, which it asks once, this needs nothing
  more: what the person copied is told to the machine when its screen gets the
  focus, and what is copied on the machine is in the person's clipboard. A
  screenshot taken on the machine is there to paste on one's own device, and
  one taken here can be pasted on the machine. In a browser that doesn't pass
  its clipboard on, the bar's clipboard panel has a field for what goes to the
  machine, which takes text and a pasted picture, and shows what came from it,
  with a button that copies it. Of a clipboard that holds text and a picture,
  the text passes. Text keeps its formatting where it has some, such as bold,
  a table or a link: it passes as the plain text and, with it, the text with
  its formatting, and a program that pastes it takes whichever it reads; in a
  browser that doesn't pass its clipboard on, the panel's own fields hold the
  plain text. Text passes up to about a quarter of a million characters,
  and a picture up to a screen of 3840 by 2160 pixels; one that is larger does
  not pass, and the session goes on. The gateway packs each picture anew, so
  the browser is given nothing the machine wrote. The panel's **copy a picture
  of the screen** takes one of what the session shows into the person's
  clipboard, for any kind of machine.
- **Files copied on a Windows machine are downloaded from the clipboard
  panel**, where the machine's entry lets the clipboard pass from the machine.
  No browser lets a page put a file into its clipboard, so the panel lists
  them, each with its size and a button, and offers all of them as one ZIP
  file, in which a folder keeps its files. A line at the foot of the session
  says when files were copied. A file is asked of the machine only once its
  button is pressed, and comes in pieces, no faster than the browser takes
  them; the machine is told to keep the files meanwhile, so that they are
  still there after something else was copied. Each file that passed is a
  record, with its name and its size. A file of more than 1 GB doesn't pass
  yet.
- **One's own files are pasted on a Windows machine**, where the machine's
  entry lets the clipboard pass to the machine. They are given from the
  clipboard panel, with its **add files** button or by pasting them there, or
  by dropping them on the session. The machine is told their names and sizes
  and has them in its clipboard; pasted where files go there, it asks for what
  is in them a piece at a time, and the page reads each piece off the person's
  device then. Nothing of a file is kept by Away, so the session has to stay
  open until the machine has it, and a file may be as large as the device
  holds. A program on the machine that reads a file in one go, and not a
  piece at a time as the file manager does, is given all it asks for up to
  16 MB at once; more than that in one go it is told it can't have, and not
  given a part of. Each file the machine had to its end is a record. Folders
  of one's own don't pass yet.
- **A Windows desktop follows its window.** Once the window has rested at
  another size, the machine is told and offers its desktop anew at that size,
  so nothing is scaled and text keeps its size. A machine that doesn't take a
  new size keeps the one it opened with: its picture is then fitted to the
  window, larger or smaller than it is, and keeps its shape. The windows of a
  program keep their size, and are only made smaller where the window has no
  room for them.
- **Fingers work a desktop as a trackpad does**, on a phone or a tablet. The
  whole screen is the pad: a finger that moves carries the pointer along from
  where it was, a tap clicks where the pointer is, and a tap followed at once
  by a finger that moves drags. A hold or a tap with two fingers is the other
  mouse button, and a tap with three the middle one. Two fingers that move
  together scroll the way they go, and two that spread or close zoom into the
  picture and out of it; zoomed in, the part that shows follows the pointer.
  Away draws the pointer itself, as an arrow.
- **A phone's keyboard types into the machine.** On a phone, and on any device
  that is touched, the session's bar has a keyboard button. It brings the
  device's own keyboard, and over it a row of the keys such a keyboard lacks:
  Esc, Tab, Ctrl, Alt and the four arrows, and behind fn the function keys,
  Home, End, Page up and Page down. A Mac's desktop has opt and cmd there. Ctrl,
  Alt and the command key are held for the next key. What is typed reaches the
  machine as the characters it is, whatever layout the machine has; with a held
  key, a letter or a digit goes as its key. The keyboard goes when the bar is
  opened.
- **The pointer takes the shapes the machine gives it.** Over the edge of a
  window it has the arrows that resize the window, over text the bar, over a
  link the hand, and it is hidden where the machine hides it. A Windows machine
  says which shape its pointer has; the person's own pointer takes it, as
  large as the picture is shown, and moves without delay. A Mac's screen
  sharing says nothing of its pointer and draws it into its picture.
- **A key writes what it writes at home.** The session is given the layout of
  the person's keyboard: where the browser says what the keys write, by that;
  elsewhere by the language the browser is set to. A Windows machine takes the
  layout when it begins a session; a session it had open before, begun from
  another device, keeps its own in the windows that are open. Of a program, the
  windows that open after the person came are given their layout, also in such
  a session; the ones open before keep theirs until the person signs out on the
  machine. On a desktop, the machine's own language switch in its taskbar
  changes it.
- **Ending a session leaves the desktop running** on the machine, for the
  account to come back to, on the same device or on another. Away signs
  nobody out of a machine: whoever wants the desktop gone signs out there.
- **A desktop is taken along from one device to the next.** Opened on another
  device, or in another window, it is there with everything that was open,
  and the device it was on says so: “this desktop is open somewhere else”,
  with a button that brings it back.
- **A desktop whose connection drops is opened again by itself**: at once,
  and then at longer intervals. After two seconds without the machine a card
  over the last picture says so, with a button to try now and one to leave.
  Where the person is signed in as themselves, the desktop is back as it was
  left with nothing typed; where people type, the machine asks again. When
  Away itself is updated, the gateway tells every open session before it
  stops, and the card says that the desktop comes back by itself.
- **A session that shows nothing new stays open.** The gateway pings the
  browser every thirty seconds, so that what lies between them, such as a
  proxy that closes a connection after an hour without traffic, never takes
  a quiet session for a finished one.
- **No machine is opened without a record.** That a desktop was asked for,
  that it is open, and how it ended or failed is each kept as a record, with
  who it was and which machine. A sign-in that Away made for a person is a
  record too, kept before they are signed in: as which account, and until
  when. Without a database, no machine is opened.

It needs a database ([installing Away](./install.md#the-database)), and the
gateway has to reach the machines
([what opening a machine needs](./install.md#opening-machines)).

### A desktop over VNC

A Mac's own screen sharing and most desktops on Linux speak VNC. Such a
desktop opens like any other, with what the protocol makes different:

- **The machine asks for the password of its desktop, or for nothing.** It
  knows no names: the person types the password alone, Away passes it on and
  keeps it nowhere, and a wrong one is asked for again. On a Mac, that is the
  password set for VNC viewers in the screen sharing's settings, of which the
  machine reads the first eight characters. Where Away keeps the password for
  the machine, nobody types it ([a kept password](#a-kept-password)). The
  Mac's own way of signing in, with an account's name and password, is not
  built yet.
- **Nothing is checked.** VNC has nothing a machine shows of itself, so there is
  no step of checking who it is. What travels between the gateway and the
  machine, the picture and the keys, is not secured by the protocol either: a
  machine is reached over VNC on a network that is trusted with that.
- **Keys arrive as what they write.** The machine is told the character a key
  writes on the person's own keyboard, so it types that character whatever its
  own layout is. The command key of a Mac and the Windows key are one key to
  it. The keys menu of a Mac's desktop holds the command key's combinations
  that a browser keeps for itself.
- **The wheel scrolls as far as it turns.** VNC has steps of a wheel, and
  machines make different things of one. Most scroll by a few lines for a
  step, so a notch of a wheel is one step, and a trackpad's small turns add up
  to one. A Mac's own screen sharing scrolls by a single pixel for a step,
  which makes a wheel crawl with other programs; Away tells such a machine as
  many steps as the pixels the person turned, so a page scrolls as far and as
  smoothly as on their own device. Nothing has to be installed on the Mac for
  it.
- **Text that is copied passes both ways**, where the files let it, in the
  characters of the western alphabet, which is what the protocol carries.
- **A Mac's display that goes to sleep stops the picture.** A Mac turns its
  display off once nobody has used it for the time its settings say, and its
  screen sharing then sends nothing new: the session shows the last picture
  until the next key or movement of the pointer wakes the display. Away
  changes nothing on the machine for it: where a desktop that was quiet for a
  while shows nothing at once as the person comes back, a line at the top says
  that the machine is waking up, until it shows something again.
- **The desktop has the size the machine gives it**, and is fitted to the
  window: larger or smaller than it is, in its own shape, with what the window
  has left over empty. VNC has no way to ask a machine such as a Mac for
  another size. Others who look at the same desktop, and whoever sits at the
  machine, stay where they are.

### A physical console

Use [a separate entry for each console channel](./console.md) to open
KVM or serial through a machine's controller. Each entry needs its own
viewing rule, input policy, account, identity pin and kept password.

### A kept password

A desktop over VNC whose password everyone who reaches it would type anyway can
have Away keep it, so that it opens with nothing typed:

```yaml
  - name: mac-01
    kind: mac
    address: mac-01.corp.example
    desktop: true
    signs-in: { kept: mac-01 }
```

- **The file names the password, and holds nothing of it.** An administrator
  types the password once, on the administration's page **passwords**, which
  lists every name the files give, with the machines that give it. The page
  seals the password before it leaves the browser, so that only Away's issuer
  opens it, and it is never shown again: it is replaced or removed. A name is
  made of letters, digits and `- _ .`, 63 of them at most.
- **Where it is kept.** Away keeps it in its database, sealed
  ([kept passwords](./install.md#kept-passwords)). An installation that keeps
  such passwords as secrets of the cluster instead names a folder of them, and
  a name Away's own store doesn't hold is looked for there.
- **Everyone a rule gives the machine is signed in with it.** Who reaches the
  machine is the rules' to say, as for any machine: whoever they give it opens
  the desktop without knowing its password.
- **Only the issuer reads it.** For a session of such a machine the gateway
  asks the issuer, which checks with the server that the session runs and with
  the sign-in service who it is of, has the server write a record, and hands
  the password to the gateway for that sign-in alone. It never reaches the
  browser, and no line of Away holds it.
- **A password that doesn't open the desktop is asked for.** Where the issuer
  has none under that name, or the machine refuses the one it has, the person
  is asked for the password as where nothing is kept, and the line of the
  gateway says why.
- **Each time it is kept, replaced, removed or handed out is a record**, with
  the person, the name of the password and, where it opened a desktop, the
  machine; never with anything of the password.

## Opening a program

A click on a program opens it: on home, on the programs' page, and on its
machine's page. The steps, the machine's question for a name and a password,
and the records are those of a desktop.

- **A program opens in windows of its own, and no desktop is around them.**
  The windows are where the machine has them, on Away's ground. Keys, clicks
  and the wheel go to the window they are over.
- **A program's session has a rail down the left, as a taskbar.** The Away
  mark at its top lists the machine's programs: one chosen there opens in the
  same session, in a window of its own, and the way to the other machines is
  under them. The program's windows stand under the mark, each as the icon the
  machine gives it, in the order they opened; a click on one brings it to the
  front and gives it the keys, and it keeps its place. The one in front is
  marked. A window is closed as its program closes it. Then the keys, the
  clipboard, filling the screen and ending; and at its foot the icons the
  programs put in the tray, behind a button, then the keyboard the machine
  types as and the time. A click on an icon of the tray chooses it; the second
  button, or the menu key, asks for its menu, which opens on the machine. On a
  computer the rail stands always and the windows sit beside it. On a phone it
  waits at the left edge: a swipe from the edge, or a tap on it, brings it in
  over the picture, and a touch beside it puts it away. Dialogues and menus
  belong to their window and are in no list.
- **The windows have the browser window's room.** When the window changes
  size, or fills the screen, the machine is told, and a window as large as it
  gets grows with it.
- **Another program in the session is asked for like the first.** The server
  decides whether the person may open it on that machine, as their sign-in
  says at that moment, and keeps the record that it was asked for before the
  machine is asked. One the machine doesn't start is said in the list, with
  the machine's reason behind *details*, and the session goes on. A machine
  with more programs than the window is high has a list that turns; what
  didn't start and the way to the other machines stay in view.
- **Windows' own language bar is not shown over a program's windows.** The
  machine's floating bar is hidden; the rail says which keyboard the machine
  was told of.
- **Closing the program's last window ends the session**, and the person is
  back on the machine's page. Ending the session from the rail leaves the
  program running on the machine, for the account to come back to.
- **Programs of one machine share one sign-in there.** A program that is
  opened while another of the same machine still runs for the account shows
  beside it, and the rail holds the windows of both.
- **The machine decides which programs it starts.** A Windows machine starts
  the programs that are published on it for remote use, each under the name
  it is published as; a farm's feed says those names itself. A program that
  the machine doesn't let be started fails at its step, with the machine's
  reason behind *details*.
- **A program the machine doesn't find is published at a place where it no
  longer is.** The machine's reason then reads `the machine does not find the
  program`, and the gateway's log has the line `a program did not start in a
  session` with the program and that reason. It happens to programs that are
  installed in a folder named after their version, which an update of the
  program replaces: publish such a program by a path that stays, and it
  starts again without a change to Away.

In the files a program is its name, or its name with its icon and with what
the machine is asked to start:

```yaml
    programs:
      - Ledger
      - name: Payroll
        icon: icons/payroll.png
      - name: Reports
        run: '||reports-2026'
```

| Part | Means | |
|---|---|---|
| `name` | what people know the program by | needed |
| `icon` | its picture: a PNG among the files, named by where it is in the folder | none |
| `run` | what the machine is asked to start: the name the program is published under, with `\|\|` before it, or the path of a program on the machine | `\|\|` and the program's name |

## What people and administrators see

- **Programs** is a page of every program a person may open, each an entry of
  its own, named with its machine, with a field that finds a program by its
  name.
- **Machines** is a page of the machines a person may reach, in the groups of
  the files, with a field that finds a machine by its name, its address or its
  group. A machine in no group is under *other machines*.
- **Home** is the place for what a person starred: every tile has a star, on
  the programs' page, on the machines' page and on a machine's own. What is
  starred is kept with the person, so it is the same in every browser they
  sign in with, and it shows for as long as a rule gives it to them. Someone
  who starred nothing is told where the programs and the machines are.
- **Without a database** nothing is kept
  ([installing Away](./install.md#the-database)). There are no stars then,
  and home shows everything: the machines that have a desktop or a shell, and
  after them every program.
- **The order is the files' own.** The files are read in the order of their
  names, and inside a file the machines and their programs keep their place.
  A group comes where a machine first names it.
- **A machine's page**, at `/machines/<name>`, says what the machine offers
  and what it is. A link to it works for everyone the machine is given to.
- **The administration**, for the groups in `administrators`, lists the
  machines and the rules that are in force, each with its file and its line,
  who reaches each machine and by which rule, and since when the set is in
  force. It lists the farms as well: each with its feed, what it publishes,
  when its feed was last read, and what kept it from being read.

### Browser Restricted Admin

For a direct management desktop, `signs-in: restricted-admin-sso` opens the Windows
session inside Away. This is separate from the native `restricted-admin` mode.
The installation must explicitly enable `restrictedAdmin` in the chart and map
immutable OIDC subjects to canonical AD UPNs. Only configured DNS targets on port
3389 are admitted; farms, redirects and RemoteApps are refused. Existing Desktop
and Apps collections retain their own sign-in settings.

A dedicated AD service account needs protocol transition and constrained
delegation to the exact target TERMSRV SPNs. It needs no administrator membership.
The signed-in user must already be an administrator on the destination, and that
host must allow Restricted Admin. Away refreshes the browser sign-in, validates
its subject, checks the configured certificate fingerprint and obtains a
short-lived target ticket. The RDP exchange requires Restricted Admin with NLA
and sends empty credentials. Failure never falls back to asking for a password.

See [the installation guide](install.md#browser-restricted-admin) for the opt-in.


### One management tile with two methods

Use `signs-in: management-sso` on a direct Windows desktop to offer Restricted
Admin by default plus **Open with certificate SSO** on the same tile. Both
`restrictedAdmin` and the relevant certificate policy must be configured in the
installation. The server only accepts the methods allowed by the catalog; a URL
or API parameter cannot enable another method. Both methods fail closed, without
falling back to a password. This mode does not apply to farms or RemoteApps.

Shared desktops and RemoteApps use `signs-in: themselves` and their existing
resource access rules. Certificate SSO uses the person's normal Windows identity;
it does not change their privileges or mean Windows Restricted Admin mode.

## Desktop picture and responsiveness

On an RDP desktop, open the session bar and choose **picture**. Switch on
**performance mode** to request a desktop that fits within 1920 × 1080
in landscape or 1080 × 1920 in portrait. Windows can rearrange open
windows when the size changes. Switch it off to return to the usual size.
Away remembers the choice for that machine in the current browser.

**Keep figures on screen** shows the resolution, the format covering the
largest area in the latest update, updates drawn per second (FPS), round-trip
time to the gateway and incoming data rate. A still desktop can show zero
FPS. The round trip includes time queued at the gateway. It does not include
the time Windows takes to respond to a key press.

Even at full size, Away can compress detailed changes more heavily during
motion or on a slow connection. Text and still images return to exact detail
when the screen settles. Programs, VNC and physical consoles retain their
existing picture formats.
