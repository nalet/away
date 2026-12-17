# 18 Physical console and MCP

When a machine stops at a boot menu, you may still be able to reach its
physical screen or serial port. This chapter draws both in one session. It
also shows how you can let an AI assistant see a session or work in it
through the Model Context Protocol (MCP).

The [console guide](../../docs/console.md) and [MCP guide](../../docs/mcp.md)
describe the current implementation. In this build, approving Write gives
initial control and opening a session uses the approving browser.

These are proposed screens for [the physical console](../capabilities/session.md#the-physical-console)
and [sessions over MCP](../capabilities/app.md#sessions-over-mcp).
You can use the console yourself. You can also share a desktop, programs or
a shell without opening a physical console.

## 18.1 Opening a physical console

![The page for build-01 offers a shell and, separately, the physical screen, serial console or both.](img/console-machine-computer.png)

**Figure 18.1** Opening the physical console on a machine.

1. **The machine** is the one you chose in [machines](./machines.md).
   Here you can also open a shell when the operating system is running.
2. **Physical console** appears when you have access to at least one of its
   channels. The screen is the one a person standing at the machine sees.
3. **Screen (KVM)** opens the picture, keyboard and pointer. **Serial**
   opens the text that the machine sends to its serial port. **Side by side**
   opens both. Away shows only the choices your rules and the machine allow.

Each channel has its own rights to see and to send input. A right to the
desktop or shell grants neither. Away uses a kept account to open the
connection to the machine's management controller. The machine can still
ask you to sign in on its own screen.

## 18.2 One keyboard, two views

![The boot menu appears on the left and serial startup messages on the right. The serial heading says keyboard here.](img/console-computer.png)

**Figure 18.2** The physical screen and serial console side by side.

1. **Screen** fits the physical display to its pane, keeping its shape. When
   the machine changes resolution, Away redraws the whole picture. Resizing
   the browser window scales the view locally. Away maps each click back to
   the corresponding point on the physical screen.
2. **Serial** shows text as it arrives. Here the same menu appears in both
   panes. Only Serial shows the earlier startup checks. You can scroll
   back, search and copy text as in [a shell](./shell.md).
3. **Keyboard here** marks the one pane that takes input. Select its heading
   to give it the keyboard. Only the screen takes pointer input. If you
   select Serial and press Enter, Away sends one Return over Serial.
4. **Expand** shows one pane alone. Choose **side by side** in the session's
   bar to see both again. **Unplug** beside a pane leaves only that channel.
   The button in the session's bar ends the whole console session.

A pane you can only watch says **read only**. When you move between panes,
Away releases held keys and buttons and discards waiting input. If a pane
drops, select a pane again before typing. When the last participant leaves,
Away releases its connections. The machine keeps running.

## 18.3 When one channel is busy

![The physical screen still accepts input while the serial pane says someone else is using it.](img/console-busy-computer.png)

**Figure 18.3** The serial console is busy.

1. **The screen** still works. Here the person has selected it.
2. **Serial console in use** leaves the other person's connection alone.
3. **Try again** asks for Serial once. It leaves the screen open and the
   keyboard where it was.

During startup the screen can lose its signal while Serial stays open.
Away marks an old picture as out of date and waits for a complete new
picture before accepting clicks. A quiet serial port can still be connected.
If some output is missing, Away marks the gap in the text. If Away
cannot tell whether a key got through, it stops sending input. Check the
new picture or prompt and select the pane again. Away never repeats an
earlier key when a connection returns.

## 18.4 On a phone

![The phone shows the serial sign-in prompt. Screen and serial sit above the text, with an extra row of keys above the phone keyboard.](img/console-phone.png)

**Figure 18.4** Switching consoles on a phone.

1. **Screen and serial** show one channel at a time. Switching keeps the
   other connection open and moves input to the selected writable pane.
2. **Serial** keeps the prompt above the keyboard. On the screen, two
   fingers zoom and one finger moves the pointer, as in [chapter 10](./phone.md).
3. **Keyboard** shows the phone's keys.
4. **The extra row** adds the keys the phone lacks. The selected channel
   takes those keys too.

## 18.5 Letting a client join

![Workshop asks to join Alex Urban's desktop on fin-app-02. Read is selected and Write is off. The person can decline or allow read only.](img/console-grant-computer.png)

**Figure 18.5** An MCP client asks to join a desktop.

1. **Who and where.** Away names the client, the person it acts for, the
   exact session or channel, and when access ends. Here Workshop wants to
   join Alex Urban's open desktop for ten minutes.
2. **Read** lets the client see what the session shows. A desktop can show
   private information. A session of programs can show every open window
   in that session, even if you have only one in front.
3. **Write** adds the ability to send input. It includes Read. You decide
   separately when to give the client control. For a physical console,
   check the channel. A grant for the screen never includes Serial.
4. **Allow read only** grants just what is selected. With Write selected,
   the button says **allow read and write**. Declining or closing the
   request gives the client nothing.

A client acts under your sign-in and the rules in force. Read alone
lets the client join your existing connection. Joining a session of
programs never starts a second copy. If the session has ended, the request
ends there.

**Opening a new session** is a separate choice. Before the client opens
anything, you must name the machine and way in, authorise opening it, grant
Write and give control. For a published program you must also name that
program. The new session appears immediately in [sessions](./sessions.md).
You can join to watch without interrupting the client.

## 18.6 Taking back control

![The boot menu fills the window above a persistent line naming Workshop, its rights and time left. The person can take back control, pause sharing or stop sharing.](img/console-control-computer.png)

**Figure 18.6** Taking back control of the physical console.

1. **The picture** is the same one the client sees. In this example you
   granted Read and Write for the physical screen and chose **give control**.
2. **The line at the foot** stays visible even when the session's bar is
   closed. It names the client, what it can do, who has control and the
   time left. The [sessions page](./sessions.md) shows this too.
3. **Take back control** stops the client's input immediately. Using the
   local controls also takes control back. The client can still read while
   its Read grant lasts. It needs another handover before it can type again.
4. **Stop sharing** ends both rights immediately. Your session stays open.

Away accepts input from one writer at a time across both console panes.
Taking over discards waiting input. It cannot undo a key the machine has
already received. Someone standing at the machine can still use its own
keyboard.

Choose **pause sharing** before entering anything private. Away suspends
sharing during its own sign-in and when it recognises a protected prompt.
It cannot recognise every prompt on a screen or serial line. Before
resuming, check that private information is off the screen. The client sees
a fresh view and receives no history from the pause. It may retain anything
it saw earlier.

## 18.7 Sharing text

![Workshop has Read only on a shell showing test results. The person keeps the keyboard and can pause or stop sharing.](img/console-shell-computer.png)

**Figure 18.7** An MCP client reads a shell.

1. **The shell** shows six passing tests. The client can read the current
   text and new output. The same applies to a serial console.
2. **Read only** leaves the keyboard with you. To let the client type, you
   would have to grant Write and give it control.
3. **Stop sharing** ends the client's access without closing the shell.

## 18.8 Letting a client type on Serial

![The physical screen shows a sign-in prompt. In the serial pane Workshop has typed pwd at the shell prompt. The cursor follows the d.](img/console-write-computer.png)

**Figure 18.8** An MCP client writes to the serial console.

1. **Screen** stays visible to you. Workshop has no grant to see it or use
   its keyboard and pointer.
2. **Workshop has control** marks the serial pane. Here you signed in
   yourself before granting the client Read and Write and giving it control.
3. **The cursor** follows `pwd`. Workshop typed the three letters. Sending
   Return to ask for the current directory is a separate action. If the
   prompt changes first, the client must look again.
4. **Take back control** stops the client before it can send another key.
   Text that has reached the machine stays there. You can edit or clear
   the line yourself.

The same rules apply to a shell. When delivery is uncertain, the client
must look again before deciding what to do. Away never sends the input
again on its own. The tools receive neither Away's sign-in secrets nor the
machine's kept password.

## 18.9 Words

| Where | Text |
|---|---|
| The machine's page | physical console · See what build-01 shows as it starts. Anyone at the machine can see what you do on its screen. · screen (KVM) · serial · side by side |
| Pane headings and controls | screen (KVM) · serial · keyboard here · read only · screen only · serial only · leave screen · leave serial |
| A busy serial console | serial console in use · Someone else is using the serial console on build-01. You can still use the screen. · try again |
| Waiting | waiting for a picture · waiting for serial text |
| A gap | picture out of date · some serial text is missing · Check the prompt and select the pane again. |
| Uncertain delivery | The machine may have received your last key. Check before sending it again. |
| Asking to join | share this desktop? · Workshop wants to join your open desktop. Choose what this AI assistant can do through MCP. |
| Asking to open | open a new session? · Workshop wants to open a shell on build-01 as you. · allow opening and give control |
| Grant | Client · Session · As · Until · Read · Write · decline · allow read only · allow read and write |
| Desktop rights | See the whole desktop, including anything private on screen. · Use the keyboard and pointer as you. You can take back control at any time. |
| Client present | Workshop (AI) controls the screen of build-01. · MCP · Read and Write · 8 min left |
| Serial input | Workshop has control · Workshop (AI) controls Serial on build-01. |
| Client observing | Workshop (AI) can read the shell on build-01. · MCP · Read only · 8 min left |
| Control and sharing | give control · take back control · pause sharing · resume sharing · stop sharing |
| Sharing ends | Sharing with Workshop ended. · Access expired. |

## 18.10 What the figures draw

<!-- generated: draws -->
| Figure | Draws |
|---|---|
| 18.1 Opening the physical console on a machine | [Choose a desktop, a program, a shell or the physical console on a machine](../capabilities/app.md#finding-a-machine), [Open the physical screen and work the keyboard and pointer during startup](../capabilities/session.md#the-physical-console), [Open the serial console, read its output and send text and control keys](../capabilities/session.md#the-physical-console), [Set viewing and input rights for each console channel independently of desktop access](../capabilities/admin.md#who-reaches-what) |
| 18.2 The physical screen and serial console side by side | [Open the physical screen and work the keyboard and pointer during startup](../capabilities/session.md#the-physical-console), [Open the serial console, read its output and send text and control keys](../capabilities/session.md#the-physical-console), [See screen and serial side by side, or switch between them on a phone](../capabilities/session.md#the-physical-console), [Choose which channel receives the keyboard and see that choice before typing](../capabilities/session.md#the-physical-console), [Fit the machine's screen to the window, and follow when its size changes](../capabilities/session.md#the-picture) |
| 18.3 The serial console is busy | [Keep working when one channel is busy, silent or disconnected](../capabilities/session.md#the-physical-console), [Open the physical screen and work the keyboard and pointer during startup](../capabilities/session.md#the-physical-console), [See screen and serial side by side, or switch between them on a phone](../capabilities/session.md#the-physical-console) |
| 18.4 Switching consoles on a phone | [Find a machine and open it on a phone, with every page fitted to it](../capabilities/session.md#on-a-phone-or-a-tablet), [See screen and serial side by side, or switch between them on a phone](../capabilities/session.md#the-physical-console), [Choose which channel receives the keyboard and see that choice before typing](../capabilities/session.md#the-physical-console), [Open the serial console, read its output and send text and control keys](../capabilities/session.md#the-physical-console) |
| 18.5 An MCP client asks to join a desktop | [Choose a client, a session or a named machine, a channel and an expiry for Read and Write](../capabilities/app.md#sessions-over-mcp), [Join a session without launching anything or taking its keyboard](../capabilities/app.md#sessions-over-mcp), [Read a current picture of the desktop, published program or physical screen](../capabilities/app.md#sessions-over-mcp), [Send keys, type text, move the pointer, click, drag and scroll](../capabilities/app.md#sessions-over-mcp) |
| 18.6 Taking back control of the physical console | [See which client is watching or controlling the session and when access ends](../capabilities/app.md#sessions-over-mcp), [Send keys, type text, move the pointer, click, drag and scroll](../capabilities/app.md#sessions-over-mcp), [Take back control and let the client continue to read](../capabilities/app.md#sessions-over-mcp), [Pause sharing for private input and resume from a fresh view](../capabilities/app.md#sessions-over-mcp), [Stop sharing with the client while continuing to work](../capabilities/app.md#sessions-over-mcp), [Choose which channel receives the keyboard and see that choice before typing](../capabilities/session.md#the-physical-console) |
| 18.7 An MCP client reads a shell | [See which client is watching or controlling the session and when access ends](../capabilities/app.md#sessions-over-mcp), [Read the output of a shell or serial console from a position](../capabilities/app.md#sessions-over-mcp), [Stop sharing with the client while continuing to work](../capabilities/app.md#sessions-over-mcp) |
| 18.8 An MCP client writes to the serial console | [Write text, line endings and control keys to a shell or serial console](../capabilities/app.md#sessions-over-mcp), [Read the output of a shell or serial console from a position](../capabilities/app.md#sessions-over-mcp), [See which client is watching or controlling the session and when access ends](../capabilities/app.md#sessions-over-mcp), [Take back control and let the client continue to read](../capabilities/app.md#sessions-over-mcp), [Reject repeated or stale input, including after a lost reply](../capabilities/app.md#sessions-over-mcp), [See screen and serial side by side, or switch between them on a phone](../capabilities/session.md#the-physical-console), [Choose which channel receives the keyboard and see that choice before typing](../capabilities/session.md#the-physical-console) |
<!-- end: draws -->
