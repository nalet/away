# Physical console

Open a machine and choose **screen (KVM)**, **serial**, or both. Each pane
connects independently. Select the pane that should receive the keyboard.
The pointer belongs to the screen. On a phone, switch panes to see the
other connection. A disconnected pane cannot receive input. A busy serial
line stays with its current user.

If a powered-on machine shows **No Signal**, wait for the controller to
finish opening, select **use keyboard here** on the screen pane and move
the pointer over the picture. A sleeping display may take a few seconds
to wake. If another viewer already controls the screen, use that viewer
or wait for it to disconnect. Away never takes over a controller session.

The screen comes from the controller's AMI HTML5 viewer. Serial uses IPMI
2.0 Serial over LAN (SOL), with authenticated encryption using cipher suite
17. The controller decides which physical UART it carries. To see COM1, the
machine must route COM1 there and the firmware or operating system must
write to it. A silent line can be connected. Away leaves firmware, serial
configuration and power settings alone.

## Give each channel its own entry

The example uses two entries in the [machine files](./machines.md). Both
use the same console label and controller address. The label can also be
the name of the machine's ordinary desktop entry. The access rules match
the distinct entry names. Replace both sample identities before use.

```yaml
machines:
  - name: build-01-kvm
    kind: linux
    address: controller.example
    console: build-01
    desktop: { over: kvm }
    account: viewer
    pin: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
    signs-in: { kept: build-01-screen }
    input: [operators]
  - name: build-01-serial
    kind: linux
    address: controller.example
    console: build-01
    desktop: { over: serial }
    account: operator
    pin: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
    signs-in: { kept: build-01-line }
    input: [operators]
rules:
  - name: see-the-screen
    who: [observers, operators]
    reaches: build-01-kvm
  - name: use-the-line
    who: operators
    reaches: build-01-serial
```

* A matching rule gives viewing access. Only members of a group in
  `input` who also have viewing access can send input. Omit `input` for a
  view-only channel. Leave clipboard, programs, collections and shell off
  these entries. The controller account and pin stay off the user's page.
* Give each account just the privileges needed for that channel. Save the
  passwords under the two names on Away's [passwords page](./install.md#kept-passwords)
  or supply the installation's kept secrets. No browser prompt substitutes
  for a missing controller password. The issuer releases a password for an
  authorised session, after checking the user's sign-in again.
* For KVM, obtain the trusted controller certificate independently. Use
  the 64 hex digits of SHA-256 over the leaf certificate in DER form.
  For example, on an administrator's verified copy use
  `openssl x509 -in controller.pem -outform DER | openssl dgst -sha256`.
  Refresh the pin through the same trusted process when renewing the
  certificate. The viewer checks it for HTTPS and secure WebSockets.
* For SOL, use the 16 bytes from the controller's IPMI Get System GUID
  response in wire order, as 32 hex digits without separators. UUID display
  tools may reorder the first fields. Verify the GUID independently. The
  controller must support IPMI 2.0, an operator session and cipher suite 17.
  Use an ASCII account name of at most 16 bytes and a password of at most
  20 bytes. The connection never deactivates another user's payload.

## Open KVM directly in the browser

For a direct link beside **serial**, add `kvm-url: https://controller.example/`
to the serial entry. Use an HTTPS hostname without credentials, port, path,
query or custom fragment. For AMI controllers, the fixed suffix
`/#remote_control` opens the Remote Control section after sign-in.
Only people with access to that serial entry see the link.
**Open KVM in browser** opens the controller in a new tab without sending
a referrer. Sign in there separately and launch its KVM viewer. The controller
manages access in that tab. Away keeps serial available and sends neither
the link nor the external screen to MCP.

A direct link needs no KVM entry or viewer in Away. The person's browser
must be able to reach the controller and trust its HTTPS certificate.

## Install the optional viewer

Serial is part of the Rust gateway. For KVM, use the signed
`ghcr.io/nalet/away:ami-<version>` image with the same version as the
published chart. Supply its verified digest in the chart values. For a
local build, `make viewer` creates `away-ami:dev` from the repository root.
The following example assumes sign-in, PostgreSQL, kept passwords and
network rules are already configured.

```yaml
console:
  controllers:
    - cidr: 192.0.2.10/32
      kvm: true
      serial: true
  viewer:
    image: registry.example/away-ami:example
```

Use one IPv4 address per controller. Here `controller.example` must resolve
to `192.0.2.10`. The chart grants TCP 443 for KVM and UDP 623 for serial
only on the selected addresses. Remove any general permission for TCP 443
from the gateway's machine ports. An installation using only serial can
omit the viewer entirely.

The gateway hands the viewer the fixed destination, certificate pin and
account over a private Unix socket at `/run/away/console/kvm.sock`. The
viewer runs a separate ephemeral browser per connection and
returns canvas pixels. It does not forward a controller page to the person
or the MCP client. Keep browser debugging, traces and request logs off.
The viewer is part of the gateway's trust boundary.

**Chromium sandbox.** Use a non-root runtime that allows Chromium to create
its nested user namespace. Some default container profiles prevent this.
The optional chart value `console.viewer.seccompProfile` names a reviewed
Localhost profile relative to the node's seccomp directory, for example
`profiles/away-viewer.json`. It applies to the viewer alone. The chart
does not install profiles on the nodes. In our isolated Linux test we used
the [Playwright Docker profile](https://playwright.dev/docs/docker#recommended-docker-configuration)
with the additional `chroot` system call allowed inside the namespace. We
dropped all container capabilities and kept the root filesystem read-only.
See [the viewer tests](../adapters/ami/viewer.test.js) for a synthetic
controller that requires no infrastructure account.

### Firefox on restricted Linux runtimes

The separate `Dockerfile.firefox` image runs Playwright's pinned Firefox
build. Use it only on Linux hosts enforcing seccomp with the same dropped
capabilities, read-only root and private temporary memory as the chart.
The browser opens a synthetic page first. Before reading any page from
the controller it requires an isolated web process with no capabilities,
no privilege escalation and a seccomp filter in addition to the container
filter. An unreadable process status or missing filter fails the connection.
WebRTC is disabled and controller traffic uses the same pinned transport.

A runtime that denies unprivileged user namespaces prevents Firefox
from using the additional namespace layer. Review
[Mozilla's explanation](https://support.mozilla.org/en-US/kb/linux-security-warning)
before choosing this variant. It needs no change to node security profiles.

The Firefox workflow publishes its tested Linux AMD64 image as
`ghcr.io/nalet/away:ami-firefox-<full commit>`. Verify its digest against
the identity of `.github/workflows/viewer-firefox.yml` on main and set
`console.viewer.image` to the verified digest. The two viewers speak the
same private socket protocol. Choose one explicitly for the installation.

## Verification and limits

Run `npm --prefix adapters/ami ci --ignore-scripts` and then
`AWAY_CHROME_CHANNEL=chrome npm --prefix adapters/ami test` on a machine
with Chrome, or set `AWAY_CHROMIUM` to the executable instead. The tests
check the certificate before HTTP traffic, reject other origins, restrict
input to the canvas and verify a picture and balanced input events over
a local TLS connection. `bash chart/tests/console.sh` checks the opt-ins.
The gateway tests also exercise a simulated SOL controller. The ignored
`serial_without_input` test opens a real slot briefly when supplied with
`AWAY_TEST_HOST`, `AWAY_TEST_GUID` and `AWAY_TEST_ACCOUNT_FILE` pointing to
a private file holding one `user:password` line. Use it only on an authorised
controller with a free slot.

| Check | Result for this implementation |
|---|---|
| AMI H5Viewer on ASRock Rack firmware 10.03.00 and ASUS ASMB11 firmware 1.2.37 | Both supplied an 800 × 600 framebuffer showing the controller's powered-off message. A changing desktop, firmware menus and input still need a running test machine. |
| SOL on the same two controllers | Both authenticated, activated and closed the connection. Neither sent text during the observation. Real COM1 output and input are unverified. |
| Browser and gateway | Tested with synthetic pictures, serial output, keyboard and pointer input, loss of a channel, a busy slot and human takeover. |

The first adapter expects the English AMI H5Viewer controls and a binary
WebSocket on the same origin. Other viewer layouts and protocols need
separate verification. The terminal shows 80 columns and 25 rows with
bounded scrollback and common ANSI controls. KVM text actions use printable
ASCII on a US keyboard layout. Use explicit keys for shortcuts. See
[sharing a session over MCP](./mcp.md) for the optional assistant controls.
