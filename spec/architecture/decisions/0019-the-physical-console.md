# ADR-0019: The physical console

**Status:** Proposed · 2026-12-17. An [initial implementation](../../../docs/console.md) opens both channels. Package 17 still needs a running test machine for video and input checks.

## Context

When a machine stops at a boot prompt, there may be no desktop or shell to
open. Its management controller can still show the screen and pass keys and
pointer movements to the machine (KVM). Where the machine sends its output
to a serial port, the controller may also carry those characters over the
network (IPMI Serial over LAN, or SOL). A person watching both might see the
boot menu on one and the reason the machine stopped on the other.

The two paths can reach the same prompt. Sending Return on both can answer
two questions. A controller can also be in use by somebody else, or offer
only one of the paths. The [physical console](../../capabilities/session.md#the-physical-console)
has to keep these distinctions visible.

## Decision

1. **One machine has one physical console with two independent channels.**
   The machine's entry names its controller, the supported adapter, the
   addresses and ports it may use, its expected identity and the kept account
   for each enabled channel. Each has its own rights to see and to send input.
   A right to the desktop, a shell or the other channel gives neither.
   A person can open KVM, Serial or both side by side. Each shows its own
   state and can be disconnected and opened again on its own.
2. **Only the gateway reaches the controller.** The chart allows just the
   configured destinations. The gateway refuses an address supplied by a
   client or a redirect outside that set. It checks the rule and records
   the opening per channel. The issuer opens the kept controller password
   for that connection alone, as in
   [ADR-0017](./0017-away-keeps-the-secrets-of-machines-sealed.md).
   The account needs only the rights to use that console. Controller
   credentials, cookies and session keys stay out of pages, tools and logs.
   Signing in at the machine's own prompt is a separate act.
3. **KVM uses an adapter proven for the controller.** A controller can
   advertise a [vendor-specific KVM protocol](https://redfish.dmtf.org/schemas/v1/DSP0268_2025.2.pdf#page=857).
   The gateway checks the controller's TLS certificate against the configured
   trust and name or pin before sending the password. It checks every further
   connection too. The adapter decodes video into the gateway's
   [picture](./0004-the-session-and-its-picture.md). Only the picture, keys
   and pointer cross the usual session connection. The page fits the picture
   to the pane and maps the pointer back to the machine's coordinates.
4. **Serial uses IPMI 2.0 SOL.** The gateway requires RMCP+ with mutual
   authentication, integrity and encryption, a credential unique to the
   controller and a match to its configured identity. It refuses weaker
   negotiation or a changed identity. It activates only the machine's serial
   payload. The configured port might be different from COM1. Verify the
   firmware and operating system redirection separately, including the line
   speed. Away never changes either setting. A busy channel stays with its holder. A disabled one stays
   disabled. The person sees text through the
   [shell's screen](./0005-the-shells-screen-in-the-browser.md) even when
   the machine is still in firmware.
5. **Input has one destination.** The person selects a writable pane and
   sees which one has focus. The two panes share a single writer. The gateway
   accepts input only from that writer for the selected channel.
   On a switch, a drop or loss of a right it discards pending input,
   releases held keys and buttons where
   possible and clears focus. The other pane never inherits a keystroke.
   The same check applies to [a client using MCP](./0020-sessions-over-mcp.md).
6. **A gap is visible.** The gateway bounds frame sizes, serial history,
   queues and retry time. It marks a stale picture and asks for a complete
   frame. For SOL it tracks sequence numbers and accepted character counts,
   acknowledges duplicates without displaying them twice, and limits
   [retries](https://www.intel.co.jp/content/dam/www/public/us/en/documents/product-specifications/ipmi-v2-rev1-1-spec-rev-6-addendum.pdf#page=98)
   to the current connection. On exhausted retries or uncertain delivery it
   stops input, marks the gap and requires a fresh look and selection.
   It never replays input into a new connection.
7. **Leaving releases only what Away opened.** The gateway closes its KVM
   connection and deactivates its own SOL payload as each is left. It records
   who used which channel, when, the result and the reason it ended. It
   keeps no transcript, pictures or keys in the record.

### Validation

For each of two controller families, prove the adapter against a named
model and firmware on an authorised test machine. Publish the combinations
that worked. Check the picture and serial output independently, then
show both together and send a harmless key to
one pane at a time. Use a stand-in to change identity, refuse access, occupy
one channel, lose acknowledgements and cut either connection. The other
channel must keep working. Verify the record and that no input crosses
panes or survives reconnection.

## Consequences

- Someone at the machine or using another console can see or change the same
  screen. Away controls its own writers. It cannot lock a physical keyboard.
- Support depends on the controller and firmware, and on serial redirection
  already being set up at the machine. A quiet serial port can be connected.
- Even ordinary keys can change a machine at a boot prompt. Granting input
  needs the same care as letting someone use the keyboard at the machine.

### What this rules out

- No power, reset, boot order, firmware, virtual media or controller settings
  operations. Away never starts or restarts the machine to get a picture.
- No general IPMI command interface, controller web page, arbitrary serial
  port, forced takeover of another console or automatic fallback to another
  channel.
